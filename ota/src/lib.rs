//! Saran OS updates: what one says about itself, and whether to believe it.
//!
//! The announcement (os.json, in the saran-os repository) is `{"release": "<JSON text>",
//! "signature": "<hex>"}`. The text names the package and its SHA-256, and is signed with
//! Saran's own key: an update replaces the whole system, so a web server's word isn't enough.
//! The program `saran-update` (main.rs) downloads and installs; Home only shows how it goes.
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

pub const URL: &str = "https://raw.githubusercontent.com/SirSharanChakradhar/saran-os/master/store/os.json";
/// The public half of the key releases are signed with (tools/src/mkrelease.rs has the other).
const KEY: &str = include_str!("../key.pub");
/// What is signed starts with this, so a signature can't be used for anything else.
pub const PURPOSE: &str = "saran-os release 1\n";

pub const SYSTEM: &str = "/usr/saranpod";
/// Everything an update needs, in internal memory.
pub const DIR: &str = "/mnt/UDISK/saranpod/update";
pub const PROGRAM: &str = "/usr/saranpod/bin/saran-update";
/// How it is going, for Home: see `Now`.
pub const STATUS: &str = saranpod_hw::busy::UPDATE;

pub fn file(name: &str) -> String {
    format!("{DIR}/{name}")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Release {
    pub version: String,
    pub date: String,
    pub size: u64,
    pub sha256: String,
    pub url: String,
    pub notes: Vec<String>,
}

/// "1.2.3" as numbers.
fn numbers(v: &str) -> Option<[u32; 3]> {
    let mut p = v.trim().split('.').map(|n| n.parse().ok());
    let r = [p.next()??, p.next()??, p.next()??];
    p.next().is_none().then_some(r)
}

/// Is `a` a later version than `b`? (Something that isn't a version is never later.)
pub fn later(a: &str, b: &str) -> bool {
    numbers(a).is_some_and(|a| numbers(b).is_none_or(|b| a > b))
}

/// The Saran OS version on this Brick.
pub fn installed() -> String {
    std::fs::read_to_string(format!("{SYSTEM}/VERSION")).unwrap_or_default().trim().to_string()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    (s.len() % 2 == 0 && s.is_ascii()).then(|| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect())?
}

/// An announcement, if Saran signed it.
pub fn read(text: &str) -> Result<Release, String> {
    read_with(text, KEY)
}

fn read_with(text: &str, key: &str) -> Result<Release, String> {
    const BAD: &str = "This update isn't from Saran: not used";
    let v: Value = serde_json::from_str(text).map_err(|_| "The update's details are damaged")?;
    let (Some(r), Some(sig)) = (v["release"].as_str(), v["signature"].as_str().and_then(unhex)) else { return Err(BAD.into()) };
    let key = unhex(key).and_then(|k| VerifyingKey::from_bytes(&k.try_into().ok()?).ok()).ok_or("No key to check updates with")?;
    let sig = Signature::from_slice(&sig).map_err(|_| BAD)?;
    key.verify_strict(format!("{PURPOSE}{r}").as_bytes(), &sig).map_err(|_| BAD)?;
    let r: Value = serde_json::from_str(r).map_err(|_| "The update's details are damaged")?;
    let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
    let out = Release {
        version: s("version"),
        date: s("date"),
        size: r["size"].as_u64().unwrap_or(0),
        sha256: s("sha256").to_lowercase(),
        url: s("url"),
        notes: r["notes"].as_array().map(|a| a.iter().filter_map(|n| n.as_str().map(String::from)).collect()).unwrap_or_default(),
    };
    (numbers(&out.version).is_some() && out.sha256.len() == 64 && out.size > 0).then_some(out).ok_or("The update's details are damaged".into())
}

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(8)).timeout_read(Duration::from_secs(30)).user_agent("saran-update/1").build()
}

/// The newest release: its details, and the announcement as it came (kept for the install,
/// which checks it again). None: nothing has been announced.
pub fn newest(url: &str) -> Result<Option<(Release, String)>, String> {
    let t = match agent().get(url).call() {
        Ok(r) => r.into_string().map_err(|_| "The download stopped")?,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(ureq::Error::Status(c, _)) => return Err(format!("The update server answered {c}")),
        Err(_) => return Err("No connection".into()),
    };
    Ok(Some((read(&t)?, t)))
}

/// What `saran-update` is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum Now {
    Idle,
    Getting(u32), // percent
    Ready(String), // downloaded and checked: this version can be installed
    Installing(String), // what it is doing
    Failed(String),
}

