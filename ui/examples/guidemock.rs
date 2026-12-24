// Mockups of the design guide applied to two apps (Store, Music), drawn with Saran's own renderer.
// usage: guidemock <fonts dir> <assets dir: wall.jpg, art/*.jpg, icons/*.png> <store.png> <music.png> [plain]
use saranpod_ui::gfx::{self, Align, Fonts, Gfx, F};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

const RAIL_W: f32 = 74.0;
const RAIL_X: f32 = 1024.0 - 24.0 - RAIL_W;
const SEC: u32 = 0x99ffffff;
const TER: u32 = 0x66ffffff;
const BLUE: u32 = 0xff0091ff;

fn load(p: &str) -> Pixmap {
    gfx::decode(&std::fs::read(p).unwrap_or_else(|_| panic!("{p}")), 1600).unwrap()
}

fn save(g: &Gfx, p: &str) {
    let mut b = g.px.data().to_vec();
    b.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    image::RgbaImage::from_raw(g.px.width(), g.px.height(), b).unwrap().save(p).unwrap();
}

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

/// Wallpaper, softened and dimmed for a content-heavy screen (content sits on it, no boxes).
fn backdrop(g: &mut Gfx, wall: &Pixmap) {
    let mut w = wall.clone();
    gfx::blur(&mut w, 3);
    g.image(&w, 0.0, 0.0, 1024.0, 768.0, 0.0, 1.0);
    g.rect(0.0, 0.0, 1024.0, 768.0, 0x80000000);
}

fn status(g: &mut Gfx) {
    g.text(F::Semi, 30.0, "12:30", 48.0, 52.0, 0xffffffff, Align::Left);
    g.glyph("wifi", 862.0, 42.0, 30.0, 0xffffffff);
    g.pill(900.0, 30.0, 56.0, 26.0, 8.0, 0xff30d158);
    g.text(F::Bold, 18.0, "84", 928.0, 50.0, 0xff000000, Align::Center);
}

/// A numbered marker that the legend explains.
fn mark(g: &mut Gfx, on: bool, n: u32, x: f32, y: f32) {
    if !on {
        return;
    }
    g.circle(x, y, 19.0, 0xff000000);
    g.circle(x, y, 16.0, 0xffff9f0a);
    g.text(F::Bold, 20.0, &n.to_string(), x, y + 7.0, 0xff000000, Align::Center);
}

/// The button letter in a small dark disc at an item's lower right.
fn key(g: &mut Gfx, k: &str, x: f32, y: f32) {
    g.circle(x, y, 12.0, 0xf0101012);
    g.ring(x, y, 12.0, 1.5, 0x66ffffff);
    g.text(F::Bold, 15.0, k, x, y + 5.5, 0xffffffff, Align::Center);
}

struct RailItem<'a> {
    glyph: &'a str,
    key: &'a str,
    tint: bool,
    name: &'a str,
}

/// The side rail: app controls on top (Back first, then the main action, then the rest), a gap,
/// then the round system buttons at the foot. `focus` = index of the focused item.
fn rail(g: &mut Gfx, items: &[RailItem], foot: &[RailItem], focus: Option<usize>, np: Option<&Pixmap>) -> Vec<(f32, f32)> {
    let cx = RAIL_X + RAIL_W / 2.0;
    let mut y = 76.0;
    let mut centres = vec![];
    let top_n = items.len() + np.is_some() as usize;
    let h = top_n as f32 * 66.0 + 14.0;
    g.glass(RAIL_X, y, RAIL_W, h, RAIL_W / 2.0);
    y += 7.0 + 33.0;
    if let Some(art) = np {
        // now playing: the album as a disc with its progress ring
        g.image(art, cx - 22.0, y - 22.0, 44.0, 44.0, 22.0, 1.0);
        g.ring(cx, y, 28.0, 4.0, 0x40ffffff);
        g.arc(cx, y, 28.0, -1.5708, -1.5708 + 6.2832 * 0.38, 4.0, 0xffffffff);
        y += 66.0;
    }
    for (i, it) in items.iter().enumerate() {
        let on = focus == Some(i);
        let r = if on { 29.0 } else { 26.0 };
        if on {
            g.circle(cx, y + 4.0, r + 3.0, 0x50000000);
            g.circle(cx, y, r, 0xffffffff);
        } else if it.tint {
            g.circle(cx, y, r, BLUE);
        } else {
            g.circle(cx, y, r, 0x1fffffff);
        }
        let c = if on { 0xff000000 } else { 0xffffffff };
        if it.glyph == "play" {
            tri(g, cx + 1.0, y, 20.0, c);
        } else if it.glyph == "back" {
            g.arrow(cx - 2.0, y, 22.0, c, "left");
        } else {
            g.glyph(it.glyph, cx, y, 28.0, c);
        }
        key(g, it.key, cx + 20.0, y + 20.0);
        centres.push((cx, y));
        if on {
            let w = g.fonts.width(F::Semi, 22.0, it.name) + 32.0;
            let tx = RAIL_X - 14.0 - w;
            g.shadow(tx, y - 20.0, w, 40.0, 20.0, 1.0);
            g.pill(tx, y - 20.0, w, 40.0, 20.0, 0xf0202024);
            g.text(F::Semi, 22.0, it.name, tx + w / 2.0, y + 8.0, 0xffffffff, Align::Center);
        }
        y += 66.0;
    }
    // the foot: round system buttons, their own group
    let mut fy = 768.0 - 32.0 - 31.0 - (foot.len() as f32 - 1.0) * 72.0;
    for it in foot {
        g.glass(cx - 31.0, fy - 31.0, 62.0, 62.0, 31.0);
        g.glyph(it.glyph, cx, fy, 28.0, 0xffffffff);
        centres.push((cx, fy));
        fy += 72.0;
    }
    centres
}

