// Round 2 of the design mockups: a bigger side rail at real iOS sizes, glass drawn with the
// rust-glass material recipe (MIT/Apache, github.com/MasterKPG/rust-glass) on the CPU, and four
// ways to lay out the Music menus.
// usage: guidemock2 <fonts dir> <assets dir: wall.jpg, art/*.jpg, icons/*.png> <out dir>
use saranpod_ui::gfx::{self, Align, Fonts, Gfx, F};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

const SEC: u32 = 0xa6ffffff;
const TER: u32 = 0x73ffffff;
const BLUE: u32 = 0xff0a84ff;

// ---- sizes: the Brick shows 1 pt of iOS as about 2.4 px, so iOS sizes are used as they are
const RAIL_W: f32 = 112.0;
const RAIL_X: f32 = 1024.0 - 18.0 - RAIL_W;
const RIGHT: f32 = RAIL_X - 26.0; // content stops here
const ITEM: f32 = 80.0; // a rail button
const STEP: f32 = 92.0;

fn load(p: &str) -> Pixmap {
    gfx::decode(&std::fs::read(p).unwrap_or_else(|_| panic!("{p}")), 1600).unwrap()
}

fn save(g: &Gfx, p: &str) {
    let mut b = g.px.data().to_vec();
    b.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    image::RgbaImage::from_raw(g.px.width(), g.px.height(), b).unwrap().save(p).unwrap();
}

// ------------------------------------------------------------------ glass, the rust-glass way

/// The material knobs of rust-glass (crates/rust-glass/src/material.rs), sized for the Brick.
#[derive(Clone, Copy)]
struct Mat {
    refraction: f32,
    depth: f32,
    outer_refraction: f32,
    outer_depth: f32,
    dispersion: f32,
    blur: i32,
    range: (f32, f32), // backdrop brightness is mapped into this range (dark glass)
    saturation: f32,
    rim: f32,
    rim_width: f32,
    rim_base: f32,
    dark_edge: f32,
    inner_glow: f32,
    shadow: f32,
}

const REGULAR: Mat = Mat {
    refraction: 24.0,
    depth: 18.0,
    outer_refraction: 4.0,
    outer_depth: 5.0,
    dispersion: 0.10,
    blur: 6,
    range: (0.06, 0.52),
    saturation: 1.45,
    rim: 0.75,
    rim_width: 1.2,
    rim_base: 0.34,
    dark_edge: 0.22,
    inner_glow: 0.16,
    shadow: 0.16,
};
/// Clear glass for the focus lens over content: bends more, hardly blurs, stays see-through.
const CLEAR: Mat = Mat { refraction: 30.0, depth: 22.0, dispersion: 0.20, blur: 1, range: (0.10, 0.92), saturation: 1.25, rim: 0.85, inner_glow: 0.12, ..REGULAR };

fn bevel(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - (1.0 - u * u).max(0.0).sqrt()
}

