//! Album Alive: a Home screen that takes its colour from the song playing.
//!
//! Three small widgets over two rows of six apps, sized in saranpod_ui::design. Behind them, soft clouds in the cover's own colours,
//! made once per song. Page 2 is the App Library (Right off the edge), as before.
use saranpod_ui::design::color;
use crate::{App, Rect4, Zone};
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use saranpod_ui::widgets as wd;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

// Sizes come from saranpod_ui::design, the one place every grid takes them from.
use saranpod_ui::design::{self, COLS, ICON as IS, MARGIN as M, NAME, TITLE, WIDGET as WS};
const SUB: f32 = NAME; // a widget's second line
const WY: f32 = 84.0; // widgets' top
const IY: f32 = WY + WS + 34.0; // first app row's top (the widgets have no names)
const BASE: f32 = 391.0; // the widget size its insides were laid out at
const LIFT_MS: f32 = 140.0;
const FADE_MS: f32 = 1200.0; // clouds crossfade when the song changes
const DRIFT: (f32, f32) = (32.0, 24.0); // how far the clouds wander (they are made this much bigger)
const FRAME: Duration = Duration::from_millis(90); // drifting: about 11 frames a second

/// What moves: the focus lift, the clouds' crossfade and drift.
struct Anim {
    key: (u8, usize),
    prev: (u8, usize),
    since: Instant,
    fade: Option<(Pixmap, Instant)>,
    start: Instant,
    last: Instant,
    /// 0 = the wallpaper (nothing playing), 1 = the song's colours; eased between
    mix: f32,
    mix_at: Instant,
    /// the minute last drawn (the clock icon moves once a minute)
    drawn_min: u64,
}

fn minute_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 60).unwrap_or(0)
}

/// The gear's turn when focus reaches Settings: once, then still (no idle loops).
const GEAR_MS: f32 = 600.0;

/// Icons drawn fresh every frame over the saved layer: they move.
/// None now: Clock and Settings use their normal icons again (user, 28 Dec).
const LIVE: [&str; 0] = [];
static ANIM: Mutex<Option<Anim>> = Mutex::new(None);

fn zkey(z: Zone) -> u8 {
    match z {
        Zone::Music => 0,
        Zone::Pin => 1,
        Zone::Grid => 2,
        _ => 9,
    }
}

/// Something is moving: the main loop draws again soon.
pub fn busy(app: &App) -> bool {
    if app.cfg.layout != 1 {
        return false;
    }
    let a = ANIM.lock().unwrap();
    let Some(a) = a.as_ref() else { return false };
    let target = if app.music.playing { 1.0 } else { 0.0 };
    let shown = apps(&app.cfg);
    let gear_on = app.zone == Zone::Grid && shown.get(app.grid_sel).is_some_and(|p| p == "app:settings");
    a.since.elapsed().as_millis() < LIFT_MS as u128 + 120 // past the end, so the settled frame is drawn
        || a.fade.is_some()
        || a.mix != target
        || (app.music.playing && a.last.elapsed() >= FRAME)
        || (gear_on && !LIVE.is_empty() && a.since.elapsed() < Duration::from_millis(GEAR_MS as u64 + 120)) // its one turn
        || (shown.iter().any(|p| LIVE.contains(&"app:clockapp") && p == "app:clockapp") && minute_now() != a.drawn_min) // the clock's minute hand
}

