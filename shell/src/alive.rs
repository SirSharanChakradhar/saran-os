//! Home: widgets and apps as glass over the wallpaper.
//!
//! Three small widgets over two rows of six apps, sized in saranpod_ui::design. Behind them, the wallpaper. Page 2 is the App Library (Right off the edge), as before.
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
const TOP: f32 = 74.0; // the first row's top
const ROWS: usize = 4; // rows of apps on a page
const THIRDS: usize = 3; // small widgets across
const BASE: f32 = 391.0; // the widget size its insides were laid out at
const LIFT_MS: f32 = 140.0;
const FRAME: Duration = Duration::from_millis(90); // the level bars: about 11 frames a second

/// What moves: the focus lift, and the level bars while a song plays.
struct Anim {
    key: (u8, usize),
    prev: (u8, usize),
    since: Instant,
    last: Instant,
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
    let shown = apps(&app.cfg);
    let gear_on = app.zone == Zone::Grid && shown.get(app.grid_sel).is_some_and(|p| p == "app:settings");
    a.since.elapsed().as_millis() < LIFT_MS as u128 + 120 // past the end, so the settled frame is drawn
        || (app.music.playing && a.last.elapsed() >= FRAME)
        || (gear_on && !LIVE.is_empty() && a.since.elapsed() < Duration::from_millis(GEAR_MS as u64 + 120)) // its one turn
        || (shown.iter().any(|p| LIVE.contains(&"app:clockapp") && p == "app:clockapp") && minute_now() != a.drawn_min) // the clock's minute hand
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

// An app stands where the person put it: a page's list has one entry for each free cell, in
// reading order, and GAP for a cell left empty. (Nothing after the last app.)
pub const GAP: &str = "-";
const SETTINGS: &str = "app:settings";

pub fn trim(v: &mut Vec<String>) {
    while v.last().is_some_and(|x| x == GAP) {
        v.pop();
    }
}

/// The apps in a list, without the empty places and Settings.
fn used(v: &[String]) -> usize {
    v.iter().filter(|x| *x != GAP && *x != SETTINGS).count()
}

/// Down to `n` entries by giving up empty places, the last ones first.
fn squeeze(v: &mut Vec<String>, n: usize) {
    trim(v);
    while v.len() > n {
        let Some(i) = v.iter().rposition(|x| x == GAP) else { return };
        v.remove(i);
    }
}

/// `x` put in cell `t` of a page of `n` cells. An app already there moves over, towards the
/// nearest empty place; everything else stays.
fn put_in(v: &[String], x: String, t: usize, n: usize) -> Vec<String> {
    let mut v = v.to_vec();
    v.resize(v.len().max(n).max(t + 1), GAP.into());
    let after = v[t..].iter().position(|a| a == GAP).map(|i| t + i);
    let before = v[..t].iter().rposition(|a| a == GAP);
    match (after, before) {
        (Some(a), Some(b)) if t - b < a - t => v[b..=t].rotate_left(1),
        (Some(a), _) => v[t..=a].rotate_right(1),
        (None, Some(b)) => v[b..=t].rotate_left(1),
        (None, None) => v.insert(t, GAP.into()),
    }
    v[t] = x;
    trim(&mut v);
    v
}

/// How many apps page `p` holds beside its widgets (page 1: and Settings).
fn app_room(cfg: &crate::Cfg, p: usize) -> usize {
    cells(&page_widgets(cfg, p)).len() - (p == 0) as usize
}

fn has_room(cfg: &crate::Cfg, page: usize) -> bool {
    let n = if page == 0 { used(&cfg.home_apps) } else { cfg.home_more.get(page - 1).map_or(0, |v| used(v)) };
    n < app_room(cfg, page)
}

/// Apps a widget took the place of go on to the next page, or to a new one in between.
fn spill(cfg: &mut crate::Cfg, p: usize) {
    let room = app_room(cfg, p);
    let v = if p == 0 { &mut cfg.home_apps } else { &mut cfg.home_more[p - 1] };
    // (Settings never leaves page 1)
    let kept = v.iter().position(|x| x == SETTINGS).map(|i| (i, v.remove(i)));
    squeeze(v, room);
    let mut rest = if v.len() > room { v.split_off(room) } else { vec![] };
    if let Some((i, x)) = kept {
        v.insert(i.min(v.len()), x);
    }
    rest.retain(|x| x != GAP);
    if rest.is_empty() {
        return;
    }
    match cfg.home_more.get(p).map(|n| used(n) + rest.len() <= app_room(cfg, p + 1)) {
        Some(true) => {
            let n = app_room(cfg, p + 1);
            cfg.home_more[p].splice(0..0, rest);
            squeeze(&mut cfg.home_more[p], n);
        }
        _ => {
            cfg.home_more.insert(p, rest);
            cfg.home_rows.resize(cfg.home_rows.len().max(p), vec![]);
            cfg.home_rows.insert(p, vec![]);
        }
    }
}

/// Take extra page `p` away when nothing is left on it. Returns whether it went.
fn drop_empty(cfg: &mut crate::Cfg, p: usize) -> bool {
    let gone = p > 0 && cfg.home_more.get(p - 1).is_some_and(|v| v.is_empty()) && page_widgets(cfg, p).is_empty();
    if gone {
        cfg.home_more.remove(p - 1);
        if p <= cfg.home_rows.len() {
            cfg.home_rows.remove(p - 1);
        }
    }
    gone
}

/// Put an app on the page shown, or on the next one with room (a new one at the end if they
/// are all full), and go there.
pub fn add_app(app: &mut App, launch: String) {
    let p = (app.cfg.page..).find(|p| has_room(&app.cfg, *p)).unwrap_or(0);
    if p > app.cfg.home_more.len() {
        app.cfg.home_more.push(vec![]);
    }
    app.cfg.page = p;
    let n = cells(&page_widgets(&app.cfg, p)).len();
    let v = page_apps(&mut app.cfg);
    // after the last app (Settings aside), else in the first empty place
    let end = v.len() - v.last().is_some_and(|x| x == SETTINGS) as usize;
    let at = if v.len() < n { end } else { v.iter().position(|x| x == GAP).unwrap_or(end) };
    if v.len() < n {
        v.insert(at, launch);
    } else if let Some(x) = v.get_mut(at) {
        *x = launch;
    }
    app.grid_sel = at;
    app.zone = Zone::Grid;
}

/// Pick up the app in focus: its place is empty while it is in your hand.
pub fn pick_up(app: &mut App) {
    let k = app.grid_sel;
    app.carry_base = page_apps(&mut app.cfg).clone();
    app.carry_base[k] = GAP.into();
    app.carry = Some(k);
}

/// The app in your hand goes to cell `t` of this page. What it only passed over is back where
/// it was.
pub fn carry_to(app: &mut App, t: usize) {
    let Some(c) = app.carry else { return };
    let n = cells(&widgets_of(&app.cfg)).len();
    let base = std::mem::take(&mut app.carry_base);
    let v = page_apps(&mut app.cfg);
    *v = put_in(&base, v[c].clone(), t.min(n - 1), n);
    app.carry_base = base;
    app.carry = Some(t.min(n - 1));
    app.grid_sel = t.min(n - 1);
}

/// Focus is on an empty place (an app went, a page was turned): to the app nearest to it, or a
/// widget when the page has no apps. True: focus moved.
pub fn settle(app: &mut App) -> bool {
    if app.cfg.layout != 1 || app.zone != Zone::Grid || app.carry.is_some() {
        return false;
    }
    let v = apps(&app.cfg);
    if v.get(app.grid_sel).is_some_and(|x| x != GAP) {
        return false;
    }
    let at = cells(&widgets_of(&app.cfg));
    let (c, r) = at.get(app.grid_sel).or(at.last()).copied().unwrap_or((0, 0));
    if let Some(k) = (0..v.len().min(at.len())).filter(|k| v[*k] != GAP).min_by_key(|k| (at[*k].1.abs_diff(r) * 2 + at[*k].0.abs_diff(c), *k)) {
        app.grid_sel = k;
        return true;
    }
    if let Some(l) = widget_layout(&app.cfg).first() {
        app.zone = l.1;
        app.pin_sel = l.2;
        return true;
    }
    false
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
        let x = page_apps(&mut app.cfg)[c].clone();
        let alone = from > 0 && used(&app.carry_base) == 0 && page_widgets(&app.cfg, from).is_empty();
        if x == SETTINGS || (to > last && alone) || !has_room(&app.cfg, to) {
            return true; // nowhere to put it: it stays in your hand here
        }
        let row = cells(&page_widgets(&app.cfg, from)).get(c).map_or(0, |p| p.1);
        *page_apps(&mut app.cfg) = std::mem::take(&mut app.carry_base);
        trim(page_apps(&mut app.cfg));
        if to > last {
            app.cfg.home_more.push(vec![]);
        }
        if drop_empty(&mut app.cfg, from) {
            to -= (d > 0) as usize;
        }
        app.cfg.page = to;
        // it comes in at the edge it crossed, in the same row where there is a place
        let at = cells(&widgets_of(&app.cfg));
        let edge = |i: &usize| if d > 0 { at[*i].0 } else { COLS - 1 - at[*i].0 };
        let t = (0..at.len()).min_by_key(|i| (at[*i].1.abs_diff(row), edge(i))).unwrap_or(0);
        let v = page_apps(&mut app.cfg);
        let base = v.clone();
        *v = put_in(&base, x, t, at.len());
        app.carry_base = base;
        app.carry = Some(t);
        app.grid_sel = t;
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
    let gone = std::mem::replace(&mut v[k], GAP.into()); // the others stay where they are
    trim(v);
    let p = app.cfg.page;
    if drop_empty(&mut app.cfg, p) {
        app.cfg.page -= 1;
    }
    app.grid_sel = k;
    settle(app);
    gone
}

/// The apps on the page shown. On page 1: Home's pinned apps first, then Saran's own, with
/// Settings last.
pub fn apps(cfg: &crate::Cfg) -> Vec<String> {
    if cfg.page > 0 {
        return cfg.home_more.get(cfg.page - 1).cloned().unwrap_or_default();
    }
    let room = app_room(cfg, 0);
    // edited on Home (edit mode): exactly that order, then Settings
    if !cfg.home_apps.is_empty() {
        let mut v = cfg.home_apps.clone();
        let own = v.iter().any(|p| p == SETTINGS);
        squeeze(&mut v, room + own as usize);
        if !own || v.len() > room + 1 {
            v.retain(|p| p != SETTINGS);
            v.truncate(room);
            v.push(SETTINGS.to_string());
        }
        return v;
    }
    let mut v: Vec<String> = cfg.pins.iter().take(room + 1).cloned().collect();
    // Settings always takes the last place (as on iPhone, it is always on Home)
    v.retain(|p| p != "app:settings" && !p.strip_prefix("app:").is_some_and(|k| crate::CC_ONLY.contains(&k)));
    v.truncate(room);
    for d in ["app:gallery", "app:homeapp", "app:notes", "app:weather", "app:calc", "app:clockapp", "app:files", "app:storeapp", "app:batteryapp", "app:fitapp", "app:panchang", "app:calapp"] {
        if v.len() >= room.min(2 * COLS - 1) {
            break;
        }
        if !v.iter().any(|p| p == d) {
            v.push(d.to_string());
        }
    }
    v.push("app:settings".to_string());
    v
}

// ---- widgets: a page is a grid of 6 by 4 apps. A small widget takes the place of 2 by 2 of
// them, a big one of 4 by 2; it can be on any row, and in any third across. The apps fill the
// cells that are left, in their order.

/// A widget on Home: which one, its size, the third (0..3) and the row (0..3) it starts at.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub k: String,
    pub big: bool,
    pub c: usize,
    pub r: usize,
}

