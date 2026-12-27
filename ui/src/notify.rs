//! Notifications, a Saran system service. Any program posts one (`notify::post`, or a JSON
//! line appended to /tmp/saran-notify.jsonl from a script); the screen that is showing picks
//! it up and the Dynamic Island at the top grows from a small black capsule into a card with
//! the app, the title and the words, holds a moment, and shrinks away. Every notification is
//! also kept (the last 50) for the Notifications app.
//!
//! Line format: {"app":"Music","glyph":"note","title":"Downloaded","body":"3 songs","t":1735000000}
use crate::design::size;
use crate::design::color;
use crate::gfx::{Align, Gfx, F, W};
use serde_json::{json, Value};
use std::io::Write as _;
use std::time::{Duration, Instant};

/// Waiting to be shown (RAM, so a restart never replays old ones).
pub const SPOOL: &str = "/tmp/saran-notify.jsonl";
const KEEP: usize = 50;

fn history_path() -> String {
    crate::conf::state("notifications.jsonl")
}

#[derive(Clone, Debug)]
pub struct Note {
    pub app: String,
    pub glyph: String,
    pub title: String,
    pub body: String,
    pub t: i64, // unix seconds
}

impl Note {
    fn from(v: &Value) -> Option<Note> {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let title = s("title");
        if title.is_empty() {
            return None;
        }
        Some(Note { app: s("app"), glyph: s("glyph"), title, body: s("body"), t: v["t"].as_i64().unwrap_or_else(now) })
    }
    fn json(&self) -> String {
        json!({"app": self.app, "glyph": self.glyph, "title": self.title, "body": self.body, "t": self.t}).to_string()
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Post a notification. `glyph` is one of the design kit's glyph names ("note", "bolt"…).
pub fn post(app: &str, glyph: &str, title: &str, body: &str) {
    let n = Note { app: app.into(), glyph: glyph.into(), title: title.into(), body: body.into(), t: now() };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(SPOOL) {
        let _ = writeln!(f, "{}", n.json());
    }
}

/// The kept notifications, newest first.
pub fn history() -> Vec<Note> {
    let t = std::fs::read_to_string(history_path()).unwrap_or_default();
    let mut v: Vec<Note> = t.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter_map(|v| Note::from(&v)).collect();
    v.reverse();
    v
}

pub fn clear_history() {
    let _ = std::fs::remove_file(history_path());
}

fn keep(n: &Note) {
    let p = history_path();
    let mut lines: Vec<String> = std::fs::read_to_string(&p).unwrap_or_default().lines().map(String::from).collect();
    lines.push(n.json());
    let start = lines.len().saturating_sub(KEEP);
    let _ = std::fs::write(&p, lines[start..].join("\n") + "\n");
}

/// Take what is waiting (and keep it in the history).
fn take_spool() -> Vec<Note> {
    // rename first, so a post landing meanwhile goes to a fresh file and is never lost
    let tmp = format!("{SPOOL}.taking");
    if std::fs::rename(SPOOL, &tmp).is_err() {
        return vec![];
    }
    let t = std::fs::read_to_string(&tmp).unwrap_or_default();
    let _ = std::fs::remove_file(&tmp);
    let v: Vec<Note> = t.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter_map(|v| Note::from(&v)).collect();
    for n in &v {
        keep(n);
    }
    v
}

const GROW_MS: f32 = 420.0;
const SHRINK_MS: f32 = 320.0;
const HOLD: Duration = Duration::from_millis(4200);
const POLL: Duration = Duration::from_millis(400);

/// The Dynamic Island: shows each new notification in turn.
pub struct Dyn {
    queue: std::collections::VecDeque<Note>,
    cur: Option<(Note, Instant)>,
    polled: Instant,
    /// A notification was shown since the last call to `seen` (Home can refresh a badge).
    pub fresh: bool,
}

impl Default for Dyn {
    fn default() -> Self {
        Dyn { queue: Default::default(), cur: None, polled: Instant::now() - POLL, fresh: false }
    }
}

/// An overshooting ease-out, so the island springs open.
fn spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c = 1.5;
    1.0 + (c + 1.0) * (t - 1.0).powi(3) + c * (t - 1.0).powi(2)
}

impl Dyn {
    /// Looks for new notifications (cheaply, a few times a second). True while it is drawing.
    pub fn poll(&mut self) -> bool {
        if self.polled.elapsed() >= POLL {
            self.polled = Instant::now();
            if std::fs::metadata(SPOOL).is_ok() {
                self.queue.extend(take_spool());
            }
        }
        let total = HOLD + Duration::from_millis((GROW_MS + SHRINK_MS) as u64);
        if self.cur.as_ref().is_some_and(|c| c.1.elapsed() >= total) {
            self.cur = None;
        }
        if self.cur.is_none() {
            if let Some(n) = self.queue.pop_front() {
                self.cur = Some((n, Instant::now()));
                self.fresh = true;
            }
        }
        self.cur.is_some()
    }

    /// Showing one now.
    pub fn live(&self) -> bool {
        self.cur.is_some()
    }

