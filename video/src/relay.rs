//! The player's way out: it reads from an address on the Brick itself, and Saran fetches the
//! bytes from where they really are, a piece at a time. The Brick's FFmpeg has no https and
//! can't be given a key; here both are done as everywhere else in Saran, and nothing private
//! is in an address or a log. (YouTube also slows a file down that is asked for in one go.)
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, OnceLock};

/// Gets the bytes from the first to the last, both included ("Range: bytes=first-last").
pub type Ask = Arc<dyn Fn(u64, u64) -> Result<ureq::Response, String> + Send + Sync>;

const PIECE: u64 = 2 << 20;
/// Read ahead of the player: this many blocks, 16 MB when they are full.
const BLOCK: usize = 64 << 10;
const AHEAD: usize = 256;
/// Videos that can still be asked for: the ones opened last.
const KEPT: usize = 12;

struct Relay {
    port: u16,
    open: Mutex<VecDeque<(String, Ask)>>,
}

fn relay() -> Result<&'static Relay, String> {
    static ONE: OnceLock<Result<Relay, String>> = OnceLock::new();
    let first = ONE.get().is_none();
    let mut door = None;
    let r = ONE.get_or_init(|| {
        let l = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = l.local_addr().map_err(|e| e.to_string())?.port();
        door = Some(l);
        Ok(Relay { port, open: Default::default() })
    });
    let r = r.as_ref().map_err(|e| e.clone())?;
    if let Some(l) = door.filter(|_| first) {
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                std::thread::spawn(move || serve(s, r));
            }
        });
    }
    Ok(r)
}

/// An address on the Brick for what `ask` gets.
pub fn address(ask: Ask) -> Result<String, String> {
    let r = relay()?;
    // a name nobody else on the Brick can guess
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| e.to_string())?;
    let name = format!("/{}", b.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let mut open = r.open.lock().unwrap();
    open.push_back((name.clone(), ask));
    if open.len() > KEPT {
        open.pop_front();
    }
    Ok(format!("http://127.0.0.1:{}{name}", r.port))
}

/// "bytes=5-" → (5, None), "bytes=5-9" → (5, Some(9)).
fn wanted(range: &str) -> (u64, Option<u64>) {
    let (a, b) = range.trim().strip_prefix("bytes=").and_then(|r| r.split_once('-')).unwrap_or(("0", ""));
    (a.parse().unwrap_or(0), b.parse().ok())
}

/// The size of the whole file, from "bytes 0-9/1234".
fn total(r: &ureq::Response) -> Option<u64> {
    r.header("content-range")?.rsplit('/').next()?.trim().parse().ok()
}

fn serve(mut s: TcpStream, r: &Relay) -> Option<()> {
    let mut lines = BufReader::new(s.try_clone().ok()?).lines();
    let first = lines.next()?.ok()?;
    let mut range = String::new();
    for l in lines.map_while(Result::ok).take_while(|l| !l.is_empty()) {
        if let Some((_, v)) = l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("range")) {
            range = v.to_string();
        }
    }
    let ask = r.open.lock().unwrap().iter().find(|o| Some(o.0.as_str()) == first.split(' ').nth(1)).map(|o| o.1.clone());
    let Some(ask) = ask else {
        return s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").ok();
    };
    let (mut at, last) = wanted(&range);
    let mut piece = ask(at, last.unwrap_or(u64::MAX).min(at + PIECE - 1)).ok();
    let Some(size) = piece.as_ref().and_then(total) else {
        return s.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").ok();
    };
    let last = last.unwrap_or(u64::MAX).min(size.checked_sub(1)?);
    s.write_all(format!("HTTP/1.1 206 Partial Content\r\nAccept-Ranges: bytes\r\nConnection: close\r\nContent-Length: {}\r\nContent-Range: bytes {at}-{last}/{size}\r\n\r\n", last + 1 - at).as_bytes()).ok()?;
    // fetched ahead of the player on a thread of its own, so a slow moment on the Wi-Fi isn't seen
    let (put, get) = std::sync::mpsc::sync_channel::<Vec<u8>>(AHEAD);
    std::thread::spawn(move || {
        let mut failed = 0;
        while at <= last && failed < 4 {
            let before = at;
            if let Ok(p) = piece.take().map(Ok).unwrap_or_else(|| ask(at, last.min(at + PIECE - 1))) {
                let (mut from, mut buf) = (p.into_reader(), vec![0u8; BLOCK]);
                while let Ok(n @ 1..) = from.read(&mut buf) {
                    if put.send(buf[..n].to_vec()).is_err() {
                        return; // the player hung up, to read elsewhere or for good
                    }
                    at += n as u64;
                }
            }
            failed = if at == before { failed + 1 } else { 0 };
            if failed > 0 {
                std::thread::sleep(std::time::Duration::from_millis(400 * failed));
            }
        }
    });
    get.iter().try_for_each(|b| s.write_all(&b)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server that knows only ranges, and drops every third answer half way.
    fn source(data: Arc<Vec<u8>>) -> Ask {
        let n = Arc::new(Mutex::new(0));
        Arc::new(move |a, b| {
            let mut n = n.lock().unwrap();
            *n += 1;
            let (a, b) = (a as usize, (b as usize).min(data.len() - 1));
            let end = if *n % 3 == 0 { a + (b - a) / 2 } else { b };
            let body = String::from_utf8(data[a..=end].to_vec()).unwrap();
            format!("HTTP/1.1 206 OK\r\nContent-Range: bytes {a}-{b}/{}\r\n\r\n{body}", data.len()).parse().map_err(|_| "bad".into())
        })
    }

    #[test]
    fn a_file_in_pieces_arrives_whole() {
        let data: Arc<Vec<u8>> = Arc::new((0..7_000_001u32).map(|i| b'a' + (i % 23) as u8).collect());
        let url = address(source(data.clone())).unwrap();
        for (range, want) in [(None, &data[..]), (Some("bytes=6000000-"), &data[6_000_000..]), (Some("bytes=5-9"), &data[5..10])] {
            let mut q = ureq::get(&url);
            if let Some(r) = range {
                q = q.set("Range", r);
            }
            let mut got = vec![];
            q.call().unwrap().into_reader().read_to_end(&mut got).unwrap();
            assert!(got == want, "{range:?}: {} of {}", got.len(), want.len());
        }
        assert!(ureq::get(&url[..url.len() - 1]).call().is_err());
    }
}
