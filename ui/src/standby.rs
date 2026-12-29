//! StandBy: the bedside screen shown while the Brick charges and is left alone. A big
//! analog clock and this month's calendar on black, like a phone on its stand at night.
use crate::design::size;
use crate::design::color;
use crate::gfx::{self, Align, Gfx, F};

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn now() -> (i32, i32, i32, libc::tm) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_hour, tm.tm_min, tm.tm_sec, tm)
    }
}

/// Draws the whole screen. Cheap enough to redraw once a second (for the second hand).
pub fn draw(g: &mut Gfx) {
    let _keep = crate::mode::as_is();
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
