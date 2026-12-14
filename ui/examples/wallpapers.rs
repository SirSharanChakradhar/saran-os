//! Saran's stock wallpapers: original, drawn in code (so they can ship with a public OS).
//! cargo run -q --release -p saranpod-ui --example wallpapers -- <out dir>
use tiny_skia::*;

const W: u32 = 1024;
const H: u32 = 768;

fn c(argb: u32) -> Color {
    Color::from_rgba8((argb >> 16) as u8, (argb >> 8) as u8, argb as u8, (argb >> 24) as u8)
}

fn linear(px: &mut Pixmap, x0: f32, y0: f32, x1: f32, y1: f32, stops: &[(f32, u32)]) {
    let st = stops.iter().map(|&(p, k)| GradientStop::new(p, c(k))).collect();
    let sh = LinearGradient::new(Point::from_xy(x0, y0), Point::from_xy(x1, y1), st, SpreadMode::Pad, Transform::identity()).unwrap();
    let mut p = Paint::default();
    p.shader = sh;
    px.fill_rect(Rect::from_xywh(0.0, 0.0, W as f32, H as f32).unwrap(), &p, Transform::identity(), None);
}

/// A soft glow: colour at the centre fading to nothing at radius r (stretched by sx, sy).
fn glow(px: &mut Pixmap, x: f32, y: f32, r: f32, sx: f32, sy: f32, argb: u32) {
    let st = vec![GradientStop::new(0.0, c(argb)), GradientStop::new(0.55, c((argb & 0x00ffffff) | ((argb >> 24) / 3) << 24)), GradientStop::new(1.0, c(argb & 0x00ffffff))];
    let tr = Transform::from_row(sx, 0.0, 0.0, sy, x, y);
    let sh = RadialGradient::new(Point::from_xy(0.0, 0.0), Point::from_xy(0.0, 0.0), r, st, SpreadMode::Pad, tr).unwrap();
    let mut p = Paint::default();
    p.shader = sh;
    px.fill_rect(Rect::from_xywh(0.0, 0.0, W as f32, H as f32).unwrap(), &p, Transform::identity(), None);
}

fn ring(px: &mut Pixmap, x: f32, y: f32, r: f32, width: f32, argb: u32) {
    let path = PathBuilder::from_circle(x, y, r).unwrap();
    let mut p = Paint::default();
    p.set_color(c(argb));
    p.anti_alias = true;
    px.stroke_path(&path, &p, &Stroke { width, ..Default::default() }, Transform::identity(), None);
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    std::fs::create_dir_all(&out).unwrap();
    let mut make = |name: &str, f: &dyn Fn(&mut Pixmap)| {
        let mut px = Pixmap::new(W, H).unwrap();
        px.fill(c(0xff000000));
        f(&mut px);
        // tiny-skia keeps premultiplied pixels: these are all opaque, so the bytes are plain RGBA
        image::RgbaImage::from_raw(W, H, px.data().to_vec()).unwrap().save(format!("{out}/{name}.png")).unwrap();
        println!("{name}");
    };
    make("Graphite", &|px| {
        linear(px, 0.0, 0.0, 0.0, H as f32, &[(0.0, 0xff1c1c20), (1.0, 0xff050506)]);
        glow(px, 180.0, 60.0, 520.0, 1.4, 1.0, 0x30ffffff);
    });
    make("Ember", &|px| {
        linear(px, 0.0, 0.0, W as f32, H as f32, &[(0.0, 0xff0a0606), (1.0, 0xff020101)]);
        glow(px, 860.0, 700.0, 560.0, 1.3, 1.0, 0xb0a3141c);
        glow(px, 940.0, 760.0, 260.0, 1.2, 1.0, 0x90ff5a2e);
    });
    make("Deep Sea", &|px| {
        linear(px, 0.0, 0.0, 0.0, H as f32, &[(0.0, 0xff03080f), (1.0, 0xff010205)]);
        glow(px, 250.0, 620.0, 520.0, 1.6, 0.9, 0x8a0b4f6c);
        glow(px, 780.0, 180.0, 380.0, 1.3, 1.0, 0x6a1a3a8a);
    });
    make("Dusk", &|px| {
        linear(px, 0.0, 0.0, 0.0, H as f32, &[(0.0, 0xff0d0a1f), (0.62, 0xff3a1e4a), (0.82, 0xffa2475a), (1.0, 0xffe8935c)]);
        glow(px, 512.0, 640.0, 150.0, 1.0, 1.0, 0xc0ffd9a0);
    });
    make("Aurora", &|px| {
        px.fill(c(0xff020405));
        glow(px, 300.0, 260.0, 420.0, 1.8, 0.6, 0x7a12a37a);
        glow(px, 700.0, 330.0, 380.0, 1.6, 0.5, 0x6a1e7fa8);
        glow(px, 520.0, 200.0, 300.0, 2.2, 0.4, 0x4a7affc8);
    });
    make("Rings", &|px| {
        linear(px, 0.0, 0.0, 0.0, H as f32, &[(0.0, 0xff0b0b0d), (1.0, 0xff000000)]);
        for i in 1..=14 {
            let a = (0x2a - i * 2).max(6) as u32;
            ring(px, 820.0, 610.0, 70.0 * i as f32, 1.4, a << 24 | 0xffffff);
        }
    });
}
