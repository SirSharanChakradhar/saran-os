//! Consoles' icons, drawn: a rounded square in its own colour with a white line drawing of the
//! console, front on. Simple shapes, no makers' logos or names. Every console has one: a system
//! nobody has drawn yet gets a gamepad with its short name.
//! A picture in `Roms/.media/<folder>.png` on the card still wins over these.
use crate::design::color;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use tiny_skia::{Color, FillRule, GradientStop, LinearGradient, Paint, Path, PathBuilder, Pixmap, Point, SpreadMode, Stroke, Transform};

/// The drawings' own measure; `SIZE` is what they are made at.
const S: f32 = 512.0;
const SIZE: u32 = 160;
const LINE: f32 = 20.0;

/// The icon for an emulator's tag ("GBC"), made once.
pub fn icon(tag: &str) -> Arc<Pixmap> {
    static MADE: LazyLock<Mutex<HashMap<String, Arc<Pixmap>>>> = LazyLock::new(Default::default);
    let mut m = MADE.lock().unwrap_or_else(|e| e.into_inner());
    m.entry(tag.to_string()).or_insert_with(|| Arc::new(draw(tag).px)).clone()
}

/// Is there a drawing of this very console?
pub fn drawn(tag: &str) -> bool {
    pick(tag).is_some()
}

fn draw(tag: &str) -> Pen {
    pick(tag).unwrap_or_else(gamepad)
}

