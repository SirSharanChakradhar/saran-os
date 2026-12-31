//! SaranPod design kit shared by SaranPod Music and the SaranPod theme (shell).
pub use saranpod_hw::{alarm, bus, conf};
pub mod panchang;
pub mod park;
pub mod app;
pub mod cast;
pub mod claude;
pub mod consoles;
pub mod filter;
pub mod gfx;
pub mod ipc;
pub mod island;
pub mod hud;
pub mod lock;
pub mod keyboard;
pub mod media;
pub mod mode;
pub mod motion;
pub mod notify;
pub mod nowplaying;
pub mod standby;
pub mod sys;
pub mod theme;
pub mod design;
pub mod widgets;

use std::io::Write as _;
use std::sync::OnceLock;

static LOG: OnceLock<String> = OnceLock::new();
static WHO: OnceLock<&'static str> = OnceLock::new();

/// Log to /mnt/UDISK/userdata/tg5040/logs/<name>.txt (truncated on start).
pub fn init_log(name: &str) {
    let dir = "/mnt/UDISK/userdata/tg5040/logs";
    let _ = std::fs::create_dir_all(dir);
    let p = format!("{dir}/{name}.txt");
    let _ = std::fs::write(&p, "");
    let _ = LOG.set(p);
    let who: &'static str = Box::leak(name.to_string().into_boxed_str());
    let _ = WHO.set(who);
    saranpod_hw::journal::catch_crashes(who);
}

pub fn log(msg: &str) {
    if let Some(p) = LOG.get() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{} {msg}", saranpod_hw::journal::stamp());
        }
    }
    // the journal gets everything but the speed measurements (those are only while profiling)
    if let Some(who) = WHO.get() {
        let speed = ["frame ", "frames ", "event: ", "dirty: ", "home ms:", "full draw:"];
        if !speed.iter().any(|p| msg.starts_with(p)) {
            saranpod_hw::journal::line(who, msg);
        }
    }
    eprintln!("{msg}");
}

static CLOCK12: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Use a 12-hour clock.
pub fn set_12h(on: bool) {
    CLOCK12.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn clock() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        let h = if CLOCK12.load(std::sync::atomic::Ordering::Relaxed) { (tm.tm_hour + 11) % 12 + 1 } else { tm.tm_hour };
        format!("{}:{:02}", h, tm.tm_min)
    }
}

/// "AM"/"PM" when the 12-hour clock is on, else "".
pub fn ampm() -> &'static str {
    if !CLOCK12.load(std::sync::atomic::Ordering::Relaxed) {
        return "";
    }
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        if tm.tm_hour < 12 { "AM" } else { "PM" }
    }
}

/// The time as a line of text: "11:26 PM", or "23:26".
pub fn clock_line() -> String {
    format!("{} {}", clock(), ampm()).trim_end().to_string()
}

/// The year, e.g. 2026.
pub fn year() -> i32 {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm.tm_year + 1900
    }
}

/// (weekday 0=Sun, day of month, month 0..11)
pub fn date() -> (i32, i32, i32) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_wday, tm.tm_mday, tm.tm_mon)
    }
}

/// The time left in a song ("-2:41"), or "LIVE" for a radio stream (no length).
pub fn left(duration: f32, pos: f32) -> String {
    if duration <= 0.0 { "LIVE".into() } else { format!("-{}", mmss((duration - pos).max(0.0))) }
}

pub fn mmss(t: f32) -> String {
    let t = t.max(0.0) as u32;
    format!("{}:{:02}", t / 60, t % 60)
}

pub fn shuffle<T>(v: &mut [T]) {
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64 | 1;
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

/// Button presses that piled up while the screen was stalled are dropped: replaying them
/// later fires a burst of actions the user never meant. `busy` is how long the previous
/// pass of the loop (handling and drawing, not waiting) took. SDL stamps events when they
/// are collected, not pressed, so their own timestamps can't tell. Releases, d-pad
/// centring and test presses (timestamp 0) always pass.
pub fn fresh_input(evs: Vec<sdl2::event::Event>, busy: std::time::Duration) -> Vec<sdl2::event::Event> {
    use sdl2::event::Event;
    if busy < std::time::Duration::from_millis(700) {
        return evs;
    }
    let n = evs.len();
    let out: Vec<Event> = evs
        .into_iter()
        .filter(|e| match e {
            Event::JoyButtonDown { timestamp, .. } | Event::ControllerButtonDown { timestamp, .. } | Event::KeyDown { timestamp, .. } => *timestamp == 0,
            Event::JoyHatMotion { timestamp, state, .. } => *state == sdl2::joystick::HatState::Centered || *timestamp == 0,
            _ => true,
        })
        .collect();
    if out.len() < n {
        log(&format!("dropped {} button press(es) made while the screen was stalled ({} ms)", n - out.len(), busy.as_millis()));
    }
    out
}
