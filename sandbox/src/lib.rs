//! Which apps Saran knows, and what each may do. The Store records an app when it installs
//! it: a fingerprint of its whole folder, where it came from and its permissions. The jail
//! looks the app up each time it opens. A folder that was copied onto the card by hand, or
//! changed since, has no matching record: it still runs, with no permissions.
//!
//! The record is in data/private, which no app can see; the card itself proves nothing
//! (anyone can write anything on it).
use saranpod_hw::conf;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

const FILE: &str = "app-trust.json";
pub const PERMISSIONS: [&str; 2] = ["bluetooth", "wifi"];

#[derive(Debug, Clone, PartialEq)]
pub struct Trust {
    pub by: String, // "saran" (Saran's own app, from Saran's Store), "store" (another maker's), "owner"
    pub permissions: Vec<String>,
}

/// The fingerprint of an app's folder: every file's place and contents.
pub fn fingerprint(dir: &Path) -> std::io::Result<String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let t = e.file_type()?;
            if t.is_dir() {
                walk(base, &e.path(), out)?;
            } else {
                out.push(e.path().strip_prefix(base).unwrap_or(&e.path()).to_string_lossy().into_owned());
            }
        }
        Ok(())
    }
    let mut names = vec![];
    walk(dir, dir, &mut names)?;
    names.sort();
    let mut h = Sha256::new();
    for n in names {
        let b = std::fs::read(dir.join(&n))?;
        h.update((n.len() as u64).to_le_bytes());
        h.update(n.as_bytes());
        h.update((b.len() as u64).to_le_bytes());
        h.update(&b);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn all() -> Value {
    std::fs::read_to_string(conf::private(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

fn id_of(dir: &Path) -> Result<String, String> {
    dir.file_name().and_then(|n| n.to_str()).map(String::from).ok_or_else(|| "no app folder".into())
}

/// Record an app as it is now.
pub fn record(dir: &Path, by: &str, permissions: &[String]) -> Result<(), String> {
    let id = id_of(dir)?;
    if let Some(p) = permissions.iter().find(|p| !PERMISSIONS.contains(&p.as_str())) {
        return Err(format!("no permission called {p}"));
    }
    let print = fingerprint(dir).map_err(|e| format!("{id}: {e}"))?;
    let mut v = all();
    v[&id] = json!({"fingerprint": print, "by": by, "permissions": permissions});
    let f = conf::private(FILE);
    let tmp = format!("{f}.new");
    std::fs::write(&tmp, serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| format!("{tmp}: {e}"))?;
    std::fs::rename(&tmp, &f).map_err(|e| format!("{f}: {e}"))
}

/// The app's record, if the folder is still exactly what was recorded.
pub fn check(dir: &Path) -> Option<Trust> {
    let r = all().get(id_of(dir).ok()?)?.clone();
    if fingerprint(dir).ok()? != r["fingerprint"].as_str()? {
        return None;
    }
    let permissions = r["permissions"].as_array().map(|a| a.iter().filter_map(|p| p.as_str().map(String::from)).collect()).unwrap_or_default();
    Some(Trust { by: r["by"].as_str()?.to_string(), permissions })
}

/// The app folder in Home's command for a Store app: …/saran-sandbox '<folder>' sh '<launch.sh>'
pub fn folder_of(cmd: &str) -> Option<String> {
    let (_, rest) = cmd.split_once("saran-sandbox '")?;
    rest.split_once('\'').map(|(d, _)| d.to_string())
}

/// Saran Music: part of Saran itself, always there again at once.
const MUSIC: &str = "'/usr/saranpod/SaranPod Music.pak/launch.sh'";
pub fn is_music(cmd: &str) -> bool {
    cmd == MUSIC || cmd == format!("{MUSIC} --now")
}

/// Fitness: a program of Saran's own, not an app folder.
pub const FITNESS: &str = "/usr/saranpod/bin/saran-fit";

/// One of Saran's own apps: it may stay open behind Home.
pub fn may_hide(cmd: &str) -> bool {
    if is_music(cmd) || cmd == FITNESS {
        return true;
    }
    folder_of(cmd).and_then(|d| check(Path::new(&d))).is_some_and(|t| t.by == "saran")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_or_moved_file_changes_the_fingerprint() {
        let d = std::env::temp_dir().join(format!("saran-trust-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a"), b"one").unwrap();
        std::fs::write(d.join("sub/b"), b"two").unwrap();
        let p = fingerprint(&d).unwrap();
        assert_eq!(p, fingerprint(&d).unwrap());
        std::fs::write(d.join("a"), b"onE").unwrap();
        let q = fingerprint(&d).unwrap();
        assert_ne!(p, q);
        std::fs::rename(d.join("sub/b"), d.join("sub/c")).unwrap();
        assert_ne!(q, fingerprint(&d).unwrap());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
