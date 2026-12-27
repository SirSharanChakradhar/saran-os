//! Album Alive: a Home screen that takes its colour from the song playing.
//!
//! Sizes are the iPhone's at the same real size (1 iOS point ≈ 2.5 px on the Brick):
//! two small widgets (391 px) over a row of four apps (151 px, 30 px names), on a
//! four-column grid 829 px wide. Behind them, soft clouds in the cover's own colours,
//! made once per song. Page 2 is the App Library (Right off the edge), as before.
use crate::{App, Rect4, Zone};
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use saranpod_ui::widgets as wd;
use std::sync::Mutex;
use tiny_skia::Pixmap;

const M: f32 = 97.0; // side margin
const WY: f32 = 76.0; // widgets' top
const WS: f32 = 391.0; // small widget
const WGAP: f32 = 47.0;
const WR: f32 = 55.0; // widget corner
const IY: f32 = 530.0; // app row's top
const IS: f32 = 151.0; // app icon
const IR: f32 = 34.0; // icon corner
const PITCH: f32 = 226.0;
const LIFT: f32 = 1.06; // a focused item grows this much

/// The four apps in the row: Home's pinned apps first, then Saran's own.
pub fn apps(cfg: &crate::Cfg) -> Vec<String> {
    let mut v: Vec<String> = cfg.pins.iter().take(4).cloned().collect();
    for d in ["app:gallery", "app:homeapp", "app:notes", "app:panchang", "app:weather", "app:calc"] {
        if v.len() >= 4 {
            break;
        }
        if !v.iter().any(|p| p == d) {
            v.push(d.to_string());
        }
    }
    v
}

/// Where everything sits, for moving focus: the music widget, the Panchang widget, the apps.
pub fn targets(app: &App) -> Vec<(Zone, usize, Rect4)> {
    let mut t = vec![(Zone::Music, 0, (M, WY, WS, WS)), (Zone::Pin, 0, (M + WS + WGAP, WY, WS, WS))];
    for k in 0..apps(&app.cfg).len() {
        t.push((Zone::Grid, k, (M + k as f32 * PITCH, IY, IS, IS)));
    }
    t
}

fn focused(app: &App, z: Zone, i: usize) -> bool {
    app.zone == z
        && match z {
            Zone::Pin => app.pin_sel == i,
            Zone::Grid => app.grid_sel == i,
            _ => true,
        }
}

/// A rect grown about its centre when focused.
fn lift(x: f32, y: f32, w: f32, h: f32, on: bool) -> (f32, f32, f32, f32) {
    if !on {
        return (x, y, w, h);
    }
    let (nw, nh) = (w * LIFT, h * LIFT);
    (x - (nw - w) / 2.0, y - (nh - h) / 2.0, nw, nh)
}

// ---- the clouds behind everything, made once per song

static CLOUDS: Mutex<Option<(String, Pixmap)>> = Mutex::new(None);

/// Three colours from the cover: its top-left, centre and bottom-right, made a little richer.
fn palette(art: Option<&Pixmap>) -> [u32; 3] {
    let Some(img) = art else { return [0xff3a2a6a, 0xff1d3c74, 0xff5a2f86] };
    let (w, h) = (img.width() as usize, img.height() as usize);
    let region = |x0: usize, y0: usize| {
        let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
        for y in (y0..(y0 + h / 3).min(h)).step_by(3) {
            for x in (x0..(x0 + w / 3).min(w)).step_by(3) {
                let p = img.pixels()[y * w + x];
                r += p.red() as u32;
                g += p.green() as u32;
                b += p.blue() as u32;
                n += 1;
            }
        }
        let n = n.max(1);
        rich(r / n, g / n, b / n)
    };
    [region(0, 0), region(w / 3, h / 3), region(2 * w / 3, 2 * h / 3)]
}