/// Rounded-rect glass over whatever is already drawn: bends the backdrop near the outline (red
/// more than blue), blurs and enriches it, maps it into a dark range, and lights the rim from the
/// top left with a thin dark line inside it. A port of rust-glass's glass.wgsl, simplified.
fn glass2(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, r: f32, m: Mat) {
    // soft shadow first
    for i in 0..10 {
        let k = i as f32;
        let a = (m.shadow * 255.0 * (1.0 - k / 10.0) * 0.09) as u32;
        g.pill(x - k * 0.6, y + 6.0 + k * 0.9 - k * 0.6, w + k * 1.2, h + k * 1.2, r + k, a << 24);
    }
    let pad = (m.refraction + m.blur as f32 * 3.0 + 4.0) as i32;
    let (x0, y0) = ((x as i32 - pad).max(0), (y as i32 - pad).max(0));
    let (x1, y1) = (((x + w) as i32 + pad).min(1024), ((y + h) as i32 + pad).min(768));
    let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut bg = Pixmap::new(bw as u32, bh as u32).unwrap();
    {
        let s = g.px.data();
        let d = bg.data_mut();
        for row in 0..bh {
            let a = ((y0 as usize + row) * 1024 + x0 as usize) * 4;
            d[row * bw * 4..(row + 1) * bw * 4].copy_from_slice(&s[a..a + bw * 4]);
        }
    }
    if m.blur > 0 {
        gfx::blur(&mut bg, m.blur);
    }
    let bd = bg.data();
    let samp = |px: f32, py: f32, ch: usize| -> f32 {
        let fx = (px - x0 as f32 - 0.5).clamp(0.0, bw as f32 - 1.001);
        let fy = (py - y0 as f32 - 0.5).clamp(0.0, bh as f32 - 1.001);
        let (ix, iy) = (fx as usize, fy as usize);
        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
        let at = |xx: usize, yy: usize| bd[(yy.min(bh - 1) * bw + xx.min(bw - 1)) * 4 + ch] as f32 / 255.0;
        let a = at(ix, iy) * (1.0 - tx) + at(ix + 1, iy) * tx;
        let b = at(ix, iy + 1) * (1.0 - tx) + at(ix + 1, iy + 1) * tx;
        a * (1.0 - ty) + b * ty
    };
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (hx, hy) = (w / 2.0, h / 2.0);
    let r = r.min(hx).min(hy);
    let light = (-0.42f32, -0.91f32);
    let out = g.px.data_mut();
    for py in (y as i32).max(0)..(((y + h).ceil()) as i32).min(768) {
        for pxi in (x as i32).max(0)..(((x + w).ceil()) as i32).min(1024) {
            let (p_x, p_y) = (pxi as f32 + 0.5, py as f32 + 0.5);
            let (qx, qy) = (p_x - cx, p_y - cy);
            let (ax, ay) = (qx.abs() - (hx - r), qy.abs() - (hy - r));
            let (mx, my) = (ax.max(0.0), ay.max(0.0));
            let d = (mx * mx + my * my).sqrt() + ax.max(ay).min(0.0) - r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            // outward normal
            let (nx, ny) = if ax > 0.0 && ay > 0.0 {
                let l = (mx * mx + my * my).sqrt().max(1e-4);
                (mx / l * qx.signum(), my / l * qy.signum())
            } else if ax > ay {
                (qx.signum(), 0.0)
            } else {
                (0.0, qy.signum())
            };
            let depth = (-d).max(0.0);
            let shift = m.outer_refraction * bevel(depth / m.outer_depth) - m.refraction * bevel(depth / m.depth);
            let disp = m.dispersion;
            let mut c = [
                samp(p_x + nx * shift * (1.0 + disp), p_y + ny * shift * (1.0 + disp), 0),
                samp(p_x + nx * shift, p_y + ny * shift, 1),
                samp(p_x + nx * shift * (1.0 - disp), p_y + ny * shift * (1.0 - disp), 2),
            ];
            // vibrance, then the dark range
            let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            for v in c.iter_mut() {
                *v = (lum + (*v - lum) * m.saturation).max(0.0);
                *v = m.range.0 + *v * (m.range.1 - m.range.0);
            }
            // light: a bright rim on the side facing it, a soft glow on the far side
            let facing = nx * light.0 + ny * light.1;
            let near = facing.max(0.0);
            let far = (-facing).max(0.0);
            let prof = (-((depth - 1.4) / (m.rim_width * 1.6)).powi(2)).exp();
            let rim = m.rim * (m.rim_base + (1.0 - m.rim_base) * near.powf(1.5)) * prof + m.rim * 0.35 * far.powf(2.0) * prof;
            let glow = m.inner_glow * far * (-depth / 10.0).exp();
            let dark = m.dark_edge * (-((depth - 3.2) / 1.6).powi(2)).exp();
            for v in c.iter_mut() {
                *v *= 1.0 - dark;
                *v += (1.0 - *v) * (rim + glow).min(1.0);
            }
            let o = ((py as usize) * 1024 + pxi as usize) * 4;
            for k in 0..3 {
                let src = (c[k].clamp(0.0, 1.0) * 255.0) * cov;
                out[o + k] = (src + out[o + k] as f32 * (1.0 - cov)) as u8;
            }
        }
    }
}

// ------------------------------------------------------------------ pieces

fn tri(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: u32) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx - s * 0.35, cy - s * 0.5);
    pb.line_to(cx + s * 0.55, cy);
    pb.line_to(cx - s * 0.35, cy + s * 0.5);
    pb.close();
    let mut p = Paint::default();
    p.set_color_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, (c >> 24) as u8);
    p.anti_alias = true;
    if let Some(path) = pb.finish() {
        g.px.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }
}

fn backdrop(g: &mut Gfx, wall: &Pixmap, dim: u32) {
    let mut w = wall.clone();
    gfx::blur(&mut w, 2);
    g.image(&w, 0.0, 0.0, 1024.0, 768.0, 0.0, 1.0);
    g.rect(0.0, 0.0, 1024.0, 768.0, dim);
}

fn status(g: &mut Gfx) {
    g.text(F::Semi, 32.0, "12:30", 44.0, 50.0, 0xffffffff, Align::Left);
    g.glyph("wifi", 846.0, 38.0, 34.0, 0xffffffff);
    g.pill(890.0, 24.0, 66.0, 30.0, 10.0, 0xff30d158);
    g.text(F::Bold, 21.0, "84", 923.0, 47.0, 0xff000000, Align::Center);
}

