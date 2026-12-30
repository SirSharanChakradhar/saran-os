//! StandBy: the bedside screen shown while the Brick charges and is left alone. A big
//! analog clock and this month's calendar on black, like a phone on its stand at night.
use crate::design::size;
use crate::design::color;
use crate::gfx::{self, Align, Gfx, F, H, W};
use saranpod_hw::conf;
use tiny_skia::Pixmap;

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn now() -> (i32, i32, i32, libc::tm) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_hour, tm.tm_min, tm.tm_sec, tm)
    }
}

/// Settings › Display › StandBy clock.
/// The first is the one until another is chosen.
pub const FACES: [&str; 4] = ["Duo", "Calendar", "Oversized", "Bubbles"];

/// The rounds the Duo clock shows down the right edge (keys of the shell's ROUNDS).
pub const DUO: [&str; 4] = ["battery", "weather", "date", "alarm"];

/// Draws one round fact: its key, and where (x, y, size).
pub type Fact<'a> = &'a mut dyn FnMut(&mut Gfx, &str, f32, f32, f32);

pub fn face() -> usize {
    std::fs::read_to_string(conf::settings(conf::STANDBY_FACE)).ok().and_then(|t| FACES.iter().position(|f| *f == t.trim())).unwrap_or(0)
}

pub fn set_face(i: usize) {
    let _ = std::fs::write(conf::settings(conf::STANDBY_FACE), FACES[i.min(FACES.len() - 1)]);
}

/// As on the Duo lock screen: your wallpaper, the time as large as it goes in the lock screen's
/// own style (low, so faces in a picture stay clear), and round facts down the right edge.
fn duo(g: &mut Gfx, wall: Option<&Pixmap>, accent: u32, fact: Fact) {
    use crate::design::{EDGE_ROUND as D, EDGE_X};
    crate::widgets::backdrop(g, wall, accent, 0);
    g.pill_gradient(0.0, H as f32 - 330.0, W as f32, 330.0, 0.0, color::NOTHING, color::CALM_LOW);
    let time = crate::clock();
    let (h, m) = crate::lock::halves(&time);
    crate::lock::digits(g, crate::lock::theme(), size::CLOCK_XL, h, m, 48.0, H as f32 - 60.0, Align::Left);
    let step = (H as f32 - 2.0 * 48.0 - D) / (DUO.len() - 1) as f32;
    for (i, k) in DUO.iter().enumerate() {
        fact(g, k, EDGE_X, 48.0 + i as f32 * step, D);
    }
}

/// The rounds down the right edge, as on the lock screen, and AM or PM low on the left.
fn edge(g: &mut Gfx, battery: f32, date: f32, accent: u32) {
    use crate::design::{battery_round, date_round, EDGE_ROUND, EDGE_X};
    battery_round(g, EDGE_X, battery, EDGE_ROUND);
    date_round(g, EDGE_X, date, EDGE_ROUND, accent);
    g.text(F::Semi, size::BODY, crate::ampm(), 48.0, H as f32 - 44.0, color::WHITE, Align::Left);
}

/// 12, 3, 6 and 9 as large as the screen takes, the hands over them in the accent colour.
fn oversized(g: &mut Gfx, accent: u32) {
    g.fill(color::RAISED);
    let (h, m, sec, _) = now();
    let (cx, cy) = (W as f32 / 2.0, H as f32 / 2.0);
    for (n, dx, base) in [("12", 0.0, 352.0), ("9", -262.0, 528.0), ("3", 262.0, 528.0), ("6", 0.0, 712.0)] {
        g.text(F::Med, size::NUMERAL, n, cx + dx, base, color::CREAM, Align::Center);
    }
    let tau = std::f32::consts::TAU;
    let mut hand = |turn: f32, from: f32, to: f32, w: f32, c: u32| {
        let (sx, sy) = ((turn * tau).sin(), -(turn * tau).cos());
        g.line(&[(cx + sx * from, cy + sy * from), (cx + sx * to, cy + sy * to)], w, c);
    };
    for (turn, len) in [(((h % 12) as f32 + m as f32 / 60.0) / 12.0, 190.0), ((m as f32 + sec as f32 / 60.0) / 60.0, 320.0)] {
        hand(turn, 0.0, 70.0, 8.0, accent);
        hand(turn, 70.0, len, 24.0, accent);
    }
    hand(sec as f32 / 60.0, -26.0, 350.0, 4.0, color::RED);
    g.circle(cx, cy, 11.0, accent);
    g.circle(cx, cy, 5.0, color::RED);
    // clear of the big 3
    edge(g, 36.0, 580.0, crate::theme::accent_on_dark());
}

