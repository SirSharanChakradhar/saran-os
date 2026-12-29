// The love mark, heart and star, at the sizes Saran uses: love <out.png> <fonts folder>
use saranpod_ui::gfx::{Fonts, Gfx};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut g = Gfx::new(Fonts::load(&a[2]));
    for (h, bg) in [(0.0, 0xff14141a), (384.0, 0xffeef0f4)] {
        g.pill(0.0, h, 1024.0, 384.0, 0.0, bg);
        for (k, star) in [false, true].into_iter().enumerate() {
            let (y, mut x) = (h + 90.0 + k as f32 * 180.0, 40.0);
            for s in [22.0, 26.0, 34.0, 48.0, 68.0, 130.0] {
                g.love_as(x, y, s, 0xffff7a45, star);
                x += s + 60.0;
            }
            g.love_as(820.0, y, 26.0, 0x66888888, star);
            g.love_as(910.0, y, 68.0, 0x66888888, star);
        }
    }
    image::RgbaImage::from_raw(g.px.width(), g.px.height(), g.px.data().to_vec()).unwrap().save(&a[1]).unwrap();
}
