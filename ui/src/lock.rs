//! The passcode: six presses of the Brick's own buttons (↑ ↓ ← → A B X Y L1 R1), one press a
//! symbol, so there is nothing to type. One code for the lock screen and for what only the
//! owner may do (open an app that is new here, change the code).
//!
//! Kept: a salted, slow hash (PBKDF2-HMAC-SHA256, as many rounds as take this Brick about a
//! third of a second) in data/private. Wrong tries are counted before they are checked and
//! outlive a restart; after five, each costs a longer wait. "Unlocked" is a file in /tmp, so a Brick
//! that has just started is locked, and every program sees the same.
//!
//! It keeps out whoever picks the Brick up. It does not encrypt the storage.
use crate::app::K;
use crate::design::{self, color, size};
use crate::gfx::{Align, Gfx, F, H, W};
use crate::widgets as wd;
use saranpod_hw::conf;
use sha2::{Digest, Sha256};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tiny_skia::Pixmap;

const CODE: &str = "passcode";
const TRIES: &str = "passcode-tries";
const OPEN: &str = "/tmp/saran-unlocked";
/// On the card's Saran folder: takes the code away, and the accounts with it.
const FORGOT: [&str; 2] = ["/mnt/SDCARD/Saran/forgot-passcode", "/mnt/SDCARD/Saran/forgot-passcode.txt"];
/// What stays when the code is forgotten: which apps the Store installed.
const KEEP: &str = "app-trust.json";
pub const LEN: usize = 6;
const FREE_TRIES: u32 = 5;
const WAITS: [u64; 4] = [60, 300, 900, 3600];

// ---------------------------------------------------------------- the code

fn hmac(key: &Sha256, inner: &Sha256, msg: &[u8]) -> [u8; 32] {
    let mut i = inner.clone();
    i.update(msg);
    let mut o = key.clone();
    o.update(i.finalize());
    o.finalize().into()
}

/// PBKDF2-HMAC-SHA256, the first 32 bytes.
fn stretch(code: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut k = [0u8; 64];
    k[..code.len()].copy_from_slice(code); // (a code is short: never over a block)
    let pad = |x: u8| Sha256::new_with_prefix(k.map(|b| b ^ x));
    let (outer, inner) = (pad(0x5c), pad(0x36));
    let mut u = hmac(&outer, &inner, &[salt, &1u32.to_be_bytes()].concat());
    let mut t = u;
    for _ in 1..rounds {
        u = hmac(&outer, &inner, &u);
        t.iter_mut().zip(u).for_each(|(a, b)| *a ^= b);
    }
    t
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// The line that is kept: "v1 rounds salt hash".
fn seal(code: &[u8]) -> std::io::Result<String> {
    use std::io::Read;
    let mut salt = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut salt)?;
    let t = Instant::now();
    stretch(code, &salt, 20_000);
    let rounds = (20_000.0 * 0.33 / t.elapsed().as_secs_f32().max(0.001)).clamp(50_000.0, 2_000_000.0) as u32;
    Ok(format!("v1 {rounds} {} {}", hex(&salt), hex(&stretch(code, &salt, rounds))))
}

