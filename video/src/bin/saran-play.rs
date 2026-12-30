//! Plays one video of your own Immich library: Gallery opens it, `saran-play <id> <title>`.
//! A program of its own, so Home never needs the video libraries to start.
//!
//! The player reads through `relay`, which adds the key: it is never in an address, a command
//! or a log.
use saranpod_ui::app::Ui;
use saranpod_ui::design::{color, size};
use saranpod_ui::gfx::{Align, F, H, W};
use std::time::Duration;

fn main() {
    let mut args = std::env::args().skip(1);
    let (id, title) = (args.next().unwrap_or_default(), args.next().unwrap_or_default());
    saranpod_ui::init_log("saran-play");
    let mut ui = Ui::new();
    let r = saran_video::immich::open(&id).and_then(|url| saran_video::player::play(&mut ui, &title, &|| Ok((url.clone(), None)), None));
    if let Err(e) = r {
        // say why for a moment, then back to Gallery
        ui.g.fill(color::BLACK);
        let _keep = saranpod_ui::mode::as_is();
        ui.g.text(F::Semi, size::BODY, "This video can't be played", W as f32 / 2.0, H as f32 / 2.0 - 20.0, color::WHITE, Align::Center);
        ui.g.text(F::Med, size::CAPTION, &e, W as f32 / 2.0, H as f32 / 2.0 + 28.0, color::TEXT2, Align::Center);
        ui.present();
        std::thread::sleep(Duration::from_secs(3));
    }
}
