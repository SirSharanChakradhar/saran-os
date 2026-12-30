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
use crate::ipc::State;
use crate::widgets as wd;
use saranpod_hw::conf;
use sha2::{Digest, Sha256};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tiny_skia::Pixmap;

const CODE: &str = "passcode";
const TRIES: &str = "passcode-tries";
const OPEN: &str = "/tmp/saran-unlocked";
/// When the screen went off (seconds since the start), while it still counts as unlocked.
const AWAY: &str = "/tmp/saran-away";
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
    if !is_set() {
        return false;
    }
    if long_away() {
        lock();
    }
    !std::path::Path::new(OPEN).exists()
}

fn lock() {
    let _ = std::fs::remove_file(OPEN);
    let _ = std::fs::remove_file(AWAY);
}

/// "Require passcode": how long the screen may be off before the code is needed (seconds).
pub const AFTER: [(&str, u64); 6] = [("Immediately", 0), ("After 1 minute", 60), ("After 5 minutes", 300), ("After 15 minutes", 900), ("After 1 hour", 3600), ("After 4 hours", 14400)];

/// The chosen one, as its place in AFTER (a minute until one is chosen).
pub fn after() -> usize {
    std::fs::read_to_string(conf::settings(conf::LOCK_AFTER)).ok().and_then(|t| t.trim().parse::<u64>().ok()).and_then(|s| AFTER.iter().position(|a| a.1 == s)).unwrap_or(1)
}

pub fn set_after(i: usize) {
    let _ = std::fs::write(conf::settings(conf::LOCK_AFTER), AFTER[i.min(AFTER.len() - 1)].1.to_string());
}

/// The lock screen (Settings › System): how its clock looks, and where things are. Every
/// theme works with every layout.
pub const THEMES: [&str; 5] = ["Glass", "White", "Accent", "Two-Tone", "Light"];
pub const LAYOUTS: [&str; 6] = ["Centre", "Large", "Stacked", "Corner", "Cover", "Duo"];

fn chosen(file: &str, all: &[&str]) -> usize {
    std::fs::read_to_string(conf::settings(file)).ok().and_then(|t| all.iter().position(|s| *s == t.trim())).unwrap_or(0)
}

pub fn theme() -> usize {
    chosen(conf::LOCK_THEME, &THEMES)
}

pub fn layout() -> usize {
    chosen(conf::LOCK_LAYOUT, &LAYOUTS)
}

pub fn set_theme(i: usize) {
    let _ = std::fs::write(conf::settings(conf::LOCK_THEME), THEMES[i.min(THEMES.len() - 1)]);
}

pub fn set_layout(i: usize) {
    let _ = std::fs::write(conf::settings(conf::LOCK_LAYOUT), LAYOUTS[i.min(LAYOUTS.len() - 1)]);
}

/// The time in the chosen theme: `hours` then `minutes` (either may be empty), in one line.
fn digits(g: &mut Gfx, theme: usize, s: f32, hours: &str, minutes: &str, x: f32, y: f32, align: Align) {
    let accent = crate::theme::accent_on_dark();
    let all = format!("{hours}{minutes}");
    match THEMES[theme] {
        "White" => g.text(F::Bold, s, &all, x, y, color::WHITE, align),
        "Accent" => g.text(F::Bold, s, &all, x, y, accent, align),
        "Light" => g.text(F::Med, s, &all, x, y, color::WHITE, align),
        "Two-Tone" => {
            let (a, b) = (g.fonts.width(F::Bold, s, hours), g.fonts.width(F::Bold, s, minutes));
            let left = if align == Align::Center { x - (a + b) / 2.0 } else { x };
            g.text(F::Bold, s, hours, left, y, color::WHITE, Align::Left);
            g.text(F::Bold, s, minutes, left + a, y, accent, Align::Left)
        }
        _ => g.glass_text(F::Bold, s, &all, x, y, color::WHITE, align),
    };
    // AM or PM, small, after the minutes
    let ap = crate::ampm();
    if !minutes.is_empty() && !ap.is_empty() {
        let w = g.fonts.width(if THEMES[theme] == "Light" { F::Med } else { F::Bold }, s, &all);
        let right = if align == Align::Center { x + w / 2.0 } else { x + w };
        g.text(F::Semi, (s * 0.2).max(size::CAPTION), ap, right + s * 0.06, y, color::WHITE, Align::Left);
    }
}

/// Settings › Lock now.
pub fn lock_now() {
    if is_set() {
        lock();
    }
}