/// The twelve apps: Home's pinned apps first, then Saran's own.
pub fn apps(cfg: &crate::Cfg) -> Vec<String> {
    // edited on Home (edit mode): exactly that order, then Settings
    if !cfg.home_apps.is_empty() {
        let mut v: Vec<String> = cfg.home_apps.iter().filter(|p| *p != "app:settings").take(2 * COLS - 1).cloned().collect();
        v.push("app:settings".to_string());
        return v;
    }
    let mut v: Vec<String> = cfg.pins.iter().take(2 * COLS).cloned().collect();
    // Settings always takes the last place (as on iPhone, it is always on Home)
    v.retain(|p| p != "app:settings" && !p.strip_prefix("app:").is_some_and(|k| crate::CC_ONLY.contains(&k)));
    v.truncate(2 * COLS - 1);
    for d in ["app:gallery", "app:homeapp", "app:notes", "app:weather", "app:calc", "app:clockapp", "app:files", "app:storeapp", "app:batteryapp", "app:fitapp", "app:panchang", "app:calapp"] {
        if v.len() >= 2 * COLS - 1 {
            break;
        }
        if !v.iter().any(|p| p == d) {
            v.push(d.to_string());
        }
    }
    v.push("app:settings".to_string());
    v
}

/// Where everything sits, for moving focus: the music widget, the Panchang widget, the apps.
pub fn targets(app: &App) -> Vec<(Zone, usize, Rect4)> {
    let mut t = vec![(Zone::Music, 0, (M, WY, WS, WS)), (Zone::Pin, 0, (design::widget_x(1), WY, WS, WS)), (Zone::Pin, 1, (design::widget_x(2), WY, WS, WS))];
    for k in 0..apps(&app.cfg).len() {
        let (x, y) = design::cell(k, IY);
        t.push((Zone::Grid, k, (x, y, IS, IS)));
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

/// How far each item is lifted right now (0..1): the focused one rises, the one it left settles.
static LIFTS: Mutex<((u8, usize), (u8, usize), f32)> = Mutex::new(((9, 0), (9, 0), 1.0));

fn lift(key: (u8, usize)) -> f32 {
    let (cur, prev, e) = *LIFTS.lock().unwrap();
    if key == cur { e } else if key == prev { 1.0 - e } else { 0.0 }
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
    color::BLACK | c(r) << 16 | c(g) << 8 | c(b)
}

/// The cloud picture: a dark base with three soft glows, darker towards the bottom so white
/// names stay readable.
fn make_clouds(cols: [u32; 3]) -> Pixmap {
    // worked out at a quarter size, then scaled up (soft anyway)
    let (sw, sh) = ((W + 2 * DRIFT.0 as u32) / 4, (H + 2 * DRIFT.1 as u32) / 4);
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
    let mut full = Pixmap::new(sw * 4, sh * 4).expect("pixmap");
    full.draw_pixmap(0, 0, small.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_scale(4.0, 4.0), None);
    full
}

fn backdrop(g: &mut Gfx, app: &mut App) {
    let key = app.music.song.as_ref().map(|s| format!("{}\t{}\t{}", s.title, s.artist, app.art.is_some())).unwrap_or_default();
    let mut c = CLOUDS.lock().unwrap();
    let mut anim = ANIM.lock().unwrap();
    let target = if app.music.playing { 1.0 } else { 0.0 };
    let a = anim.get_or_insert_with(|| Anim { key: (9, 0), prev: (9, 0), since: Instant::now(), fade: None, start: Instant::now(), last: Instant::now(), mix: target, mix_at: Instant::now(), drawn_min: 0 });
    a.last = Instant::now();
    a.drawn_min = minute_now();
    // ease between the wallpaper and the song's colours
    let step = a.mix_at.elapsed().as_millis() as f32 / FADE_MS;
    a.mix_at = Instant::now();
    a.mix = if a.mix < target { (a.mix + step).min(target) } else { (a.mix - step).max(target) };
    let mix = a.mix;
    if c.as_ref().map(|x| &x.0) != Some(&key) {
        let art = app.art.as_ref().filter(|_| app.music.song.is_some());
        let old = c.take().map(|x| x.1);
        *c = Some((key, make_clouds(palette(art))));
        // the first picture comes straight in; a new song fades over the old one
        a.fade = old.map(|p| (p, Instant::now()));
    }
    if mix < 1.0 {
        let wp = crate::wallpaper(app, None);
        wd::backdrop(g, wp.as_deref(), app.theme.accent, 0x66000000);
    }
    if mix <= 0.0 {
        return;
    }
    let Some((_, px)) = c.as_ref() else { return };
    // the clouds wander slowly while the song plays (a slow figure of eight)
    let still = !app.music.playing;
    let t = a.start.elapsed().as_secs_f32();
    let (ox, oy) = if still { (DRIFT.0, DRIFT.1) } else { (DRIFT.0 * (1.0 + (t * 0.11).sin()), DRIFT.1 * (1.0 + (t * 0.07 + 1.3).sin())) };
    if mix >= 1.0 {
        copy_at(g, px, ox as usize, oy as usize);
    } else {
        blend_at(g, px, ox as usize, oy as usize, mix);
    }
    if let Some((old, at)) = a.fade.as_ref() {
        let e = at.elapsed().as_millis() as f32 / FADE_MS;
        if e >= 1.0 {
            a.fade = None;
        } else {
            blend_at(g, old, ox as usize, oy as usize, 1.0 - e);
        }
    }
}

/// Lay a see-through layer (premultiplied, the same size as the screen) over it: a plain
/// "over" per pixel, skipping the empty ones, many times quicker than a general draw.
fn over(g: &mut Gfx, layer: &Pixmap) {
    let (s, d) = (layer.data(), g.px.data_mut());
    for (sp, dp) in s.chunks_exact(4).zip(d.chunks_exact_mut(4)) {
        let a = sp[3] as u32;
        if a == 0 {
            continue;
        }
        if a == 255 {
            dp.copy_from_slice(sp);
            continue;
        }
        let k = 255 - a;
        for i in 0..4 {
            dp[i] = (sp[i] as u32 + (dp[i] as u32 * k + 127) / 255) as u8;
        }
    }
}

/// Copy a W×H window of a bigger picture, from (ox, oy), onto the screen.
fn copy_at(g: &mut Gfx, src: &Pixmap, ox: usize, oy: usize) {
    let (sw, row) = (src.width() as usize * 4, W as usize * 4);
    let (s, d) = (src.data(), g.px.data_mut());
    for y in 0..H as usize {
        let a = (y + oy) * sw + ox * 4;
        d[y * row..y * row + row].copy_from_slice(&s[a..a + row]);
    }
}

/// Lay a W×H window of the old picture over the screen at strength k (0..1).
fn blend_at(g: &mut Gfx, src: &Pixmap, ox: usize, oy: usize, k: f32) {
    let (sw, row) = (src.width() as usize * 4, W as usize * 4);
    let (s, d) = (src.data(), g.px.data_mut());
    let k = (k * 256.0) as u32;
    for y in 0..H as usize {
        let a = (y + oy) * sw + ox * 4;
        for i in 0..row {
            let (o, n) = (s[a + i] as u32, d[y * row + i] as u32);
            d[y * row + i] = ((o * k + n * (256 - k)) >> 8) as u8;
        }
    }
}

/// Note where focus is, and ease the lift between the item it left and the one it reached.
fn step_lift(app: &App) {
    let key = (zkey(app.zone), match app.zone {
        Zone::Pin => app.pin_sel,
        Zone::Grid => app.grid_sel,
        _ => 0,
    });
    let mut anim = ANIM.lock().unwrap();
    let Some(a) = anim.as_mut() else { return };
    if a.key != key {
        a.prev = a.key;
        a.key = key;
        a.since = Instant::now();
    }
    let x = (a.since.elapsed().as_millis() as f32 / LIFT_MS).min(1.0);
    let e = 1.0 - (1.0 - x) * (1.0 - x) * (1.0 - x); // ease-out
    *LIFTS.lock().unwrap() = (a.key, a.prev, e);
}

// ---- drawing

/// The widgets and apps, drawn once into a see-through layer and reused while only the clouds
/// move; drawn again when focus, the song or the minute changes.
static FG: Mutex<Option<(String, Pixmap)>> = Mutex::new(None);

pub fn draw(g: &mut Gfx, app: &mut App) {
    backdrop(g, app);
    step_lift(app);
    let minute = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 60).unwrap_or(0);
    let (cur, prev, e) = *LIFTS.lock().unwrap();
    let song = app.music.song.as_ref().map(|s| format!("{}\t{}", s.title, s.artist)).unwrap_or_default();
    let key = format!("{cur:?}{prev:?}{:.2}|{song}|{}|{minute}|{}|{}|{}{:?}", e, app.art.is_some(), app.cfg.pins.join(";"), app.cfg.home_apps.join(";"), app.home_edit, app.carry) + &app.cfg.home_widgets.join(",");
    let mut fg = FG.lock().unwrap();
    if fg.as_ref().map(|x| &x.0) != Some(&key) {
        // draw into an empty layer by lending it to the drawing code
        let mut layer = fg.take().map(|x| x.1).unwrap_or_else(|| Pixmap::new(W, H).expect("pixmap"));
        layer.fill(tiny_skia::Color::TRANSPARENT);
        std::mem::swap(&mut g.px, &mut layer);
        design::layer(|| foreground(g, app));
        std::mem::swap(&mut g.px, &mut layer);
        *fg = Some((key, layer));
    }
    if let Some((_, layer)) = fg.as_ref() {
        over(g, layer);
    }
    drop(fg);
    music_bars(g, app);
    live_icons(g, app);
    wd::status_bar(g, &app.sys, M, W as f32 - M, true);
}

fn foreground(g: &mut Gfx, app: &mut App) {
    home_dock(g, app);
    music_widget(g, app);
    for slot in 0..2 {
        let key = app.cfg.home_widgets[slot].clone();
        match key.as_str() {
            "panchang" => panchang_widget(g, app, slot + 1),
            "calendar" => calendar_widget(g, app, slot + 1),
            k => {
                // any other widget: the Widgets page's own drawing, in this box
                let (x, y, w, h) = design::lifted(design::widget_x(slot + 1), WY, WS, WS, lift((1, slot)));
                crate::draw_widget(g, app, k, x, y, w, h);
                if lift((1, slot)) > 0.5 {
                    design::focus(g, x, y, w, h, 0.0);
                }
            }
        }
    }
    for (k, launch) in apps(&app.cfg).iter().enumerate() {
        let on = focused(app, Zone::Grid, k);
        let (cx0, cy0) = design::cell(k, IY);
        let tint = tile_tint(app);
        let (x, y, w, _) = design::tile(g, cx0, cy0, IS, IS, tint, lift((2, k)));
        if !LIVE.contains(&launch.as_str()) {
            crate::draw_tile_art(g, app, launch, x, y, w);
        }
        design::name(g, &crate::dock_name(launch), cx0, cy0, IS, design::NAME_ROOM, on);
        // edit mode: a "−" on each app that can go (Settings stays), as on iPhone; the one
        // being moved has none (it is in your hand)
        if app.home_edit && launch != "app:settings" && app.carry != Some(k) {
            design::remove_mark(g, x + 2.0, y + 2.0);
        }
    }
    // page 1 of 2: the App Library is page 2
    for i in 0..2 {
        let cx = W as f32 / 2.0 - 13.0 + i as f32 * 26.0;
        g.circle(cx, 750.0, 6.0, if i == 0 { color::WHITE } else { 0x66ffffff });
    }
}

fn music_widget(g: &mut Gfx, app: &mut App) {
    let song = app.music.song.clone();
    let art = app.art.clone().filter(|_| song.is_some());
    let base = art.as_ref().map(gfx::avg_color).unwrap_or(0xff2a2440);
    let tint = (gfx::shade(rich((base >> 16) & 255, (base >> 8) & 255, base & 255), 0.6) & 0x00ffffff) | 0x8c000000;
    let (x, y, w, h) = design::tile(g, M, WY, WS, WS, tint, lift((0, 0)));
    let k = w / BASE; // everything inside follows the widget's size
    let pad = 40.0 * k;
    let cs = 170.0 * k;
    match art.as_ref() {
        Some(img) => {
            g.shadow(x + pad, y + pad, cs, cs, 24.0 * k, 0.6);
            g.image(img, x + pad, y + pad, cs, cs, 24.0 * k, 1.0);
        }
        None => {
            g.pill(x + pad, y + pad, cs, cs, 24.0 * k, color::FILL2);
            g.note(x + pad + cs / 2.0, y + pad + cs / 2.0, 70.0 * k, 0xccffffff);
        }
    }
    let (title, artist) = match song.as_ref() {
        Some(s) => (s.title.clone(), s.artist.clone()),
        None => ("Not Playing".to_string(), "Press A for Music".to_string()),
    };
    let tw = w - 2.0 * pad;
    let k2 = w / WS; // text grows with the lift only
    let title = g.fit(F::Bold, TITLE * k2, &title, tw);
    let artist = if song.is_some() { g.fit(F::Med, SUB * k2, &artist, tw) } else { first_fit(g, F::Med, SUB * k2, &[artist, "Press A".to_string()], tw) };
    g.text(F::Bold, TITLE * k2, &title, x + pad, y + h - pad - 36.0 * k2, color::WHITE, Align::Left);
    g.text(F::Med, SUB * k2, &artist, x + pad, y + h - pad - 4.0 * k2, 0xb3ffffff, Align::Left);
}

/// Clock's and Settings' icons, drawn over the saved layer: the clock keeps time, the gear
/// gives one short turn when focus reaches it.
fn live_icons(g: &mut Gfx, app: &mut App) {
    // how far into the gear's one turn we are (0..1), counted from when focus arrived
    let turn = ANIM.lock().unwrap().as_ref().map(|a| (a.since.elapsed().as_millis() as f32 / GEAR_MS).min(1.0)).unwrap_or(1.0);
    for (k, launch) in apps(&app.cfg).iter().enumerate() {
        if !LIVE.contains(&launch.as_str()) {
            continue;
        }
        let (cx0, cy0) = design::cell(k, IY);
        let (x, y, w, _) = design::lifted(cx0, cy0, IS, IS, lift((2, k)));
        let (ax, ay, s) = design::art(x, y, w);
        if launch == "app:clockapp" {
            let (h, m, _, _) = crate::time_at(None);
            design::clock_icon(g, ax, ay, s, h as u32, m as u32);
        } else {
            // focus arriving turns it by two teeth, easing out, then it rests
            let e = 1.0 - (1.0 - turn).powi(3);
            let spin = if focused(app, Zone::Grid, k) { e * std::f32::consts::TAU / 6.0 } else { 0.0 };
            design::settings_icon(g, ax, ay, s, spin);
        }
    }
}

/// Three little level bars, top right of the music widget: they move while the song plays
/// (drawn every frame, over the saved layer).
fn music_bars(g: &mut Gfx, app: &mut App) {
    let song = app.music.song.clone();
    let art = app.art.clone().filter(|_| song.is_some());
    let (x, y, w, _h) = design::lifted(M, WY, WS, WS, lift((0, 0)));
    let k = w / BASE;
    let pad = 40.0 * k;
    // three little level bars, top right: they move while the song plays
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0) as f32 / 1000.0;
    let accent = gfx::shade(palette(art.as_ref())[0], 1.6) | color::BLACK;
    for i in 0..3 * song.is_some() as usize {
        let lvl = if app.music.playing { 0.35 + 0.65 * ((t * (2.1 + i as f32 * 0.7) + i as f32 * 1.7).sin() * 0.5 + 0.5) } else { 0.3 };
        let bh = 44.0 * k * lvl;
        let bx = x + w - pad - 34.0 * k + i as f32 * 13.0 * k;
        g.pill(bx, y + pad + 44.0 * k - bh, 8.0 * k, bh, 4.0 * k, accent);
    }
}