fn key(g: &mut Gfx, k: &str, x: f32, y: f32) {
    if k.is_empty() {
        return;
    }
    g.circle(x, y, 15.0, 0xf2141416);
    g.ring(x, y, 15.0, 1.5, 0x80ffffff);
    g.text(F::Bold, 18.0, k, x, y + 6.5, 0xffffffff, Align::Center);
}

struct It<'a> {
    glyph: &'a str,
    key: &'a str,
    tint: bool,
    name: &'a str,
}
fn it<'a>(glyph: &'a str, key: &'a str, name: &'a str) -> It<'a> {
    It { glyph, key, tint: false, name }
}

/// The side rail, centred in the height: the app's controls in one glass capsule (Back first,
/// then the main action, then the rest), a gap, then Home on its own.
fn rail(g: &mut Gfx, items: &[It], focus: Option<usize>, np: Option<&Pixmap>, glass_new: bool) {
    let cx = RAIL_X + RAIL_W / 2.0;
    let n = items.len() + np.is_some() as usize;
    let cap = n as f32 * STEP + 16.0;
    let foot = RAIL_W - 8.0;
    let total = cap + 30.0 + foot;
    let top = 76.0 + (768.0 - 76.0 - 24.0 - total) / 2.0;
    if glass_new {
        glass2(g, RAIL_X, top, RAIL_W, cap, RAIL_W / 2.0, REGULAR);
    } else {
        g.glass(RAIL_X, top, RAIL_W, cap, RAIL_W / 2.0);
    }
    let mut y = top + 8.0 + STEP / 2.0;
    if let Some(art) = np {
        g.image(art, cx - 30.0, y - 30.0, 60.0, 60.0, 30.0, 1.0);
        g.ring(cx, y, 38.0, 5.0, 0x40ffffff);
        g.arc(cx, y, 38.0, -1.5708, -1.5708 + 6.2832 * 0.38, 5.0, 0xffffffff);
        y += STEP;
    }
    for (i, t) in items.iter().enumerate() {
        let on = focus == Some(i);
        let rr = if on { ITEM / 2.0 + 4.0 } else { ITEM / 2.0 };
        if on {
            for k in 0..6 {
                g.circle(cx, y + 5.0 + k as f32, rr + 2.0 + k as f32, 0x12000000);
            }
            g.circle(cx, y, rr, 0xffffffff);
        } else if t.tint {
            g.circle(cx, y, rr, BLUE);
        } else {
            g.circle(cx, y, rr, 0x1affffff);
        }
        let c = if on { 0xff000000 } else { 0xffffffff };
        match t.glyph {
            "play" => tri(g, cx + 2.0, y, 28.0, c),
            "pause" => {
                g.pill(cx - 12.0, y - 15.0, 9.0, 30.0, 3.0, c);
                g.pill(cx + 3.0, y - 15.0, 9.0, 30.0, 3.0, c);
            }
            "back" => g.arrow(cx - 3.0, y, 30.0, c, "left"),
            gl => g.glyph(gl, cx, y, 38.0, c),
        }
        key(g, t.key, cx + 27.0, y + 27.0);
        if on {
            let w = g.fonts.width(F::Semi, 28.0, t.name) + 44.0;
            let tx = RAIL_X - 16.0 - w;
            for k in 0..5 {
                g.pill(tx - k as f32, y - 26.0 + 3.0 + k as f32, w + 2.0 * k as f32, 52.0, 26.0 + k as f32, 0x10000000);
            }
            g.pill(tx, y - 26.0, w, 52.0, 26.0, 0xf2232326);
            g.text(F::Semi, 28.0, t.name, tx + w / 2.0, y + 10.0, 0xffffffff, Align::Center);
        }
        y += STEP;
    }
    let fy = top + cap + 30.0;
    if glass_new {
        glass2(g, cx - foot / 2.0, fy, foot, foot, foot / 2.0, REGULAR);
    } else {
        g.glass(cx - foot / 2.0, fy, foot, foot, foot / 2.0);
    }
    g.glyph("house", cx, fy + foot / 2.0, 40.0, 0xffffffff);
}

/// A list row's focus: a clear glass lens that lifts the row.
fn lens(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
    glass2(g, x, y, w, h, h / 2.0, CLEAR);
}

fn fit(g: &Gfx, f: F, s: f32, t: &str, w: f32) -> String {
    g.fonts.fit(f, s, t, w)
}

// ------------------------------------------------------------------ screens