fn pick(tag: &str) -> Option<Pen> {
    Some(match tag {
        "GB" => portrait(0x8e8e93, 0x48484a, false),
        "GBC" => portrait(0xff9f0a, 0xc2410c, true),
        "GBA" | "MGBA" | "arqGBA" => gba(),
        "FC" | "NES" | "FDS" => nes(),
        "SFC" | "SNES" => snes(),
        "MD" | "GEN" | "GPGX" | "SMSU" => genesis(),
        "PS" | "PSX" | "PS-DEADSTATION-1" => disc(0x3d8bfd, 0x1a3f8f),
        "SATURN" | "SS" => disc(0x5b6472, 0x1d222b),
        "NEOCD" => disc(0xd4a72c, 0x5c4300),
        "SGB" | "SUPA" => cartridge(0x9a8cf0, 0x4a3d96),
        "JAGUAR" => cartridge(0xd23c3c, 0x3d0a0a),
        "INTV" => cartridge(0xb08256, 0x4a2c12),
        "O2" => cartridge(0xf08c3a, 0x7a3606),
        "GAMETANK" => cartridge(0x3bb273, 0x0e4a2b),
        "PKM" => pokemon_mini(),
        "VB" => virtual_boy(),
        "NDS" | "DSP" => two_screens(),
        "N64" => n64(),
        "GG" => wide(0x2f6fed, 0x10245c, (150.0, 176.0, 190.0, 136.0), 2),
        "LYNX" => wide(0xf2a33a, 0x7a3d06, (150.0, 190.0, 200.0, 124.0), 4),
        "PSP" | "PSP-DEADSTATION-PORTABLE" => wide(0x5b6b86, 0x161c28, (132.0, 178.0, 248.0, 140.0), 5),
        "NGP" => neo_pocket(0x7d8794, 0x2b323b),
        "NGPC" => neo_pocket(0x20b8a6, 0x0b4f63),
        "WS" | "WSC" => wonderswan(),
        "ARDENS" | "ARDUBOY" => arduboy(),
        "SMS" => master_system(),
        "SEGACD" | "MCD" => sega_cd(),
        "32X" => mushroom(),
        "DC" | "DC-DEADCAST" => dreamcast(),
        "GW" | "GW_MAME" => wide(0xc9a45c, 0x5a3d12, (150.0, 184.0, 200.0, 136.0), 2),
        "GAMATE" => portrait(0x6b7280, 0x262b33, false),
        "MEGADUCK" => portrait(0xe0b020, 0x7a5500, false),
        "SUPERVISION" => portrait(0x4f7d8c, 0x1c333b, false),
        "GBUC" => portrait(0x2aa198, 0x0b4f4a, false),
        "A800" => computer(0xa9825a, 0x4a3420),
        "VECTREX" => vectors(),
        "J2ME" => phone(),
        "PORTS" => anchor(),
        "DOOM" => crosshair(),
        "EASYRPG" => sword(0x5aa9e6, 0x174a75),
        "ZQUEST" => sword(0x4caf50, 0x14501a),
        "ScummVM" | "SCUMMVM" | "SCUMMVMSA" => bubble(),
        "PCE" | "PCECD" | "TG16" | "SGX" => pc_engine(),
        "3DO" => three_do(),
        "A2600" | "A5200" | "A7800" => atari(),
        "P8" | "PICO" => pico(0x29adff, 0x1d2b53),
        "TIC" => pico(0x41506b, 0x141a2b),
        "WASM" => pico(0x7c5cff, 0x2e1f78),
        "FBN" | "MAME" | "ARCADE" | "CPS1" | "CPS2" | "NEOGEO" => arcade(0xf43f8e, 0x6b1149),
        "DICE" => dice(),
        _ => return None,
    })
}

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
    fn at() -> Transform {
        Transform::from_scale(SIZE as f32 / S, SIZE as f32 / S)
    }
    fn paint(a: u8) -> Paint<'static> {
        let mut p = Paint { anti_alias: true, ..Default::default() };
        p.set_color_rgba8(255, 255, 255, a);
        p
    }
    /// White outline.
    fn line(&mut self, p: &Path) {
        let st = Stroke { width: LINE, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
        self.px.stroke_path(p, &Self::paint(255), &st, Self::at(), None);
    }
    /// White fill, `a` opaque.
    fn fill(&mut self, p: &Path, a: u8) {
        self.px.fill_path(p, &Self::paint(a), FillRule::Winding, Self::at(), None);
    }
    /// The one spot of colour a console may have (a power light, a button).
    fn tint(&mut self, p: &Path, c: u32) {
        let mut q = Paint { anti_alias: true, ..Default::default() };
        q.set_color(rgb(c));
        self.px.fill_path(p, &q, FillRule::Winding, Self::at(), None);
    }
    fn seg(&mut self, pts: &[(f32, f32)]) {
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            pb.line_to(x, y);
        }
        self.line(&pb.finish().unwrap());
    }
    /// A closed shape of straight lines.
    fn shape(&mut self, pts: &[(f32, f32)]) {
        let mut v = pts.to_vec();
        v.push(pts[0]);
        self.seg(&v);
    }
    /// A screen: a frame with a faint light in it.
    fn screen(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.fill(&rrect(x, y, w, h, 14.0), 80);
        self.line(&rrect(x, y, w, h, 14.0));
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

/// The background: a rounded square with a gradient and a faint top light.
fn base(top: u32, bottom: u32) -> Pen {
    let mut px = Pixmap::new(SIZE, SIZE).unwrap();
    let path = rrect(0.0, 0.0, S, S, S * 0.225);
    let shader = LinearGradient::new(Point::from_xy(0.0, 0.0), Point::from_xy(0.0, S), vec![GradientStop::new(0.0, rgb(top)), GradientStop::new(1.0, rgb(bottom))], SpreadMode::Pad, Transform::identity()).unwrap();
    px.fill_path(&path, &Paint { anti_alias: true, shader, ..Default::default() }, FillRule::Winding, Pen::at(), None);
    px.stroke_path(&path, &Pen::paint(46), &Stroke { width: 5.0, ..Default::default() }, Pen::at(), None);
    Pen { px }
}

/// A tall handheld: body, screen, d-pad, two buttons, start/select. `colour` adds a dot
/// and a second screen frame line, so the colour model reads differently.
fn portrait(top: u32, bottom: u32, colour: bool) -> Pen {
    let mut p = base(top, bottom);
    let (x, y, w, h) = (148.0, 76.0, 216.0, 360.0);
    p.line(&rrect(x, y, w, h, 22.0));
    // the classic one has a big bottom-right corner
    if !colour {
        p.seg(&[(x + w - 4.0, y + h - 70.0), (x + w - 64.0, y + h - 4.0)]);
    }
    p.fill(&rrect(x + 30.0, y + 32.0, w - 60.0, 128.0, 14.0), if colour { 90 } else { 60 });
    p.line(&rrect(x + 30.0, y + 32.0, w - 60.0, 128.0, 14.0));
    if colour {
        p.dots(&[(x + 46.0, y + 64.0)], 7.0);
    }
    p.dpad(x + 62.0, y + 238.0, 62.0);
    p.dots(&[(x + w - 50.0, y + 222.0), (x + w - 88.0, y + 250.0)], 17.0);
    p.seg(&[(x + 82.0, y + 314.0), (x + 100.0, y + 304.0)]);
    p.seg(&[(x + 120.0, y + 314.0), (x + 138.0, y + 304.0)]);
    p
}

fn gba() -> Pen {
    let mut p = base(0x7a5af8, 0x3b2a9e);
    let (x, y, w, h) = (56.0, 150.0, 400.0, 212.0);
    p.line(&rrect(x, y, w, h, 96.0));
    p.fill(&rrect(156.0, 186.0, 200.0, 140.0, 14.0), 70);
    p.line(&rrect(156.0, 186.0, 200.0, 140.0, 14.0));
    p.dpad(104.0, 236.0, 56.0);
    p.dots(&[(408.0, 226.0), (380.0, 252.0)], 14.0);
    p.dots(&[(100.0, 304.0), (116.0, 318.0)], 6.0);
    p
}

fn nes() -> Pen {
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
    p
}

fn snes() -> Pen {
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
    p
}

fn genesis() -> Pen {
    let mut p = base(0x3a3a3c, 0x0c0c0e);
    // a low console with a big round top and a cartridge slot in it
    p.line(&rrect(48.0, 190.0, 416.0, 170.0, 34.0));
    p.line(&circle(300.0, 252.0, 92.0));
    p.line(&rrect(244.0, 230.0, 112.0, 44.0, 8.0));
    p.line(&rrect(84.0, 220.0, 70.0, 90.0, 10.0));
    p.seg(&[(84.0, 330.0), (180.0, 330.0)]);
    // a red power light, the one colour on it
    p.tint(&circle(118.0, 248.0, 12.0), color::RED);
    p
}

/// A disc console from above: the round lid and two buttons.
fn disc(top: u32, bottom: u32) -> Pen {
    let mut p = base(top, bottom);
    // a square console with the round disc lid and two buttons
    p.line(&rrect(70.0, 110.0, 372.0, 292.0, 24.0));
    p.line(&circle(256.0, 236.0, 102.0));
    p.fill(&circle(256.0, 236.0, 18.0), 255);
    p.line(&circle(118.0, 346.0, 22.0));
    p.line(&circle(394.0, 346.0, 22.0));
    p.seg(&[(170.0, 360.0), (342.0, 360.0)]);
    p
}

/// A home computer: the keyboard with a screen above it.
fn computer(top: u32, bottom: u32) -> Pen {
    let mut p = base(top, bottom);
    p.screen(140.0, 84.0, 232.0, 160.0);
    p.shape(&[(104.0, 290.0), (408.0, 290.0), (452.0, 424.0), (60.0, 424.0)]);
    for (y, x, n) in [(328.0, 146.0, 6), (364.0, 136.0, 6)] {
        p.dots(&(0..n).map(|k| (x + k as f32 * (512.0 - 2.0 * x) / (n - 1) as f32, y)).collect::<Vec<_>>(), 11.0);
    }
    p.seg(&[(186.0, 398.0), (326.0, 398.0)]);
    p
}

/// A tall screen with a little ship of lines on it.
fn vectors() -> Pen {
    let mut p = base(0x30363d, 0x07090b);
    p.screen(128.0, 64.0, 256.0, 300.0);
    p.shape(&[(256.0, 130.0), (312.0, 282.0), (256.0, 248.0), (200.0, 282.0)]);
    p.line(&rrect(128.0, 396.0, 256.0, 56.0, 16.0));
    p.dots(&[(300.0, 424.0), (340.0, 424.0)], 10.0);
    p
}

/// A phone with keys.
fn phone() -> Pen {
    let mut p = base(0x4aa3a2, 0x15484a);
    p.line(&rrect(158.0, 60.0, 196.0, 392.0, 40.0));
    p.screen(188.0, 104.0, 136.0, 124.0);
    for y in [284.0, 334.0, 384.0] {
        p.dots(&[(206.0, y), (256.0, y), (306.0, y)], 14.0);
    }
    p
}

/// Games brought over from computers: a port, so an anchor.
fn anchor() -> Pen {
    let mut p = base(0x1f8fb3, 0x0b3046);
    p.line(&circle(256.0, 116.0, 38.0));
    p.seg(&[(256.0, 154.0), (256.0, 424.0)]);
    p.seg(&[(184.0, 210.0), (328.0, 210.0)]);
    p.seg(&[(104.0, 290.0), (124.0, 352.0), (178.0, 402.0), (256.0, 424.0), (334.0, 402.0), (388.0, 352.0), (408.0, 290.0)]);
    p.seg(&[(70.0, 334.0), (104.0, 290.0), (150.0, 322.0)]);
    p.seg(&[(442.0, 334.0), (408.0, 290.0), (362.0, 322.0)]);
    p
}

fn crosshair() -> Pen {
    let mut p = base(0xb3261e, 0x3a0805);
    p.line(&circle(256.0, 256.0, 118.0));
    for (a, b) in [((256.0, 84.0), (256.0, 190.0)), ((256.0, 322.0), (256.0, 428.0)), ((84.0, 256.0), (190.0, 256.0)), ((322.0, 256.0), (428.0, 256.0))] {
        p.seg(&[a, b]);
    }
    p.dots(&[(256.0, 256.0)], 14.0);
    p
}

/// Adventures with a hero in them: a sword.
fn sword(top: u32, bottom: u32) -> Pen {
    let mut p = base(top, bottom);
    p.shape(&[(256.0, 64.0), (292.0, 112.0), (292.0, 300.0), (220.0, 300.0), (220.0, 112.0)]);
    p.seg(&[(256.0, 130.0), (256.0, 292.0)]);
    p.seg(&[(156.0, 316.0), (356.0, 316.0)]);
    p.line(&rrect(234.0, 320.0, 44.0, 90.0, 12.0));
    p.dots(&[(256.0, 436.0)], 20.0);
    p
}

/// Talking adventures: a speech bubble.
fn bubble() -> Pen {
    let mut p = base(0x3f8f5b, 0x103d22);
    p.shape(&[(92.0, 112.0), (420.0, 112.0), (420.0, 324.0), (250.0, 324.0), (172.0, 408.0), (172.0, 324.0), (92.0, 324.0)]);
    p.dots(&[(182.0, 218.0), (256.0, 218.0), (330.0, 218.0)], 20.0);
    p
}

/// A wide handheld with its screen in the middle: `n` buttons on the right.
fn wide(top: u32, bottom: u32, (sx, sy, sw, sh): (f32, f32, f32, f32), n: usize) -> Pen {
    let mut p = base(top, bottom);
    p.line(&rrect(44.0, 146.0, 424.0, 216.0, if n == 5 { 100.0 } else { 54.0 }));
    p.screen(sx, sy, sw, sh);
    p.dpad(96.0, 246.0, 54.0);
    match n {
        2 => p.dots(&[(418.0, 232.0), (386.0, 268.0)], 15.0),
        4 => p.dots(&[(388.0, 210.0), (424.0, 210.0), (388.0, 296.0), (424.0, 296.0)], 13.0),
        _ => p.dots(&[(422.0, 222.0), (422.0, 270.0), (402.0, 246.0), (442.0, 246.0)], 10.0),
    }
    p
}

fn cartridge(top: u32, bottom: u32) -> Pen {
    let mut p = base(top, bottom);
    p.shape(&[(110.0, 110.0), (402.0, 110.0), (402.0, 330.0), (366.0, 330.0), (366.0, 402.0), (146.0, 402.0), (146.0, 330.0), (110.0, 330.0)]);
    p.screen(166.0, 160.0, 180.0, 116.0);
    for x in [196.0, 236.0, 276.0, 316.0] {
        p.seg(&[(x, 350.0), (x, 380.0)]);
    }
    p
}

fn pokemon_mini() -> Pen {
    let mut p = base(0x4cc2ff, 0x135d9c);
    p.line(&rrect(136.0, 92.0, 240.0, 328.0, 64.0));
    p.screen(180.0, 140.0, 152.0, 104.0);
    p.dpad(200.0, 324.0, 64.0);
    p.dots(&[(312.0, 324.0)], 26.0);
    p
}

fn virtual_boy() -> Pen {
    let mut p = base(0xe5383b, 0x4a0609);
    // the visor on its stand
    p.line(&rrect(70.0, 120.0, 372.0, 168.0, 56.0));
    p.fill(&circle(176.0, 204.0, 42.0), 90);
    p.fill(&circle(336.0, 204.0, 42.0), 90);
    p.line(&circle(176.0, 204.0, 42.0));
    p.line(&circle(336.0, 204.0, 42.0));
    p.seg(&[(256.0, 290.0), (256.0, 352.0)]);
    p.seg(&[(162.0, 414.0), (256.0, 352.0), (350.0, 414.0)]);
    p
}

fn two_screens() -> Pen {
    let mut p = base(0xb9c0ca, 0x59616d);
    p.line(&rrect(92.0, 72.0, 328.0, 172.0, 24.0));
    p.line(&rrect(92.0, 264.0, 328.0, 176.0, 24.0));
    p.screen(180.0, 104.0, 152.0, 108.0);
    p.screen(180.0, 298.0, 152.0, 108.0);
    p.dpad(136.0, 350.0, 46.0);
    p.dots(&[(376.0, 330.0), (376.0, 370.0), (358.0, 350.0), (394.0, 350.0)], 9.0);
    p
}

/// A controller with three grips and a stick in the middle.
fn n64() -> Pen {
    let mut p = base(0x2fa35b, 0x0d4a2a);
    p.shape(&[
        (70.0, 200.0), (120.0, 150.0), (392.0, 150.0), (442.0, 200.0), (424.0, 370.0), (380.0, 376.0), (356.0, 280.0), (302.0, 280.0),
        (290.0, 410.0), (222.0, 410.0), (210.0, 280.0), (156.0, 280.0), (132.0, 376.0), (88.0, 370.0),
    ]);
    p.dpad(136.0, 214.0, 54.0);
    p.line(&circle(256.0, 300.0, 24.0));
    p.dots(&[(388.0, 192.0), (388.0, 236.0), (366.0, 214.0), (410.0, 214.0)], 10.0);
    p.tint(&circle(256.0, 206.0, 16.0), color::RED);
    p.dots(&[(322.0, 240.0)], 13.0);
    p
}

fn neo_pocket(top: u32, bottom: u32) -> Pen {
    let mut p = base(top, bottom);
    p.line(&rrect(54.0, 140.0, 404.0, 232.0, 40.0));
    p.screen(166.0, 180.0, 180.0, 152.0);
    p.line(&circle(110.0, 236.0, 26.0));
    p.dots(&[(110.0, 236.0)], 10.0);
    p.dots(&[(388.0, 250.0), (420.0, 222.0)], 15.0);
    p
}

fn wonderswan() -> Pen {
    let mut p = base(0x9be15d, 0x2f7d32);
    p.line(&rrect(50.0, 148.0, 412.0, 216.0, 30.0));
    p.screen(168.0, 182.0, 210.0, 148.0);
    // two sets of four buttons, one over the other: it was held both ways
    p.dots(&[(112.0, 186.0), (112.0, 226.0), (92.0, 206.0), (132.0, 206.0)], 10.0);
    p.dots(&[(112.0, 284.0), (112.0, 324.0), (92.0, 304.0), (132.0, 304.0)], 10.0);
    p.dots(&[(422.0, 236.0), (422.0, 286.0)], 13.0);
    p
}

/// As big as a bank card.
fn arduboy() -> Pen {
    let mut p = base(0x14b8a6, 0x0b3b46);
    p.line(&rrect(128.0, 70.0, 256.0, 372.0, 26.0));
    p.screen(166.0, 116.0, 180.0, 112.0);
    p.dpad(200.0, 330.0, 76.0);
    p.dots(&[(332.0, 312.0), (290.0, 352.0)], 19.0);
    p
}

fn master_system() -> Pen {
    let mut p = base(0x3a3a3c, 0x0c0c0e);
    p.shape(&[(60.0, 200.0), (452.0, 200.0), (430.0, 350.0), (82.0, 350.0)]);
    p.line(&rrect(166.0, 150.0, 180.0, 50.0, 8.0));
    p.tint(&rrect(104.0, 236.0, 300.0, 22.0, 6.0), color::RED);
    p.seg(&[(120.0, 306.0), (190.0, 306.0)]);
    p.dots(&[(330.0, 306.0), (376.0, 306.0)], 13.0);
    p
}

fn sega_cd() -> Pen {
    let mut p = base(0x44506a, 0x10141d);
    p.line(&circle(256.0, 212.0, 124.0));
    p.line(&circle(256.0, 212.0, 30.0));
    p.line(&rrect(64.0, 372.0, 384.0, 66.0, 16.0));
    p.seg(&[(160.0, 405.0), (296.0, 405.0)]);
    p.tint(&circle(390.0, 405.0, 11.0), color::RED);
    p
}

/// The add-on that sat on top of another console.
fn mushroom() -> Pen {
    let mut p = base(0x52525b, 0x141417);
    p.line(&rrect(96.0, 128.0, 320.0, 124.0, 56.0));
    p.line(&rrect(176.0, 160.0, 160.0, 34.0, 8.0));
    p.seg(&[(180.0, 254.0), (180.0, 300.0)]);
    p.seg(&[(332.0, 254.0), (332.0, 300.0)]);
    p.line(&rrect(56.0, 300.0, 400.0, 104.0, 26.0));
    p.tint(&circle(110.0, 352.0, 12.0), color::RED);
    p
}

fn dreamcast() -> Pen {
    let mut p = base(0xff8a3d, 0xb23a06);
    // the controller, with its little screen
    p.shape(&[(86.0, 210.0), (150.0, 140.0), (362.0, 140.0), (426.0, 210.0), (420.0, 366.0), (372.0, 384.0), (338.0, 318.0), (174.0, 318.0), (140.0, 384.0), (92.0, 366.0)]);
    p.screen(204.0, 172.0, 104.0, 78.0);
    p.dpad(150.0, 264.0, 46.0);
    p.line(&circle(148.0, 200.0, 18.0));
    p.dots(&[(364.0, 206.0), (364.0, 254.0), (340.0, 230.0), (388.0, 230.0)], 11.0);
    p
}

fn pc_engine() -> Pen {
    let mut p = base(0xb8a98c, 0x5e5139);
    p.line(&rrect(96.0, 96.0, 320.0, 320.0, 24.0));
    // the card goes in at the front
    p.line(&rrect(166.0, 150.0, 180.0, 130.0, 10.0));
    p.seg(&[(200.0, 190.0), (312.0, 190.0)]);
    p.seg(&[(96.0, 340.0), (416.0, 340.0)]);
    p.tint(&rrect(136.0, 366.0, 60.0, 24.0, 8.0), color::RED);
    p.dots(&[(364.0, 378.0)], 13.0);
    p
}

fn three_do() -> Pen {
    let mut p = base(0xd4a017, 0x5e3d05);
    p.line(&rrect(56.0, 156.0, 400.0, 206.0, 20.0));
    // the disc tray, open
    p.line(&rrect(150.0, 192.0, 212.0, 44.0, 10.0));
    p.seg(&[(56.0, 276.0), (456.0, 276.0)]);
    p.line(&rrect(96.0, 304.0, 60.0, 28.0, 8.0));
    p.line(&rrect(186.0, 304.0, 60.0, 28.0, 8.0));
    p.dots(&[(352.0, 318.0), (400.0, 318.0)], 14.0);
    p
}

/// A joystick on its square base.
fn atari() -> Pen {
    let mut p = base(0xa8662f, 0x3d2008);
    p.line(&rrect(116.0, 282.0, 280.0, 140.0, 26.0));
    p.line(&rrect(228.0, 84.0, 56.0, 190.0, 26.0));
    p.seg(&[(196.0, 282.0), (316.0, 282.0)]);
    p.tint(&circle(166.0, 330.0, 19.0), color::RED);
    p.seg(&[(230.0, 372.0), (346.0, 372.0)]);
    p
}

/// A game made of a few big pixels.
fn pico(top: u32, bottom: u32) -> Pen {
    let mut p = base(top, bottom);
    p.line(&rrect(104.0, 84.0, 304.0, 344.0, 18.0));
    p.screen(142.0, 122.0, 228.0, 190.0);
    // a heart in pixels
    for (y, row) in ["01010", "11111", "11111", "01110", "00100"].iter().enumerate() {
        for (x, _) in row.chars().enumerate().filter(|c| c.1 == '1') {
            p.tint(&rrect(191.0 + x as f32 * 26.0, 152.0 + y as f32 * 26.0, 26.6, 26.6, 0.5), color::RED);
        }
    }
    p.seg(&[(160.0, 372.0), (352.0, 372.0)]);
    p
}

/// A cabinet from the side of the player.
fn arcade(top: u32, bottom: u32) -> Pen {
    let mut p = base(top, bottom);
    p.line(&rrect(136.0, 64.0, 240.0, 384.0, 22.0));
    p.seg(&[(136.0, 122.0), (376.0, 122.0)]);
    p.screen(172.0, 152.0, 168.0, 118.0);
    p.seg(&[(136.0, 306.0), (376.0, 306.0)]);
    p.seg(&[(196.0, 366.0), (196.0, 340.0)]);
    p.dots(&[(196.0, 334.0)], 15.0);
    p.dots(&[(268.0, 346.0), (306.0, 338.0), (344.0, 346.0)], 12.0);
    p.line(&rrect(222.0, 396.0, 68.0, 52.0, 6.0));
    p
}

/// The first arcade games, from before processors: two bats and a ball.
fn dice() -> Pen {
    let mut p = base(0x3b3f8f, 0x0d0f2b);
    p.screen(70.0, 106.0, 372.0, 300.0);
    p.fill(&rrect(112.0, 160.0, 24.0, 92.0, 6.0), 255);
    p.fill(&rrect(376.0, 252.0, 24.0, 92.0, 6.0), 255);
    p.fill(&rrect(290.0, 208.0, 28.0, 28.0, 4.0), 255);
    for k in 0..6 {
        p.fill(&rrect(250.0, 128.0 + k as f32 * 46.0, 12.0, 26.0, 2.0), 200);
    }
    p
}

/// Any other system.
fn gamepad() -> Pen {
    let mut p = base(0x5b7cfa, 0x26327a);
    p.shape(&[(116.0, 150.0), (396.0, 150.0), (446.0, 330.0), (404.0, 372.0), (342.0, 300.0), (170.0, 300.0), (108.0, 372.0), (66.0, 330.0)]);
    p.dpad(170.0, 224.0, 70.0);
    p.dots(&[(342.0, 196.0), (342.0, 252.0), (314.0, 224.0), (370.0, 224.0)], 14.0);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The consoles Home can name (shell: MORE_CONSOLES) and the built-in ones.
    #[test]
    fn every_console_has_its_own_drawing() {
        let all = ["GB", "GBC", "GBA", "FC", "SFC", "MD", "PS", "3DO", "ARDENS", "ARDUBOY", "DICE", "SUPA", "SGB", "VB", "NGP", "NGPC", "PKM", "PCE", "SMS", "GG", "32X", "SEGACD", "P8", "FBN", "A2600", "LYNX", "WS", "N64", "NDS", "PSP", "DC", "SATURN", "NEOCD", "JAGUAR", "INTV", "O2", "GAMETANK", "A800", "VECTREX", "J2ME", "DOOM", "EASYRPG", "ZQUEST", "ScummVM", "GW", "GAMATE", "MEGADUCK", "SUPERVISION", "GBUC", "TIC", "WASM", "PORTS"];
        assert!(all.iter().all(|t| drawn(t)), "{:?}", all.iter().filter(|t| !drawn(t)).collect::<Vec<_>>());
        assert!(!drawn("XYZ"));
        assert_eq!(icon("XYZ").width(), SIZE);
    }

    /// All of them on one sheet, to look at: cargo test -p saranpod-ui console_sheet -- --ignored
    #[test]
    #[ignore]
    fn console_sheet() {
        let tags = std::env::var("TAGS").unwrap_or_default();
        let tags: Vec<&str> = tags.split_whitespace().collect();
        let (n, cell) = (8, SIZE as i32 + 16);
        let rows = (tags.len() as i32 + n - 1) / n;
        let mut sheet = Pixmap::new((n * cell) as u32, (rows * cell) as u32).unwrap();
        for (i, t) in tags.iter().enumerate() {
            let (x, y) = (i as i32 % n * cell + 8, i as i32 / n * cell + 8);
            sheet.draw_pixmap(x, y, icon(t).as_ref().as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
        }
        let px: Vec<u8> = sheet.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
        image::RgbaImage::from_raw(sheet.width(), sheet.height(), px).unwrap().save(std::env::temp_dir().join("consoles.png")).unwrap();
    }
}
