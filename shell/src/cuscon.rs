//! The Cuscon icon pack (by MiepHD, github.com/MiepHD/cuscon; icons CC BY-NC-ND 4.0).
//! It is too big for Saran's package (about 95 MB), so Saran fetches it once, in the
//! background, from Saran's own GitHub release, into internal memory: res/cuscon links
//! there. Until it arrives apps show their own icons or a letter tile.
//!
//! The release holds cuscon.json ({"version", "file", "size", "sha256"}) and the archive
//! it names, a .tar.gz with everything under cuscon/ (see tools/src/cuscon.rs `release`).
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

const UDS: &str = "/mnt/UDISK/saranpod";
const DIR: &str = "/mnt/UDISK/saranpod/cuscon";
const RELEASE: &str = "https://github.com/SirSharanChakradhar/saran-os/releases/download/cuscon";

// what Settings › About shows
const WAITING: u8 = 0;
const FETCHING: u8 = 1;
const READY: u8 = 2;
const FAILED: u8 = 3;
static STATE: AtomicU8 = AtomicU8::new(WAITING);
static PCT: AtomicU8 = AtomicU8::new(0);
/// set when the icons have just arrived: Home drops its cached icons and looks again
static FRESH: AtomicBool = AtomicBool::new(false);

pub fn installed() -> bool {
    Path::new(&format!("{DIR}/index.txt")).exists()
}

/// Home calls this each frame: true once, right after the icons arrive.
pub fn take_fresh() -> bool {
    FRESH.swap(false, Ordering::SeqCst)
}

/// For Settings › About.
pub fn status() -> String {
    match STATE.load(Ordering::SeqCst) {
        READY => "Installed".into(),
        FETCHING => format!("Downloading… {}%", PCT.load(Ordering::SeqCst)),
        FAILED => "Waiting for the internet".into(),
        _ => if installed() { "Installed".into() } else { "Not downloaded yet".into() },
    }
}

/// Start the background download if the pack isn't there. Tries again later when there's
/// no internet (every 30 s at first, then less often, at most every 30 min).
pub fn start() {
    if installed() {
        STATE.store(READY, Ordering::SeqCst);
        return;
    }
    std::thread::spawn(|| {
        let mut wait = 30;
        loop {
            STATE.store(FETCHING, Ordering::SeqCst);
            PCT.store(0, Ordering::SeqCst);
            match fetch() {
                Ok(()) => {
                    STATE.store(READY, Ordering::SeqCst);
                    FRESH.store(true, Ordering::SeqCst);
                    eprintln!("cuscon: icons installed");
                    return;
                }
                Err(e) => {
                    eprintln!("cuscon: {e}");
                    STATE.store(FAILED, Ordering::SeqCst);
                }
            }
            std::thread::sleep(Duration::from_secs(wait));
            wait = (wait * 2).min(1800);
        }
    });
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(8)).timeout_read(Duration::from_secs(30)).user_agent("saran-icons/1").build()
}

fn fetch() -> Result<(), String> {
    let m: serde_json::Value = agent().get(&format!("{RELEASE}/cuscon.json")).call().map_err(|e| format!("manifest: {e}"))?.into_json().map_err(|e| format!("manifest: {e}"))?;
    let file = m["file"].as_str().unwrap_or("");
    let want = m["sha256"].as_str().unwrap_or("").to_lowercase();
    if file.is_empty() || file.contains('/') || want.len() != 64 {
        return Err("manifest: incomplete".into());
    }
    let size = m["size"].as_u64().unwrap_or(1).max(1);
    // room for the archive and the unpacked icons side by side
    if free_bytes(UDS) < size * 2 + 50_000_000 {
        return Err("not enough room in internal memory".into());
    }
    let arc = format!("{UDS}/cuscon-download.tar.gz");
    let new = format!("{UDS}/cuscon-new");
    let old = format!("{UDS}/cuscon-old");
    let _ = std::fs::remove_dir_all(&new);
    let _ = std::fs::remove_dir_all(&old);
    let cleanup = || {
        let _ = std::fs::remove_file(&arc);
        let _ = std::fs::remove_dir_all(&new);
    };
    // 1. download, hashing as it comes
    let r = agent().get(&format!("{RELEASE}/{file}")).call().map_err(|e| format!("download: {e}"))?;
    let mut body = r.into_reader();
    let mut f = std::fs::File::create(&arc).map_err(|e| format!("{arc}: {e}"))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = 0u64;
    loop {
        let n = match body.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                cleanup();
                return Err(format!("download stopped: {e}"));
            }
        };
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        if std::io::Write::write_all(&mut f, &buf[..n]).is_err() {
            cleanup();
            return Err("internal memory full".into());
        }
        got += n as u64;
        PCT.store(((got * 100 / size).min(99)) as u8, Ordering::SeqCst);
    }
    drop(f);
    let sum: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if sum != want {
        cleanup();
        return Err("checksum didn't match".into());
    }
    // 2. every path must stay inside cuscon/
    let list = std::process::Command::new("tar").arg("tzf").arg(&arc).output().map_err(|e| format!("tar: {e}"))?;
    let names = String::from_utf8_lossy(&list.stdout);
    let safe = list.status.success()
        && names.lines().any(|l| l.trim_start_matches("./") == "cuscon/index.txt")
        && names.lines().all(|l| {
            let l = l.trim_start_matches("./");
            !l.starts_with('/') && !l.split('/').any(|p| p == "..") && (l == "cuscon" || l.starts_with("cuscon/"))
        });
    if !safe {
        cleanup();
        return Err("archive isn't safe".into());
    }
    // 3. unpack beside the old folder, then swap it in (res/cuscon links to DIR)
    std::fs::create_dir_all(&new).map_err(|e| format!("{new}: {e}"))?;
    let ok = std::process::Command::new("tar").arg("xzf").arg(&arc).arg("-C").arg(&new).status().is_ok_and(|s| s.success());
    let _ = std::fs::remove_file(&arc);
    if !ok || !Path::new(&format!("{new}/cuscon/index.txt")).exists() {
        cleanup();
        return Err("unpacking failed".into());
    }
    if Path::new(DIR).exists() {
        std::fs::rename(DIR, &old).map_err(|e| format!("{DIR}: {e}"))?;
    }
    if let Err(e) = std::fs::rename(format!("{new}/cuscon"), DIR) {
        let _ = std::fs::rename(&old, DIR); // put the old one back
        cleanup();
        return Err(format!("swap: {e}"));
    }
    let _ = std::fs::write(format!("{DIR}/version"), m["version"].as_str().unwrap_or("?"));
    let _ = std::fs::remove_dir_all(&old);
    let _ = std::fs::remove_dir_all(&new);
    Ok(())
}

fn free_bytes(path: &str) -> u64 {
    let Ok(c) = std::ffi::CString::new(path) else { return 0 };
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return 0;
    }
    s.f_bavail as u64 * s.f_frsize as u64
}