fn panchang_widget(g: &mut Gfx, _app: &mut App, col: usize) {
    let (x, y, w, h) = design::tile(g, design::widget_x(col), WY, WS, WS, 0xa60e1640, lift((1, col - 1)));
    let k = w / BASE;
    let pad = 40.0 * k;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let off = crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0);
    let place = std::fs::read_to_string(saranpod_ui::conf::cache(saranpod_ui::conf::PLACE)).ok().and_then(|t| {
        let c = t.lines().find_map(|l| l.strip_prefix("coords="))?.to_string();
        let (a, b) = c.split_once(',')?;
        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    });
    let d = crate::panchang::compute(now, off, place);
    moon(g, x + pad + 75.0 * k, y + pad + 75.0 * k, 68.0 * k, d.lit, d.waxing, place.map(|p: (f64, f64)| p.0 < 0.0).unwrap_or(false));
    let at = |t: i64| {
        let l = t + off;
        let (hh, mm) = ((l / 3600).rem_euclid(24), (l / 60).rem_euclid(60));
        let h12 = if hh % 12 == 0 { 12 } else { hh % 12 };
        let ap = if hh < 12 { " am" } else { " pm" };
        if mm == 0 { format!("{h12}{ap}") } else { format!("{h12}:{mm:02}{ap}") }
    };
    let pk = if d.paksha.starts_with("Krishna") { "Krishna" } else { "Shukla" };
    let tithi = d.tithi.0.clone();
    // the fortnight as a small saffron word beside the moon (full and new moon need none)
    if tithi != "Purnima" && tithi != "Amavasya" {
        let k2 = w / WS;
        g.text(F::Bold, 22.0 * k2, &pk.to_uppercase(), x + w - pad, y + pad + 22.0 * k2, color::SAFFRON, Align::Right);
    }
    let tw = w - 2.0 * pad;
    // a long name gets smaller before it is cut
    let k2 = w / WS;
    let mut ts = TITLE * k2;
    while ts > SUB * k2 && g.fonts.width(F::Bold, ts, &tithi) > tw {
        ts -= 1.0;
    }
    let tithi = g.fit(F::Bold, ts, &tithi, tw);
    g.text(F::Bold, ts, &tithi, x + pad, y + h - pad - 36.0 * k2, color::WHITE, Align::Left);
    // Rahu Kalam while it is still ahead today, else the nakshatra
    // the longest wording that fits: "Rahu 6:36–8:12 am", then without am/pm
    let lines: Vec<String> = match d.kalam.iter().find(|q| q.0 == "Rahu Kalam" && q.2 > now) {
        Some(r) => {
            let (a, b) = (at(r.1), at(r.2));
            let bare = |t: &str| t.rsplit_once(' ').map(|x| x.0.to_string()).unwrap_or_else(|| t.to_string());
            match (a.rsplit_once(' '), b.rsplit_once(' ')) {
                (Some((a0, ha)), Some((_, hb))) if ha == hb => vec![format!("Rahu {a0}–{b}"), format!("Rahu {a0}–{}", bare(&b))],
                _ => vec![format!("Rahu {a} – {b}"), format!("Rahu {}–{}", bare(&a), bare(&b))],
            }
        }
        None => vec![d.nakshatra.0.clone()],
    };
    let line = first_fit(g, F::Semi, SUB * k2, &lines, tw);
    g.text(F::Semi, SUB * k2, &line, x + pad, y + h - pad - 4.0 * k2, 0xffffb35c, Align::Left);
}