impl Spot {
    fn new(k: &str, big: bool, c: usize, r: usize) -> Spot {
        Spot { k: k.into(), big, c, r }
    }

    fn w(&self) -> usize {
        1 + self.big as usize
    }

    fn on_grid(&self) -> bool {
        self.c + self.w() <= THIRDS && self.r + 2 <= ROWS
    }

    fn touches(&self, o: &Spot) -> bool {
        self.c < o.c + o.w() && o.c < self.c + self.w() && self.r.abs_diff(o.r) < 2
    }
}

/// Page 1 when every widget has moved away (an empty list means it was never changed).
const NO_WIDGETS: &str = "-";

/// The cells (column, row) the widgets leave for apps, in reading order.
fn cells(v: &[Spot]) -> Vec<(usize, usize)> {
    (0..ROWS * COLS).map(|i| (i % COLS, i / COLS)).filter(|(c, r)| !v.iter().any(|s| (s.c * 2..(s.c + s.w()) * 2).contains(c) && (s.r..s.r + 2).contains(r))).collect()
}

/// Can `s` be there with the others? Page 1 always keeps a place for Settings.
fn fits(others: &[Spot], s: &Spot, page: usize) -> bool {
    s.on_grid() && !others.iter().any(|o| o.touches(s)) && (page > 0 || others.iter().map(|o| o.w()).sum::<usize>() + s.w() < THIRDS * 2)
}

/// The free place nearest to where `s` is, in the size it has.
fn nearest(others: &[Spot], s: &Spot, page: usize) -> Option<Spot> {
    let far = |t: &Spot| (t.r.abs_diff(s.r) + t.c.abs_diff(s.c), t.r, t.c);
    (0..THIRDS * ROWS).map(|i| Spot { c: i % THIRDS, r: i / THIRDS, ..s.clone() }).filter(|t| fits(others, t, page)).min_by_key(far)
}

