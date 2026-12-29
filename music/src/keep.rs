//! The library kept on the Brick, so a page is there at once: every list and cover seen is
//! saved in internal memory. A saved list is asked for again only when Navidrome has scanned
//! its folders since, when a favourite changed here, or after `OLD` (play counts and
//! playlists change without a scan); the page then updates quietly.
use crate::api::{Entry, Kind, Server};
use saranpod_ui::ipc::Song;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DIR: &str = "/mnt/UDISK/saranpod/music-cache";
const OLD: u64 = 10 * 60;
/// How long the server's answer about its last scan is believed.
const ASK: Duration = Duration::from_secs(60);
/// Covers kept, at most; the oldest go first.
const COVERS_MAX: u64 = 300 << 20;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Letters and digits stay; anything else could mean something in a file name.
fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || "-_@".contains(c) { c } else { '_' }).take(120).collect()
}

/// This account's folder: another server or account (the settings file changed) starts anew.
fn dir(srv: &Server) -> PathBuf {
    PathBuf::from(DIR).join(srv.account())
}

fn write(path: PathBuf, b: &[u8]) {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // two threads may save the same cover: each its own unfinished file
    let tmp = path.with_extension(format!("{:?}.new", std::thread::current().id()).replace(['(', ')'], ""));
    if std::fs::write(&tmp, b).and_then(|_| std::fs::rename(&tmp, &path)).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

// ---- lists: a line about the list, then one line for each entry

fn text(es: &[Entry]) -> String {
    let c = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let mut out = String::with_capacity(es.len() * 200);
    for e in es {
        let k = match e.kind {
            Kind::Playlist => "p",
            Kind::Artist => "r",
            Kind::Album => "a",
            Kind::Song(_) => "s",
        };
        out += &[k, &c(&e.id), &c(&e.title), &c(&e.sub), &c(&e.cover)].join("\t");
        if let Kind::Song(s) = &e.kind {
            out += &format!("\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", c(&s.artist), c(&s.album), c(&s.cover), c(&s.suffix), s.duration, s.starred as u8, s.bits, s.rate, s.kbps, s.plays);
            out += &format!("\t{}", c(&s.added));
        }
        out.push('\n');
    }
    out
}

fn entry(l: &str) -> Option<Entry> {
    let f: Vec<&str> = l.split('\t').collect();
    let t = |i: usize| f.get(i).map(|s| s.to_string());
    let n = |i: usize| f.get(i).and_then(|s| s.parse::<u32>().ok());
    let kind = match *f.first()? {
        "p" => Kind::Playlist,
        "r" => Kind::Artist,
        "a" => Kind::Album,
        _ => Kind::Song(Song {
            id: t(1)?,
            title: t(2)?,
            artist: t(5)?,
            album: t(6)?,
            cover: t(7)?,
            suffix: t(8)?,
            duration: n(9)?,
            starred: n(10)? == 1,
            bits: n(11)?,
            rate: n(12)?,
            kbps: n(13)?,
            plays: n(14)?,
            added: t(15)?,
        }),
    };
    Some(Entry { id: t(1)?, title: t(2)?, sub: t(3)?, cover: t(4)?, kind })
}

/// A saved list, and whether it still holds (else ask the server again).
pub fn get(srv: &Server, key: &str) -> Option<(Vec<Entry>, bool)> {
    let t = std::fs::read_to_string(dir(srv).join(safe(key))).ok()?;
    let (head, body) = t.split_once('\n')?;
    let (at, scan) = head.split_once('\t')?;
    let at: u64 = at.parse().ok()?;
    let es: Vec<Entry> = body.lines().filter_map(entry).collect();
    if es.is_empty() {
        return None;
    }
    let changed = std::fs::read_to_string(dir(srv).join("changed")).ok().and_then(|t| t.parse::<u64>().ok()).unwrap_or(0);
    let holds = now().saturating_sub(at) < OLD && at > changed && scan == last_scan(srv, false);
    Some((es, holds))
}

/// Save a list; true when it is not what was saved before.
pub fn put(srv: &Server, key: &str, es: &[Entry]) -> bool {
    // the SD card's songs stand in while the server is away: not the library
    if es.is_empty() || es.iter().any(|e| e.id.starts_with("local-") || e.id.starts_with("file:")) {
        return true;
    }
    let path = dir(srv).join(safe(key));
    let new = text(es);
    let same = std::fs::read_to_string(&path).is_ok_and(|t| t.split_once('\n').is_some_and(|(_, b)| b == new));
    write(path, format!("{}\t{}\n{new}", now(), last_scan(srv, true)).as_bytes());
    !same
}

/// A favourite changed here: every saved list may show it.
pub fn changed(srv: &Server) {
    write(dir(srv).join("changed"), now().to_string().as_bytes());
}

/// When Navidrome last scanned its folders, and what it found. `ask` false never waits for
/// the server: the last answer, which a list being checked in the background brings up to date.
pub fn last_scan(srv: &Server, ask: bool) -> String {
    static LAST: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let file = dir(srv).join("scan");
    let mut l = LAST.lock().unwrap();
    if ask && l.as_ref().is_none_or(|l| l.0.elapsed() > ASK) {
        if let Ok(v) = srv.call("getScanStatus", "") {
            let s = &v["scanStatus"];
            let t = format!("{} {}", s["lastScan"].as_str().unwrap_or(""), s["count"]);
            write(file.clone(), t.as_bytes());
            *l = Some((Instant::now(), t));
        }
    }
    l.as_ref().map(|l| l.1.clone()).unwrap_or_else(|| std::fs::read_to_string(file).unwrap_or_default())
}

// ---- covers (Navidrome's cover ids change when the picture does)

pub fn cover(srv: &Server, id: &str, size: u32) -> Option<Vec<u8>> {
    std::fs::read(dir(srv).join("covers").join(safe(&format!("{id}@{size}")))).ok().filter(|b| !b.is_empty())
}

pub fn put_cover(srv: &Server, id: &str, size: u32, b: &[u8]) {
    write(dir(srv).join("covers").join(safe(&format!("{id}@{size}"))), b);
}

/// Once per start: other accounts' folders go, and the oldest covers past the limit.
pub fn tidy(srv: &Server) {
    let mine = dir(srv);
    for d in std::fs::read_dir(DIR).into_iter().flatten().flatten() {
        if d.path() != mine {
            let _ = std::fs::remove_dir_all(d.path());
        }
    }
    let mut v: Vec<(SystemTime, u64, PathBuf)> = std::fs::read_dir(mine.join("covers")).into_iter().flatten().flatten().filter_map(|f| f.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), f.path())))).collect();
    let mut total: u64 = v.iter().map(|f| f.1).sum();
    v.sort();
    for (_, n, p) in v {
        if total <= COVERS_MAX {
            break;
        }
        let _ = std::fs::remove_file(p);
        total -= n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_comes_back_as_it_was() {
        let sg = Song { id: "s1".into(), title: "Tab\there".into(), artist: "A".into(), album: "B".into(), plays: 7, starred: true, added: "2026".into(), ..Default::default() };
        let es = vec![
            Entry { id: "s1".into(), title: "Tab\there".into(), sub: String::new(), cover: "c".into(), kind: Kind::Song(sg) },
            Entry { id: "a1".into(), title: "Album".into(), sub: "x · 2020".into(), cover: String::new(), kind: Kind::Album },
        ];
        let t = text(&es);
        let back: Vec<Entry> = t.lines().filter_map(entry).collect();
        assert_eq!(text(&back), t);
        assert_eq!(back[0].title, "Tab here");
        assert!(matches!(&back[0].kind, Kind::Song(s) if s.plays == 7 && s.starred && s.added == "2026"));
        assert_eq!(safe("../al-1_é"), "___al-1__");
    }
}