fn store(g: &mut Gfx, a: &str, marks: bool) {
    backdrop(g, &load(&format!("{a}/wall.jpg")));
    status(g);
    let x0 = 48.0;
    let right = RAIL_X - 22.0;
    // large title + a plain status line: no box around it
    g.text(F::Bold, 60.0, "Store", x0, 140.0, 0xffffffff, Align::Left);
    g.text(F::Med, 26.0, "2 updates · 10 apps installed", x0, 180.0, SEC, Align::Left);

    let rows: [(&str, &str, &str, &str, bool); 5] = [
        ("Moonlight", "Moonlight", "Play your PC games here", "Update", true),
        ("Kodi", "Kodi", "Films, shows and music", "Update", true),
        ("RetroArch", "RetroArch", "Classic consoles", "Open", false),
        ("PPSSPP", "PPSSPP", "PSP games", "Open", false),
        ("Gallery", "Gallery", "Your photos", "Open", false),
    ];
    let focus = 1;
    let mut y = 214.0;
    for (i, (icon, name, sub, act, upd)) in rows.iter().enumerate() {
        if i == 0 {
            g.text(F::Semi, 22.0, "UPDATES", x0, y + 26.0, TER, Align::Left);
            y += 40.0;
        }
        if i == 2 {
            y += 18.0;
            g.text(F::Semi, 22.0, "INSTALLED", x0, y + 26.0, TER, Align::Left);
            y += 40.0;
        }
        let h = 88.0;
        let on = i == focus;
        let isz = if on { 70.0 } else { 60.0 };
        if on {
            // focus = glass: the row lifts into a lens, slightly bigger, with a soft shadow
            g.shadow(x0 - 20.0, y - 4.0, right - x0 + 40.0, h + 8.0, 30.0, 1.4);
            g.glass(x0 - 20.0, y - 4.0, right - x0 + 40.0, h + 8.0, 30.0);
        }
        let ic = load(&format!("{a}/icons/{icon}.png"));
        g.image(&ic, x0 + (70.0 - isz) / 2.0, y + (h - isz) / 2.0, isz, isz, isz * 0.225, 1.0);
        let tx = x0 + 90.0;
        g.text(F::Semi, if on { 34.0 } else { 32.0 }, name, tx, y + 40.0, 0xffffffff, Align::Left);
        g.text(F::Med, 24.0, sub, tx, y + 72.0, if on { 0xccffffff } else { SEC }, Align::Left);
        // the row's action: a small capsule control; the only tint is the focused row's Update
        let bw = g.fonts.width(F::Bold, 22.0, act) + 40.0;
        let bx = right - bw;
        let col = if on && *upd { BLUE } else { 0x26ffffff };
        g.pill(bx, y + h / 2.0 - 22.0, bw, 44.0, 22.0, col);
        g.text(F::Bold, 22.0, act, bx + bw / 2.0, y + h / 2.0 + 8.0, 0xffffffff, Align::Center);
        y += h + 6.0;
    }
    let items = [
        RailItem { glyph: "back", key: "B", tint: false, name: "Back" },
        RailItem { glyph: "down", key: "A", tint: false, name: "Update" },
        RailItem { glyph: "search", key: "X", tint: false, name: "Search" },
        RailItem { glyph: "sliders", key: "Y", tint: false, name: "Sort" },
    ];
    let foot = [RailItem { glyph: "house", key: "", tint: false, name: "Home" }];
    let c = rail(g, &items, &foot, None, None);
    // markers
    mark(g, marks, 1, c[0].0 - 46.0, c[0].1 - 26.0);
    mark(g, marks, 2, 300.0, 120.0);
    mark(g, marks, 3, x0 - 20.0, 346.0);
    mark(g, marks, 4, right - 130.0, 380.0);
    mark(g, marks, 5, 196.0, 480.0);
}

