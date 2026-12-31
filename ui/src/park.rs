//! Hiding an app: Menu leaves it open behind Home, and it comes back where it was.
//!
//! `saran-keeper` (sandbox/src/bin/saran-keeper.rs) starts each of Saran's own apps with one end of
//! a socket (its number in SARAN_HIDE_FD). To hide, the app sends its last picture and waits;
//! one byte back means "you have the screen again". Its other threads (a radio, say) go on.
//! Without the socket (an older Home, someone else's app) nothing here happens: Menu closes.
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

pub const ENV: &str = "SARAN_HIDE_FD";
pub use saranpod_hw::bus::CARD_PIC as PIC;

static LINK: LazyLock<Mutex<Option<UnixStream>>> = LazyLock::new(|| {
    let fd = std::env::var(ENV).ok().and_then(|v| v.parse::<i32>().ok()).filter(|&fd| fd > 2);
    // only a real socket, and not for the programs this one starts
    let ok = fd.filter(|&fd| unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } == 0);
    Mutex::new(ok.map(|fd| unsafe { UnixStream::from_raw_fd(fd) }).filter(|s| s.peer_addr().is_ok()))
});

static BUSY: AtomicBool = AtomicBool::new(false);

/// In the middle of something that must not be lost (a workout): it comes back as it was, even
/// when the look changed meanwhile.
pub fn busy(on: bool) {
    BUSY.store(on, Ordering::Relaxed);
}

static HIDDEN: AtomicBool = AtomicBool::new(false);

/// Is another app on the screen now? What goes on behind then takes it easy.
pub fn hidden() -> bool {
    HIDDEN.load(Ordering::Relaxed)
}

#[derive(Debug, PartialEq)]
pub enum Back {
    Shown,  // on the screen again
    Closed, // asked to close while hidden (or saran-keeper is gone)
    Cannot, // hiding isn't possible here
}

/// At an app's start: programs it starts (the music player) don't get the socket.
pub fn ready() {
    LazyLock::force(&LINK);
}

/// Hide until shown again. `px`: the app's picture, 1024×768 RGBA.
pub fn hide(px: &[u8], w: u32, h: u32) -> Back {
    let mut l = LINK.lock().unwrap();
    let Some(s) = l.as_mut() else { return Back::Cannot };
    let was = looks();
    HIDDEN.store(true, Ordering::Relaxed);
    let r = hide_on(s, &small(px, w, h), || crate::app::signalled().is_some());
    HIDDEN.store(false, Ordering::Relaxed);
    if r == Back::Shown && !BUSY.load(Ordering::Relaxed) && looks() != was {
        std::process::exit(saranpod_hw::bus::AGAIN); // drawn anew in today's look
    }
    if r == Back::Closed {
        *l = None;
    }
    r
}

/// The settings that change how an app is drawn, as they are now.
fn looks() -> Vec<String> {
    let mut v: Vec<String> = ["look", "mode", "accent", "font", "shape", "filter"].iter().map(|f| std::fs::read_to_string(saranpod_hw::conf::settings(f)).unwrap_or_default()).collect();
    let theme = saranpod_hw::conf::text(saranpod_hw::conf::THEME);
    v.extend(theme.lines().filter(|l| l.starts_with("wallpaper=") || l.starts_with("wp=")).map(String::from));
    v
}

fn hide_on(s: &mut UnixStream, pic: &[u8], closing: impl Fn() -> bool) -> Back {
    if s.write_all(b"H").and_then(|_| s.write_all(pic)).is_err() {
        return Back::Closed;
    }
    loop {
        let mut p = libc::pollfd { fd: s.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd. A signal ends the wait early.
        let n = unsafe { libc::poll(&mut p, 1, Duration::from_secs(5).as_millis() as i32) };
        if closing() {
            return Back::Closed;
        }
        if n > 0 {
            let mut b = [0u8; 1];
            return match s.read(&mut b) {
                Ok(1) if b[0] == b'S' => Back::Shown,
                _ => Back::Closed,
            };
        }
    }
}

/// The picture at the card's size (each pixel the average of what it covers).
pub fn small(px: &[u8], w: u32, h: u32) -> Vec<u8> {
    let (pw, ph) = PIC;
    let mut out = Vec::with_capacity((pw * ph * 4) as usize);
    for y in 0..ph {
        let (y0, y1) = (y * h / ph, ((y + 1) * h).div_ceil(ph).min(h));
        for x in 0..pw {
            let (x0, x1) = (x * w / pw, ((x + 1) * w).div_ceil(pw).min(w));
            let (mut sum, mut n) = ([0u32; 3], 0);
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let i = ((yy * w + xx) * 4) as usize;
                    (0..3).for_each(|c| sum[c] += px[i + c] as u32);
                    n += 1;
                }
            }
            out.extend([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, 255]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_its_colour_and_size() {
        let px: Vec<u8> = [10u8, 20, 30, 255].repeat(1024 * 768);
        let s = small(&px, 1024, 768);
        assert_eq!(s.len(), (PIC.0 * PIC.1 * 4) as usize);
        assert!(s.chunks_exact(4).all(|p| p == [10, 20, 30, 255]));
    }

    #[test]
    fn hidden_then_shown_or_closed() {
        for (send, want) in [(Some(b"S"), Back::Shown), (None, Back::Closed)] {
            let (mut app, mut sys) = UnixStream::pair().unwrap();
            let t = std::thread::spawn(move || hide_on(&mut app, &[7; 100], || false));
            let mut b = [0u8; 101];
            sys.read_exact(&mut b).unwrap();
            assert_eq!((b[0], b[100]), (b'H', 7));
            if let Some(x) = send {
                sys.write_all(x).unwrap();
            } else {
                drop(sys);
            }
            assert_eq!(t.join().unwrap(), want);
        }
    }
}