/// Clear glass, or with Look › Tinted the song's own colour, for app tiles.
fn tile_tint(app: &App) -> u32 {
    if gfx::tinted() {
        let c = palette(app.art.as_ref().filter(|_| app.music.song.is_some()))[0];
        (c & 0x00ffffff) | 0x66000000
    } else {
        design::NONE
    }
}

fn calendar_widget(g: &mut Gfx, _app: &mut App, col: usize) {
    let (x, y, w, h) = design::tile(g, design::widget_x(col), WY, WS, WS, 0x40000000, lift((1, col - 1)));
    let k2 = w / WS;
    let pad = design::PAD * k2;
    let (wd, d, mo) = saranpod_ui::date();
    const DAYS: [&str; 7] = ["SUNDAY", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    g.text(F::Bold, SUB * k2, DAYS[wd.clamp(0, 6) as usize], x + pad, y + pad + 24.0 * k2, color::RED, Align::Left);
    g.text(F::Bold, 130.0 * k2, &d.to_string(), x + pad - 4.0 * k2, y + pad + 160.0 * k2, color::WHITE, Align::Left);
    g.text(F::Semi, SUB * k2, MONTHS[mo.clamp(0, 11) as usize], x + pad, y + h - pad - 4.0 * k2, color::TEXT2, Align::Left);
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

/// Home's dock, like every screen's: what the buttons do here. X shows Now Playing on the
/// playing music widget (Search everywhere else); Y opens the App Library; Control Centre
/// sits in the corner.
fn home_dock(g: &mut Gfx, app: &App) {
    if app.home_edit {
        // edit mode: the dock says what each button does now
        let carrying = app.carry.is_some();
        let items = [
            wd::RailItem { glyph: "txt:Done", key: "B", name: if carrying { "Put down" } else { "Done" }, tint: false },
            if app.zone == Zone::Pin {
                wd::RailItem { glyph: "txt:Swap", key: "A", name: "Change widget", tint: true }
            } else {
                wd::RailItem { glyph: if carrying { "txt:Drop" } else { "txt:Move" }, key: "A", name: if carrying { "Drop here" } else { "Move" }, tint: true }
            },
            wd::RailItem { glyph: "xmark", key: "X", name: "Remove", tint: false },
            wd::RailItem { glyph: "plus", key: "Y", name: "Add app", tint: false },
        ];
        // on a widget only Done and Change mean anything; on Music only Done
        let n = match app.zone {
            Zone::Pin => 2,
            Zone::Music => 1,
            _ => items.len(),
        };
        wd::home_dock(g, &items[..n]);
        return;
    }
    let on_song = app.zone == Zone::Music && app.music.song.is_some();
    let items = [
        wd::RailItem { glyph: "check", key: "A", name: "Open", tint: true },
        if on_song { wd::RailItem { glyph: "now", key: "X", name: "Now Playing", tint: false } } else { wd::RailItem { glyph: "search", key: "X", name: "Search", tint: false } },
        wd::RailItem { glyph: "apps", key: "Y", name: "App Library", tint: false },
    ];
    wd::home_dock(g, &items);
}

/// The first of `options` that fits `room` (the last one cut short if none does).
fn first_fit(g: &mut Gfx, f: F, size: f32, options: &[String], room: f32) -> String {
    for o in options {
        if g.fonts.width(f, size, o) <= room {
            return o.clone();
        }
    }
    g.fit(f, size, options.last().map(|s| s.as_str()).unwrap_or(""), room)
}

/// Widgets the 2nd and 3rd boxes on Home can show (edit mode: A on a box goes to the next).
pub const WIDGET_CHOICES: [&str; 9] = ["panchang", "calendar", "weather", "battery", "world", "analog", "notes", "clockapp", "storage"];

pub fn widget_name(k: &str) -> String {
    match k {
        "panchang" => "Panchang",
        "calendar" => "Calendar",
        "weather" => "Weather",
        "battery" => "Battery",
        "world" => "World Clock",
        "analog" => "Clock",
        "notes" => "Notes",
        "clockapp" => "Timer",
        "storage" => "Storage",
        _ => k,
    }
    .to_string()
}

/// The app a Home widget opens.
pub fn widget_app(k: &str) -> &'static str {
    match k {
        "calendar" => "calapp",
        "weather" => "weather",
        "battery" | "storage" => "batteryapp",
        "world" | "analog" | "clockapp" => "clockapp",
        "notes" => "notes",
        _ => "panchang",
    }
}