    /// Put it away early (a press while it shows).
    pub fn dismiss(&mut self) {
        if let Some(c) = self.cur.as_mut() {
            let shown = c.1.elapsed();
            let at = Duration::from_millis(GROW_MS as u64) + HOLD;
            if shown < at {
                c.1 = Instant::now() - at;
            }
        }
    }

    pub fn draw(&self, g: &mut Gfx) {
        let Some((n, at)) = &self.cur else { return };
        let ms = at.elapsed().as_secs_f32() * 1000.0;
        let hold_ms = HOLD.as_millis() as f32;
        // 0 = the small capsule, 1 = the full card
        let k = if ms < GROW_MS {
            spring(ms / GROW_MS)
        } else if ms < GROW_MS + hold_ms {
            1.0
        } else {
            let t = ((ms - GROW_MS - hold_ms) / SHRINK_MS).clamp(0.0, 1.0);
            1.0 - t * t * (3.0 - 2.0 * t)
        };
        // it fades in as a capsule at the very start and out at the very end
        let fade = if ms < GROW_MS { (ms / 120.0).min(1.0) } else { ((GROW_MS + hold_ms + SHRINK_MS - ms) / 120.0).clamp(0.0, 1.0) };
        if fade <= 0.0 {
            return;
        }
        let (w0, h0, w1, h1) = (150.0f32, 38.0f32, 600.0f32, 108.0f32);
        let w = w0 + (w1 - w0) * k;
        let h = h0 + (h1 - h0) * k.max(0.0);
        let x = (W as f32 - w) / 2.0;
        let y = 10.0;
        let r = (h / 2.0).min(36.0 + (h0 / 2.0 - 36.0).max(0.0) * (1.0 - k));
        let a = |c: u32, m: f32| ((((c >> 24) as f32 * m) as u32) << 24) | (c & 0x00ffffff);
        // true black, like the island on iPhone, with a faint rim to lift it off black wallpapers
        g.shadow(x, y, w, h, r, 1.0 * fade);
        g.pill(x, y, w, h, r, a(color::BLACK, fade));
        g.ring_rrect(x, y, w, h, r, 1.0, a(color::FILL, fade));
        // the words come in once it is mostly open
        let tk = ((k - 0.6) / 0.4).clamp(0.0, 1.0) * fade;
        if tk <= 0.01 {
            // the small capsule carries just the app's colour dot
            g.circle(x + w - 22.0, y + h / 2.0, 6.0, a(colour(&n.app), fade));
            return;
        }
        let ic = 64.0;
        let (ix, iy) = (x + 22.0, y + (h - ic) / 2.0);
        g.pill(ix, iy, ic, ic, ic * 0.26, a(colour(&n.app), tk));
        let gl = if n.glyph.is_empty() { "info" } else { n.glyph.as_str() };
        if gl == "note" {
            g.note(ix + ic / 2.0, iy + ic / 2.0, ic * 0.55, a(color::WHITE, tk));
        } else {
            g.glyph(gl, ix + ic / 2.0, iy + ic / 2.0, ic * 0.56, a(color::WHITE, tk));
        }
        let tx = ix + ic + 18.0;
        let tw = x + w - 24.0 - tx;
        let app = g.fit(F::Semi, size::CAPTION, &n.app.to_uppercase(), tw - 60.0);
        g.text(F::Semi, size::CAPTION, &app, tx, y + 32.0, a(color::TEXT2, tk), Align::Left);
        g.text(F::Med, size::CAPTION, "now", x + w - 26.0, y + 32.0, a(0x73ffffff, tk), Align::Right);
        let t = g.fit(F::Bold, size::CAPTION, &n.title, tw);
        g.text(F::Bold, size::CAPTION, &t, tx, y + 64.0, a(color::WHITE, tk), Align::Left);
        if !n.body.is_empty() {
            let b = g.fit(F::Med, size::CAPTION, &n.body, tw);
            g.text(F::Med, size::CAPTION, &b, tx, y + 92.0, a(0xccffffff, tk), Align::Left);
        }
    }
}

/// Each app's colour, for its icon square (made up from the name when unknown).
pub fn colour(app: &str) -> u32 {
    match app {
        "Music" => 0xffff2d55,
        "Battery" => color::GREEN,
        "Clock" | "Timer" => color::ORANGE,
        "Store" => color::BLUE,
        "Bluetooth" | "Wi-Fi" => color::BLUE,
        "Saran" => 0xff5e5ce6,
        _ => {
            let h = app.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
            [0xff5e5ce6, 0xff64d2ff, 0xffbf5af2, color::ORANGE, color::GREEN, color::RED][(h % 6) as usize]
        }
    }
}

/// "now", "5m", "2h", "Yesterday", "3d".
pub fn ago(t: i64) -> String {
    let d = (now() - t).max(0);
    match d {
        0..60 => "now".into(),
        60..3600 => format!("{}m", d / 60),
        3600..86400 => format!("{}h", d / 3600),
        86400..172800 => "Yesterday".into(),
        _ => format!("{}d", d / 86400),
    }
}