fn store(g: &mut Gfx, a: &str) {
    backdrop(g, &load(&format!("{a}/wall.jpg")), 0x8a000000);
    status(g);
    let x0 = 44.0;
    g.text(F::Bold, 68.0, "Store", x0, 140.0, 0xffffffff, Align::Left);
    let rows: [(&str, &str, &str, bool); 5] = [
        ("Moonlight", "Play your PC games here", "Update", true),
        ("Kodi", "Films, shows and music", "Update", true),
        ("RetroArch", "Classic consoles", "Open", false),
        ("PPSSPP", "PSP games", "Open", false),
        ("Gallery", "Your photos", "Open", false),
    ];
    let focus = 1;
    let mut y = 176.0;
    for (i, (name, sub, act, upd)) in rows.iter().enumerate() {
        if i == 0 || i == 2 {
            y += if i == 2 { 14.0 } else { 0.0 };
            g.text(F::Semi, 24.0, if i == 0 { "UPDATES" } else { "INSTALLED" }, x0, y + 30.0, TER, Align::Left);
            y += 44.0;
        }
        let h = 108.0;
        let on = i == focus;
        if on {
            lens(g, x0 - 22.0, y - 2.0, RIGHT - x0 + 34.0, h + 4.0);
        }
        let isz = if on { 82.0 } else { 76.0 };
        let ic = load(&format!("{a}/icons/{name}.png"));
        g.image(&ic, x0 + (82.0 - isz) / 2.0, y + (h - isz) / 2.0, isz, isz, isz * 0.225, 1.0);
        let tx = x0 + 104.0;
        g.text(F::Semi, 38.0, name, tx, y + 48.0, 0xffffffff, Align::Left);
        g.text(F::Med, 28.0, sub, tx, y + 84.0, SEC, Align::Left);
        if i == 0 {
            // updating: a ring that fills, with the percentage beside it
            let (rx, ry) = (RIGHT - 44.0, y + h / 2.0);
            g.ring(rx, ry, 22.0, 5.0, 0x33ffffff);
            g.arc(rx, ry, 22.0, -1.5708, -1.5708 + 6.2832 * 0.62, 5.0, BLUE);
            g.rect(rx - 6.0, ry - 6.0, 12.0, 12.0, 0xffffffff);
            g.text(F::Semi, 26.0, "62%", rx - 40.0, ry + 9.0, SEC, Align::Right);
            y += h + 4.0;
            continue;
        }
        let bw = g.fonts.width(F::Bold, 26.0, act) + 48.0;
        let bx = RIGHT - 12.0 - bw;
        let col = if on && *upd { BLUE } else { 0x2effffff };
        g.pill(bx, y + h / 2.0 - 26.0, bw, 52.0, 26.0, col);
        g.text(F::Bold, 26.0, act, bx + bw / 2.0, y + h / 2.0 + 9.0, 0xffffffff, Align::Center);
        y += h + 4.0;
    }
    rail(g, &[it("back", "B", "Back"), it("down", "A", "Update"), it("search", "X", "Search"), it("sliders", "Y", "Sort")], None, None, true);
}

struct Art {
    jatt: Pixmap,
    smd: Pixmap,
    boy: Pixmap,
    diya: Pixmap,
}

/// The app's own page: what it is, what's new, and its actions on the rail.
fn store_app(g: &mut Gfx, a: &str) {
    backdrop(g, &load(&format!("{a}/wall.jpg")), 0x9a000000);
    status(g);
    let x0 = 44.0;
    let ic = load(&format!("{a}/icons/Kodi.png"));
    for k in 0..8 {
        g.pill(x0 - k as f32, 104.0 + 8.0, 168.0 + 2.0 * k as f32, 168.0 + k as f32, 38.0 + k as f32, 0x10000000);
    }
    g.image(&ic, x0, 100.0, 168.0, 168.0, 38.0, 1.0);
    let tx = x0 + 196.0;
    g.text(F::Bold, 56.0, "Kodi", tx, 160.0, 0xffffffff, Align::Left);
    g.text(F::Med, 30.0, "Films, shows and music", tx, 204.0, SEC, Align::Left);
    g.text(F::Med, 26.0, "Version 21.2 · 48 MB · Update 21.3 ready", tx, 246.0, TER, Align::Left);
    // facts in a row, split by thin lines: no boxes
    let facts = [("Category", "Media"), ("Size", "48 MB"), ("Last opened", "Yesterday")];
    let fw = (RIGHT - x0) / 3.0;
    for (i, (k, v)) in facts.iter().enumerate() {
        let fx = x0 + i as f32 * fw;
        if i > 0 {
            g.rect(fx - 1.0, 306.0, 1.5, 70.0, 0x2effffff);
        }
        g.text(F::Semi, 22.0, &k.to_uppercase(), fx + if i > 0 { 20.0 } else { 0.0 }, 326.0, TER, Align::Left);
        g.text(F::Semi, 32.0, v, fx + if i > 0 { 20.0 } else { 0.0 }, 366.0, 0xffffffff, Align::Left);
    }
    g.text(F::Bold, 34.0, "What's new", x0, 446.0, 0xffffffff, Align::Left);
    g.text(F::Med, 26.0, "Version 21.3 · 2 days ago", x0, 482.0, TER, Align::Left);
    let lines = ["Faster start on small handhelds.", "Fixes subtitles that came too late.", "Remembers where you stopped in a film."];
    for (i, l) in lines.iter().enumerate() {
        g.text(F::Med, 30.0, l, x0, 532.0 + i as f32 * 44.0, 0xd9ffffff, Align::Left);
    }
    let mut upd = it("down", "A", "Update");
    upd.tint = true;
    rail(g, &[it("back", "B", "Back"), upd, it("apps", "X", "Open"), it("xmark", "Y", "Remove")], Some(1), None, true);
}

