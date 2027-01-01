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
    // bright ones: sheets of colour folding over each other, lit along their edges
    make("Silk", &|px| sheets(px, &[0x1b2a8f, 0xff7a3c, 0x3d55e8, 0x7a4df0, 0xd444c8, 0xff4f7b, 0xff7d3a, 0xffb03a], 0.55, 0.0));
    make("Lagoon", &|px| sheets(px, &[0x0b3d91, 0x00b7c2, 0x1464e0, 0x1f8ff5, 0x23b5ee, 0x39d0c8, 0x7be0a4], -0.5, 1.1));
    make("Saffron", &|px| sheets(px, &[0xff9a2e, 0xc8102e, 0xff8a2a, 0xff6430, 0xf43b46, 0xd01f5a, 0x7a1f6e], 0.6, 2.2));
}

/// `cols`: the top and bottom of the ground, then the sheets from the back to the front.
fn sheets(px: &mut Pixmap, cols: &[u32], tilt: f32, phase: f32) {
    let rgb = |c: u32| [(c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32];
    let (top, bottom) = (rgb(cols[0]), rgb(cols[1]));
    let n = (cols.len() - 2) as f32;
    let mut seed = 1u32;
    for (i, p) in px.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i as u32 % W) as f32 / W as f32, (i as u32 / W) as f32 / H as f32);
        let mut c: [f32; 3] = std::array::from_fn(|k| top[k] + (bottom[k] - top[k]) * y);
        for (j, &s) in cols[2..].iter().enumerate() {
            let (ph, s) = (j as f32 * 1.35 + phase, rgb(s));
            let edge = 0.12 + 0.86 * j as f32 / n + 0.13 * (x * 3.1 + ph).sin() + 0.05 * (x * 6.7 + ph * 1.7).sin() - tilt * (x - 0.5) * 0.5;
            let d = y - edge;
            let body = 1.0 / (1.0 + (-d * 420.0).exp());
            let cover = body * (0.30 + 0.62 * (-d.max(0.0) * 3.0).exp());
            let light = (1.0 - d.abs() * 16.0).max(0.0) * body * 46.0;
            let shade = 1.0 - (d.min(0.0) * 26.0).exp() * (1.0 - body) * 0.34;
            for k in 0..3 {
                c[k] = c[k] * shade * (1.0 - cover) + s[k] * cover + light;
            }
        }
        // a grain too fine to see, against bands in the gradients
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let grain = (seed >> 24) as f32 / 128.0 - 1.0;
        for k in 0..3 {
            p[k] = (c[k] + grain).clamp(0.0, 255.0) as u8;
        }
        p[3] = 255;
    }
}
