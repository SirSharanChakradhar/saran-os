//! TEMPLATE: an app with its own screen (a game, a tool, a dashboard).
//!
//! `Ui` gives you the window, the buttons (with held-key repeat), Saran's backdrop, status
//! bar, title and button hints; `ui.g` is the drawing kit (text, glass cards, pills, images).
//! Copy to apps/src/bin/saran-<id>.rs and change `draw` and the key handling.
use saranpod_ui::app::{K, Ui, signalled};
use saranpod_ui::gfx::{Align, F, H, W};
use saranpod_ui::widgets as wd;
use std::time::Duration;

fn main() {
    let mut ui = Ui::new();
    let mut count = 0i32;
    let mut dirty = true;
    loop {
        if signalled().is_some() {
            return; // the system asked us to close
        }
        // wait up to 250 ms for buttons; use a shorter wait while something animates
        for k in ui.keys(Duration::from_millis(250)) {
            dirty = true;
            match k {
                K::B | K::Menu => return, // B closes, like every Saran app
                K::A | K::Up => count += 1,
                K::Down => count -= 1,
                K::X => count = 0,
                _ => {}
            }
        }
        if !dirty {
            continue; // draw only when something changed: it saves battery
        }
        dirty = false;
        ui.backdrop(true, 0x66000000); // wallpaper (dimmed) + status bar
        ui.title("Counter", "left");
        let (w, h) = (W as f32, H as f32);
        ui.g.glass(w / 2.0 - 200.0, h / 2.0 - 120.0, 400.0, 240.0, wd::RADIUS); // a glass card
        ui.g.text(F::Bold, 120.0, &count.to_string(), w / 2.0, h / 2.0 + 40.0, wd::FG, Align::Center);
        ui.hints(&[("B".into(), "Close".into()), ("X".into(), "Reset".into())], &[("A".into(), "Add".into())]);
        ui.present();
    }
}
