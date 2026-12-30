//! HLS radio (All India Radio and many others): a playlist that keeps naming the next few
//! seconds of sound, each a small file. `Hls` reads them one after the other and gives plain
//! AAC (ADTS), as if the station sent one endless stream, so the player needs to know nothing
//! about it. The files hold either that AAC already, or AAC wrapped in MPEG-TS (sometimes with
//! a still picture as video, which is left out).
use std::collections::VecDeque;
use std::io::Read;
use std::time::{Duration, Instant};

/// Fetch an address: (where it really was, after redirects; its bytes).
pub type Fetch = Box<dyn Fn(&str) -> Result<(String, Vec<u8>), String> + Send>;

/// How far from the newest piece to start: enough to ride out a slow moment.
const BEHIND: usize = 3;
/// Nothing new for this long: the station has stopped.
const GIVE_UP: Duration = Duration::from_secs(45);
/// The highest quality taken when there are several (bits a second).
const MAX_RATE: u64 = 200_000;

pub fn is_hls(url: &str) -> bool {
    url.split(['?', '#']).next().unwrap_or("").to_lowercase().ends_with(".m3u8")
}

#[derive(Debug, PartialEq)]
enum List {
    /// other playlists: (bits a second, address)
    Choices(Vec<(u64, String)>),
    Pieces { first: u64, pieces: Vec<(f32, String)>, target: f32, ended: bool },
}

/// `link` as found in the file at `base`, made whole.
fn join(base: &str, link: &str) -> String {
    if link.contains("://") {
        return link.into();
    }
    let base = base.split(['?', '#']).next().unwrap_or("");
    let host_at = base.find("://").map_or(0, |i| i + 3);
    if let Some(l) = link.strip_prefix("//") {
        return format!("{}//{l}", &base[..host_at.saturating_sub(2)]);
    }
    let path_at = base[host_at..].find('/').map_or(base.len(), |i| host_at + i);
    if link.starts_with('/') {
        return format!("{}{link}", &base[..path_at]);
    }
    let dir = base[path_at..].rfind('/').map_or(base.len(), |i| path_at + i);
    format!("{}/{link}", &base[..dir])
}

fn parse(base: &str, text: &str) -> Result<List, String> {
    if !text.trim_start_matches('\u{feff}').trim_start().starts_with("#EXTM3U") {
        return Err("The station sent something else".into());
    }
    let (mut choices, mut pieces) = (vec![], vec![]);
    let (mut rate, mut secs, mut first, mut target, mut ended) = (None, 0.0f32, 0, 10.0f32, false);
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(a) = l.strip_prefix("#EXT-X-STREAM-INF:") {
            let r = a.split(',').find_map(|p| p.trim().strip_prefix("BANDWIDTH=")).and_then(|v| v.parse().ok());
            rate = Some(r.unwrap_or(0));
        } else if let Some(v) = l.strip_prefix("#EXTINF:") {
            secs = v.split(',').next().and_then(|v| v.trim().parse().ok()).unwrap_or(0.0);
        } else if let Some(v) = l.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            first = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = l.strip_prefix("#EXT-X-TARGETDURATION:") {
            target = v.trim().parse().unwrap_or(10.0);
        } else if l == "#EXT-X-ENDLIST" {
            ended = true;
        } else if l.starts_with("#EXT-X-KEY:") && !l.contains("METHOD=NONE") {
            return Err("This station is locked".into());
        } else if l.starts_with("#EXT-X-MAP:") {
            return Err("This station's format isn't supported yet".into());
        } else if !l.starts_with('#') {
            match rate.take() {
                Some(r) => choices.push((r, join(base, l))),
                None => pieces.push((secs, join(base, l))),
            }
        }
    }
    Ok(if choices.is_empty() { List::Pieces { first, pieces, target: target.clamp(1.0, 30.0), ended } } else { List::Choices(choices) })
}

/// The best of the choices that isn't more than a radio needs (else the smallest).
fn choose(c: &[(u64, String)]) -> Option<&str> {
    c.iter().filter(|c| c.0 <= MAX_RATE).max_by_key(|c| c.0).or_else(|| c.iter().min_by_key(|c| c.0)).map(|c| c.1.as_str())
}

/// The AAC in one piece.
fn aac(b: Vec<u8>) -> Vec<u8> {
    if b.len() >= 188 && b[0] == 0x47 && b.get(188).is_none_or(|x| *x == 0x47) {
        return from_ts(&b);
    }
    // an ID3 tag (the time) comes before the sound
    let mut at = 0;
    while b.len() >= at + 10 && &b[at..at + 3] == b"ID3" {
        let n = b[at + 6..at + 10].iter().fold(0usize, |n, x| n << 7 | (*x & 0x7f) as usize);
        at += 10 + n;
    }
    b.get(at..).map(<[u8]>::to_vec).unwrap_or_default()
}

