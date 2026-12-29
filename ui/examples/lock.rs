// Every lock screen, a row for each theme and a column for each layout:
// lock <out.png> <fonts folder> <wallpaper> <cover>
use saranpod_ui::gfx::{decode, Fonts, Gfx};
use saranpod_ui::ipc::{Song, State};
use saranpod_ui::lock::{Ask, Pad, LAYOUTS, THEMES};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut g = Gfx::new(Fonts::load(&a[2]));
    let wall = decode(&std::fs::read(&a[3]).unwrap(), 1024);
    let song = Song { title: "Star Nursery".into(), artist: "Carina".into(), ..Default::default() };
    let music = State { song: Some(song), playing: true, position: 60.0, duration: 180.0, art: a[4].clone(), ..Default::default() };
    let pad = Pad::new(Ask::Unlock);
    let mut sheet = image::RgbaImage::new(LAYOUTS.len() as u32 * 400, THEMES.len() as u32 * 300);
    for t in 0..THEMES.len() {
        for l in 0..LAYOUTS.len() {
            pad.draw_locked(&mut g, wall.as_ref(), 0xffc71432, &music, t, l);
            let p = image::RgbaImage::from_raw(g.px.width(), g.px.height(), g.px.data().to_vec()).unwrap();
            let p = image::imageops::resize(&p, 392, 294, image::imageops::FilterType::Triangle);
            image::imageops::replace(&mut sheet, &p, l as i64 * 400 + 4, t as i64 * 300 + 3);
        }
    }
    sheet.save(&a[1]).unwrap();
}