/// A shape's outline from its round corners: (centre, radius, where the arc starts and ends
/// in quarter turns, clockwise from the right).
fn outline(corners: &[(f32, f32, f32, f32, f32)]) -> Vec<(f32, f32)> {
    let q = std::f32::consts::FRAC_PI_2;
    corners.iter().flat_map(|&(x, y, r, a, b)| (0..=16).map(move |i| {
        let t = (a + (b - a) * i as f32 / 16.0) * q;
        (x + t.cos() * r, y + t.sin() * r)
    })).collect()
}

/// A box with its own radius at the left and at the right corners.
fn boxy(x0: f32, y0: f32, x1: f32, y1: f32, left: f32, right: f32) -> Vec<(f32, f32)> {
    outline(&[(x1 - right, y1 - right, right, 0.0, 1.0), (x0 + left, y1 - left, left, 1.0, 2.0), (x0 + left, y0 + left, left, 2.0, 3.0), (x1 - right, y0 + right, right, 3.0, 4.0)])
}

/// A capsule from one point to another.
fn capsule(a: (f32, f32), b: (f32, f32), r: f32) -> Vec<(f32, f32)> {
    let t = (b.1 - a.1).atan2(b.0 - a.0) / std::f32::consts::FRAC_PI_2;
    outline(&[(b.0, b.1, r, t - 1.0, t + 1.0), (a.0, a.1, r, t + 1.0, t + 3.0)])
}

/// A figure built of a few simple shapes, in a cell 152 wide and 200 high.
fn figure(n: i32) -> Vec<Vec<(f32, f32)>> {
    let dot = |x: f32, y: f32| capsule((x, y), (x + 0.01, y), 32.0);
    match n {
        0 => vec![boxy(0.0, 0.0, 152.0, 200.0, 72.0, 72.0)],
        1 => vec![dot(32.0, 52.0), boxy(76.0, 0.0, 148.0, 200.0, 36.0, 36.0)],
        2 => vec![dot(32.0, 35.0), boxy(71.0, 0.0, 152.0, 129.0, 14.0, 62.0), boxy(0.0, 137.0, 152.0, 200.0, 31.0, 31.0)],
        3 => vec![dot(32.0, 35.0), boxy(71.0, 0.0, 144.0, 96.0, 14.0, 48.0), dot(32.0, 165.0), boxy(71.0, 104.0, 152.0, 200.0, 14.0, 48.0)],
        4 => vec![capsule((85.0, 30.0), (30.0, 158.0), 30.0), boxy(92.0, 85.0, 152.0, 200.0, 30.0, 30.0)],
        5 => vec![boxy(0.0, 0.0, 146.0, 60.0, 14.0, 30.0), boxy(0.0, 68.0, 62.0, 124.0, 14.0, 28.0), boxy(70.0, 68.0, 152.0, 200.0, 14.0, 62.0), dot(32.0, 165.0)],
        6 => vec![capsule((112.0, 28.0), (46.0, 42.0), 28.0), boxy(0.0, 78.0, 152.0, 200.0, 61.0, 61.0)],
        7 => vec![boxy(0.0, 0.0, 152.0, 62.0, 31.0, 31.0), capsule((112.0, 101.0), (66.0, 170.0), 30.0)],
        8 => vec![boxy(12.0, 0.0, 140.0, 90.0, 45.0, 45.0), boxy(0.0, 98.0, 152.0, 200.0, 51.0, 51.0)],
        _ => vec![boxy(0.0, 0.0, 152.0, 122.0, 61.0, 61.0), capsule((106.0, 158.0), (40.0, 172.0), 28.0)],
    }
}

/// Hours over minutes in clear glass shapes, on the wallpaper out of focus.
fn bubbles(g: &mut Gfx, wall: Option<&Pixmap>, accent: u32) {
    crate::widgets::backdrop(g, wall, accent, 0);
    g.frost_behind();
    let (h, m, _, _) = now();
    let h = if crate::ampm().is_empty() { h } else { (h + 11) % 12 + 1 };
    let k = 1.6;
    let (cw, ch, gap) = (152.0 * k, 200.0 * k, 36.0);
    let (x0, y0) = ((W as f32 - 2.0 * cw - gap) / 2.0, (H as f32 - 2.0 * ch - gap) / 2.0);
    for (i, n) in [h / 10, h % 10, m / 10, m % 10].into_iter().enumerate() {
        let (x, y) = (x0 + (i % 2) as f32 * (cw + gap), y0 + (i / 2) as f32 * (ch + gap));
        for shape in figure(n) {
            let mut at: Vec<(f32, f32)> = shape.iter().map(|p| (x + p.0 * k, y + p.1 * k)).collect();
            g.polygon(&at, color::FILL);
            at.push(at[0]);
            at.push(at[1]);
            g.line(&at, 3.5, color::TEXT_SOFT);
        }
    }
    edge(g, 106.0, 270.0, crate::theme::accent_on_dark());
}

