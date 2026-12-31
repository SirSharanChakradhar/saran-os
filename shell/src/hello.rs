//! The welcome on a new Brick: "hello" writes itself, then the few buttons to know, then
//! Wi-Fi if it isn't connected. Seen once: never by anyone who already set up their Home.
use crate::{control, App};
use saranpod_ui::app::K;
use saranpod_ui::conf;
use saranpod_ui::design::{self, color, size};
use saranpod_ui::gfx::{Align, Gfx, F, H, W};
use saranpod_ui::widgets as wd;
use sdl2::event::Event;
use std::time::Instant;

const SEEN: &str = "welcomed";
const WRITING: f32 = 1.8; // seconds

pub struct Hello {
    page: usize,
    since: Instant,
    still: bool, // written, and drawn that way
}

pub fn first() -> Option<Hello> {
    let known = std::path::Path::new(&conf::settings(conf::THEME)).exists() || std::path::Path::new(&conf::state(SEEN)).exists();
    (!known).then(|| Hello { page: 0, since: Instant::now(), still: false })
}

const BUTTONS: [(&str, &str); 6] = [("A", "Open"), ("B", "Back"), ("X", "Search"), ("L1 R1", "Next page, or next song"), ("SELECT", "Control Centre"), ("HOLD A", "Move apps and widgets")];

/// One stroke of a pen, through these points (x to the right, y up from the line written on;
/// a small letter is 1 high).
const PEN: [(f32, f32); 52] = [
    // h
    (0.0, 0.15), (0.4, 0.75), (0.78, 1.7), (0.76, 2.2), (0.55, 2.2), (0.42, 1.6), (0.36, 0.8), (0.3, 0.0), (0.42, 0.55), (0.7, 0.95), (0.95, 0.85), (0.98, 0.4), (1.08, 0.04), (1.3, 0.08),
    // e
    (1.6, 0.42), (1.95, 0.72), (1.96, 0.96), (1.75, 0.98), (1.56, 0.65), (1.6, 0.22), (1.86, 0.0), (2.15, 0.14),
    // l, l
    (2.45, 0.65), (2.8, 1.65), (2.8, 2.17), (2.6, 2.2), (2.46, 1.6), (2.43, 0.7), (2.52, 0.12), (2.75, 0.03), (2.95, 0.22),
    (3.15, 0.65), (3.5, 1.65), (3.5, 2.17), (3.3, 2.2), (3.16, 1.6), (3.13, 0.7), (3.22, 0.12), (3.45, 0.03), (3.7, 0.3),
    // o
    (3.95, 0.78), (4.25, 0.98), (4.02, 0.82), (3.9, 0.45), (4.05, 0.08), (4.35, 0.03), (4.6, 0.32), (4.58, 0.75), (4.3, 0.97), (4.4, 0.8), (4.65, 0.74), (4.98, 0.9),
];

/// The pen's way as a smooth line (Catmull-Rom), `n` steps between two points.
fn written(n: usize) -> Vec<(f32, f32)> {
    let at = |i: isize| PEN[i.clamp(0, PEN.len() as isize - 1) as usize];
    let mut out = vec![];
    for i in 0..PEN.len() as isize - 1 {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for k in 0..n {
            let t = k as f32 / n as f32;
            let one = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t);
            out.push((one(a.0, b.0, c.0, d.0), one(a.1, b.1, c.1, d.1)));
        }
    }
    out.push(PEN[PEN.len() - 1]);
    out
}

/// A press during the welcome: true if it was one (then it is for nobody else).
pub fn event(app: &mut App, e: &Event) -> bool {
    let k = match e {
        Event::JoyButtonDown { button_idx, .. } => K::from_button(*button_idx),
        Event::JoyHatMotion { .. } | Event::JoyButtonUp { .. } => None,
        _ => return false,
    };
    let Some(h) = app.hello.as_mut() else { return false };
    match (k, h.page) {
        (Some(K::A), 0) => h.page = 1,
        (Some(K::B), 1) => h.page = 0,
        (Some(K::A), _) => {
            app.hello = None;
            let _ = std::fs::create_dir_all(conf::STATE);
            let _ = std::fs::write(conf::state(SEEN), "");
            if !app.sys.wifi() {
                control::open_page(app, "Wi-Fi");
                app.toast("Connect to Wi-Fi for the time, icons and Store");
            }
        }
        _ => {}
    }
    true
}

/// Every pass: true while "hello" is being written.
pub fn tick(app: &mut App) -> bool {
    let Some(h) = app.hello.as_mut().filter(|h| !h.still) else { return false };
    h.still = conf::reduce_motion() || h.since.elapsed().as_secs_f32() > WRITING;
    true
}

pub fn draw(g: &mut Gfx, app: &mut App) {
    let wall = crate::wallpaper(app, None);
    let Some(h) = &app.hello else { return };
    let _keep = saranpod_ui::mode::as_is();
    wd::backdrop(g, wall.as_deref(), app.theme.accent, 0);
    g.pill_gradient(0.0, H as f32 - 260.0, W as f32, 260.0, 0.0, color::NOTHING, color::CALM_LOW);
    let (w, cx) = (W as f32, W as f32 / 2.0);
    if h.page == 0 {
        let all = written(10);
        let k = if h.still { 1.0 } else { (h.since.elapsed().as_secs_f32() / WRITING).min(1.0) };
        let k = k * k * (3.0 - 2.0 * k); // the pen starts and ends slowly
        let u = 142.0;
        let pts: Vec<(f32, f32)> = all[..((all.len() as f32 * k) as usize).max(2)].iter().map(|p| (cx + (p.0 - 2.5) * u, 480.0 - p.1 * u)).collect();
        g.line(&pts, 22.0, color::WHITE);
        if h.still {
            g.text(F::Semi, size::TITLE3, "Welcome to Saran OS", cx, 590.0, color::WHITE, Align::Center);
        }
        wd::hints_center(g, H as f32 - 50.0, &[("A", "Start")]);
        return;
    }
    g.text(F::Bold, size::TITLE1, "The buttons to know", cx, 112.0, color::WHITE, Align::Center);
    let (x, y, bw, rh) = (152.0, 160.0, w - 304.0, 80.0);
    g.glass(x, y, bw, BUTTONS.len() as f32 * rh + 24.0, 40.0);
    for (i, (key, what)) in BUTTONS.iter().enumerate() {
        let cy = y + 12.0 + (i as f32 + 0.5) * rh;
        design::key_chip(g, x + 36.0, cy - 22.0, 44.0, key);
        g.text(F::Semi, size::HEADLINE, what, x + 230.0, cy + 11.0, color::WHITE, Align::Left);
    }
    wd::hints_center(g, H as f32 - 50.0, &[("A", if app.sys.wifi() { "Done" } else { "Connect to Wi-Fi" }), ("B", "Back")]);
}

#[cfg(test)]
mod tests {
    #[test]
    fn hello_fits_the_screen() {
        let p = super::written(10);
        assert!(p.iter().all(|(x, y)| (-0.1..=5.1).contains(x) && (-0.1..=2.4).contains(y)));
    }
}