fn music_rail(g: &mut Gfx, art: &Art, focus: Option<usize>) {
    let mut play = it("play", "A", "Play");
    play.tint = true;
    rail(g, &[it("back", "B", "Back"), play, it("shuffle", "X", "Shuffle"), it("search", "Y", "Search")], focus, Some(&art.smd), true);
}

/// A: two columns, the iPod's menus side by side. Going deeper slides them left.
fn music_columns(g: &mut Gfx, a: &str, art: &Art) {
    backdrop(g, &load(&format!("{a}/wall.jpg")), 0x8a000000);
    status(g);
    g.text(F::Bold, 52.0, "Music", 44.0, 128.0, 0xffffffff, Align::Left);
    let c2 = 410.0;
    g.rect(c2 - 18.0, 160.0, 2.0, 580.0, 0x2effffff);
    g.text(F::Semi, 24.0, "ARTISTS", 52.0, 184.0, TER, Align::Left);
    g.text(F::Semi, 24.0, "SIDHU MOOSE WALA", c2 + 8.0, 184.0, TER, Align::Left);
    let artists = ["Arijit Singh", "Diljit Dosanjh", "Ilaiyaraaja", "Sidhu Moose Wala", "Thaman S", "Yuvan Shankar Raja"];
    for (i, n) in artists.iter().enumerate() {
        let y = 204.0 + i as f32 * 84.0;
        if i == 3 {
            g.pill(36.0, y, c2 - 70.0, 74.0, 37.0, 0x24ffffff);
        }
        let t = fit(g, F::Semi, 34.0, n, c2 - 110.0);
        g.text(F::Semi, 34.0, &t, 56.0, y + 49.0, if i == 3 { 0xffffffff } else { 0xd9ffffff }, Align::Left);
        g.arrow(c2 - 54.0, y + 37.0, 18.0, TER, "right");
    }
    let albums: [(&Pixmap, &str, &str); 3] = [(&art.jatt, "Jatt Mehkma (Remix)", "Single · 2021"), (&art.smd, "Something Different", "Single · 2019"), (&art.boy, "Moosetape", "Album · 2021")];
    for (i, (img, t, s)) in albums.iter().enumerate() {
        let y = 204.0 + i as f32 * 128.0;
        if i == 0 {
            lens(g, c2 - 4.0, y - 4.0, RIGHT - c2 + 8.0, 124.0);
        }
        g.image(img, c2 + 12.0, y + 8.0, 100.0, 100.0, 14.0, 1.0);
        let tt = fit(g, F::Semi, 32.0, t, RIGHT - c2 - 150.0);
        g.text(F::Semi, 32.0, &tt, c2 + 132.0, y + 52.0, 0xffffffff, Align::Left);
        g.text(F::Med, 26.0, s, c2 + 132.0, y + 88.0, SEC, Align::Left);
    }
    music_rail(g, art, None);
}

