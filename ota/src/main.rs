//! saran-update get      download the newest Saran OS and check it
//! saran-update install  put it in place and restart
//!
//! Runs apart from Home, which an update replaces. The old version is kept, and guard.sh
//! brings it back if the new one doesn't start or the power goes half-way.
use saran_ota::{DIR, Release, STATUS, SYSTEM, file};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const GUARD: &str = include_str!("guard.sh");
const START: &str = "/usr/trimui/bin/runtrimui.sh";
const DOWNLOADS: &str = "/mnt/SDCARD/Music/Downloaded";

fn say(s: &str) {
    let _ = std::fs::write(format!("{STATUS}.new"), s).and_then(|_| std::fs::rename(format!("{STATUS}.new"), STATUS));
}

fn log(s: &str) {
    saranpod_hw::journal::line("update", s);
}

fn free(dir: &str) -> u64 {
    let c = std::ffi::CString::new(dir).unwrap();
    // SAFETY: a valid path and a zeroed struct for the answer
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut s) == 0 { s.f_bavail as u64 * s.f_frsize as u64 } else { 0 }
    }
}

fn sum(path: &str) -> std::io::Result<String> {
    let (mut f, mut h, mut b) = (std::fs::File::open(path)?, Sha256::new(), vec![0u8; 256 * 1024]);
    loop {
        match f.read(&mut b)? {
            0 => return Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect()),
            n => h.update(&b[..n]),
        }
    }
}

/// Written, and really on the disk.
fn keep(path: &str, text: &str) -> Result<(), String> {
    let no = |_| "Internal memory can't be written".to_string();
    let mut f = std::fs::File::create(format!("{path}.new")).map_err(no)?;
    f.write_all(text.as_bytes()).and_then(|_| f.sync_all()).map_err(no)?;
    std::fs::rename(format!("{path}.new"), path).map_err(no)?;
    // SAFETY: no arguments
    unsafe { libc::sync() };
    Ok(())
}

fn run(cmd: &mut Command) -> Result<(), String> {
    match cmd.output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

fn get() -> Result<(), String> {
    say("getting 0");
    let url = saranpod_hw::conf::get(saranpod_hw::conf::APPS, "os_url").unwrap_or_else(|| saran_ota::URL.into());
    let Some((r, text)) = saran_ota::newest(&url)? else { return Err("No update has been announced".into()) };
    if !saran_ota::later(&r.version, &saran_ota::installed()) {
        return Err("Saran OS is up to date".into());
    }
    std::fs::create_dir_all(DIR).map_err(|_| "Internal memory can't be written")?;
    if free(DIR) < r.size * 5 + (60 << 20) {
        return Err("Not enough room in internal memory".into());
    }
    let (part, pkg) = (file("package.part"), file("package.tar.gz"));
    let _ = std::fs::remove_file(&pkg);
    let resp = saran_ota::agent().get(&r.url).call().map_err(|e| match e {
        ureq::Error::Status(c, _) => format!("The update server answered {c}"),
        _ => "No connection".into(),
    })?;
    // (never more than was announced)
    let mut body = resp.into_reader().take(r.size + 1);
    let mut f = std::fs::File::create(&part).map_err(|_| "Internal memory can't be written")?;
    let (mut b, mut got, mut last) = (vec![0u8; 128 * 1024], 0u64, Instant::now());
    loop {
        let n = body.read(&mut b).map_err(|_| "The download stopped")?;
        if n == 0 {
            break;
        }
        f.write_all(&b[..n]).map_err(|_| "Internal memory is full")?;
        got += n as u64;
        if last.elapsed() > Duration::from_millis(300) {
            last = Instant::now();
            say(&format!("getting {}", (got * 99 / r.size).min(99)));
        }
    }
    f.sync_all().map_err(|_| "Internal memory is full")?;
    if got < r.size {
        return Err("The download stopped".into());
    }
    if got > r.size || sum(&part).ok().as_deref() != Some(r.sha256.as_str()) {
        let _ = std::fs::remove_file(&part);
        return Err("The download is damaged: not used".into());
    }
    keep(&file("release.json"), &text)?;
    std::fs::rename(&part, &pkg).map_err(|_| "Internal memory can't be written")?;
    log(&format!("Saran OS {} downloaded and checked", r.version));
    let _ = std::fs::remove_file(STATUS); // (now() sees that it is ready)
    Ok(())
}

/// Not now: why.
fn not_now() -> Option<&'static str> {
    let (pct, charging) = saranpod_hw::battery();
    if pct < 30 && !charging {
        return Some("Charge the Brick first (30% or more)");
    }
    let going = |p: &Path| p.extension().is_some_and(|x| x == "part") && p.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < Duration::from_secs(120)));
    if std::fs::read_dir(DOWNLOADS).is_ok_and(|d| d.flatten().any(|e| going(&e.path()))) {
        return Some("Music is downloading: wait for it, or stop it");
    }
    None
}