/// Widgets as theme.cfg keeps them: "music@0.0,weather:big@1.2" (third.row). Ones written by
/// an older Saran have no place: they stand along the top, as they did there.
pub fn read_spots(v: &str) -> Vec<Spot> {
    let mut out: Vec<Spot> = vec![];
    for t in v.split(',') {
        let (name, at) = t.split_once('@').map(|(n, a)| (n, Some(a))).unwrap_or((t, None));
        let (k, big) = name.strip_suffix(":big").map(|k| (k, true)).unwrap_or((name, false));
        if !(k == "music" || k == NO_WIDGETS || WIDGET_CHOICES.contains(&k)) || out.iter().any(|o| o.k == k) {
            continue;
        }
        let at = at.and_then(|a| a.split_once('.')).and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)));
        let s = match at {
            Some((c, r)) if c < THIRDS && r < ROWS => Spot::new(k, big, c, r),
            _ => Spot::new(k, big, out.iter().map(|o| o.c + o.w()).max().unwrap_or(0), 0),
        };
        if fits(&out, &s, 1) {
            out.push(s);
        }
    }
    out
}

pub fn write_spots(v: &[Spot]) -> String {
    v.iter().map(|s| format!("{}{}@{}.{}", s.k, if s.big { ":big" } else { "" }, s.c, s.r)).collect::<Vec<_>>().join(",")
}

/// The widgets of a page.
fn page_widgets(cfg: &crate::Cfg, page: usize) -> Vec<Spot> {
    match page {
        0 if cfg.home_row.is_empty() => vec![Spot::new("music", false, 0, 0), Spot::new(&cfg.home_widgets[0], false, 1, 0), Spot::new(&cfg.home_widgets[1], false, 2, 0)],
        0 => cfg.home_row.iter().filter(|x| x.k != NO_WIDGETS).cloned().collect(),
        p => cfg.home_rows.get(p - 1).cloned().unwrap_or_default(),
    }
}

/// The widgets of the page shown.
pub fn widgets_of(cfg: &crate::Cfg) -> Vec<Spot> {
    page_widgets(cfg, cfg.page)
}

fn set_widgets(cfg: &mut crate::Cfg, page: usize, v: Vec<Spot>) {
    if page > 0 {
        if cfg.home_rows.len() < page {
            cfg.home_rows.resize(page, vec![]);
        }
        cfg.home_rows[page - 1] = v;
    } else if v.is_empty() {
        cfg.home_row = vec![Spot::new(NO_WIDGETS, false, 0, 0)];
    } else {
        cfg.home_row = v;
    }
}

/// The widget `pin_sel` means on the page shown: Music is not counted.
pub fn pin_kind(cfg: &crate::Cfg, i: usize) -> Option<String> {
    widgets_of(cfg).into_iter().map(|x| x.k).filter(|k| k != "music").nth(i)
}

/// Is the widget on any page of Home?
pub fn on_home(cfg: &crate::Cfg, k: &str) -> bool {
    (0..=cfg.home_more.len()).any(|p| page_widgets(cfg, p).iter().any(|x| x.k == k))
}

/// A widget on the screen: its number on the page, zone and index there, and its box's x, y, width.
type Placed = (usize, Zone, usize, f32, f32, f32);

pub fn widget_layout(cfg: &crate::Cfg) -> Vec<Placed> {
    let mut pin = 0;
    widgets_of(cfg)
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (zone, zi) = if s.k == "music" { (Zone::Music, 0) } else { (Zone::Pin, pin) };
            pin += (s.k != "music") as usize;
            let w = WS * s.w() as f32 + design::WGAP * (s.w() as f32 - 1.0);
            (i, zone, zi, design::widget_x(s.c), TOP + s.r as f32 * design::ROWH, w)
        })
        .collect()
}

/// Top-left of each app on the page shown.
fn app_places(cfg: &crate::Cfg) -> Vec<(f32, f32)> {
    cells(&widgets_of(cfg)).into_iter().take(apps(cfg).len()).map(|(c, r)| design::cell(r * COLS + c, TOP)).collect()
}

fn app_place(cfg: &crate::Cfg, k: usize) -> (f32, f32) {
    app_places(cfg).get(k).copied().unwrap_or((0.0, H as f32))
}

/// The focused widget's number on the page shown.
fn focused_widget(app: &App) -> Option<usize> {
    widget_layout(&app.cfg).iter().find(|p| p.1 == app.zone && (app.zone == Zone::Music || p.2 == app.pin_sel)).map(|p| p.0)
}

fn focus_widget(app: &mut App, k: &str) {
    if k == "music" {
        app.zone = Zone::Music;
    } else {
        app.zone = Zone::Pin;
        app.pin_sel = widgets_of(&app.cfg).iter().filter(|x| x.k != "music").position(|x| x.k == k).unwrap_or(0);
    }
}

/// Edit mode, a widget picked up: one step across or down. Widgets in its way make room; past
/// the left or right edge it goes to the next page (a new one after the last). Focus stays on
/// it. False: no room there.
pub fn move_widget(app: &mut App, dx: i32, dy: i32) -> bool {
    let Some(i) = focused_widget(app) else { return true };
    let page = app.cfg.page;
    let mut v = widgets_of(&app.cfg);
    let k = v[i].k.clone();
    let ok = if step(&mut v, i, dx.signum(), dy.signum(), page) {
        set_widgets(&mut app.cfg, page, v);
        true
    } else {
        dx == 0 || widget_to_page(&mut app.cfg, i, dx.signum())
    };
    focus_widget(app, &k);
    ok
}

/// Move widget `i` one step on its page. False: nothing that way.
fn step(v: &mut Vec<Spot>, i: usize, dx: i32, dy: i32, page: usize) -> bool {
    let old = v[i].clone();
    let rest: Vec<Spot> = v.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, s)| s.clone()).collect();
    for n in 1..ROWS as i32 {
        let (c, r) = (old.c as i32 + n * dx, old.r as i32 + n * dy);
        if c < 0 || r < 0 {
            return false;
        }
        let to = Spot { c: c as usize, r: r as usize, ..old.clone() };
        if !to.on_grid() {
            return false;
        }
        // the ones in the way each take the free place nearest to them
        let mut now: Vec<Spot> = rest.iter().filter(|s| !s.touches(&to)).cloned().collect();
        now.push(to.clone());
        let moved: Option<Vec<Spot>> = rest
            .iter()
            .filter(|s| s.touches(&to))
            .map(|s| {
                let t = nearest(&now, s, page)?;
                now.push(t.clone());
                Some(t)
            })
            .collect();
        if let Some(moved) = moved {
            for s in v.iter_mut() {
                if s.k == old.k {
                    *s = to.clone();
                } else if let Some(t) = moved.iter().find(|t| t.k == s.k) {
                    *s = t.clone();
                }
            }
            return true;
        }
    }
    false
}