/// B: the iPod Classic split. One menu at a time on the left, the focused album's art
/// filling the right half.
fn music_ipod(g: &mut Gfx, a: &str, art: &Art) {
    backdrop(g, &load(&format!("{a}/wall.jpg")), 0xa0000000);
    // the art, edge to edge in the right half, fading into the list
    let ax = 430.0;
    g.image(&art.jatt, ax, 0.0, RAIL_X + 40.0 - ax, 768.0, 0.0, 1.0);
    for i in 0..60 {
        let t = i as f32 / 60.0;
        let a = ((1.0 - t).powf(1.6) * 255.0) as u32;
        g.rect(ax + i as f32 * 3.0, 0.0, 3.0, 768.0, (a << 24) | 0x0a0a0c);
    }
    g.rect(ax, 600.0, RAIL_X + 40.0 - ax, 168.0, 0x00000000);
    for i in 0..40 {
        let a = (i as f32 / 40.0 * 200.0) as u32;
        g.rect(ax, 560.0 + i as f32 * 5.2, 600.0, 5.2, a << 24);
    }
    g.text(F::Bold, 34.0, "Jatt Mehkma (Remix)", 560.0, 690.0, 0xffffffff, Align::Left);
    g.text(F::Med, 26.0, "Single · 2021 · 1 song", 560.0, 728.0, SEC, Align::Left);
    status(g);
    g.arrow(52.0, 110.0, 22.0, SEC, "left");
    g.text(F::Bold, 48.0, "Sidhu Moose Wala", 74.0, 126.0, 0xffffffff, Align::Left);
    let items = [("Jatt Mehkma (Remix)", true), ("Something Different", false), ("Moosetape", false), ("Vaar", false), ("All Songs", false)];
    for (i, (t, _)) in items.iter().enumerate() {
        let y = 168.0 + i as f32 * 88.0;
        if i == 0 {
            lens(g, 26.0, y, 420.0, 80.0);
        }
        let tt = fit(g, F::Semi, 34.0, t, 330.0);
        g.text(F::Semi, 34.0, &tt, 56.0, y + 52.0, 0xffffffff, Align::Left);
        g.arrow(414.0, y + 40.0, 18.0, TER, "right");
    }
    music_rail(g, art, None);
}

/// C: Cover Flow. The albums as a shelf, the focused one big and lifted in the middle.
fn music_coverflow(g: &mut Gfx, a: &str, art: &Art) {
    backdrop(g, &load(&format!("{a}/wall.jpg")), 0xa8000000);
    status(g);
    g.text(F::Bold, 52.0, "Albums", 44.0, 128.0, 0xffffffff, Align::Left);
    let mid = (44.0 + RIGHT) / 2.0;
    let big = 330.0;
    let side = 210.0;
    let cy = 360.0;
    let shelf: [(&Pixmap, f32); 4] = [(&art.boy, -2.0), (&art.boy, 2.0), (&art.diya, -1.0), (&art.smd, 1.0)];
    for (img, k) in shelf.iter() {
        let off = if k.abs() > 1.5 { 330.0 } else { 240.0 };
        let x = mid + k.signum() * off - side / 2.0;
        let s = if k.abs() > 1.5 { side * 0.82 } else { side };
        g.image(img, x + (side - s) / 2.0, cy - s / 2.0, s, s, 16.0, 1.0);
        g.pill(x + (side - s) / 2.0, cy - s / 2.0, s, s, 16.0, if k.abs() > 1.5 { 0xb0000000 } else { 0x70000000 });
        // reflection
        g.image(img, x + (side - s) / 2.0, cy + s / 2.0 + 6.0, s, s * 0.35, 6.0, 0.18);
    }
    for k in 0..12 {
        g.pill(mid - big / 2.0 - k as f32, cy - big / 2.0 + 10.0, big + 2.0 * k as f32, big + k as f32, 22.0 + k as f32, 0x0c000000);
    }
    g.image(&art.jatt, mid - big / 2.0, cy - big / 2.0, big, big, 22.0, 1.0);
    g.image(&art.jatt, mid - big / 2.0, cy + big / 2.0 + 8.0, big, 80.0, 8.0, 0.2);
    g.text(F::Bold, 38.0, "Jatt Mehkma (Remix)", mid, 640.0, 0xffffffff, Align::Center);
    g.text(F::Med, 28.0, "Sidhu Moose Wala · 2021", mid, 682.0, SEC, Align::Center);
    // the L1/R1 hint, as glass chips under the shelf
    music_rail(g, art, None);
}