/// Draws the whole screen. Cheap enough to redraw once a second (for the second hand).
pub fn draw(g: &mut Gfx, wall: Option<&Pixmap>, accent: u32, fact: Fact) {
    let _keep = crate::mode::as_is();
    match FACES[face()] {
        "Duo" => return duo(g, wall, accent, fact),
        "Oversized" => return oversized(g, accent),
        "Bubbles" => return bubbles(g, wall, accent),
        _ => {}
    }
    g.fill(color::BLACK);
    let (h, m, sec, tm) = now();
    // ---- the clock
    let (cx, cy, r) = (262.0f32, 384.0f32, 228.0f32);
    for k in 0..60 {
        let a = k as f32 * std::f32::consts::TAU / 60.0;
        let (sx, sy) = (a.sin(), -a.cos());
        let (len, wid, col) = if k % 5 == 0 { (22.0, 5.0, color::WHITE) } else { (14.0, 3.0, 0x80ffffff) };
        let (r0, r1) = (r - len, r);
        g.line(&[(cx + sx * r0, cy + sy * r0), (cx + sx * r1, cy + sy * r1)], wid, col);
    }
    for n in 1..=12 {
        let a = n as f32 * std::f32::consts::TAU / 12.0;
        let rr = r - 62.0;
        g.text(F::Semi, size::TITLE2, &n.to_string(), cx + a.sin() * rr, cy - a.cos() * rr + 16.0, color::WHITE, Align::Center);
    }
    let hand = |g: &mut Gfx, a: f32, len: f32, wid: f32| {
        let (sx, sy) = (a.sin(), -a.cos());
        // a thin stem from the centre, then the broad rounded hand
        g.line(&[(cx, cy), (cx + sx * 26.0, cy + sy * 26.0)], 5.0, color::WHITE);
        g.line(&[(cx + sx * 26.0, cy + sy * 26.0), (cx + sx * len, cy + sy * len)], wid, color::WHITE);
    };
    let tau = std::f32::consts::TAU;
    hand(g, ((h % 12) as f32 + m as f32 / 60.0) / 12.0 * tau, r * 0.5, 15.0);
    hand(g, (m as f32 + sec as f32 / 60.0) / 60.0 * tau, r * 0.86, 13.0);
    g.circle(cx, cy, 10.0, color::WHITE);
    let a = sec as f32 / 60.0 * tau;
    let orange = color::ORANGE;
    g.line(&[(cx - a.sin() * 32.0, cy + a.cos() * 32.0), (cx + a.sin() * (r - 6.0), cy - a.cos() * (r - 6.0))], 3.0, orange);
    g.circle(cx, cy, 6.0, orange);
    g.circle(cx, cy, 2.5, color::BLACK);
    // ---- this month, weeks starting on Monday
    let today = tm.tm_mday;
    let first_sun = ((tm.tm_wday - (today - 1) % 7) + 7) % 7; // 0 = Sunday
    let first = (first_sun + 6) % 7; // 0 = Monday
    let year = tm.tm_year + 1900;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let ndays = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][tm.tm_mon as usize];
    let (gx, gw) = (562.0f32, 420.0f32);
    let cell = gw / 7.0;
    let red = if gfx::noir() { color::WHITE } else { color::RED };
    g.text(F::Bold, size::TITLE2, &MONTHS[tm.tm_mon as usize].to_uppercase(), gx + 4.0, 112.0, red, Align::Left);
    for (k, d) in ["M", "Tu", "W", "Th", "F", "Sa", "Su"].iter().enumerate() {
        let col = if k >= 5 { 0x8cffffff } else { color::WHITE };
        g.text(F::Bold, size::BODY, d, gx + cell * (k as f32 + 0.5), 182.0, col, Align::Center);
    }
    let rows = (first + ndays + 6) / 7;
    let rh = ((700.0 - 220.0) / rows as f32).min(84.0);
    for day in 1..=ndays {
        let i = first + day - 1;
        let (row, col) = ((i / 7) as f32, (i % 7) as f32);
        let (x, y) = (gx + cell * (col + 0.5), 220.0 + rh * (row + 0.5));
        if day == today {
            g.circle(x, y, 30.0, red);
            g.text(F::Bold, size::BODY, &day.to_string(), x, y + 11.0, if gfx::noir() { color::BLACK } else { color::WHITE }, Align::Center);
        } else {
            let c = if col >= 5.0 { 0x8cffffff } else { color::WHITE };
            g.text(F::Bold, size::BODY, &day.to_string(), x, y + 11.0, c, Align::Center);
        }
    }
}