/// Take widget `i` to the page before (-1) or after (1), and go there. False: that page has no
/// room for it.
fn widget_to_page(cfg: &mut crate::Cfg, i: usize, d: i32) -> bool {
    let from = cfg.page;
    let mut v = page_widgets(cfg, from);
    let last = cfg.home_more.len();
    let alone = from > 0 && v.len() == 1 && cfg.home_more[from - 1].is_empty();
    if from as i32 + d < 0 || (from == last && d > 0 && alone) {
        return true; // nowhere further that way: it stays where it is
    }
    let mut to = (from as i32 + d) as usize;
    let mut there = page_widgets(cfg, to);
    // it comes in at the edge it crossed, small when there is only room for that
    let place = |big: bool| {
        let s = Spot { big, ..v[i].clone() };
        nearest(&there, &Spot { c: if d > 0 { 0 } else { THIRDS - s.w() }, ..s }, to)
    };
    let Some(s) = place(v[i].big).or_else(|| place(false)) else { return false };
    v.remove(i);
    there.push(s);
    if to > last {
        cfg.home_more.push(vec![]);
    }
    set_widgets(cfg, from, v);
    set_widgets(cfg, to, there);
    spill(cfg, to);
    if drop_empty(cfg, from) {
        to -= (d > 0) as usize;
    }
    cfg.page = to;
    true
}

/// Edit mode: the focused widget small or big. None: no room to make it big.
pub fn resize_widget(app: &mut App) -> Option<bool> {
    let page = app.cfg.page;
    let mut v = widgets_of(&app.cfg);
    let s = v.remove(focused_widget(app)?);
    let s = nearest(&v, &Spot { big: !s.big, ..s }, page)?;
    let (k, big) = (s.k.clone(), s.big);
    v.push(s);
    set_widgets(&mut app.cfg, page, v);
    spill(&mut app.cfg, page);
    focus_widget(app, &k);
    Some(big)
}

/// Edit mode: another widget in the focused one's place, the next that is not on Home.
pub fn next_widget(app: &mut App) -> Option<&'static str> {
    let mut v = widgets_of(&app.cfg);
    let i = focused_widget(app)?;
    let n = WIDGET_CHOICES.len();
    let at = WIDGET_CHOICES.iter().position(|k| *k == v[i].k).unwrap_or(0);
    let next = (1..n).map(|d| WIDGET_CHOICES[(at + d) % n]).find(|k| !on_home(&app.cfg, k))?;
    v[i].k = next.into();
    let page = app.cfg.page;
    set_widgets(&mut app.cfg, page, v);
    Some(next)
}

/// Edit mode: take the focused widget off Home; a page left empty goes too.
pub fn remove_widget(app: &mut App) -> Option<String> {
    let page = app.cfg.page;
    let mut v = widgets_of(&app.cfg);
    let gone = v.remove(focused_widget(app)?).k;
    set_widgets(&mut app.cfg, page, v);
    if drop_empty(&mut app.cfg, page) {
        app.cfg.page -= 1;
    }
    app.pin_sel = 0;
    Some(gone)
}

/// Where everything sits, for moving focus: the widget row, then the apps.
pub fn targets(app: &App) -> Vec<(Zone, usize, Rect4)> {
    // an app in your hand can go to any cell the widgets leave, and nowhere else
    if app.carry.is_some() {
        return cells(&widgets_of(&app.cfg)).into_iter().enumerate().map(|(k, (c, r))| { let (x, y) = design::cell(r * COLS + c, TOP); (Zone::Grid, k, (x, y, IS, IS)) }).collect();
    }
    let shown = apps(&app.cfg);
    let mut t: Vec<(Zone, usize, Rect4)> = widget_layout(&app.cfg).into_iter().map(|(_, z, i, x, y, w)| (z, i, (x, y, w, WS))).collect();
    for (k, (x, y)) in app_places(&app.cfg).into_iter().enumerate().filter(|(k, _)| shown[*k] != GAP) {
        t.push((Zone::Grid, k, (x, y, IS, IS)));
    }
    t
}