/// Push a colour away from grey and keep it from being too dark or too bright to glow.
fn rich(r: u32, g: u32, b: u32) -> u32 {
    let (r, g, b) = (r as f32, g as f32, b as f32);
    let m = (r + g + b) / 3.0;
    let s = |v: f32| (m + (v - m) * 1.5).clamp(0.0, 255.0);
    let (r, g, b) = (s(r), s(g), s(b));
    let l = (r + g + b) / 3.0;
    let k = if l < 60.0 { 60.0 / l.max(1.0) } else if l > 150.0 { 150.0 / l } else { 1.0 };
    let c = |v: f32| (v * k).clamp(0.0, 255.0) as u32;
    0xff000000 | c(r) << 16 | c(g) << 8 | c(b)
}

/// The cloud picture: a dark base with three soft glows, darker towards the bottom so white
/// names stay readable.
fn make_clouds(cols: [u32; 3]) -> Pixmap {
    // worked out at a quarter size, then scaled up (soft anyway)
    let (sw, sh) = (W / 4, H / 4);
    let mut small = Pixmap::new(sw, sh).expect("pixmap");
    let blobs = [(0.17f32, 0.18f32, 0.42f32, cols[0]), (0.82, 0.24, 0.40, cols[2]), (0.52, 0.86, 0.46, cols[1])];
    let data = small.data_mut();
    for y in 0..sh as usize {
        for x in 0..sw as usize {
            let (fx, fy) = (x as f32 / sw as f32, y as f32 / sh as f32);
            let (mut r, mut g, mut b) = (7.0f32, 6.0f32, 11.0f32);
            for &(cx, cy, rad, c) in &blobs {
                let dx = (fx - cx) * 1.33;
                let dy = fy - cy;
                let k = (-(dx * dx + dy * dy) / (rad * rad)).exp() * 0.85;
                r += ((c >> 16) & 255) as f32 * k;
                g += ((c >> 8) & 255) as f32 * k;
                b += (c & 255) as f32 * k;
            }
            let shade = 1.0 - 0.45 * fy * fy; // the bottom a little darker
            let i = (y * sw as usize + x) * 4;
            data[i] = (r * shade).min(255.0) as u8;
            data[i + 1] = (g * shade).min(255.0) as u8;
            data[i + 2] = (b * shade).min(255.0) as u8;
            data[i + 3] = 255;
        }
    }
    let mut full = Pixmap::new(W, H).expect("pixmap");
    full.draw_pixmap(0, 0, small.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_scale(4.0, 4.0), None);
    full
}

fn backdrop(g: &mut Gfx, app: &App) {
    let key = app.music.song.as_ref().map(|s| format!("{}\t{}\t{}", s.title, s.artist, app.art.is_some())).unwrap_or_default();
    let mut c = CLOUDS.lock().unwrap();
    if c.as_ref().map(|x| &x.0) != Some(&key) {
        let art = app.art.as_ref().filter(|_| app.music.song.is_some());
        *c = Some((key, make_clouds(palette(art))));
    }
    if let Some((_, px)) = c.as_ref() {
        g.px.data_mut().copy_from_slice(px.data());
    }
}

// ---- drawing

pub fn draw(g: &mut Gfx, app: &mut App) {
    backdrop(g, app);
    wd::status_bar(g, &app.sys, M, W as f32 - M, true);
    music_widget(g, app);
    panchang_widget(g, app);
    for (k, launch) in apps(&app.cfg).iter().enumerate() {
        let on = focused(app, Zone::Grid, k);
        let (x, y, w, h) = lift(M + k as f32 * PITCH, IY, IS, IS, on);
        g.shadow(x, y, w, h, IR, if on { 0.9 } else { 0.5 });
        g.pill_gradient(x, y, w, h, IR, 0xff3c3a46, 0xff1b1a21);
        if on {
            g.focus_card(x, y, w, h, IR);
        }
        let s = w * 0.69;
        match launch.strip_prefix("app:") {
            Some(key) => crate::draw_app_icon(g, app, "stock", key, x + (w - s) / 2.0, y + (h - s) / 2.0, s),
            None => crate::draw_app_icon(g, app, "app", &crate::pak_name(launch), x + (w - s) / 2.0, y + (h - s) / 2.0, s),
        }
        let name = g.fit(F::Semi, 30.0, &crate::dock_name(launch), PITCH - 12.0);
        g.text(F::Semi, 30.0, &name, M + k as f32 * PITCH + IS / 2.0, IY + IS + 38.0, 0xffffffff, Align::Center);
    }
    // page 1 of 2: the App Library is page 2
    for i in 0..2 {
        let cx = W as f32 / 2.0 - 13.0 + i as f32 * 26.0;
        g.circle(cx, 750.0, 6.0, if i == 0 { 0xffffffff } else { 0x66ffffff });
    }
}