/// Seconds since the Brick started, asleep or not (setting the clock doesn't change it).
fn uptime() -> u64 {
    std::fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split('.').next()?.parse().ok()).unwrap_or(0)
}

/// Call while the screen is off: from the first call on, the time counts.
pub fn away() {
    if !is_set() {
    } else if AFTER[after()].1 == 0 {
        lock();
    } else if !std::path::Path::new(AWAY).exists() {
        let _ = std::fs::write(AWAY, uptime().to_string());
    }
}

/// Call while the screen is on: back in time, or the code is needed.
pub fn back() {
    if std::path::Path::new(AWAY).exists() && !locked() {
        let _ = std::fs::remove_file(AWAY);
    }
}

fn long_away() -> bool {
    std::fs::read_to_string(AWAY).is_ok_and(|t| t.trim().parse::<u64>().map_or(true, |since| too_long(since, uptime(), AFTER[after()].1)))
}

fn too_long(since: u64, now: u64, allowed: u64) -> bool {
    now.saturating_sub(since) >= allowed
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
    pressed: Instant,
    art: std::cell::RefCell<(String, Option<Pixmap>)>, // the song's cover, and its file
}

const KEYS: [(K, &str); 10] = [(K::Up, "↑"), (K::Down, "↓"), (K::Left, "←"), (K::Right, "→"), (K::A, "A"), (K::B, "B"), (K::X, "X"), (K::Y, "Y"), (K::L1, "L1"), (K::R1, "R1")];

/// The code's page goes back to the lock screen after this long without a press.
const QUIET: Duration = Duration::from_secs(8);

fn padlock(g: &mut Gfx, cx: f32, cy: f32, s: f32) {
    let (w, h) = (s * 0.78, s * 0.56);
    g.ring_rrect(cx - w * 0.33, cy - s * 0.5, w * 0.66, s * 0.8, w * 0.33, s * 0.11, color::WHITE);
    g.pill(cx - w / 2.0, cy - s * 0.04, w, h, s * 0.13, color::WHITE);
}

impl Pad {
    pub fn new(ask: Ask) -> Pad {
        Pad { ask, typed: vec![], first: None, note: String::new(), waits: wait(), busy: None, pressed: Instant::now(), art: Default::default() }
    }

    fn entering(&self) -> bool {
        !self.typed.is_empty() || !self.note.is_empty() || self.busy.is_some()
    }

    fn wait_text(&self) -> String {
        format!("Too many tries. Again in {}:{:02}", self.waits / 60, self.waits % 60)
    }