/// D: the album page, as in Music on iOS 27: big art, title, and the songs beside it.
fn music_album(g: &mut Gfx, a: &str, art: &Art) {
    backdrop(g, &load(&format!("{a}/wall.jpg")), 0x9a000000);
    status(g);
    let s = 300.0;
    for k in 0..10 {
        g.pill(44.0 - k as f32, 96.0 + 12.0, s + 2.0 * k as f32, s + k as f32, 22.0 + k as f32, 0x10000000);
    }
    g.image(&art.smd, 44.0, 96.0, s, s, 22.0, 1.0);
    let tt = fit(g, F::Bold, 34.0, "Something Different", s + 20.0);
    g.text(F::Bold, 34.0, &tt, 44.0, 450.0, 0xffffffff, Align::Left);
    g.text(F::Semi, 30.0, "Sidhu Moose Wala", 44.0, 492.0, 0xffff453a, Align::Left);
    g.text(F::Med, 26.0, "Punjabi · 2019", 44.0, 530.0, SEC, Align::Left);
    let lx = 390.0;
    let songs = [("1", "Something Different", "3:42"), ("2", "Intro", "1:05"), ("3", "Something Different (Lofi)", "4:10"), ("4", "Instrumental", "3:40")];
    for (i, (n, t, d)) in songs.iter().enumerate() {
        let y = 100.0 + i as f32 * 92.0;
        if i == 0 {
            // focus is on the rail: the row you'll return to stays faintly lit
            g.pill(lx - 8.0, y, RIGHT - lx + 16.0, 84.0, 42.0, 0x24ffffff);
        } else {
            g.rect(lx + 52.0, y - 4.0, RIGHT - lx - 60.0, 1.5, 0x22ffffff);
        }
        g.text(F::Med, 28.0, n, lx + 22.0, y + 54.0, TER, Align::Center);
        let tt = fit(g, F::Semi, 32.0, t, RIGHT - lx - 170.0);
        g.text(F::Semi, 32.0, &tt, lx + 56.0, y + 54.0, 0xffffffff, Align::Left);
        g.text(F::Med, 26.0, d, RIGHT - 14.0, y + 54.0, SEC, Align::Right);
    }
    g.text(F::Med, 24.0, "4 songs, 12 minutes", lx + 56.0, 500.0, TER, Align::Left);
    music_rail(g, art, Some(1));
}

/// The start of Music: the iPod's menu on the left, the focused item's covers on the right.
fn music_root(g: &mut Gfx, a: &str, art: &Art) {
    backdrop(g, &load(&format!("{a}/wall.jpg")), 0xa0000000);
    // a 2x2 of recent covers filling the right half, fading into the menu
    let ax = 430.0;
    let cw = (RAIL_X + 40.0 - ax) / 2.0;
    for (k, img) in [&art.jatt, &art.smd, &art.diya, &art.boy].iter().enumerate() {
        g.image(img, ax + (k % 2) as f32 * cw, (k / 2) as f32 * 384.0, cw, 384.0, 0.0, 1.0);
    }
    for i in 0..60 {
        let t = i as f32 / 60.0;
        let al = ((1.0 - t).powf(1.6) * 255.0) as u32;
        g.rect(ax + i as f32 * 3.0, 0.0, 3.0, 768.0, (al << 24) | 0x0a0a0c);
    }
    g.rect(ax, 0.0, 600.0, 768.0, 0x40000000);
    status(g);
    g.text(F::Bold, 56.0, "Music", 44.0, 130.0, 0xffffffff, Align::Left);
    let items = ["Playlists", "Artists", "Albums", "Songs", "Downloaded", "Radio"];
    for (i, t) in items.iter().enumerate() {
        let y = 160.0 + i as f32 * 86.0;
        if i == 2 {
            lens(g, 26.0, y, 420.0, 78.0);
        }
        g.text(F::Semi, 34.0, t, 56.0, y + 51.0, 0xffffffff, Align::Left);
        g.arrow(414.0, y + 39.0, 18.0, TER, "right");
    }
    music_rail(g, art, None);
}