fn fits(line: &str, code: &[u8]) -> bool {
    let v: Vec<&str> = line.split_whitespace().collect();
    let [ver, rounds, salt, hash] = v[..] else { return false };
    let (Ok(rounds), Some(salt), Some(hash)) = (rounds.parse(), unhex(salt), unhex(hash)) else { return false };
    let got = stretch(code, &salt, rounds);
    ver == "v1" && hash.len() == got.len() && got.iter().zip(hash).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

pub fn is_set() -> bool {
    std::path::Path::new(&conf::private(CODE)).exists()
}

pub fn locked() -> bool {
    is_set() && !std::path::Path::new(OPEN).exists()
}

/// The screen goes off: the code is needed again.
pub fn lock() {
    if is_set() {
        let _ = std::fs::remove_file(OPEN);
    }
}

fn unlock() {
    let _ = std::fs::write(OPEN, "");
}

pub fn turn_off() {
    let _ = std::fs::remove_file(conf::private(CODE));
    let _ = std::fs::remove_file(conf::private(TRIES));
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Wrong tries so far, and when the last one was.
fn tries() -> (u32, u64) {
    let t = std::fs::read_to_string(conf::private(TRIES)).unwrap_or_default();
    let mut v = t.split_whitespace();
    (v.next().and_then(|v| v.parse().ok()).unwrap_or(0), v.next().and_then(|v| v.parse().ok()).unwrap_or(0))
}

/// Seconds until the next try. (A clock that was set back starts the wait again.)
fn wait_for(tries: u32, last: u64, now: u64) -> u64 {
    if tries < FREE_TRIES {
        return 0;
    }
    let w = WAITS[((tries - FREE_TRIES) as usize).min(WAITS.len() - 1)];
    if now < last { w } else { w.saturating_sub(now - last) }
}

fn wait() -> u64 {
    let (n, last) = tries();
    let t = now();
    if last > t {
        let _ = conf::write_private(&conf::private(TRIES), &format!("{n} {t}"));
    }
    wait_for(n, last, t)
}

/// Is it the code? Slow on purpose; the try counts even if the power goes meanwhile.
fn check(code: &[u8]) -> bool {
    let (n, _) = tries();
    if conf::write_private(&conf::private(TRIES), &format!("{} {}", n + 1, now())).is_err() {
        return false;
    }
    let ok = std::fs::read_to_string(conf::private(CODE)).is_ok_and(|l| fits(&l, code));
    if ok {
        let _ = std::fs::remove_file(conf::private(TRIES));
    }
    ok
}

/// At Home's start: the forgotten-code file on the card. True: the code and accounts are gone.
pub fn forgotten() -> bool {
    if !is_set() || !FORGOT.iter().any(|f| std::path::Path::new(f).exists()) {
        return false;
    }
    // (a card that can't be written would do this at every start)
    if FORGOT.iter().any(|f| std::path::Path::new(f).exists() && std::fs::remove_file(f).is_err()) {
        return false;
    }
    for f in std::fs::read_dir(conf::PRIVATE).into_iter().flatten().flatten().filter(|f| f.file_name() != KEEP) {
        let _ = std::fs::remove_file(f.path());
    }
    true
}

// ---------------------------------------------------------------- asking for it

#[derive(Clone, PartialEq)]
pub enum Ask {
    Unlock,
    Owner(String), // what it is needed for
    New,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Said {
    Nothing,
    Draw,
    Right, // the code was right, or the new one is kept
    Cancel,
}

pub struct Pad {
    pub ask: Ask,
    typed: Vec<u8>,
    first: Option<Vec<u8>>,
    note: String,
    waits: u64,
    busy: Option<Receiver<bool>>,
}

const KEYS: [(K, &str); 10] = [(K::Up, "↑"), (K::Down, "↓"), (K::Left, "←"), (K::Right, "→"), (K::A, "A"), (K::B, "B"), (K::X, "X"), (K::Y, "Y"), (K::L1, "L1"), (K::R1, "R1")];

impl Pad {
    pub fn new(ask: Ask) -> Pad {
        Pad { ask, typed: vec![], first: None, note: String::new(), waits: wait(), busy: None }
    }

    pub fn press(&mut self, k: K) -> Said {
        if self.busy.is_some() {
            return Said::Nothing;
        }
        match k {
            K::Menu if self.ask != Ask::Unlock => return Said::Cancel,
            K::Select => {
                self.typed.pop();
                return Said::Draw;
            }
            _ => {}
        }
        let Some(i) = KEYS.iter().position(|x| x.0 == k).filter(|_| self.ask == Ask::New || self.waits == 0) else { return Said::Nothing };
        self.note.clear();
        self.typed.push(i as u8);
        if self.typed.len() < LEN {
            return Said::Draw;
        }
        let code = std::mem::take(&mut self.typed);
        let (tx, rx) = channel();
        if self.ask != Ask::New {
            self.note = "Checking…".into();
            std::thread::spawn(move || tx.send(check(&code)));
            self.busy = Some(rx);
            return Said::Draw;
        }
        match self.first.take() {
            None => {
                self.first = Some(code);
                self.note = "Once more, to be sure".into();
            }
            Some(f) if f == code => {
                self.note = "Saving…".into();
                unlock(); // (first, or the new code would lock the screen at once)
                std::thread::spawn(move || {
                    let ok = seal(&code).and_then(|l| conf::write_private(&conf::private(CODE), &l)).is_ok();
                    let _ = std::fs::remove_file(conf::private(TRIES));
                    let _ = tx.send(ok);
                });
                self.busy = Some(rx);
            }
            Some(_) => self.note = "Not the same. Choose again".into(),
        }
        Said::Draw
    }

    /// Call every pass: the answer, and the wait counting down.
    pub fn tick(&mut self) -> Said {
        if let Some(rx) = &self.busy {
            let Ok(ok) = rx.try_recv() else { return Said::Nothing };
            self.busy = None;
            if ok {
                unlock();
                return Said::Right;
            }
            self.note = if self.ask == Ask::New { "It couldn't be saved" } else { "Wrong code" }.into();
            self.waits = wait();
            return Said::Draw;
        }
        if self.waits > 0 {
            let w = wait();
            if w != self.waits {
                self.waits = w;
                return Said::Draw;
            }
        }
        Said::Nothing
    }

    /// The whole screen. `line`: the song that is playing, on the lock screen.
    pub fn draw(&self, g: &mut Gfx, wall: Option<&Pixmap>, accent: u32, line: &str) {
        let _keep = crate::mode::as_is(); // white on a dimmed picture, in both modes
        wd::backdrop(g, wall, accent, 0x99000000);
        let cx = W as f32 / 2.0;
        let mid = |g: &mut Gfx, f: F, s: f32, t: &str, y: f32, c: u32| {
            let t = g.fit(f, s, t, W as f32 - 120.0);
            g.text(f, s, &t, cx, y, c, Align::Center);
        };
        match &self.ask {
            Ask::Unlock => {
                let t = std::process::Command::new("date").arg("+%A, %-d %B").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
                mid(g, F::Semi, size::TITLE3, &t, 150.0, color::WHITE);
                mid(g, F::Semi, 150.0, &crate::clock(), 290.0, color::WHITE);
                mid(g, F::Med, size::BODY, line, 350.0, color::TEXT2);
            }
            Ask::Owner(why) => {
                mid(g, F::Bold, size::TITLE1, "Passcode", 200.0, color::WHITE);
                mid(g, F::Med, size::BODY, why, 260.0, color::TEXT2);
            }
            Ask::New => {
                mid(g, F::Bold, size::TITLE1, "Choose a passcode", 150.0, color::WHITE);
                mid(g, F::Med, size::BODY, "Any six presses of these buttons", 206.0, color::TEXT2);
                mid(g, F::Med, size::CAPTION, "If you forget it: put a file named forgot-passcode in the card's Saran", 262.0, color::TEXT2);
                mid(g, F::Med, size::CAPTION, "folder and restart. The code goes, and your saved accounts with it.", 296.0, color::TEXT2);
            }
        }
        // the six places
        let (gap, y) = (64.0, 450.0);
        for i in 0..LEN {
            let x = cx + (i as f32 - (LEN as f32 - 1.0) / 2.0) * gap;
            match self.typed.get(i) {
                // a new code is shown as it is chosen; one that is asked for never is
                Some(k) if self.ask == Ask::New => g.text(F::Semi, size::TITLE3, KEYS[*k as usize].1, x, y + 13.0, color::WHITE, Align::Center),
                Some(_) => {
                    g.circle(x, y, 13.0, color::WHITE);
                    0.0
                }
                None => {
                    g.ring(x, y, 12.0, 2.5, if self.busy.is_some() { color::WHITE } else { color::GLYPH_DIM });
                    0.0
                }
            };
        }
        let note = if self.waits > 0 && self.ask != Ask::New {
            format!("Too many tries. Again in {}:{:02}", self.waits / 60, self.waits % 60)
        } else {
            self.note.clone()
        };
        mid(g, F::Semi, size::BODY, &note, 528.0, color::WHITE);
        // the buttons that count, then what else there is
        let h = 40.0;
        let wide: Vec<f32> = KEYS.iter().map(|k| g.fonts.width(if k.1.is_ascii() { F::Bold } else { F::Semi }, size::BADGE, k.1).max(16.0) + 18.0).collect();
        let mut x = cx - (wide.iter().sum::<f32>() + 12.0 * (KEYS.len() as f32 - 1.0)) / 2.0;
        for (k, w) in KEYS.iter().zip(wide) {
            design::key_chip(g, x, 612.0, h, k.1);
            x += w + 12.0;
        }
        let y = H as f32 - 40.0;
        let foot = if self.ask == Ask::Unlock { "SELECT deletes" } else { "SELECT deletes · MENU goes back" };
        g.text(F::Med, size::CAPTION, foot, cx, y, color::TEXT2, Align::Center);
    }
}

/// How long a try takes here (for tuning).
pub fn speed() -> (u32, Duration) {
    let l = seal(b"123456").unwrap_or_default();
    let t = Instant::now();
    fits(&l, b"654321");
    (l.split(' ').nth(1).and_then(|r| r.parse().ok()).unwrap_or(0), t.elapsed())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretching_is_the_standard_one() {
        // RFC 7914, section 11
        assert_eq!(hex(&stretch(b"passwd", b"salt", 1)), "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc");
        assert_eq!(hex(&stretch(b"Password", b"NaCl", 80_000)), "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56");
    }

    #[test]
    fn only_the_code_fits() {
        let l = seal(&[0, 1, 2, 3, 4, 5]).unwrap();
        assert!(fits(&l, &[0, 1, 2, 3, 4, 5]));
        assert!(!fits(&l, &[0, 1, 2, 3, 4, 6]) && !fits(&l, &[]) && !fits("", &[0, 1, 2, 3, 4, 5]) && !fits("v1 1 zz zz", &[0]));
        assert_ne!(l, seal(&[0, 1, 2, 3, 4, 5]).unwrap()); // its own salt each time
    }

    #[test]
    fn waits_grow() {
        assert_eq!((wait_for(4, 100, 100), wait_for(5, 100, 100), wait_for(5, 100, 150), wait_for(5, 100, 160)), (0, 60, 10, 0));
        assert_eq!((wait_for(6, 100, 100), wait_for(99, 100, 100)), (300, 3600));
        assert_eq!(wait_for(5, 100, 50), 60); // the clock went back
    }

    #[test]
    fn a_new_code_is_asked_for_twice() {
        let mut p = Pad { ask: Ask::New, typed: vec![], first: None, note: String::new(), waits: 0, busy: None };
        let six = |p: &mut Pad, k: K| (0..LEN).for_each(|_| { p.press(k); });
        six(&mut p, K::A);
        assert!(p.first.is_some() && p.typed.is_empty());
        six(&mut p, K::B);
        assert!(p.first.is_none() && p.busy.is_none() && p.note.starts_with("Not the same"));
        p.press(K::Up);
        assert_eq!((p.press(K::Select), p.typed.len()), (Said::Draw, 0));
        assert_eq!(p.press(K::Menu), Said::Cancel);
        p.ask = Ask::Unlock;
        assert_eq!(p.press(K::Menu), Said::Nothing); // no way round
    }
}