    /// The lock screen in one theme (THEMES) and layout (LAYOUTS).
    pub fn draw_locked(&self, g: &mut Gfx, wall: Option<&Pixmap>, accent: u32, music: &State, theme: usize, layout: usize) {
        let _keep = crate::mode::as_is();
        wd::backdrop(g, wall, accent, 0); // the wallpaper as it is…
        g.pill_gradient(0.0, 0.0, W as f32, 380.0, 0.0, color::CALM_TOP, color::NOTHING); // …calmer behind the words
        g.pill_gradient(0.0, H as f32 - 260.0, W as f32, 260.0, 0.0, color::NOTHING, color::CALM_LOW);
        let day = std::process::Command::new("date").arg("+%A, %-d %B").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        let time = crate::clock();
        let (cx, left) = (W as f32 / 2.0, 56.0);
        let song = music.song.as_ref();
        let card = |g: &mut Gfx, x: f32, w: f32| {
            if let Some(s) = song {
                self.music_card(g, music, &s.title, &s.artist, x, w, LAYOUTS[layout] != "Cover");
            }
        };
        // "8:15" is "8:" and "15" (and whatever follows the minutes)
        let (h, m) = time.split_at(time.find(':').map_or(time.len(), |i| i + 1));
        match LAYOUTS[layout] {
            "Large" => {
                padlock(g, cx, 58.0, 34.0);
                digits(g, theme, size::CLOCK_XL, h, m, cx, 290.0, Align::Center);
                g.text(F::Semi, size::TITLE3, &day, cx, 360.0, color::WHITE, Align::Center);
                card(g, 172.0, 680.0);
            }
            "Stacked" => {
                // hours over minutes
                padlock(g, left + 14.0, 58.0, 34.0);
                g.text(F::Semi, size::TITLE3, &day, left, 134.0, color::WHITE, Align::Left);
                digits(g, theme, size::CLOCK_XL, h.trim_end_matches(':'), "", left, 330.0, Align::Left);
                digits(g, theme, size::CLOCK_XL, "", m, left, 530.0, Align::Left);
                card(g, 404.0, 564.0);
            }
            "Corner" => {
                // the picture first: everything small, low and to the left
                padlock(g, left + 14.0, 58.0, 34.0);
                g.text(F::Semi, size::TITLE3, &day, left, 336.0, color::WHITE, Align::Left);
                digits(g, theme, size::CLOCK_M, h, m, left, 446.0, Align::Left);
                card(g, left - 8.0, 680.0);
            }
            "Duo" => {
                // the clock high on the left, two round widgets down the right edge
                padlock(g, left + 14.0, 58.0, 34.0);
                digits(g, theme, size::CLOCK_XL, h, m, left, 290.0, Align::Left);
                let (r, x) = (70.0, W as f32 - left - 70.0);
                let (pct, charging) = saranpod_hw::battery();
                let c = if charging || pct > 20 { color::GREEN } else { color::RED };
                let top = -std::f32::consts::FRAC_PI_2;
                g.glass(x - r, 106.0, 2.0 * r, 2.0 * r, r);
                g.ring(x, 106.0 + r, r - 15.0, 9.0, color::FILL);
                g.arc(x, 106.0 + r, r - 15.0, top, top + std::f32::consts::TAU * pct.clamp(1, 100) as f32 / 100.0, 9.0, c);
                g.text(F::Bold, size::TITLE3, &pct.to_string(), x, 106.0 + r + 13.0, color::WHITE, Align::Center);
                // ("Wednesday, 30 December")
                let (week, date) = day.split_once(", ").unwrap_or((&day, ""));
                g.glass(x - r, 270.0, 2.0 * r, 2.0 * r, r);
                g.text(F::Bold, size::CAPTION, &week.chars().take(3).collect::<String>().to_uppercase(), x, 270.0 + r - 18.0, crate::theme::accent_on_dark(), Align::Center);
                g.text(F::Bold, size::TITLE1, date.split(' ').next().unwrap_or(""), x, 270.0 + r + 34.0, color::WHITE, Align::Center);
                card(g, 172.0, 680.0);
            }
            "Cover" if song.is_some() => {
                digits(g, theme, size::CLOCK_S, h, m, cx, 112.0, Align::Center);
                g.text(F::Semi, size::CAPTION, &day, cx, 152.0, color::WHITE, Align::Center);
                let s = 300.0;
                self.cover(g, music, cx - s / 2.0, 180.0, s);
                card(g, 172.0, 680.0);
            }
            _ => {
                padlock(g, cx, 58.0, 34.0);
                g.text(F::Semi, size::TITLE3, &day, cx, 134.0, color::WHITE, Align::Center);
                digits(g, theme, size::CLOCK_L, h, m, cx, 306.0, Align::Center);
                card(g, 172.0, 680.0);
            }
        }
        let foot = if self.waits > 0 { self.wait_text() } else { "Enter your passcode to unlock".into() };
        g.text(F::Semi, size::CAPTION, &foot, cx, H as f32 - 36.0, color::WHITE, Align::Center);
    }

    /// The song's cover, or a note where there is none.
    fn cover(&self, g: &mut Gfx, m: &State, x: f32, y: f32, s: f32) {
        let mut art = self.art.borrow_mut();
        if art.0 != m.art {
            *art = (m.art.clone(), std::fs::read(&m.art).ok().and_then(|b| crate::gfx::decode(&b, 300)));
        }
        match &art.1 {
            Some(p) => g.image(p, x, y, s, s, 20.0, 1.0),
            None => {
                g.pill(x, y, s, s, 20.0, color::NO_ART);
                g.glyph("now", x + s / 2.0, y + s / 2.0, s * 0.4, color::GLYPH_DIM);
            }
        }
    }