pub fn now() -> Now {
    let t = std::fs::read_to_string(STATUS).unwrap_or_default();
    let (what, rest) = t.trim_end().split_once(' ').unwrap_or((t.trim_end(), ""));
    match what {
        "getting" => Now::Getting(rest.parse().unwrap_or(0)),
        "installing" => Now::Installing(rest.into()),
        "failed" => Now::Failed(rest.into()),
        _ => match ready() {
            Some(r) => Now::Ready(r.version),
            None => Now::Idle,
        },
    }
}

/// The downloaded release that is waiting to be installed.
pub fn ready() -> Option<Release> {
    let r = std::fs::read_to_string(file("release.json")).ok().and_then(|t| read(&t).ok())?;
    let whole = std::fs::metadata(file("package.tar.gz")).is_ok_and(|m| m.len() == r.size);
    (whole && later(&r.version, &installed())).then_some(r)
}

/// Start `saran-update` on its own: Home may end meanwhile.
pub fn start(what: &str) {
    use std::os::unix::process::CommandExt;
    let mut c = std::process::Command::new(PROGRAM);
    c.arg(what).stdin(std::process::Stdio::null());
    // SAFETY: setsid is safe to call between fork and exec
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    if let Ok(mut c) = c.spawn() {
        std::thread::spawn(move || c.wait());
    }
}

/// Did the last update work? Asked by Home once it has run for a while.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Updated(String),            // to this version
    WentBack(String, String), // this one didn't start; the one that is back
}

pub fn outcome() -> Option<Outcome> {
    outcome_in(Path::new(DIR))
}

fn outcome_in(dir: &Path) -> Option<Outcome> {
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).ok();
    if let Some(t) = read("failed") {
        let _ = std::fs::remove_file(dir.join("failed"));
        let mut w = t.split_whitespace().map(String::from);
        return Some(Outcome::WentBack(w.next()?, w.next()?));
    }
    // "trial <starts> <new> <old>": it started, so guard.sh has nothing to undo
    let t = read("pending")?;
    let mut w = t.split_whitespace();
    if w.next() != Some("trial") {
        return None;
    }
    let new = w.nth(1)?.to_string();
    std::fs::remove_file(dir.join("pending")).ok()?;
    Some(Outcome::Updated(new))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn signed(k: &SigningKey, release: &str) -> String {
        serde_json::json!({ "release": release, "signature": hex(&k.sign(format!("{PURPOSE}{release}").as_bytes()).to_bytes()) }).to_string()
    }

    #[test]
    fn only_saran_can_announce_an_update() {
        let (k, other) = (SigningKey::from_bytes(&[7; 32]), SigningKey::from_bytes(&[8; 32]));
        let public = hex(k.verifying_key().as_bytes());
        let r = format!(r#"{{"version":"1.2.0","size":5,"sha256":"{}","url":"u","notes":["a","b"]}}"#, "ab".repeat(32));
        let ok = read_with(&signed(&k, &r), &public).unwrap();
        assert_eq!((ok.version.as_str(), ok.size, ok.notes.len()), ("1.2.0", 5, 2));
        // another key, a changed text, no signature
        assert!(read_with(&signed(&other, &r), &public).is_err());
        assert!(read_with(&signed(&k, &r).replace("1.2.0", "9.9.9"), &public).is_err());
        assert!(read_with(&serde_json::json!({ "release": r }).to_string(), &public).is_err());
        assert!(read_with("<html>", &public).is_err());
        // signed, but not a release
        assert!(read_with(&signed(&k, r#"{"version":"new"}"#), &public).is_err());
    }

    #[test]
    fn the_key_in_the_program_is_a_key() {
        assert!(VerifyingKey::from_bytes(&unhex(KEY).unwrap().try_into().unwrap()).is_ok());
    }

    #[test]
    fn later_versions() {
        assert!(later("1.10.0", "1.9.9") && later("2.0.0", "1.99.0") && later("1.0.0", ""));
        assert!(!later("1.1.0", "1.1.0") && !later("1.0.9", "1.1.0") && !later("dev", "1.0.0") && !later("1.2", "1.0.0"));
    }

    #[test]
    fn how_it_went() {
        let d = std::env::temp_dir().join(format!("saran-ota-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(outcome_in(&d), None);
        std::fs::write(d.join("pending"), "installing 0 1.2.0 1.1.0\n").unwrap();
        assert_eq!(outcome_in(&d), None); // not Home's to clear
        std::fs::write(d.join("pending"), "trial 1 1.2.0 1.1.0\n").unwrap();
        assert_eq!(outcome_in(&d), Some(Outcome::Updated("1.2.0".into())));
        assert_eq!(outcome_in(&d), None); // told once
        std::fs::write(d.join("failed"), "1.2.0 1.1.0\n").unwrap();
        assert_eq!(outcome_in(&d), Some(Outcome::WentBack("1.2.0".into(), "1.1.0".into())));
        let _ = std::fs::remove_dir_all(&d);
    }
}