pub fn focused(app: &App, z: Zone, i: usize) -> bool {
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

// ---- the picture behind everything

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


/// The wallpaper, as on the Widgets page and in the App Library.
fn tick_anim() {
    let mut anim = ANIM.lock().unwrap();
    let a = anim.get_or_insert_with(|| Anim { key: (9, 0), prev: (9, 0), since: Instant::now(), last: Instant::now(), drawn_min: 0 });
    a.last = Instant::now();
    a.drawn_min = minute_now();
}

/// A part of the screen in whole pixels: x0, y0, x1, y1.
pub type Part = [usize; 4];

fn part(x: f32, y: f32, w: f32, h: f32) -> Part {
    [x.max(0.0) as usize, y.max(0.0) as usize, (x + w).clamp(0.0, W as f32) as usize, (y + h).clamp(0.0, H as f32) as usize]
}

/// The bytes of each of its rows.
fn rows(p: Part) -> impl Iterator<Item = std::ops::Range<usize>> {
    (p[1]..p[3]).map(move |y| (y * W as usize + p[0]) * 4..(y * W as usize + p[2]) * 4)
}

/// Lay a see-through layer (the same size as the screen) over part of it.
fn over(g: &mut Gfx, layer: &Pixmap, p: Part) {
    let (s, d) = (layer.data(), g.px.data_mut());
    for r in rows(p) {
        gfx::over(&s[r.clone()], &mut d[r]);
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

/// Home with nothing in focus, drawn once: (what it shows, the finished picture, an empty
/// layer to draw on). Each frame copies it and draws again only the item in focus and the one
/// focus left, so a press costs the same however much is on Home.
static STILL: Mutex<Option<(String, Pixmap, Pixmap)>> = Mutex::new(None);
const NOWHERE: (u8, usize) = (9, 0);
const ALL: Part = [0, 0, W as usize, H as usize];

/// The wallpaper with the glass of every widget and app on it, drawn once: real glass (it bends
/// what is behind it) takes long, and nothing about it changes while focus moves.
struct Under {
    key: String,
    _wp: Option<saranpod_ui::theme::Pic>, // held, so that its address (in the key) stays its own
    px: Pixmap,
    plates: bool, // the glass is on it (not in Noir: its cards are black)
    picture: u64,
    stands: Stands,
    look: u64,
    behind: saranpod_ui::mode::Behind,
}
type Stands = Option<(u64, u32, u32, u32)>;
static UNDER: Mutex<Option<Under>> = Mutex::new(None);

/// Which picture is on the screen now: one pixel in 61.
fn picture(g: &Gfx) -> u64 {
    g.px.data().chunks_exact(4).step_by(61).fold(0xcbf2_9ce4_8422_2325u64, |k, p| (k ^ u32::from_le_bytes([p[0], p[1], p[2], p[3]]) as u64).wrapping_mul(0x0100_0000_01b3))
}

/// Where Home has glass: (x, y, width, height, corner asked for).
fn plates(app: &App) -> Vec<(f32, f32, f32, f32, f32)> {
    let kinds = widgets_of(&app.cfg);
    let mut boxes = vec![];
    for l in widget_layout(&app.cfg) {
        if kinds[l.0].k == "rounds" {
            let d = design::ROUND;
            boxes.extend(design::rounds(l.3, l.4, l.5, WS).into_iter().map(|(x, y)| (x, y, d, d, d / 2.0)));
        } else {
            boxes.push((l.3, l.4, l.5, WS, 0.0));
        }
    }
    for ((x, y), a) in app_places(&app.cfg).into_iter().zip(apps(&app.cfg)) {
        if crate::stock::round_of(&a).is_some() {
            boxes.push((round_x(x), y, design::ROUND, design::ROUND, design::ROUND / 2.0));
        } else if app.cfg.home_boxes && a != GAP {
            boxes.push((x, y, IS, IS, 0.0));
        }
    }
    boxes
}

/// Everything that the look of wallpaper and glass comes from.
fn look_key(app: &App, wp: Option<&saranpod_ui::theme::Pic>) -> String {
    format!(
        "{:?}{:x}{}{}{:?}{}{}",
        wp.map(std::sync::Arc::as_ptr),
        app.theme.accent,
        gfx::look(),
        saranpod_ui::mode::key(),
        gfx::shape_steps(),
        gfx::vivid(),
        gfx::noir()
    )
}

/// The pages beside Home, drawn out of sight while Home rests, so that their glass and icons are
/// ready when they are opened: (the look they were made for, how many are done, when).
static READY: Mutex<Option<(String, usize, Instant)>> = Mutex::new(None);

/// Prepare one of them, if it is time. True: one was drawn, so Home must be drawn again.
pub fn prepare(g: &mut Gfx, app: &mut App) -> bool {
    if app.last_input.elapsed() < Duration::from_millis(1200) {
        return false;
    }
    let wp = crate::wallpaper(app, None);
    let key = look_key(app, wp.as_ref());
    let mut ready = READY.lock().unwrap();
    let done = match ready.as_ref() {
        Some(r) if r.0 == key && (r.1 >= 2 || r.2.elapsed() < Duration::from_millis(400)) => return false,
        Some(r) if r.0 == key => r.1,
        _ => 0,
    };
    if done == 0 {
        crate::prepare_library(g, app);
    } else {
        crate::prepare_widgets(g, app);
    }
    *ready = Some((key, done + 1, Instant::now()));
    true
}

/// What everything on Home stands on. Kept until something in its key changes, so a press
/// doesn't draw, copy or look over a whole screen that is the same as before.
fn under(g: &mut Gfx, app: &mut App) -> Under {
    let wp = crate::wallpaper(app, None);
    let boxes = plates(app);
    let key = format!("{}{boxes:?}", look_key(app, wp.as_ref()));
    if let Some(u) = UNDER.lock().unwrap().take().filter(|u| u.key == key && g.stand_on(u.stands)) {
        saranpod_ui::mode::set_behind(u.behind.clone());
        return u;
    }
    wd::home_backdrop(g, wp.as_deref(), app.theme.accent);
    let plates = !gfx::noir();
    if plates {
        for (x, y, w, h, r) in boxes {
            design::glass(g, x, y, w, h, r, design::NONE);
        }
    }
    let look = saranpod_ui::mode::look_behind(&g.px);
    Under { key, _wp: wp, px: g.px.clone(), plates, picture: picture(g), stands: g.stands_on(), look, behind: saranpod_ui::mode::behind_now() }
}

pub fn draw(g: &mut Gfx, app: &mut App) {
    let mut pt = (Instant::now(), String::new());
    tick_anim();
    let under = under(g, app);
    let on_plates = under.plates;
    crate::pmark(&mut pt, "under");
    step_lift(app);
    let minute = minute_now();
    let lifts = *LIFTS.lock().unwrap();
    let song = app.music.song.as_ref().map(|s| format!("{}\t{}\t{}{}", s.title, s.artist, s.starred, s.plays)).unwrap_or_default();
    let mut key = format!("{on_plates}|{song}|{}|{minute}|{}|{}|{}{:?}", app.art.is_some(), app.cfg.pins.join(";"), app.cfg.home_apps.join(";"), app.home_edit, app.carry) + &format!("{}{:?}{}{}{:?}", under.look ^ saranpod_ui::mode::key() as u64, app.cfg.home_row, app.wcarry, app.cfg.page, (&app.cfg.home_more, &app.cfg.home_rows));
    // the picture under it all, and what the widgets and icons are drawn from
    key += &format!("{}{:?}{:x}{}{}{}{:?}{}", under.picture, app.sys.battery(), app.theme.accent, gfx::text_size(), gfx::font_in_use(), app.art_path, app.apps.stock.weather.now, crate::cuscon_index().len());
    if widgets_of(&app.cfg).iter().any(|s| s.k == "claude") {
        key += &format!("{:?}", app.apps.claude_now());
    }
    key += &app.facts;
    key += if app.cfg.home_boxes { "" } else { "bare" };
    if app.home_edit {
        key += &format!("{:?}", lifts.0); // the hints are for the item in focus
    }
    let (_, still, mut layer) = match STILL.lock().unwrap().take() {
        Some(s) if s.0 == key => s,
        old => {
            let (mut still, mut layer) = old.map(|o| (o.1, o.2)).unwrap_or_else(|| (Pixmap::new(W, H).expect("pixmap"), Pixmap::new(W, H).expect("pixmap")));
            still.data_mut().copy_from_slice(under.px.data()); // the wallpaper and its glass
            g.px.data_mut().copy_from_slice(under.px.data());
            layer.fill(tiny_skia::Color::TRANSPARENT);
            *LIFTS.lock().unwrap() = (NOWHERE, NOWHERE, 1.0);
            std::mem::swap(&mut g.px, &mut layer); // draw into the layer by lending it to the drawing code
            design::layer(on_plates, || foreground(g, app));
            std::mem::swap(&mut g.px, &mut layer);
            *LIFTS.lock().unwrap() = lifts;
            over(g, &layer, ALL);
            std::mem::swap(&mut g.px, &mut still);
            layer.fill(tiny_skia::Color::TRANSPARENT);
            (String::new(), still, layer)
        }
    };
    crate::pmark(&mut pt, "still");
    // the two that move: the one focus left, then the one it reached (over the other's glow)
    let moving: Vec<((u8, usize), Part)> = [lifts.1, lifts.0].into_iter().filter(|k| lift(*k) > 0.0).filter_map(|k| Some((k, place(app, k)?))).collect();
    // the still picture, but bare wallpaper and glass in their places
    let bare: Vec<Vec<u8>> = moving.iter().map(|m| rows(m.1).flat_map(|r| under.px.data()[r].iter().copied()).collect()).collect();
    g.px.data_mut().copy_from_slice(still.data());
    for ((_, p), b) in moving.iter().zip(&bare) {
        rows(*p).zip(b.chunks_exact((p[2] - p[0]) * 4)).for_each(|(r, b)| g.px.data_mut()[r].copy_from_slice(b));
    }
    crate::pmark(&mut pt, "copy");
    for (k, p) in &moving {
        let glow = [p[0].saturating_sub(GLOW), p[1].saturating_sub(GLOW), (p[2] + GLOW).min(W as usize), (p[3] + GLOW).min(H as usize)];
        std::mem::swap(&mut g.px, &mut layer);
        design::layer(on_plates, || item(g, app, *k));
        std::mem::swap(&mut g.px, &mut layer);
        over(g, &layer, glow);
        rows(glow).for_each(|r| layer.data_mut()[r].fill(0));
    }
    crate::pmark(&mut pt, "items");
    *STILL.lock().unwrap() = Some((key, still, layer));
    *UNDER.lock().unwrap() = Some(under);
    saranpod_ui::mode::forget_behind();
    music_bars(g, app);
    live_icons(g, app);
    // (while Home is arranged, the line at the top says what the buttons do)
    if !app.home_edit {
        wd::status_bar(g, &app.sys, M, W as f32 - M, true);
    }
    crate::pmark(&mut pt, "live");
    if !pt.1.is_empty() {
        crate::log(&format!("home ms:{}", pt.1));
    }
}

/// How far a focused item's glow reaches past its place.
const GLOW: usize = 72;

/// An item's own place on Home, out to halfway to its neighbours. None: not on this page.
fn place(app: &App, (z, i): (u8, usize)) -> Option<Part> {
    if z == 2 {
        let (x, y) = app_place(&app.cfg, i);
        let side = (design::PITCH - IS) / 2.0;
        return (i < apps(&app.cfg).len()).then(|| part(x - side, y - 12.0, design::PITCH, design::ROWH));
    }
    widget_layout(&app.cfg).into_iter().find(|l| (zkey(l.1), l.2) == (z, i)).map(|l| part(l.3 - design::WGAP / 2.0, l.4 - 16.0, l.5 + design::WGAP, WS + 32.0))
}

/// What the page shown shows facts of: its widgets' keys and its single rounds'.
pub fn facts_of(cfg: &crate::Cfg) -> Vec<String> {
    let rounds = apps(cfg).into_iter().filter_map(|a| crate::stock::round_of(&a).map(|r| r.0.to_string()));
    widgets_of(cfg).iter().map(|s| s.k.clone()).chain(rounds).collect()
}

/// Every widget and app of the page shown, by name, and its place.
pub fn places(app: &App) -> Vec<(String, Part)> {
    let widgets = widget_layout(&app.cfg).into_iter().filter_map(|l| Some((format!("widget {}", widgets_of(&app.cfg)[l.0].k), place(app, (zkey(l.1), l.2))?)));
    let icons = apps(&app.cfg).into_iter().enumerate().filter(|(_, a)| a != GAP).filter_map(|(i, a)| Some((a.to_string(), place(app, (2, i))?)));
    widgets.chain(icons).collect()
}

/// One widget or app, as lifted as it is now.
fn item(g: &mut Gfx, app: &mut App, (z, i): (u8, usize)) {
    if z == 2 {
        if let Some(launch) = apps(&app.cfg).get(i).filter(|a| *a != GAP).cloned() {
            icon(g, app, i, &launch);
        }
    } else if let Some(l) = widget_layout(&app.cfg).into_iter().find(|l| (zkey(l.1), l.2) == (z, i)) {
        widget(g, app, l);
    }
}

fn widget(g: &mut Gfx, app: &mut App, (i, zone, zi, x0, y0, w0): Placed) {
    let key = widgets_of(&app.cfg)[i].k.clone();
    let lk = (zkey(zone), zi);
    match key.as_str() {
        "music" => music_widget(g, app, x0, y0, w0, lift(lk)),
        k => {
            // any other widget, or a big one: the Widgets page's own drawing, in this box
            let (x, y, w, h) = design::lifted(x0, y0, w0, WS, lift(lk));
            crate::draw_widget(g, app, k, x, y, w, h);
            if lift(lk) > 0.5 {
                crate::focus_widget(g, k, x, y, w, h);
            }
        }
    }
    // edit mode: the widget in your hand is marked, so you know the d-pad moves it
    if app.home_edit && app.wcarry && focused(app, zone, zi) {
        g.pill(x0 + w0 / 2.0 - 84.0, y0 + WS - 24.0, 168.0, 40.0, 20.0, color::BLUE);
        g.text(F::Semi, design::size::CAPTION, "← ↑ ↓ →", x0 + w0 / 2.0, y0 + WS + 4.0, color::WHITE, Align::Center);
    }
}

/// A round stands over the middle of the icon's place at `x`.
fn round_x(x: f32) -> f32 {
    x + (IS - design::ROUND) / 2.0
}

fn icon(g: &mut Gfx, app: &mut App, k: usize, launch: &str) {
    let (cx0, cy0) = app_place(&app.cfg, k);
    let up = lift((2, k));
    if crate::stock::round_of(launch).is_some() {
        // a round takes the place of an icon and its name
        let (x, y, d, _) = design::lifted(round_x(cx0), cy0, design::ROUND, design::ROUND, up);
        crate::draw_launch_icon(g, app, launch, x, y, d);
        if up > 0.5 {
            design::focus(g, x, y, d, d, d / 2.0);
        }
        if app.home_edit && app.carry != Some(k) {
            design::remove_mark(g, x + d * 0.15, y + d * 0.15);
        }
        return;
    }
    let tint = tile_tint(app);
    let boxed = app.cfg.home_boxes;
    let (x, y, w) = design::slot(g, cx0, cy0, IS, tint, up, boxed);
    if !LIVE.contains(&launch) {
        crate::draw_tile_art(g, app, launch, x, y, w, boxed);
    }
    design::name(g, &crate::dock_name(launch), cx0, cy0, IS, design::NAME_ROOM, up > 0.5);
    // edit mode: a "−" on each app that can go (Settings stays), as on iPhone; the one
    // being moved has none (it is in your hand)
    if app.home_edit && launch != "app:settings" && app.carry != Some(k) {
        design::remove_mark(g, x + 2.0, y + 2.0);
    }
}

fn foreground(g: &mut Gfx, app: &mut App) {
    home_dock(g, app);
    for l in widget_layout(&app.cfg) {
        widget(g, app, l);
    }
    if app.home_edit {
        // no dock: what the buttons do, along the bottom (over the page dots)
        let on_widget = matches!(app.zone, Zone::Pin | Zone::Music);
        let h: &[(&str, &str)] = if app.wcarry {
            &[("D-pad", "Move"), ("A", "Put down")]
        } else if app.zone == Zone::Music {
            &[("A", "Move"), ("X", "Small / Big"), ("B", "Done")]
        } else if on_widget {
            &[("A", "Move"), ("X", "Size"), ("Y", "Swap"), ("START", "Remove"), ("B", "Done")]
        } else if app.carry.is_some() {
            &[("D-pad", "Move anywhere"), ("A", "Put down")]
        } else {
            &[("A", "Move"), ("X", "Remove"), ("Y", "Add"), ("B", "Done")]
        };
        wd::hints_center(g, 42.0, h);
    }
    let shown = apps(&app.cfg);
    if app.carry.is_some() {
        // the empty places it can go to
        for (k, (c, r)) in cells(&widgets_of(&app.cfg)).into_iter().enumerate().filter(|(k, _)| shown.get(*k).is_none_or(|a| a == GAP)) {
            let _ = k;
            let (x, y) = design::cell(r * COLS + c, TOP);
            g.ring_rrect(x, y, IS, IS, design::radius(IS, IS, 0.0), 2.0, color::TEXT3);
        }
    }
    for (k, launch) in shown.iter().enumerate().filter(|(_, a)| *a != GAP) {
        icon(g, app, k, launch);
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

fn music_widget(g: &mut Gfx, app: &mut App, x0: f32, y0: f32, w0: f32, lf: f32) {
    let song = app.music.song.clone();
    let art = app.art.clone().filter(|_| song.is_some());
    let base = art.as_ref().map(gfx::avg_color).unwrap_or(0xff2a2440);
    // the song's colour while one is loaded; otherwise the same card as every widget
    let day = saranpod_ui::mode::light();
    let tint = if art.is_some() && day { (gfx::lighten(rich((base >> 16) & 255, (base >> 8) & 255, base & 255), 205) & color::RGB) | 0xb0000000 } else if art.is_some() { (gfx::shade(rich((base >> 16) & 255, (base >> 8) & 255, base & 255), 0.6) & 0x00ffffff) | 0x8c000000 } else { design::WIDGET_TINT };
    let (x, y, w, h) = design::tile(g, x0, y0, w0, WS, tint, lf);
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
                g.love(mx + 12.0 * k2, y + pad + 15.0 * k2, 24.0 * k2, love);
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
        g.love(x + w - pad - 17.0 * k, y + pad + cs - 16.0 * k, 34.0 * k, love); // under the level bars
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
        let (cx0, cy0) = app_place(&app.cfg, k);
        let (x, y, w, _) = design::lifted(cx0, cy0, IS, IS, lift((2, k)));
        let (ax, ay, s) = if app.cfg.home_boxes { design::art(x, y, w) } else { design::art_bare(x, y, w) };
        if launch == "app:clockapp" {
            let (h, m, _, _) = crate::time_at(None);
            design::clock_icon(g, ax, ay, s, h as u32, m as u32);
        } else {
            // focus arriving turns it from one spoke to the next, easing out, then it rests
            let e = 1.0 - (1.0 - turn).powi(3);
            let spin = if focused(app, Zone::Grid, k) { e * std::f32::consts::TAU / 3.0 } else { 0.0 };
            design::settings_icon(g, ax, ay, s, spin);
        }
    }
}

/// Three little level bars, top right of the music widget: they move while the song plays
/// (drawn every frame, over the saved layer).
fn music_bars(g: &mut Gfx, app: &mut App) {
    let song = app.music.song.clone();
    let art = app.art.clone().filter(|_| song.is_some());
    // (wherever the widget is in the row, small or big; none when it isn't there)
    let Some((_, zone, zi, x0, y0, w0)) = widget_layout(&app.cfg).into_iter().find(|l| l.1 == Zone::Music) else { return };
    let (x, y, w, h) = design::lifted(x0, y0, w0, WS, lift((zkey(zone), zi)));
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
    if w < 200.0 {
        // small: the weekday short and big enough to read, the day under it (like the icon)
        let cx = x + w / 2.0;
        g.text(F::Bold, SUB, &DAYS[wd.clamp(0, 6) as usize][..3], cx, y + h * 0.29, color::RED, Align::Center);
        g.text(F::Bold, h * 0.5, &d.to_string(), cx, y + h * 0.79, color::WHITE, Align::Center);
        return;
    }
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

/// Home's dock, like every screen's: what the buttons do here. X is Search; Y opens the App Library; Control Centre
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
    let items = [
        wd::RailItem { glyph: "check", key: "A", name: "Open", tint: true },
        wd::RailItem { glyph: "search", key: "X", name: "Search", tint: false },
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
pub const WIDGET_CHOICES: [&str; 24] = ["rounds", "photo", "panchang", "calendar", "weather", "battery", "world", "analog", "clock", "glass", "notes", "clockapp", "calc", "storage", "status", "system", "wifi", "speed", "lan", "memos", "tv", "claude", "torch", "water"];

pub fn widget_name(k: &str) -> String {
    crate::WIDGETS.iter().find(|w| w.0 == k).map(|w| w.1.to_string()).unwrap_or_else(|| k.to_string())
}

/// The app a Home widget opens (None: the widget is only to look at).
pub fn widget_app(k: &str) -> Option<&'static str> {
    Some(match k {
        "panchang" => "panchang",
        "calendar" => "calapp",
        "weather" => "weather",
        "battery" | "storage" | "status" | "system" | "rounds" => "batteryapp",
        "world" | "analog" | "clock" | "glass" | "clockapp" => "clockapp",
        "notes" | "memos" => "notes",
        "calc" => "calc",
        "claude" => "claude",
        "torch" => "torch",
        "tv" => "tv",
        "water" => "water",
        "photo" => "gallery",
        _ => return None,
    })
}

/// Put a widget on Home (from the Widgets page): on the first page with room for it and all the
/// apps there, else on a new one. The page it went to, or None when Home has it already.
pub fn put_on_home(cfg: &mut crate::Cfg, k: &str) -> Option<usize> {
    if on_home(cfg, k) {
        return None;
    }
    let last = cfg.home_more.len();
    for p in 0..=last + 1 {
        if p > last {
            cfg.home_more.push(vec![]);
        }
        let mut v = page_widgets(cfg, p);
        let n = if p > 0 { used(&cfg.home_more[p - 1]) } else if cfg.home_apps.is_empty() { 2 * COLS - 1 } else { used(&cfg.home_apps) };
        if n + 4 > app_room(cfg, p) {
            continue;
        }
        if let Some(s) = nearest(&v, &Spot::new(k, false, 0, 0), p) {
            v.push(s);
            set_widgets(cfg, p, v);
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_round_has_a_name_and_an_app() {
        for r in crate::stock::ROUNDS {
            let launch = format!("round:{}", r.0);
            assert_eq!(crate::dock_name(&launch), r.1);
            assert!(crate::stock::STOCK.iter().any(|a| a.0 == r.2), "{} opens {}", r.0, r.2);
        }
        assert!(crate::stock::round_of("app:battery").is_none() && crate::stock::round_of("round:none").is_none());
    }

    #[test]
    fn a_widget_opens_its_own_app() {
        // (the TV Remote once opened Smart Home)
        for (k, _) in crate::WIDGETS {
            if let Some(a) = widget_app(k) {
                assert!(crate::apps::APPS.contains(&a), "{k} opens {a}, which isn't an app");
                assert!(!crate::apps::APPS.contains(&k) || a == k || k == "memos", "{k} opens {a}");
            }
        }
        assert_eq!(widget_app("tv"), Some("tv"));
    }

    fn home(row: &str, pages: &[usize]) -> crate::Cfg {
        let mut c = crate::Cfg::load();
        c.page = 0;
        c.home_apps = (0..11).map(|i| format!("app:h{i}")).collect();
        c.home_rows = vec![];
        c.home_row = read_spots(row);
        c.home_more = pages.iter().map(|n| (0..*n).map(|i| format!("app:{i}")).collect()).collect();
        c
    }

    fn at(v: &[Spot], k: &str) -> (usize, usize) {
        v.iter().find(|s| s.k == k).map(|s| (s.c, s.r)).unwrap()
    }

    #[test]
    fn old_rows_stand_along_the_top_and_places_are_kept() {
        assert_eq!(write_spots(&read_spots("music,memos:big,water")), "music@0.0,memos:big@1.0"); // water never showed
        let t = "music@1.1,weather:big@0.2";
        assert_eq!(write_spots(&read_spots(t)), "music@1.1"); // one over another: left out
        let t = "music@2.0,weather:big@0.2";
        assert_eq!(write_spots(&read_spots(t)), t);
        assert_eq!(read_spots("nonsense@9.9,music@7.7").len(), 1);
    }

    #[test]
    fn a_widget_goes_up_down_and_past_others() {
        let mut v = read_spots("music,weather,claude");
        for r in 1..=2 {
            assert!(step(&mut v, 0, 0, 1, 0));
            assert_eq!(at(&v, "music"), (0, r));
        }
        assert!(!step(&mut v, 0, 0, 1, 0)); // the bottom
        assert!(step(&mut v, 0, 1, 0, 0) && at(&v, "music") == (1, 2));
        let mut v = read_spots("music,weather,claude");
        assert!(step(&mut v, 0, 1, 0, 0)); // the neighbour makes room
        assert_eq!((at(&v, "music"), at(&v, "weather"), at(&v, "claude")), ((1, 0), (0, 0), (2, 0)));
        assert!(!step(&mut v, 2, 1, 0, 0)); // the edge: the next page's turn
    }

    #[test]
    fn widgets_never_overlap_however_they_are_moved() {
        let mut v = read_spots("music,weather:big,claude@0.2,water:big@1.2");
        assert_eq!(v.len(), 4);
        for n in 0..400usize {
            let (dx, dy) = [(1, 0), (0, 1), (-1, 0), (0, -1)][(n * 7 + n / 5) % 4];
            step(&mut v, n % 4, dx, dy, 1);
            for (i, a) in v.iter().enumerate() {
                assert!(a.on_grid() && v[i + 1..].iter().all(|b| !a.touches(b)), "{v:?}");
            }
        }
    }

    #[test]
    fn a_widget_goes_to_a_new_page_and_back() {
        let mut c = home("music,weather,claude", &[]);
        assert!(widget_to_page(&mut c, 2, 1));
        assert_eq!((c.page, page_widgets(&c, 0).len(), at(&page_widgets(&c, 1), "claude")), (1, 2, (0, 0)));
        assert!(widget_to_page(&mut c, 0, 1)); // alone on the last page: no further
        assert_eq!(c.page, 1);
        assert!(widget_to_page(&mut c, 0, -1)); // back: its page goes
        assert_eq!((c.page, c.home_more.len(), c.home_rows.len()), (0, 0, 0));
        assert_eq!(at(&page_widgets(&c, 0), "claude"), (2, 0));
        assert_eq!(c.home_apps.len(), 11);
    }

    #[test]
    fn apps_a_widget_pushes_out_go_on_and_none_is_lost() {
        let mut c = home("music,weather", &[ROWS * COLS, 2]);
        assert!(widget_to_page(&mut c, 1, 1));
        assert_eq!(c.home_more.iter().map(|v| v.len()).collect::<Vec<_>>(), [20, 6]);
        assert!(!has_room(&c, 1) && has_room(&c, 2));
    }

    #[test]
    fn settings_always_has_a_place() {
        let mut c = home("music:big,weather,claude:big@0.2", &[]);
        assert!(nearest(&page_widgets(&c, 0), &Spot::new("water", false, 0, 0), 0).is_none());
        assert_eq!(apps(&c).last().map(String::as_str), Some("app:settings"));
        assert_eq!(apps(&c).len(), 4);
        // so a new one goes to a page of its own
        assert_eq!(put_on_home(&mut c, "water"), Some(1));
        assert_eq!(put_on_home(&mut c, "water"), None);
    }

    fn list(t: &str) -> Vec<String> {
        t.split(' ').map(String::from).collect()
    }

    #[test]
    fn an_app_goes_anywhere_and_the_rest_stay() {
        // into an empty place, however far: nothing else moves
        assert_eq!(put_in(&list("a - c"), "x".into(), 7, 24), list("a - c - - - - x"));
        // onto another app: that one moves over, only as far as the nearest empty place
        assert_eq!(put_in(&list("a b - d"), "x".into(), 0, 24), list("x a b d"));
        assert_eq!(put_in(&list("- b c d"), "x".into(), 2, 4), list("b c x d"));
        assert_eq!(put_in(&list("a b c -"), "x".into(), 3, 4), list("a b c x"));
    }

    #[test]
    fn a_widget_uses_up_empty_places_before_apps_move_on() {
        let mut c = home("music,weather,claude", &[1]);
        c.home_apps = list("app:settings - - a - b - - c");
        c.home_row = read_spots("music,weather,claude,notes@0.2,water:big@1.2"); // no: one place is always left
        c.home_row = read_spots("music:big,weather,claude@0.2,water@1.2");
        spill(&mut c, 0);
        let v = apps(&c);
        assert!(v.len() <= app_room(&c, 0) + 1 && ["a", "b", "c", SETTINGS].iter().all(|k| v.iter().any(|x| x == k)), "{v:?}");
        assert_eq!(c.home_more.len(), 1);
    }

    #[test]
    fn settings_can_stand_anywhere_on_the_first_page() {
        let mut c = home("music,weather,claude", &[]);
        c.home_apps = list("a app:settings - b");
        assert_eq!(apps(&c), list("a app:settings - b"));
        c.home_apps = list("a - b");
        assert_eq!(apps(&c), list("a - b app:settings"));
    }
}
