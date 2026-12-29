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

/// An extra page holds four rows of apps and no widgets.
const MORE: usize = 4 * COLS;

/// The top of the first row of apps on the page shown.
fn top(cfg: &crate::Cfg) -> f32 {
    if cfg.page > 0 { IY - 2.0 * design::ROWH } else { IY }
}

/// The apps of the page shown that can be moved (page 1 has Settings after them).
pub fn page_apps(cfg: &mut crate::Cfg) -> &mut Vec<String> {
    match cfg.page {
        0 => &mut cfg.home_apps,
        p => &mut cfg.home_more[p - 1],
    }
}

/// Is the app on any page of Home?
pub fn on_any_page(cfg: &crate::Cfg, launch: &str) -> bool {
    launch == "app:settings" || cfg.home_apps.iter().chain(cfg.home_more.iter().flatten()).any(|p| p == launch)
}

fn has_room(cfg: &crate::Cfg, page: usize) -> bool {
    match page {
        0 => cfg.home_apps.len() < 2 * COLS - 1,
        p => cfg.home_more.get(p - 1).is_none_or(|v| v.len() < MORE),
    }
}

/// Put an app on the page shown, or on the next one with room (a new one at the end if they
/// are all full), and go there.
pub fn add_app(app: &mut App, launch: String) {
    let p = (app.cfg.page..).find(|p| has_room(&app.cfg, *p)).unwrap_or(0);
    if p > app.cfg.home_more.len() {
        app.cfg.home_more.push(vec![]);
    }
    app.cfg.page = p;
    let v = page_apps(&mut app.cfg);
    v.push(launch);
    app.grid_sel = v.len() - 1;
    app.zone = Zone::Grid;
}

/// Go to the page left (-1) or right (1) of this one. False if there is none that way.
/// An app being carried comes along; carried past the last page, it starts a new one.
pub fn turn_page(app: &mut App, d: i32) -> bool {
    let (from, to) = (app.cfg.page, app.cfg.page as i32 + d);
    if to < 0 {
        return app.carry.is_some();
    }
    let mut to = to as usize;
    let last = app.cfg.home_more.len();
    if let Some(c) = app.carry {
        let alone = from > 0 && app.cfg.home_more[from - 1].len() == 1;
        if (to > last && alone) || !has_room(&app.cfg, to) {
            return true; // nowhere to put it: it stays in your hand here
        }
        let x = page_apps(&mut app.cfg).remove(c);
        if to > last {
            app.cfg.home_more.push(vec![]);
        }
        if alone {
            app.cfg.home_more.remove(from - 1);
            to -= (d > 0) as usize;
        }
        app.cfg.page = to;
        let v = page_apps(&mut app.cfg);
        let at = if d > 0 { 0 } else { v.len() };
        v.insert(at, x);
        app.carry = Some(at);
        app.grid_sel = at;
    } else {
        if to > last {
            return false;
        }
        app.cfg.page = to;
        app.grid_sel = if d > 0 { 0 } else { (COLS - 1).min(apps(&app.cfg).len().saturating_sub(1)) };
    }
    app.zone = Zone::Grid;
    true
}

/// Take the app at `k` off the page shown; a page left empty goes too.
pub fn remove_app(app: &mut App, k: usize) -> String {
    let v = page_apps(&mut app.cfg);
    let gone = v.remove(k);
    if v.is_empty() && app.cfg.page > 0 {
        app.cfg.home_more.remove(app.cfg.page - 1);
        app.cfg.page -= 1;
    }
    app.grid_sel = k.min(apps(&app.cfg).len().saturating_sub(1));
    gone
}

