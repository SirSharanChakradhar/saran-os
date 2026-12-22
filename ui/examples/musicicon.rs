// Draws the Music app icon at a few sizes to a PNG (for checking it on a PC).
use saranpod_ui::gfx::{Fonts, Gfx};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut g = Gfx::new(Fonts::load(&a[1]));
    g.rect(0.0, 0.0, 1024.0, 768.0, 0xff111111);
    g.music_app_icon(60.0, 60.0, 400.0);
    g.music_app_icon(520.0, 60.0, 176.0);
    g.music_app_icon(740.0, 60.0, 84.0);
    g.music_app_icon(860.0, 60.0, 48.0);
    let mut b = g.px.data().to_vec();
    b.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    image::RgbaImage::from_raw(g.px.width(), g.px.height(), b).unwrap().save(&a[2]).unwrap();
}
