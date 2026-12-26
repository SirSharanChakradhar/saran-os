//! Saran's journal: one timeline of what every Saran program did, kept across restarts.
//!
//! Each program also keeps its own log; this file is where they all meet, every line with the
//! time and who wrote it, so a problem can be followed from one program into the next (a key
//! press, the app it opened, the crash, the restart). Crashes are written here with the exact
//! place in the code. It lives in internal memory (it works without an SD card), one file a day
//! (logs/journal/2026-12-26.log), kept for good; only if internal memory runs nearly full do
//! the oldest days make room, so the journal can never fill the Brick.
use std::io::Write;
use std::sync::Mutex;

pub const DIR: &str = "/mnt/UDISK/saranpod/logs/journal";
/// Below this much free internal memory, the oldest days are removed.
const KEEP_FREE: u64 = 300 * 1024 * 1024;

static LOCK: Mutex<()> = Mutex::new(());

/// The local time now, "12-26 21:03:05".
pub fn stamp() -> String {
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{:02}-{:02} {:02}:{:02}:{:02}", tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Today's journal file.
pub fn today() -> String {
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{DIR}/{:04}-{:02}-{:02}.log", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
}

/// Free internal memory, in bytes.
fn free_bytes() -> u64 {
    let c = std::ffi::CString::new("/mnt/UDISK").unwrap();
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return u64::MAX;
    }
    st.f_bavail as u64 * st.f_frsize as u64
}

/// Room for the journal: the oldest days go only when internal memory is nearly full.
fn make_room() {
    let mut days: Vec<String> = std::fs::read_dir(DIR).into_iter().flatten().flatten().map(|e| e.path().to_string_lossy().to_string()).filter(|p| p.ends_with(".log")).collect();
    days.sort();
    while free_bytes() < KEEP_FREE && days.len() > 7 {
        let _ = std::fs::remove_file(days.remove(0));
    }
}

/// One line in the journal: "12-26 21:03:05 sysd: battery 61% (3.68 V)".
pub fn line(who: &str, msg: &str) {
    let _g = LOCK.lock();
    let _ = std::fs::create_dir_all(DIR);
    let file = today();
    if !std::path::Path::new(&file).exists() {
        make_room(); // once a day, as the new day's file starts
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
        for l in msg.lines() {
            let _ = writeln!(f, "{} {who}: {l}", stamp());
        }
        // on the storage now: a sudden restart or power cut must not take the last lines with it
        let _ = f.sync_data();
    }
}

/// Write any crash (panic) of this program to the journal and to stderr, with where it
/// happened and how it got there, then carry on with the normal crash.
pub fn catch_crashes(who: &'static str) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let what = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        // the frames worth reading: Saran's own code, not the standard library's
        let ours: Vec<&str> = trace.lines().filter(|l| l.contains("saran") || l.contains("/src/")).take(24).collect();
        line(who, &format!("CRASH in thread {thread} at {place}: {what}\n{}", ours.join("\n")));
        before(info);
    }));
    line(who, &format!("started (pid {})", std::process::id()));
}

/// The battery as one short text, for lines about power: "61% 3.68 V discharging".
pub fn battery() -> String {
    let r = |f: &str| std::fs::read_to_string(format!("/sys/class/power_supply/axp2202-battery/{f}")).unwrap_or_default().trim().to_string();
    let v = r("voltage_now").parse::<f32>().map(|uv| format!("{:.2} V", uv / 1_000_000.0)).unwrap_or_default();
    format!("{}% {v} {}", r("capacity"), r("status").to_lowercase())
}
