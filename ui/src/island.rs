//! The level pop-up (called the island from its first look): when the volume or the
//! brightness changes (by the keys, Control Centre or Settings), an iOS-style Liquid Glass
//! capsule slides in at the right edge, beside the volume keys, fills with white to the
//! level, and slides away a moment later. At volume 0 it says Silent, in red.
use crate::design::size;
use crate::design::color;
use crate::gfx::{Align, Gfx, F, W};
use std::time::{Duration, Instant};

const OPEN_MS: f32 = 340.0; // growing open, with a spring
const CLOSE_MS: f32 = 260.0; // shrinking away
const HOLD: Duration = Duration::from_millis(1500); // how long it stays after the last change
const POLL: Duration = Duration::from_millis(60);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Volume,
    Brightness,
}

pub struct Island {
    kind: Kind,
    value: i32,
    max: i32,
    shown: Option<Instant>,   // when it began to open
    changed: Option<Instant>, // the last change
    last: Option<(i32, i32, bool)>, // (volume, brightness, mute) last seen
    polled: Instant,
    icon: &'static str,
}

impl Default for Island {
    fn default() -> Self {
        Island { kind: Kind::Volume, value: 0, max: 1, shown: None, changed: None, last: None, polled: Instant::now(), icon: "speaker" }
    }
}

/// An overshooting ease-out (0 → 1, passing a little beyond 1 first).
fn spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c = 1.9;
    1.0 + (c + 1.0) * (t - 1.0).powi(3) + c * (t - 1.0).powi(2)
}

impl Island {
    /// Take the current volume and brightness as known, without showing them: for a
    /// change the user didn't make with the level keys (the Flashlight lighting the screen).
    pub fn quiet(&mut self) {
        let s = saranpod_hw::load();
        self.last = Some((s.volume(), s.brightness, s.mute));
        self.polled = Instant::now();
    }

    /// Look at the saved volume and brightness; open the island when one changed.
    /// Returns true while it needs drawing.
    pub fn poll(&mut self) -> bool {
        if self.polled.elapsed() >= POLL {
            self.polled = Instant::now();
            let s = saranpod_hw::load();
            let now = (s.volume(), s.brightness, s.mute);
            if let Some(last) = self.last {
                let kind = if now.1 != last.1 { Some(Kind::Brightness) } else if now.0 != last.0 || now.2 != last.2 { Some(Kind::Volume) } else { None };
                if let Some(k) = kind {
                    self.kind = k;
                    (self.value, self.max) = match k {
                        Kind::Volume => (if s.mute && s.mute_volume == 0 { 0 } else { now.0 }, saranpod_hw::VOLUME_MAX),
                        Kind::Brightness => (now.1, saranpod_hw::BRIGHTNESS_MAX),
                    };
                    self.icon = match k {
                        Kind::Brightness => "sun",
                        Kind::Volume if s.sink == saranpod_hw::SINK_BLUETOOTH => "bluetooth",
                        Kind::Volume if s.sink == saranpod_hw::SINK_USB => "headphones",
                        Kind::Volume if s.jack => "earpods",
                        Kind::Volume => "speaker",
                    };
                    // a new change while it is open keeps it open; otherwise it opens again
                    if !self.live() {
                        self.shown = Some(Instant::now());
                    }
                    self.changed = Some(Instant::now());
                }
            }
            self.last = Some(now);
        }
        self.live()
    }

    /// Open or closing: it needs frames.
    pub fn live(&self) -> bool {
        self.changed.is_some_and(|c| c.elapsed() < HOLD + Duration::from_millis(CLOSE_MS as u64))
    }

    pub fn draw(&self, g: &mut Gfx) {
    let _keep = crate::mode::as_is();
        let (Some(shown), Some(changed)) = (self.shown, self.changed) else { return };
        if !self.live() {
            return;
        }
        let open = spring(shown.elapsed().as_secs_f32() * 1000.0 / OPEN_MS);
        let closing = changed.elapsed().saturating_sub(HOLD).as_secs_f32() * 1000.0 / CLOSE_MS;
        let close = 1.0 - (1.0 - closing.clamp(0.0, 1.0)).powi(2); // ease in
        let k = (open * (1.0 - close)).max(0.0);
        if k <= 0.01 {
            return;
        }
        // iOS-style: a tall Liquid Glass capsule slides in from the right edge (beside the
        // Brick's volume keys) and fills from the bottom with white, the icon sitting in it
        let (cw, ch) = (86.0f32, 300.0f32);
        let x = W as f32 - 22.0 - cw + (1.0 - k) * (cw + 40.0);
        let y = (crate::gfx::H as f32 - ch) / 2.0;
        let r = cw / 2.0;
        g.liquid(x, y, cw, ch, r);
        g.pill(x, y, cw, ch, r, 0x40000000); // darker glass, so the white level reads
        let pct = (self.value as f32 / self.max.max(1) as f32).clamp(0.0, 1.0);
        let silent = self.kind == Kind::Volume && self.value == 0;
        if pct > 0.0 {
            // the white level, flat on top, inside the capsule's round ends
            let fh = (ch * pct).max(r);
            let white = 0xfff2f2f7; // opaque, so the overlapping pieces show no seam
            if fh >= ch - r {
                g.pill(x, y + ch - fh, cw, fh, r, white);
            } else {
                g.pill(x, y + ch - 2.0 * r, cw, 2.0 * r, r, white);
                if fh > r {
                    g.pill(x, y + ch - fh, cw, fh - r, 0.0, white);
                }
            }
        }
        let (ix, iy) = (x + cw / 2.0, y + ch - 44.0);
        if silent {
            // a speaker crossed out, in red
            g.glyph("speaker", ix, iy, 34.0, color::RED);
            g.line(&[(ix - 19.0, iy - 19.0), (ix + 19.0, iy + 19.0)], 4.0, color::RED);
        } else {
            g.glyph(self.icon, ix, iy, 34.0, color::PRESSED);
        }
        // the value above the capsule; "Silent" in red when muted
        let a = ((k - 0.4) / 0.4).clamp(0.0, 1.0);
        let alpha = |c: u32| ((((c >> 24) as f32 * a) as u32) << 24) | (c & 0x00ffffff);
        let label = if silent { "Silent".to_string() } else { format!("{}", (pct * 100.0).round() as i32) };
        g.text(F::Semi, size::CAPTION, &label, x + cw / 2.0, y - 14.0, alpha(if silent { color::RED } else { color::WHITE }), Align::Center);
    }
}