fn music_widget(g: &mut Gfx, app: &mut App) {
    let on = focused(app, Zone::Music, 0);
    let (x, y, w, h) = lift(M, WY, WS, WS, on);
    let k = w / WS; // everything inside grows with the widget
    let pad = 40.0 * k;
    let song = app.music.song.clone();
    let art = app.art.clone().filter(|_| song.is_some());
    let base = art.as_ref().map(gfx::avg_color).unwrap_or(0xff2a2440);
    g.shadow(x, y, w, h, WR, if on { 1.0 } else { 0.6 });
    g.pill_gradient(x, y, w, h, WR, gfx::shade(rich((base >> 16) & 255, (base >> 8) & 255, base & 255), 0.75), 0xff1e1520);
    if on {
        g.focus_card(x, y, w, h, WR);
    }
    let cs = 170.0 * k;
    match art.as_ref() {
        Some(img) => {
            g.shadow(x + pad, y + pad, cs, cs, 24.0 * k, 0.6);
            g.image(img, x + pad, y + pad, cs, cs, 24.0 * k, 1.0);
        }
        None => {
            g.pill(x + pad, y + pad, cs, cs, 24.0 * k, 0x26ffffff);
            g.note(x + pad + cs / 2.0, y + pad + cs / 2.0, 70.0 * k, 0xccffffff);
        }
    }
    // three little level bars, top right: they move while the song plays
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0) as f32 / 1000.0;
    let accent = gfx::shade(palette(art.as_ref())[0], 1.6) | 0xff000000;
    for i in 0..3 * song.is_some() as usize {
        let lvl = if app.music.playing { 0.35 + 0.65 * ((t * (2.1 + i as f32 * 0.7) + i as f32 * 1.7).sin() * 0.5 + 0.5) } else { 0.3 };
        let bh = 44.0 * k * lvl;
        let bx = x + w - pad - 34.0 * k + i as f32 * 13.0 * k;
        g.pill(bx, y + pad + 44.0 * k - bh, 8.0 * k, bh, 4.0 * k, accent);
    }
    let (title, artist) = match song.as_ref() {
        Some(s) => (s.title.clone(), s.artist.clone()),
        None => ("Not Playing".to_string(), "Press A for Music".to_string()),
    };
    let tw = w - 2.0 * pad;
    let title = g.fit(F::Bold, 40.0 * k, &title, tw);
    let artist = g.fit(F::Med, 32.0 * k, &artist, tw);
    g.text(F::Bold, 40.0 * k, &title, x + pad, y + h - pad - 50.0 * k, 0xffffffff, Align::Left);
    g.text(F::Med, 32.0 * k, &artist, x + pad, y + h - pad - 8.0 * k, 0xb3ffffff, Align::Left);
    g.text(F::Semi, 30.0, "Music", M + WS / 2.0, WY + WS + 40.0, 0xffffffff, Align::Center);
}