/// The first AAC track of an MPEG-TS file. Every length in it is checked: a broken packet is
/// left out.
fn from_ts(b: &[u8]) -> Vec<u8> {
    let (mut pmt, mut sound) = (None, None);
    let mut out = vec![];
    for p in b.chunks_exact(188).filter(|p| p[0] == 0x47) {
        let start = p[1] & 0x40 != 0;
        let pid = (p[1] as u16 & 0x1f) << 8 | p[2] as u16;
        let at = match p[3] >> 4 & 3 {
            1 => 4,
            3 => 5 + p[4] as usize,
            _ => continue, // no payload
        };
        let Some(d) = p.get(at..).filter(|d| !d.is_empty()) else { continue };
        if pid == 0 && start && pmt.is_none() {
            // the table of programmes: the first one's table is wanted
            pmt = table(d).and_then(|t| t.get(8..)?.chunks_exact(4).find(|e| e[0] != 0 || e[1] != 0).map(|e| (e[2] as u16 & 0x1f) << 8 | e[3] as u16));
        } else if Some(pid) == pmt && start && sound.is_none() {
            sound = table(d).and_then(|t| {
                let mut i = 12 + ((*t.get(10)? as usize & 0x0f) << 8 | *t.get(11)? as usize);
                while let Some(e) = t.get(i..i + 5) {
                    if e[0] == 0x0f {
                        return Some((e[1] as u16 & 0x1f) << 8 | e[2] as u16);
                    }
                    i += 5 + ((e[3] as usize & 0x0f) << 8 | e[4] as usize);
                }
                None
            });
        } else if Some(pid) == sound {
            let d = if start && d.starts_with(&[0, 0, 1]) { d.get(8).and_then(|n| d.get(9 + *n as usize..)).unwrap_or(&[]) } else { d };
            out.extend_from_slice(d);
        }
    }
    out
}

/// A table that starts in this payload, without its checksum.
fn table(d: &[u8]) -> Option<&[u8]> {
    let t = d.get(1 + d[0] as usize..)?;
    let n = (*t.get(1)? as usize & 0x0f) << 8 | *t.get(2)? as usize;
    t.get(..(3 + n).min(t.len()).checked_sub(4)?)
}

pub struct Hls {
    get: Fetch,
    list: String,
    next: Option<u64>, // the number of the piece to fetch next
    todo: VecDeque<(f32, String)>,
    out: Vec<u8>,
    at: usize,
    target: f32,
    ended: bool,
    fresh: Instant, // the last new piece
    got: usize,
}

impl Hls {
    pub fn open(url: &str, get: Fetch) -> Result<Hls, String> {
        let mut h = Hls { get, list: url.into(), next: None, todo: VecDeque::new(), out: vec![], at: 0, target: 10.0, ended: false, fresh: Instant::now(), got: 0 };
        for _ in 0..3 {
            let (at, b) = (h.get)(&h.list)?;
            match parse(&at, &String::from_utf8_lossy(&b))? {
                List::Choices(c) => h.list = choose(&c).ok_or("The station has nothing to play")?.into(),
                l => {
                    h.list = at;
                    h.add(l);
                    // the first piece now: some stations still list pieces that are long gone
                    return if h.fill().unwrap_or(false) { Ok(h) } else { Err("The station isn't on air".into()) };
                }
            }
        }
        Err("The station sent something else".into())
    }

    /// What is new in the list since last time.
    fn add(&mut self, l: List) {
        let List::Pieces { first, pieces, target, ended } = l else { return };
        let end = first + pieces.len() as u64;
        // where to go on; numbers that went back mean the station started again
        let from = match self.next {
            None if ended => first,
            None => end.saturating_sub(BEHIND as u64).max(first),
            Some(n) if n > end + 5 => end.saturating_sub(BEHIND as u64).max(first),
            Some(n) => n.max(first),
        };
        let new: Vec<_> = pieces.into_iter().skip((from - first) as usize).collect();
        if !new.is_empty() {
            self.fresh = Instant::now();
        }
        self.todo.extend(new);
        self.next = Some(from.max(end));
        (self.target, self.ended) = (target, ended);
    }

