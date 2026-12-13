// Renders a few glyphs large and small to a PNG (for checking icon drawings on a PC).
use saranpod_ui::gfx::{Align, F, Fonts, Gfx};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut g = Gfx::new(Fonts::load(&a[1]));
    g.rect(0.0, 0.0, 1024.0, 768.0, 0xff111111);
    let names = ["earpods", "earbuds", "headphones", "speaker"];
    for (i, n) in names.iter().enumerate() {
        let x = 130.0 + i as f32 * 250.0;
        g.glyph(n, x, 220.0, 180.0, 0xffffffff);
        g.glyph(n, x - 40.0, 460.0, 44.0, 0xffffffff);
        g.glyph(n, x + 40.0, 460.0, 26.0, 0xffffffff);
        g.text(F::Semi, 28.0, n, x, 560.0, 0x99ffffff, Align::Center);
    }
    let mut b = g.px.data().to_vec();
    b.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    image::RgbaImage::from_raw(g.px.width(), g.px.height(), b).unwrap().save(&a[2]).unwrap();
}