fn music(g: &mut Gfx, a: &str, marks: bool) {
    let art = |f: &str| load(&format!("{a}/art/{f}.jpg"));
    let (jatt, smd) = (art("0633853a"), art("09ae8dc4"));
    backdrop(g, &load(&format!("{a}/wall.jpg")));
    status(g);
    let right = RAIL_X - 22.0;
    g.text(F::Bold, 44.0, "Music", 48.0, 116.0, 0xffffffff, Align::Left);
    // three columns, like the iPod's menus laid side by side; thin dividers, not cards
    let (c1, c2, c3) = (40.0f32, 300.0f32, 590.0f32);
    for x in [c2 - 14.0, c3 - 14.0] {
        g.rect(x, 150.0, 1.5, 590.0, 0x26ffffff);
    }
    let hdr = |g: &mut Gfx, s: &str, x: f32| g.text(F::Semi, 20.0, s, x + 8.0, 168.0, TER, Align::Left);
    hdr(g, "ARTISTS", c1);
    hdr(g, "ALBUMS", c2);
    hdr(g, "SONGS", c3);
    let artists = ["A. R. Rahman", "Arijit Singh", "Diljit Dosanjh", "Ilaiyaraaja", "Sidhu Moose Wala", "Thaman S", "Yuvan Shankar Raja"];
    for (i, n) in artists.iter().enumerate() {
        let y = 186.0 + i as f32 * 62.0;
        if i == 4 {
            // the path you took stays faintly lit
            g.pill(c1 - 4.0, y, c2 - c1 - 22.0, 54.0, 27.0, 0x1fffffff);
        }
        g.text(F::Semi, 26.0, n, c1 + 14.0, y + 36.0, if i == 4 { 0xffffffff } else { 0xccffffff }, Align::Left);
    }
    let albums: [(&Pixmap, &str, &str); 2] = [(&jatt, "Jatt Mehkma (Remix)", "Single · 2021"), (&smd, "Something Different", "Single · 2019")];
    for (i, (img, t, s)) in albums.iter().enumerate() {
        let y = 186.0 + i as f32 * 92.0;
        if i == 0 {
            g.pill(c2 - 4.0, y - 4.0, c3 - c2 - 24.0, 88.0, 22.0, 0x1fffffff);
        }
        g.image(img, c2 + 6.0, y + 4.0, 72.0, 72.0, 12.0, 1.0);
        let t = g.fonts.fit(F::Semi, 23.0, t, c3 - c2 - 130.0);
        g.text(F::Semi, 23.0, &t, c2 + 92.0, y + 36.0, 0xffffffff, Align::Left);
        g.text(F::Med, 20.0, s, c2 + 92.0, y + 64.0, SEC, Align::Left);
    }
    // songs column: the album art on top, then the songs
    g.shadow(c3 + 8.0, 186.0, 170.0, 170.0, 16.0, 1.0);
    g.image(&jatt, c3 + 8.0, 186.0, 170.0, 170.0, 16.0, 1.0);
    g.text(F::Bold, 26.0, "Jatt Mehkma", c3 + 8.0, 392.0, 0xffffffff, Align::Left);
    g.text(F::Med, 21.0, "Sidhu Moose Wala · 3 songs", c3 + 8.0, 422.0, SEC, Align::Left);
    let songs = [("1", "Jatt Mehkma (Remix)", "3:41"), ("2", "Jatt Mehkma", "3:22"), ("3", "Jatt Mehkma (Slowed)", "4:05")];
    for (i, (n, t, d)) in songs.iter().enumerate() {
        let y = 446.0 + i as f32 * 62.0;
        if i == 0 {
            g.pill(c3 - 4.0, y, right - c3 + 4.0, 56.0, 28.0, 0x1fffffff);
        }
        g.text(F::Med, 22.0, n, c3 + 14.0, y + 36.0, TER, Align::Left);
        let t = g.fonts.fit(F::Semi, 23.0, t, right - c3 - 130.0);
        g.text(F::Semi, 23.0, &t, c3 + 44.0, y + 36.0, 0xffffffff, Align::Left);
        g.text(F::Med, 21.0, d, right - 14.0, y + 36.0, SEC, Align::Right);
    }
    let items = [
        RailItem { glyph: "back", key: "B", tint: false, name: "Back" },
        RailItem { glyph: "play", key: "A", tint: true, name: "Play" },
        RailItem { glyph: "shuffle", key: "X", tint: false, name: "Shuffle Album" },
        RailItem { glyph: "search", key: "Y", tint: false, name: "Search" },
    ];
    let foot = [RailItem { glyph: "gear", key: "", tint: false, name: "Settings" }, RailItem { glyph: "power", key: "", tint: false, name: "Power" }];
    let c = rail(g, &items, &foot, Some(2), Some(&smd));
    mark(g, marks, 6, c[0].0 - 44.0, 70.0);
    mark(g, marks, 7, c2 - 14.0, 640.0);
    mark(g, marks, 8, c3 + 8.0, 190.0);
    mark(g, marks, 9, c1 + 236.0, 186.0 + 4.0 * 62.0 - 6.0);
    mark(g, marks, 10, c[2].0 - 44.0, c[2].1 + 22.0);
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let marks = a.get(5).map(|s| s != "plain").unwrap_or(true);
    gfx::set_look("liquid");
    let mut g = Gfx::new(Fonts::load(&a[1]));
    store(&mut g, &a[2], marks);
    save(&g, &a[3]);
    let mut g = Gfx::new(Fonts::load(&a[1]));
    music(&mut g, &a[2], marks);
    save(&g, &a[4]);
}