/// The apps on the page shown. On page 1: Home's pinned apps first, then Saran's own, with
/// Settings last.
pub fn apps(cfg: &crate::Cfg) -> Vec<String> {
    if cfg.page > 0 {
        return cfg.home_more.get(cfg.page - 1).cloned().unwrap_or_default();
    }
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

// ---- the widget row: Music and two widgets, each small (1 cell) or big (2 cells), in the
// person's order. Three cells across: a widget that no longer fits waits off the row until
// another gets small again.

/// The row as saved (made from the old two-widget setting the first time).
pub fn row(cfg: &mut crate::Cfg) -> &mut Vec<(String, bool)> {
    if cfg.home_row.len() != 3 {
        cfg.home_row = vec![("music".into(), false), (cfg.home_widgets[0].clone(), false), (cfg.home_widgets[1].clone(), false)];
    }
    &mut cfg.home_row
}

fn row_of(cfg: &crate::Cfg) -> Vec<(String, bool)> {
    if cfg.home_row.len() == 3 {
        cfg.home_row.clone()
    } else {
        vec![("music".into(), false), (cfg.home_widgets[0].clone(), false), (cfg.home_widgets[1].clone(), false)]
    }
}

/// home_widgets follows the row (the widgets other than Music, in order).
pub fn sync_row(cfg: &mut crate::Cfg) {
    let w: Vec<String> = row(cfg).iter().filter(|x| x.0 != "music").map(|x| x.0.clone()).collect();
    if w.len() == 2 {
        cfg.home_widgets = [w[0].clone(), w[1].clone()];
    }
}

/// What the row shows: (place in the row, its zone, its zone index, x, width).
pub fn row_layout(cfg: &crate::Cfg) -> Vec<(usize, Zone, usize, f32, f32)> {
    let (mut col, mut pin, mut out) = (0usize, 0usize, vec![]);
    for (i, (k, big)) in row_of(cfg).iter().enumerate() {
        let (zone, zi) = if k == "music" { (Zone::Music, 0) } else { (Zone::Pin, pin) };
        if k != "music" {
            pin += 1;
        }
        let cells = if *big { 2 } else { 1 };
        if col + cells <= 3 {
            let w = WS * cells as f32 + design::WGAP * (cells as f32 - 1.0);
            out.push((i, zone, zi, design::widget_x(col), w));
            col += cells;
        }
    }
    out
}

/// The focused widget's place in the row.
pub fn focused_row(app: &App) -> usize {
    let lay = row_layout(&app.cfg);
    lay.iter().find(|p| p.1 == app.zone && (app.zone == Zone::Music || p.2 == app.pin_sel)).map(|p| p.0).unwrap_or(0)
}

/// Edit mode, a widget picked up: ← → swap it with its neighbour; focus stays on it.
pub fn move_widget(app: &mut App, dx: i32) {
    let r = focused_row(app);
    let to = r as i32 + dx.signum();
    if !(0..3).contains(&to) {
        return;
    }
    row(&mut app.cfg).swap(r, to as usize);
    sync_row(&mut app.cfg);
    // focus follows the widget to its new place
    let k = app.cfg.home_row[to as usize].0.clone();
    if k == "music" {
        app.zone = Zone::Music;
    } else {
        app.zone = Zone::Pin;
        app.pin_sel = app.cfg.home_row.iter().filter(|x| x.0 != "music").position(|x| x.0 == k).unwrap_or(0);
    }
}

/// Where everything sits, for moving focus: the widget row, then the apps.
pub fn targets(app: &App) -> Vec<(Zone, usize, Rect4)> {
    let mut t: Vec<(Zone, usize, Rect4)> = row_layout(&app.cfg).into_iter().filter(|_| app.cfg.page == 0).map(|(_, z, i, x, w)| (z, i, (x, WY, w, WS))).collect();
    for k in 0..apps(&app.cfg).len() {
        let (x, y) = design::cell(k, top(&app.cfg));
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

/// How white the clouds' darkest part is in light mode (0..255).
const PALE: f32 = 158.0;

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
            if saranpod_ui::mode::light() {
                // light mode: the same colours as a pale wash, so cards, icons and names match
                let pale = |v: f32| (PALE + (1.0 - PALE / 255.0) * v.min(255.0) * 1.15).min(255.0) as u8;
                (data[i], data[i + 1], data[i + 2], data[i + 3]) = (pale(r), pale(g), pale(b), 255);
                continue;
            }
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
    let key = format!("{key}\t{}", saranpod_ui::mode::light());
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
        wd::home_backdrop(g, wp.as_deref(), app.theme.accent);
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

/// The wallpaper with the glass of every widget and app on it, drawn once: real glass (it bends
/// what is behind it) takes long, and nothing about it changes while focus moves.
static PLATES: Mutex<Option<(String, Pixmap)>> = Mutex::new(None);

/// Real glass, when what is behind it stands still. False while a song's colours drift: glass
/// is then painted into the layer.
fn plates(g: &mut Gfx, app: &App) -> bool {
    if gfx::noir() || ANIM.lock().unwrap().as_ref().is_none_or(|a| a.mix > 0.0) {
        return false;
    }
    let mut boxes: Vec<(f32, f32, f32, f32)> = if app.cfg.page == 0 { row_layout(&app.cfg).into_iter().map(|l| (l.3, WY, l.4, WS)).collect() } else { vec![] };
    boxes.extend((0..apps(&app.cfg).len()).map(|k| design::cell(k, top(&app.cfg))).map(|(x, y)| (x, y, IS, IS)));
    // which picture it is: one pixel in 61
    let word = g.px.data().chunks_exact(4).step_by(61).fold(0xcbf2_9ce4_8422_2325u64, |k, p| (k ^ u32::from_le_bytes([p[0], p[1], p[2], p[3]]) as u64).wrapping_mul(0x0100_0000_01b3));
    let key = format!("{word}{boxes:?}{}{}{:?}", gfx::look(), saranpod_ui::mode::key(), gfx::shape_steps());
    let mut p = PLATES.lock().unwrap();
    match p.as_ref() {
        Some((k, px)) if *k == key => g.px.data_mut().copy_from_slice(px.data()),
        _ => {
            for (x, y, w, h) in boxes {
                design::glass(g, x, y, w, h, 0.0, design::NONE);
            }
            *p = Some((key, g.px.clone()));
        }
    }
    true
}

pub fn draw(g: &mut Gfx, app: &mut App) {
    backdrop(g, app);
    let on_plates = plates(g, app);
    step_lift(app);
    let minute = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 60).unwrap_or(0);
    let (cur, prev, e) = *LIFTS.lock().unwrap();
    let song = app.music.song.as_ref().map(|s| format!("{}\t{}\t{}{}", s.title, s.artist, s.starred, s.plays)).unwrap_or_default();
    let key = format!("{on_plates}{cur:?}{prev:?}{:.2}|{song}|{}|{minute}|{}|{}|{}{:?}", e, app.art.is_some(), app.cfg.pins.join(";"), app.cfg.home_apps.join(";"), app.home_edit, app.carry) + &format!("{}{:?}{}{}{:?}", saranpod_ui::mode::look_behind(&g.px) ^ saranpod_ui::mode::key() as u64, app.cfg.home_row, app.wcarry, app.cfg.page, app.cfg.home_more);
    let mut fg = FG.lock().unwrap();
    if fg.as_ref().map(|x| &x.0) != Some(&key) {
        // draw into an empty layer by lending it to the drawing code
        let mut layer = fg.take().map(|x| x.1).unwrap_or_else(|| Pixmap::new(W, H).expect("pixmap"));
        layer.fill(tiny_skia::Color::TRANSPARENT);
        std::mem::swap(&mut g.px, &mut layer);
        design::layer(on_plates, || foreground(g, app));
        std::mem::swap(&mut g.px, &mut layer);
        *fg = Some((key, layer));
    }
    saranpod_ui::mode::forget_behind();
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
    let row = row_of(&app.cfg);
    // (the widgets are on page 1)
    let widgets = if app.cfg.page == 0 { row_layout(&app.cfg) } else { Default::default() };
    for (i, zone, zi, x0, w0) in widgets {
        let (key, _big) = row[i].clone();
        let lk = (zkey(zone), zi);
        match key.as_str() {
            "music" => music_widget(g, app, x0, w0, lift(lk)),
            k => {
                // any other widget, or a big one: the Widgets page's own drawing, in this box
                let (x, y, w, h) = design::lifted(x0, WY, w0, WS, lift(lk));
                crate::draw_widget(g, app, k, x, y, w, h);
                if lift(lk) > 0.5 {
                    design::focus(g, x, y, w, h, 0.0);
                }
            }
        }
        // edit mode: the widget in your hand is marked, so you know ← → moves it
        if app.home_edit && app.wcarry && focused(app, zone, zi) {
            g.pill(x0 + w0 / 2.0 - 60.0, WY + WS - 24.0, 120.0, 40.0, 20.0, color::BLUE);
            g.text(F::Semi, design::size::CAPTION, "← →", x0 + w0 / 2.0, WY + WS + 4.0, color::WHITE, Align::Center);
        }
    }
    if app.home_edit {
        // no dock: what the buttons do, along the bottom (over the page dots)
        let on_widget = matches!(app.zone, Zone::Pin | Zone::Music);
        let h: &[(&str, &str)] = if app.wcarry {
            &[("←→", "Move"), ("A", "Put down")]
        } else if on_widget {
            &[("A", "Move"), ("X", "Small / Big"), ("Y", "Change"), ("B", "Done")]
        } else if app.carry.is_some() {
            &[("A", "Put down")]
        } else {
            &[("A", "Move"), ("X", "Remove"), ("Y", "Add app"), ("B", "Done")]
        };
        wd::hints_center(g, 42.0, h);
    }
    for (k, launch) in apps(&app.cfg).iter().enumerate() {
        let on = focused(app, Zone::Grid, k);
        let (cx0, cy0) = design::cell(k, top(&app.cfg));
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
    // a dot for each page; the last is the App Library
    let dot = if g.wants_dark(W as f32 / 2.0 - 60.0, 735.0, 120.0, 30.0) { color::BLACK } else { color::WHITE };
    let _keep = saranpod_ui::mode::as_is();
    let n = app.cfg.home_more.len() + 2;
    for i in 0..n {
        let cx = W as f32 / 2.0 + (i as f32 - (n - 1) as f32 / 2.0) * 26.0;
        g.circle(cx, 750.0, 6.0, if i == app.cfg.page { dot } else { (dot & color::RGB) | color::DOT_OFF });
    }
}

fn music_widget(g: &mut Gfx, app: &mut App, x0: f32, w0: f32, lf: f32) {
    let song = app.music.song.clone();
    let art = app.art.clone().filter(|_| song.is_some());
    let base = art.as_ref().map(gfx::avg_color).unwrap_or(0xff2a2440);
    // the song's colour while one is loaded; otherwise the same card as every widget
    let day = saranpod_ui::mode::light();
    let tint = if art.is_some() && day { (gfx::lighten(rich((base >> 16) & 255, (base >> 8) & 255, base & 255), 205) & color::RGB) | 0xb0000000 } else if art.is_some() { (gfx::shade(rich((base >> 16) & 255, (base >> 8) & 255, base & 255), 0.6) & 0x00ffffff) | 0x8c000000 } else { design::WIDGET_TINT };
    let (x, y, w, h) = design::tile(g, x0, WY, w0, WS, tint, lf);
    // the card is dark once it has a cover's colour, except in light mode
    let love = if art.is_some() && !day { saranpod_ui::theme::accent_on_dark() } else { saranpod_ui::theme::accent() };
    if w0 > WS * 1.5 {
        // big: the cover fills the height on the left, the song beside it
        let k2 = h / WS;
        let pad = 28.0 * k2;
        let cs = h - 2.0 * pad;
        match art.as_ref() {
            Some(img) => {
                g.shadow(x + pad, y + pad, cs, cs, 20.0 * k2, 0.6);
                g.image(img, x + pad, y + pad, cs, cs, 20.0 * k2, 1.0);
            }
            None => {
                g.pill(x + pad, y + pad, cs, cs, 20.0 * k2, color::FILL2);
                g.note(x + pad + cs / 2.0, y + pad + cs / 2.0, 80.0 * k2, color::GLYPH_DIM);
            }
        }
        let (title, artist) = match song.as_ref() {
            Some(s) => (s.title.clone(), s.artist.clone()),
            None => ("Not Playing".to_string(), "Press A for Music".to_string()),
        };
        let tx = x + pad + cs + 24.0 * k2;
        let tw = x + w - pad - tx;
        let lines = wd::wrap(g, F::Bold, TITLE * k2, &title, tw, 3);
        // loved and plays, level with the top of the cover
        if let Some(s) = song.as_ref() {
            let plays = wd::plays_text(s.plays);
            let mut mx = tx;
            if s.starred {
                g.heart(mx + 12.0 * k2, y + pad + 15.0 * k2, 24.0 * k2, love);
                mx += 36.0 * k2;
            }
            g.text(F::Med, SUB * k2, &plays, mx, y + pad + 24.0 * k2, color::ON_ART2, Align::Left);
        }
        let mut ty = y + h - pad - 40.0 * k2 - (lines.len() as f32 - 1.0) * 36.0 * k2;
        for l in &lines {
            g.text(F::Bold, TITLE * k2, l, tx, ty, color::WHITE, Align::Left);
            ty += 36.0 * k2;
        }
        let artist = g.fit(F::Med, SUB * k2, &artist, tw);
        g.text(F::Med, SUB * k2, &artist, tx, y + h - pad - 4.0 * k2, color::ON_ART2, Align::Left);
        return;
    }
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
            g.note(x + pad + cs / 2.0, y + pad + cs / 2.0, 70.0 * k, color::GLYPH_DIM);
        }
    }
    let (title, artist) = match song.as_ref() {
        Some(s) => (s.title.clone(), s.artist.clone()),
        None => ("Not Playing".to_string(), "Press A for Music".to_string()),
    };
    if song.as_ref().is_some_and(|s| s.starred) {
        g.heart(x + w - pad - 17.0 * k, y + pad + cs - 16.0 * k, 34.0 * k, love); // under the level bars
    }
    let tw = w - 2.0 * pad;
    let k2 = w / WS; // text grows with the lift only
    let title = g.fit(F::Bold, TITLE * k2, &title, tw);
    let artist = if song.is_some() { g.fit(F::Med, SUB * k2, &artist, tw) } else { first_fit(g, F::Med, SUB * k2, &[artist, "Press A".to_string()], tw) };
    g.text(F::Bold, TITLE * k2, &title, x + pad, y + h - pad - 36.0 * k2, color::WHITE, Align::Left);
    g.text(F::Med, SUB * k2, &artist, x + pad, y + h - pad - 4.0 * k2, color::ON_ART2, Align::Left);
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
        let (cx0, cy0) = design::cell(k, top(&app.cfg));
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
    if app.cfg.page > 0 {
        return;
    }
    let song = app.music.song.clone();
    let art = app.art.clone().filter(|_| song.is_some());
    // (wherever the widget is in the row, small or big; none when it isn't there)
    let row = row_of(&app.cfg);
    let Some((_, zone, zi, x0, w0)) = row_layout(&app.cfg).into_iter().find(|l| row[l.0].0 == "music") else { return };
    let (x, y, w, h) = design::lifted(x0, WY, w0, WS, lift((zkey(zone), zi)));
    let k = h / BASE;
    let pad = 40.0 * k;
    // three little level bars, top right: they move while the song plays
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0) as f32 / 1000.0;
    // the cover's colour, always bright enough to see on the dark card (deep enough on a light one)
    let accent = gfx::shade(palette(art.as_ref())[0], 1.6) | color::BLACK;
    let accent = if saranpod_ui::mode::light() { gfx::shade(accent, (105.0 / saranpod_ui::mode::luma(accent).max(1) as f32).min(1.0)) } else { gfx::lighten(accent, 165) };
    for i in 0..3 * song.is_some() as usize {
        let lvl = if app.music.playing { 0.35 + 0.65 * ((t * (2.1 + i as f32 * 0.7) + i as f32 * 1.7).sin() * 0.5 + 0.5) } else { 0.3 };
        let bh = 44.0 * k * lvl;
        let bx = x + w - pad - 34.0 * k + i as f32 * 13.0 * k;
        g.pill(bx, y + pad + 44.0 * k - bh, 8.0 * k, bh, 4.0 * k, accent);
    }
}