/// Now Playing: the cover big on the left, the song on the right, the room filled by the
/// cover's own colours; transport on the rail and L1/R1.
fn music_now(g: &mut Gfx, a: &str, art: &Art) {
    let _ = a;
    let mut bg = art.jatt.clone();
    gfx::blur(&mut bg, 40);
    g.image(&bg, 0.0, 0.0, 1024.0, 768.0, 0.0, 1.0);
    g.rect(0.0, 0.0, 1024.0, 768.0, 0x73000000);
    status(g);
    let s = 400.0;
    for k in 0..14 {
        g.pill(44.0 - k as f32, 110.0 + 14.0, s + 2.0 * k as f32, s + k as f32, 26.0 + k as f32, 0x0d000000);
    }
    g.image(&art.jatt, 44.0, 110.0, s, s, 26.0, 1.0);
    let tx = 480.0;
    let tw = RIGHT - tx;
    g.text(F::Bold, 44.0, &fit(g, F::Bold, 44.0, "Jatt Mehkma (Remix)", tw), tx, 200.0, 0xffffffff, Align::Left);
    g.text(F::Semi, 32.0, "Sidhu Moose Wala", tx, 246.0, 0xffff6482, Align::Left);
    g.text(F::Med, 26.0, "Jatt Mehkma · 2021", tx, 284.0, SEC, Align::Left);
    // the lyric line now, the next one dimmer
    g.text(F::Semi, 30.0, &fit(g, F::Semi, 30.0, "Jatt da mukabla dass ki karoge", tw), tx, 362.0, 0xffffffff, Align::Left);
    g.text(F::Semi, 30.0, &fit(g, F::Semi, 30.0, "Sohniye ni gall sun meri…", tw), tx, 404.0, 0x66ffffff, Align::Left);
    // progress
    let (py, pw) = (480.0, tw);
    g.pill(tx, py, pw, 10.0, 5.0, 0x40ffffff);
    g.pill(tx, py, pw * 0.38, 10.0, 5.0, 0xffffffff);
    g.circle(tx + pw * 0.38, py + 5.0, 11.0, 0xffffffff);
    g.text(F::Med, 24.0, "1:24", tx, py + 46.0, SEC, Align::Left);
    g.text(F::Med, 24.0, "-2:17", tx + pw, py + 46.0, SEC, Align::Right);
    // L1/R1: previous and next, as small glass chips
    for (k, (label, dir)) in [("L1", "left"), ("R1", "right")].iter().enumerate() {
        let cx = tx + if k == 0 { 0.0 } else { pw - 150.0 };
        glass2(g, cx, 570.0, 150.0, 64.0, 32.0, REGULAR);
        let (gx, kx) = if k == 0 { (cx + 108.0, cx + 40.0) } else { (cx + 42.0, cx + 110.0) };
        g.arrow(gx - 7.0, 602.0, 16.0, 0xffffffff, dir);
        g.arrow(gx + 7.0, 602.0, 16.0, 0xffffffff, dir);
        g.text(F::Bold, 22.0, label, kx, 610.0, 0xffffffff, Align::Center);
    }
    g.text(F::Med, 24.0, "Up next: Something Different", tx, 690.0, TER, Align::Left);
    let mut pause = it("pause", "A", "Pause");
    pause.tint = true;
    rail(g, &[it("back", "B", "Back"), pause, it("heart", "X", "Love"), it("playlist", "Y", "Lyrics & Queue")], None, None, true);
}

/// The rail alone over the same backdrop: Saran's glass now, and the rust-glass recipe.
fn glass_compare(g: &mut Gfx, a: &str, art: &Art) {
    let wall = load(&format!("{a}/art/0afa9b27.jpg"));
    g.image(&wall, 0.0, 0.0, 1024.0, 768.0, 0.0, 1.0);
    let wall2 = load(&format!("{a}/wall.jpg"));
    g.image(&wall2, 512.0, 0.0, 512.0, 768.0, 0.0, 1.0);
    let _ = art;
    for (i, newg) in [false, true].iter().enumerate() {
        for (j, (x, y)) in [(70.0, 120.0), (582.0, 120.0)].iter().enumerate() {
            let yy = y + i as f32 * 300.0;
            let (w, h) = (360.0, 220.0);
            if *newg {
                glass2(g, *x, yy, w, h, 56.0, REGULAR);
            } else {
                g.glass(*x, yy, w, h, 56.0);
            }
            let _ = j;
            g.glyph("shuffle", x + 70.0, yy + 70.0, 44.0, 0xffffffff);
            g.text(F::Bold, 34.0, if *newg { "rust-glass recipe" } else { "Saran glass now" }, x + 30.0, yy + 170.0, 0xffffffff, Align::Left);
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (fonts, assets, out) = (&a[1], &a[2], &a[3]);
    gfx::set_look("liquid");
    let art = Art {
        jatt: load(&format!("{assets}/art/0633853a.jpg")),
        smd: load(&format!("{assets}/art/09ae8dc4.jpg")),
        boy: load(&format!("{assets}/art/0a242928.jpg")),
        diya: load(&format!("{assets}/art/0afa9b27.jpg")),
    };
    let jobs: [(&str, fn(&mut Gfx, &str, &Art)); 9] = [
        ("store", |g, a, _| store(g, a)),
        ("store-app", |g, a, _| store_app(g, a)),
        ("music-a-columns", music_columns),
        ("music-root", music_root),
        ("music-now", music_now),
        ("music-b-ipod", music_ipod),
        ("music-c-coverflow", music_coverflow),
        ("music-d-album", music_album),
        ("glass-compare", glass_compare),
    ];
    for (name, f) in jobs {
        let mut g = Gfx::new(Fonts::load(fonts));
        f(&mut g, assets, &art);
        save(&g, &format!("{out}/{name}.png"));
    }
}
