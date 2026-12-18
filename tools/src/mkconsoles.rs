//! mkconsoles: draw Saran's own console icons (run on the PC).
//!
//!   cargo run -p saranpod-tools --bin mkconsoles -- <out dir>
//!
//! One 512×512 PNG per ROM folder, named like the folder ("Game Boy (GB).png"), for
//! `Roms/.media/`. Each is a rounded square in its own colour with a white line drawing of
//! the console, front on: simple shapes, no makers' logos or names.
use tiny_skia::{Color, FillRule, GradientStop, LinearGradient, Paint, Path, PathBuilder, Pixmap, Point, SpreadMode, Stroke, Transform};

const S: f32 = 512.0;
const LINE: f32 = 20.0;

fn rgb(v: u32) -> Color {
    Color::from_rgba8((v >> 16) as u8, (v >> 8) as u8, v as u8, 255)
}

fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish().unwrap()
}

fn circle(cx: f32, cy: f32, r: f32) -> Path {
    PathBuilder::from_circle(cx, cy, r).unwrap()
}

struct Pen {
    px: Pixmap,
}

impl Pen {
    fn paint(a: u8) -> Paint<'static> {
        let mut p = Paint::default();
        p.anti_alias = true;
        p.set_color_rgba8(255, 255, 255, a);
        p
    }
    /// White outline.
    fn line(&mut self, p: &Path) {
        let st = Stroke { width: LINE, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
        self.px.stroke_path(p, &Self::paint(255), &st, Transform::identity(), None);
    }
    /// White fill, `a` opaque.
    fn fill(&mut self, p: &Path, a: u8) {
        self.px.fill_path(p, &Self::paint(a), FillRule::Winding, Transform::identity(), None);
    }
    fn seg(&mut self, pts: &[(f32, f32)]) {
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            pb.line_to(x, y);
        }
        self.line(&pb.finish().unwrap());
    }
    /// A d-pad (plus sign), filled.
    fn dpad(&mut self, cx: f32, cy: f32, s: f32) {
        let t = s * 0.34;
        self.fill(&rrect(cx - s / 2.0, cy - t / 2.0, s, t, t * 0.25), 255);
        self.fill(&rrect(cx - t / 2.0, cy - s / 2.0, t, s, t * 0.25), 255);
    }
    fn dots(&mut self, pts: &[(f32, f32)], r: f32) {
        for &(x, y) in pts {
            self.fill(&circle(x, y, r), 255);
        }
    }
}

/// The background: a squircle-ish rounded square with a gradient and a faint top light.
fn base(top: u32, bottom: u32) -> Pen {
    let mut px = Pixmap::new(S as u32, S as u32).unwrap();
    let path = rrect(0.0, 0.0, S, S, S * 0.225);
    let mut p = Paint::default();
    p.anti_alias = true;
    p.shader = LinearGradient::new(Point::from_xy(0.0, 0.0), Point::from_xy(0.0, S), vec![GradientStop::new(0.0, rgb(top)), GradientStop::new(1.0, rgb(bottom))], SpreadMode::Pad, Transform::identity()).unwrap();
    px.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    let mut rim = Paint::default();
    rim.anti_alias = true;
    rim.set_color_rgba8(255, 255, 255, 46);
    px.stroke_path(&path, &rim, &Stroke { width: 5.0, ..Default::default() }, Transform::identity(), None);
    Pen { px }
}

/// A tall handheld: body, screen, d-pad, two buttons, start/select. `color` adds a dot
/// and a second screen frame line, so the colour model reads differently.
fn portrait(top: u32, bottom: u32, color: bool) -> Pixmap {
    let mut p = base(top, bottom);
    let (x, y, w, h) = (148.0, 76.0, 216.0, 360.0);
    p.line(&rrect(x, y, w, h, 22.0));
    // the classic one has a big bottom-right corner
    if !color {
        p.seg(&[(x + w - 4.0, y + h - 70.0), (x + w - 64.0, y + h - 4.0)]);
    }
    p.fill(&rrect(x + 30.0, y + 32.0, w - 60.0, 128.0, 14.0), if color { 90 } else { 60 });
    p.line(&rrect(x + 30.0, y + 32.0, w - 60.0, 128.0, 14.0));
    if color {
        p.dots(&[(x + 46.0, y + 64.0)], 7.0);
    }
    p.dpad(x + 62.0, y + 238.0, 62.0);
    p.dots(&[(x + w - 50.0, y + 222.0), (x + w - 88.0, y + 250.0)], 17.0);
    p.seg(&[(x + 82.0, y + 314.0), (x + 100.0, y + 304.0)]);
    p.seg(&[(x + 120.0, y + 314.0), (x + 138.0, y + 304.0)]);
    p.px
}

fn gba() -> Pixmap {
    let mut p = base(0x7a5af8, 0x3b2a9e);
    let (x, y, w, h) = (56.0, 150.0, 400.0, 212.0);
    p.line(&rrect(x, y, w, h, 96.0));
    p.fill(&rrect(156.0, 186.0, 200.0, 140.0, 14.0), 70);
    p.line(&rrect(156.0, 186.0, 200.0, 140.0, 14.0));
    p.dpad(104.0, 236.0, 56.0);
    p.dots(&[(408.0, 226.0), (380.0, 252.0)], 14.0);
    p.dots(&[(100.0, 304.0), (116.0, 318.0)], 6.0);
    p.px
}