/// The small Panchang widget's face (its card is drawn first): the moon, the tithi, Rahu Kalam.
pub fn panchang_face(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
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
        g.text(F::Bold, design::size::CAPTION * k2, &pk.to_uppercase(), x + w - pad, y + pad + 22.0 * k2, color::SAFFRON, Align::Right);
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

/// The small Calendar widget's face: the weekday in red, the date big, the month.
pub fn calendar_face(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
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

/// Widgets Home's row can show: every widget on the Widgets page (Y on Home goes through them
/// in this order; the Widgets page's A puts one in the row).
pub const WIDGET_CHOICES: [&str; 22] = ["panchang", "calendar", "weather", "battery", "world", "analog", "clock", "glass", "notes", "clockapp", "calc", "storage", "status", "system", "wifi", "speed", "lan", "memos", "tv", "claude", "torch", "water"];

pub fn widget_name(k: &str) -> String {
    crate::WIDGETS.iter().find(|w| w.0 == k).map(|w| w.1.to_string()).unwrap_or_else(|| k.to_string())
}

/// The app a Home widget opens (None: the widget is only to look at).
pub fn widget_app(k: &str) -> Option<&'static str> {
    Some(match k {
        "panchang" => "panchang",
        "calendar" => "calapp",
        "weather" => "weather",
        "battery" | "storage" | "status" | "system" => "batteryapp",
        "world" | "analog" | "clock" | "glass" | "clockapp" => "clockapp",
        "notes" | "memos" => "notes",
        "calc" => "calc",
        "claude" => "claude",
        "torch" => "torch",
        "tv" => "homeapp",
        "water" => "water",
        _ => return None,
    })
}

/// Put a widget into Home's row (from the Widgets page): it takes the last widget's box,
/// or nothing changes when it is already there. Returns whether it was added.
pub fn put_on_home(cfg: &mut crate::Cfg, k: &str) -> bool {
    if row(cfg).iter().any(|x| x.0 == k) {
        return false;
    }
    if let Some(last) = row(cfg).iter_mut().rev().find(|x| x.0 != "music") {
        last.0 = k.to_string();
    }
    // the one you just put there must show: big ones get small to make room
    let at = row(cfg).iter().position(|x| x.0 == k).unwrap_or(0);
    if !row_layout(cfg).iter().any(|p| p.0 == at) {
        for x in row(cfg).iter_mut() {
            x.1 = false;
        }
    }
    sync_row(cfg);
    true
}

pub fn on_home(cfg: &crate::Cfg, k: &str) -> bool {
    row_of(cfg).iter().any(|x| x.0 == k)
}