fn panchang_widget(g: &mut Gfx, app: &mut App) {
    let on = focused(app, Zone::Pin, 0);
    let (x, y, w, h) = lift(M + WS + WGAP, WY, WS, WS, on);
    let k = w / WS;
    let pad = 40.0 * k;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let off = crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0);
    let place = std::fs::read_to_string(saranpod_ui::conf::cache(saranpod_ui::conf::PLACE)).ok().and_then(|t| {
        let c = t.lines().find_map(|l| l.strip_prefix("coords="))?.to_string();
        let (a, b) = c.split_once(',')?;
        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    });
    let d = crate::panchang::compute(now, off, place);
    g.shadow(x, y, w, h, WR, if on { 1.0 } else { 0.6 });
    g.pill_gradient(x, y, w, h, WR, 0xff0e1640, 0xff2a2356);
    if on {
        g.focus_card(x, y, w, h, WR);
    }
    moon(g, x + pad + 75.0 * k, y + pad + 75.0 * k, 68.0 * k, d.lit, d.waxing, place.map(|p: (f64, f64)| p.0 < 0.0).unwrap_or(false));
    let at = |t: i64| {
        let l = t + off;
        let (hh, mm) = ((l / 3600).rem_euclid(24), (l / 60).rem_euclid(60));
        format!("{}:{:02}{}", if hh % 12 == 0 { 12 } else { hh % 12 }, mm, if hh < 12 { " am" } else { " pm" })
    };
    let pk = if d.paksha.starts_with("Krishna") { "Krishna" } else { "Shukla" };
    let tithi = if d.tithi.0 == "Purnima" || d.tithi.0 == "Amavasya" { d.tithi.0.clone() } else { format!("{pk} {}", d.tithi.0) };
    let tw = w - 2.0 * pad;
    // a long name gets smaller before it is cut
    let mut ts = 40.0 * k;
    while ts > 32.0 * k && g.fonts.width(F::Bold, ts, &tithi) > tw {
        ts -= 1.0;
    }
    let tithi = g.fit(F::Bold, ts, &tithi, tw);
    g.text(F::Bold, ts, &tithi, x + pad, y + h - pad - 50.0 * k, 0xffffffff, Align::Left);
    // Rahu Kalam while it is still ahead today, else the nakshatra
    let line = match d.kalam.iter().find(|q| q.0 == "Rahu Kalam" && q.2 > now) {
        Some(r) => format!("Rahu {} – {}", at(r.1), at(r.2)),
        None => d.nakshatra.0.clone(),
    };
    let line = g.fit(F::Semi, 30.0 * k, &line, tw);
    g.text(F::Semi, 30.0 * k, &line, x + pad, y + h - pad - 8.0 * k, 0xffffb35c, Align::Left);
    g.text(F::Semi, 30.0, "Panchang", M + WS + WGAP + WS / 2.0, WY + WS + 40.0, 0xffffffff, Align::Center);
}

/// The moon as it looks tonight: lit fraction and side (flipped south of the equator).
fn moon(g: &mut Gfx, cx: f32, cy: f32, r: f32, lit: f32, waxing: bool, south: bool) {
    g.circle(cx, cy, r, 0x1fffffff);
    // the lit side: right when waxing (north), mirrored in the south
    let right = waxing != south;
    let s = if right { 1.0 } else { -1.0 };
    // terminator: an ellipse whose half-width goes from r (new) through 0 (half) to r (full)
    let tx = r * (1.0 - 2.0 * lit).abs();
    let gib = lit > 0.5;
    let mut pts = Vec::with_capacity(64);
    for i in 0..=32 {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 32.0;
        pts.push((cx + s * r * a.cos(), cy + r * a.sin())); // the lit limb, top to bottom
    }
    for i in 0..=32 {
        let a = std::f32::consts::FRAC_PI_2 - std::f32::consts::PI * i as f32 / 32.0;
        let ex = tx * a.cos() * if gib { -s } else { s };
        pts.push((cx + ex, cy + r * a.sin())); // the terminator, bottom to top
    }
    g.polygon(&pts, 0xfffbf4de);
}