fn nes() -> Pixmap {
    let mut p = base(0xe5484d, 0x8c1c20);
    // a boxy console seen from the front, with the lid line and the cartridge door
    let (x, y, w, h) = (60.0, 150.0, 392.0, 200.0);
    p.line(&rrect(x, y, w, h, 14.0));
    p.seg(&[(x, y + 70.0), (x + w, y + 70.0)]);
    p.line(&rrect(x + 70.0, y + 18.0, 200.0, 34.0, 6.0));
    for k in 0..4 {
        let ly = y + 92.0 + k as f32 * 20.0;
        p.seg(&[(x + w - 92.0, ly), (x + w - 30.0, ly)]);
    }
    p.line(&rrect(x + 36.0, y + 124.0, 46.0, 30.0, 6.0));
    p.line(&rrect(x + 100.0, y + 124.0, 46.0, 30.0, 6.0));
    // a controller below
    p.line(&rrect(150.0, 384.0, 212.0, 72.0, 16.0));
    p.dpad(196.0, 420.0, 36.0);
    p.dots(&[(312.0, 420.0), (336.0, 420.0)], 10.0);
    p.px
}

fn snes() -> Pixmap {
    let mut p = base(0x8e8ce8, 0x4b4796);
    // a rounded console with a cartridge sticking out of the top, and its controller
    p.line(&rrect(70.0, 160.0, 372.0, 170.0, 40.0));
    p.line(&rrect(176.0, 104.0, 160.0, 70.0, 10.0));
    p.seg(&[(196.0, 140.0), (316.0, 140.0)]);
    p.line(&rrect(110.0, 258.0, 70.0, 30.0, 15.0));
    p.line(&rrect(332.0, 258.0, 70.0, 30.0, 15.0));
    p.line(&rrect(130.0, 368.0, 252.0, 92.0, 46.0));
    p.dpad(184.0, 414.0, 40.0);
    p.dots(&[(318.0, 398.0), (340.0, 418.0), (296.0, 418.0), (318.0, 438.0)], 9.0);
    p.px
}

fn genesis() -> Pixmap {
    let mut p = base(0x3a3a3c, 0x0c0c0e);
    // a low console with a big round top and a cartridge slot in it
    p.line(&rrect(48.0, 190.0, 416.0, 170.0, 34.0));
    p.line(&circle(300.0, 252.0, 92.0));
    p.line(&rrect(244.0, 230.0, 112.0, 44.0, 8.0));
    p.line(&rrect(84.0, 220.0, 70.0, 90.0, 10.0));
    p.seg(&[(84.0, 330.0), (180.0, 330.0)]);
    // a red power light, the one colour on it
    let mut red = Paint::default();
    red.anti_alias = true;
    red.set_color_rgba8(255, 69, 58, 255);
    p.px.fill_path(&circle(118.0, 248.0, 12.0), &red, FillRule::Winding, Transform::identity(), None);
    p.px
}

fn playstation() -> Pixmap {
    let mut p = base(0x3d8bfd, 0x1a3f8f);
    // a square console with the round disc lid and two buttons
    p.line(&rrect(70.0, 110.0, 372.0, 292.0, 24.0));
    p.line(&circle(256.0, 236.0, 102.0));
    p.fill(&circle(256.0, 236.0, 18.0), 255);
    p.line(&circle(118.0, 346.0, 22.0));
    p.line(&circle(394.0, 346.0, 22.0));
    p.seg(&[(170.0, 360.0), (342.0, 360.0)]);
    p.px
}

fn save(px: &Pixmap, path: &str) {
    // tiny-skia keeps premultiplied pixels; PNG wants straight alpha
    let mut out = image::RgbaImage::new(px.width(), px.height());
    for (i, c) in px.pixels().iter().enumerate() {
        let d = c.demultiply();
        out.put_pixel(i as u32 % px.width(), i as u32 / px.width(), image::Rgba([d.red(), d.green(), d.blue(), d.alpha()]));
    }
    out.save(path).unwrap();
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "assets/consoles".into());
    std::fs::create_dir_all(&dir).unwrap();
    let icons: [(&str, Pixmap); 7] = [
        ("Game Boy (GB)", portrait(0x8e8e93, 0x48484a, false)),
        ("Game Boy Color (GBC)", portrait(0xff9f0a, 0xc2410c, true)),
        ("Game Boy Advance (GBA)", gba()),
        ("Nintendo Entertainment System (FC)", nes()),
        ("Super Nintendo Entertainment System (SFC)", snes()),
        ("Sega Genesis (MD)", genesis()),
        ("Sony PlayStation (PS)", playstation()),
    ];
    for (name, px) in &icons {
        save(px, &format!("{dir}/{name}.png"));
        println!("{dir}/{name}.png");
    }
}