    /// What is playing: the cover, the song, how far it is, and the button that pauses it.
    fn music_card(&self, g: &mut Gfx, m: &State, title: &str, artist: &str, x: f32, w: f32, small_cover: bool) {
        let (y, h, pad) = (490.0, 188.0, design::WPAD);
        design::widget_card(g, x, y, w, h);
        let s = h - 2.0 * pad;
        // (the Cover layout shows it large already)
        let tx = if small_cover {
            self.cover(g, m, x + pad, y + pad, s);
            x + pad + s + 24.0
        } else {
            x + pad + 8.0
        };
        let bx = x + w - pad - 36.0; // the button's middle
        let room = bx - 60.0 - tx;
        let t = g.fit(F::Bold, size::HEADLINE, title, room);
        g.text(F::Bold, size::HEADLINE, &t, tx, y + 58.0, color::WHITE, Align::Left);
        let a = g.fit(F::Med, size::CAPTION, artist, room);
        g.text(F::Med, size::CAPTION, &a, tx, y + 94.0, color::TEXT_SOFT, Align::Left);
        if m.playing { g.pause(bx, y + 62.0, 40.0, color::WHITE) } else { g.play(bx, y + 62.0, 38.0, color::WHITE) }
        design::key_chip(g, bx - 41.0, y + h - pad - 34.0, 34.0, "START");
        // how far the song is
        let (py, pw) = (y + h - pad - 20.0, room);
        g.pill(tx, py, pw, 8.0, 4.0, color::FILL);
        let k = if m.duration > 0.0 { (m.position / m.duration).clamp(0.0, 1.0) } else { 0.0 };
        g.pill(tx, py, (pw * k).max(8.0), 8.0, 4.0, crate::theme::accent_on_dark());
    }

    pub fn press(&mut self, k: K) -> Said {
        if self.busy.is_some() {
            return Said::Nothing;
        }
        self.pressed = Instant::now();
        match k {
            K::Start if self.ask == Ask::Unlock && !self.entering() => {
                std::thread::spawn(|| crate::ipc::send("toggle"));
                return Said::Draw;
            }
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
        if self.ask == Ask::Unlock && self.entering() && self.pressed.elapsed() > QUIET {
            self.typed.clear();
            self.note.clear();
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

    /// The whole screen. The lock screen first shows the time and `music` (START plays and
    /// pauses it); the code's page comes with its first press, and goes after a quiet while.
    pub fn draw(&self, g: &mut Gfx, wall: Option<&Pixmap>, accent: u32, music: &State) {
        let _keep = crate::mode::as_is(); // white on the picture, in both modes
        if self.ask == Ask::Unlock && !self.entering() {
            return self.draw_locked(g, wall, accent, music, theme(), layout());
        }
        wd::backdrop(g, wall, accent, 0x99000000);
        let cx = W as f32 / 2.0;
        let mid = |g: &mut Gfx, f: F, s: f32, t: &str, y: f32, c: u32| {
            let t = g.fit(f, s, t, W as f32 - 120.0);
            g.text(f, s, &t, cx, y, c, Align::Center);
        };
        match &self.ask {
            Ask::Unlock => {
                padlock(g, cx, 130.0, 44.0);
                mid(g, F::Bold, size::TITLE1, "Enter Passcode", 260.0, color::WHITE);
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
            self.wait_text()
        } else {
            self.note.clone()
        };
        mid(g, F::Semi, size::BODY, &note, 528.0, color::WHITE);
        // asked for the code: only the six places. Choosing one: the buttons that count, too
        if self.ask != Ask::New {
            return;
        }
        let h = 40.0;
        let wide: Vec<f32> = KEYS.iter().map(|k| g.fonts.width(if k.1.is_ascii() { F::Bold } else { F::Semi }, size::BADGE, k.1).max(16.0) + 18.0).collect();
        let mut x = cx - (wide.iter().sum::<f32>() + 12.0 * (KEYS.len() as f32 - 1.0)) / 2.0;
        for (k, w) in KEYS.iter().zip(wide) {
            design::key_chip(g, x, 612.0, h, k.1);
            x += w + 12.0;
        }
        let y = H as f32 - 40.0;
        g.text(F::Med, size::CAPTION, "SELECT deletes · MENU goes back", cx, y, color::TEXT2, Align::Center);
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
    fn a_short_while_away_is_fine() {
        assert!(!too_long(100, 159, 60));
        assert!(too_long(100, 160, 60));
        assert!(too_long(100, 5000, 300)); // a deep sleep counts too
        assert!(!too_long(100, 90, 60));
    }

    #[test]
    fn waits_grow() {
        assert_eq!((wait_for(4, 100, 100), wait_for(5, 100, 100), wait_for(5, 100, 150), wait_for(5, 100, 160)), (0, 60, 10, 0));
        assert_eq!((wait_for(6, 100, 100), wait_for(99, 100, 100)), (300, 3600));
        assert_eq!(wait_for(5, 100, 50), 60); // the clock went back
    }

    #[test]
    fn a_new_code_is_asked_for_twice() {
        let mut p = Pad { waits: 0, ..Pad::new(Ask::New) };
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
