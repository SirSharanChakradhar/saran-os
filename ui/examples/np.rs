// One Now Playing style on several covers: np <out.png> <fonts folder> <style> <cover>…
use saranpod_ui::gfx::{decode, Fonts, Gfx};
use saranpod_ui::ipc::{Song, State};
use saranpod_ui::nowplaying::{draw, quality, Np};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut g = Gfx::new(Fonts::load(&a[2]));
    let sys = saranpod_ui::sys::Sys::new();
    let songs = [("Star Nursery", "Carina", 24, 96000, true, 124), ("A Much Longer Song Title That Has To Move Along", "An Orchestra With a Long Name Too, and Friends", 16, 44100, false, 3), ("Dawn", "Light", 0, 0, true, 0)];
    let mut sheet = image::RgbaImage::new(a[4..].len() as u32 * 640, 480);
    for (i, c) in a[4..].iter().enumerate() {
        let (t, by, bits, rate, starred, plays) = songs[i % 3];
        let art = decode(&std::fs::read(c).unwrap(), 1024);
        let song = Song { title: t.into(), artist: by.into(), album: "Sample".into(), suffix: if bits > 0 { "flac" } else { "mp3" }.into(), bits, rate, kbps: 320, starred, plays, id: "file:x".into(), ..Default::default() };
        let (badge, detail) = quality(&song, None);
        let st = State { song: Some(song), playing: i != 1, position: 62.0, duration: 251.0, loaded: 1.0, ..Default::default() };
        draw(&mut g, &sys, a[3].parse().unwrap(), &Np { st: &st, art: art.as_ref(), bg: None, accent: 0xffc71432, badge, detail });
        let p = image::RgbaImage::from_raw(g.px.width(), g.px.height(), g.px.data().to_vec()).unwrap();
        image::imageops::replace(&mut sheet, &image::imageops::resize(&p, 632, 474, image::imageops::FilterType::Triangle), i as i64 * 640 + 4, 3);
    }
    sheet.save(&a[1]).unwrap();
}