/// Copy what is installed now (not your settings, which an update never touches).
fn keep_old() -> Result<(), String> {
    let prev = file("previous");
    let _ = std::fs::remove_dir_all(&prev);
    std::fs::create_dir_all(format!("{prev}/system")).map_err(|_| "Internal memory can't be written")?;
    for e in std::fs::read_dir(SYSTEM).map_err(|_| "Saran's folder can't be read")?.flatten() {
        let n = e.file_name();
        if n != "data" && n != "tools" {
            run(Command::new("cp").arg("-a").arg(e.path()).arg(format!("{prev}/system/"))).map_err(|e| format!("Couldn't keep the old version ({e})"))?;
        }
    }
    run(Command::new("cp").args(["-a", START, &format!("{prev}/runtrimui.sh")])).map_err(|e| format!("Couldn't keep the old version ({e})"))?;
    // SAFETY: no arguments
    unsafe { libc::sync() };
    keep(&format!("{prev}/complete"), "")
}

fn install() -> Result<(), String> {
    say("installing Checking the update");
    if let Some(why) = not_now() {
        return Err(why.into());
    }
    let text = std::fs::read_to_string(file("release.json")).map_err(|_| "Download the update first")?;
    let r: Release = saran_ota::read(&text)?;
    let old = saran_ota::installed();
    if !saran_ota::later(&r.version, &old) {
        return Err("Saran OS is up to date".into());
    }
    let pkg = file("package.tar.gz");
    if sum(&pkg).ok().as_deref() != Some(r.sha256.as_str()) {
        let _ = std::fs::remove_file(&pkg);
        return Err("The download is damaged: get it again".into());
    }
    if free(SYSTEM) < r.size * 3 || free(DIR) < r.size * 4 {
        return Err("Not enough room in internal memory".into());
    }
    let new = file("new");
    let _ = std::fs::remove_dir_all(&new);
    std::fs::create_dir_all(&new).map_err(|_| "Internal memory can't be written")?;
    say("installing Unpacking");
    run(Command::new("tar").args(["xzf", &pkg, "-C", &new])).map_err(|e| format!("Couldn't unpack the update ({e})"))?;
    let top = format!("{new}/SaranOS");
    let is = |f: &str| Path::new(&format!("{top}/{f}")).is_file();
    let whole = ["install.sh", "system/boot.sh", "system/home.sh", "system/runtrimui.sh", "system/bin/saranpod-sysd", "system/bin/saran-update", "system/SaranPod.pak/saranpod-shell"].iter().all(|f| is(f));
    if !whole || std::fs::read_to_string(format!("{top}/system/VERSION")).unwrap_or_default().trim() != r.version {
        return Err("The update is incomplete: not installed".into());
    }
    say("installing Keeping the old version");
    keep_old()?;
    std::fs::write(file("guard.sh"), GUARD).map_err(|_| "Internal memory can't be written")?;
    let _ = std::fs::remove_file(file("failed"));
    keep(&file("pending"), &format!("installing 0 {} {old}\n", r.version))?;
    log(&format!("installing Saran OS {} over {old}", r.version));
    say("installing Putting it in place");
    // the package's own installer, the one the SD card uses
    let done = Command::new("sh").arg(format!("{top}/install.sh")).env("NOREBOOT", "1").status().is_ok_and(|s| s.success());
    if !done || saran_ota::installed() != r.version {
        log("the installer failed: putting the old version back");
        say("installing Putting the old version back");
        let _ = Command::new("sh").args([&file("guard.sh"), "undo"]).status();
        let _ = std::fs::remove_file(file("failed")); // (told here)
        return Err("The update couldn't be installed. Nothing changed".into());
    }
    keep(&file("pending"), &format!("trial 0 {} {old}\n", r.version))?;
    let _ = std::fs::remove_dir_all(&new);
    let _ = std::fs::remove_file(&pkg);
    let _ = std::fs::remove_file(file("release.json"));
    say("installing Restarting");
    // SAFETY: no arguments
    unsafe { libc::sync() };
    if std::env::var_os("NOREBOOT").is_none() {
        std::thread::sleep(Duration::from_secs(1));
        let _ = Command::new("reboot").status();
    }
    Ok(())
}

fn main() {
    // one at a time
    let lock = std::fs::File::create("/tmp/saran-update.lock").ok();
    use std::os::fd::AsRawFd;
    // SAFETY: a file that stays open until the end
    if lock.as_ref().is_some_and(|f| unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0) {
        return;
    }
    let r = match std::env::args().nth(1).as_deref() {
        Some("get") => get(),
        Some("install") => install(),
        _ => {
            eprintln!("saran-update get | install");
            std::process::exit(2);
        }
    };
    if let Err(e) = r {
        log(&e);
        say(&format!("failed {e}"));
        std::process::exit(1);
    }
}