    fn fill(&mut self) -> std::io::Result<bool> {
        loop {
            if let Some((secs, u)) = self.todo.pop_front() {
                // (one that is gone already is skipped: the next one goes on)
                let b = (self.get)(&u).or_else(|_| {
                    std::thread::sleep(Duration::from_millis(300));
                    (self.get)(&u)
                });
                let b = b.map(|r| aac(r.1)).unwrap_or_default();
                if b.is_empty() {
                    continue;
                }
                (self.out, self.at) = (b, 0);
                self.got += 1;
                if self.ended && self.got > BEHIND {
                    std::thread::sleep(Duration::from_secs_f32(secs.clamp(0.0, 30.0))); // a recording: no faster than it plays
                }
                return Ok(true);
            }
            if self.ended || self.got == 0 {
                return Ok(false);
            }
            if self.fresh.elapsed() > GIVE_UP {
                return Err(std::io::Error::other("the station stopped"));
            }
            std::thread::sleep(Duration::from_secs_f32((self.target / 3.0).clamp(0.5, 4.0)));
            if let Ok((at, b)) = (self.get)(&self.list) {
                if let Ok(l) = parse(&at, &String::from_utf8_lossy(&b)) {
                    self.add(l);
                }
            }
        }
    }
}

impl Read for Hls {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if out.is_empty() || self.at >= self.out.len() && !self.fill()? {
            return Ok(0);
        }
        let n = out.len().min(self.out.len() - self.at);
        out[..n].copy_from_slice(&self.out[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_made_whole() {
        let b = "https://a.in/x/y/list.m3u8?k=1/2";
        assert_eq!(join(b, "p.ts"), "https://a.in/x/y/p.ts");
        assert_eq!(join(b, "/p.ts"), "https://a.in/p.ts");
        assert_eq!(join(b, "//c.in/p.ts"), "https://c.in/p.ts");
        assert_eq!(join(b, "http://c.in/p.ts"), "http://c.in/p.ts");
        assert!(is_hls(b) && !is_hls("https://a.in/live.mp3?x=.m3u8"));
    }

    #[test]
    fn the_right_quality_is_chosen() {
        let t = "#EXTM3U\n#EXT-X-STREAM-INF:PROGRAM-ID=1,AVERAGE-BANDWIDTH=9,BANDWIDTH=32000,CODECS=\"a,b\"\nlo.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=64000\nhi.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=900000\nvideo.m3u8\n";
        let Ok(List::Choices(c)) = parse("http://a/m.m3u8", t) else { panic!() };
        assert_eq!(choose(&c), Some("http://a/hi.m3u8"));
        assert!(parse("http://a/m.m3u8", "<html>").is_err());
        assert!(parse("http://a/m.m3u8", "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\np.ts").is_err());
    }

    #[test]
    fn a_station_plays_on_without_gaps_or_repeats() {
        // each look at the list moves on by one piece; piece 13 is missing on the server
        let n = std::sync::atomic::AtomicU64::new(10);
        let get: Fetch = Box::new(move |u| {
            if u.ends_with(".m3u8") {
                let s = n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let end = if s >= 13 { "#EXT-X-ENDLIST\n" } else { "" };
                let p: String = (s..s + 4).map(|i| format!("#EXTINF:0.01,\n{i}.aac\n")).collect();
                return Ok((u.into(), format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:{s}\n{p}{end}").into_bytes()));
            }
            let k = u.rsplit('/').next().unwrap().trim_end_matches(".aac");
            if k == "13" { Err("404".into()) } else { Ok((u.into(), format!("[{k}]").into_bytes())) }
        });
        let mut s = String::new();
        Hls::open("http://a/l.m3u8", get).unwrap().read_to_string(&mut s).unwrap();
        assert_eq!(s, "[11][12][14][15][16]");
    }

    #[test]
    fn a_station_that_is_gone_says_so_at_once() {
        let get: Fetch = Box::new(|u| if u.ends_with(".m3u8") { Ok((u.into(), b"#EXTM3U\n#EXTINF:9,\na.aac\n".to_vec())) } else { Err("404".into()) });
        assert_eq!(Hls::open("http://a/l.m3u8", get).err().as_deref(), Some("The station isn't on air"));
    }

    #[test]
    fn broken_pieces_do_no_harm() {
        // an ID3 tag is left out, also one that says it is longer than the file
        assert_eq!(aac([&b"ID3\x04\0\0\0\0\0\x02xx"[..], &[0xff, 0xf1]].concat()), [0xff, 0xf1]);
        assert!(aac(b"ID3\x04\0\0\x7f\x7f\x7f\x7f".to_vec()).is_empty());
        // packets full of anything
        let mut x = 12345u32;
        for _ in 0..3000 {
            let mut b: Vec<u8> = (0..188 * 6).map(|_| { x = x.wrapping_mul(1103515245).wrapping_add(12345); (x >> 16) as u8 }).collect();
            for (i, p) in b.chunks_exact_mut(188).enumerate() {
                p[0] = 0x47;
                if i < 3 { p[1] = 0x40 | p[1] & 1; p[2] = if i == 0 { 0 } else { p[2] }; if i == 0 { p[1] = 0x40; } }
            }
            let _ = aac(b);
        }
    }
}
