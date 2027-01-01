//! Control Centre: controls on one grid, 6 across and 4 down, laid out by the person the way Home
//! is (hold A). Every control is a round, a capsule, a tall slider or a square card; the one in
//! focus says its name and what it does now at the top, so no words are squeezed under rounds.
use crate::{geo_move, homemode_on, set_homemode, settings, sysd, Act, App, Rect4};
use crate::{B_A, B_B, B_L1, B_MENU, B_R1, B_SELECT, B_START, B_X, B_Y};
use saranpod_ui::design::{color, size};
use saranpod_ui::gfx::{self, Align, Gfx, F, H, W};
use saranpod_ui::{conf, media, mode, widgets as wd};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const COLS: usize = 6;
const ROWS: usize = 4;
const U: f32 = 122.0;
const GAP: f32 = 20.0;
const X0: f32 = (W as f32 - (COLS as f32 * U + (COLS as f32 - 1.0) * GAP)) / 2.0;
const Y0: f32 = 112.0;
const FILE: &str = "control-centre";
/// Restart and Power Off wait this long for the second press.
const SURE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Size {
    Round,
    Wide,
    Tall,
    Card,
}

impl Size {
    fn cells(self) -> (usize, usize) {
        match self {
            Size::Round => (1, 1),
            Size::Wide => (2, 1),
            Size::Tall => (1, 2),
            Size::Card => (2, 2),
        }
    }
    fn word(self) -> &'static str {
        match self {
            Size::Round => "round",
            Size::Wide => "wide",
            Size::Tall => "tall",
            Size::Card => "card",
        }
    }
}

/// Every control there is: its id, its name and the sizes it comes in, the usual one first.
const ALL: [(&str, &str, &[Size]); 19] = [
    ("wifi", "Wi-Fi", &[Size::Wide, Size::Round]),
    ("bluetooth", "Bluetooth", &[Size::Wide, Size::Round]),
    ("media", "Now Playing", &[Size::Card, Size::Wide]),
    ("bright", "Brightness", &[Size::Tall]),
    ("vol", "Volume", &[Size::Tall]),
    ("audio", "Sound Output", &[Size::Wide, Size::Round]),
    ("torch", "Flashlight", &[Size::Round, Size::Wide]),
    ("home", "Home Mode", &[Size::Round, Size::Wide]),
    ("look", "Appearance", &[Size::Round, Size::Wide]),
    ("shot", "Screenshot", &[Size::Round, Size::Wide]),
    ("notifs", "Notifications", &[Size::Wide, Size::Round]),
    ("sleep", "Screen Off", &[Size::Round, Size::Wide]),
    ("restart", "Restart", &[Size::Round, Size::Wide]),
    ("power", "Power Off", &[Size::Round, Size::Wide]),
    ("settings", "Settings", &[Size::Round, Size::Wide]),
    ("clockapp", "Clock", &[Size::Round, Size::Wide]),
    ("tv", "TV Remote", &[Size::Round, Size::Wide]),
    ("notes", "Notes", &[Size::Round, Size::Wide]),
    ("airplay", "AirPlay Receiver", &[Size::Round, Size::Wide]),
];

/// A control on the panel: which one, its size, and the place of its top left corner.
#[derive(Clone, Debug, PartialEq)]
struct Spot {
    id: &'static str,
    size: Size,
    c: usize,
    r: usize,
}

impl Spot {
    fn on_grid(&self) -> bool {
        let (w, h) = self.size.cells();
        self.c + w <= COLS && self.r + h <= ROWS
    }
    fn touches(&self, o: &Spot) -> bool {
        let ((w, h), (ow, oh)) = (self.size.cells(), o.size.cells());
        self.c < o.c + ow && o.c < self.c + w && self.r < o.r + oh && o.r < self.r + h
    }
    fn rect(&self) -> Rect4 {
        let (w, h) = self.size.cells();
        let len = |n: usize| n as f32 * U + (n as f32 - 1.0) * GAP;
        (X0 + self.c as f32 * (U + GAP), Y0 + self.r as f32 * (U + GAP), len(w), len(h))
    }
}

fn usual() -> Vec<Spot> {
    use Size::*;
    [
        ("wifi", Wide, 0, 0),
        ("bluetooth", Wide, 0, 1),
        ("media", Card, 2, 0),
        ("bright", Tall, 4, 0),
        ("vol", Tall, 5, 0),
        ("audio", Wide, 0, 2),
        ("torch", Round, 2, 2),
        ("home", Round, 3, 2),
        ("look", Round, 4, 2),
        ("shot", Round, 5, 2),
        ("notifs", Wide, 0, 3),
        ("sleep", Round, 2, 3),
        ("restart", Round, 3, 3),
        ("power", Round, 4, 3),
        ("settings", Round, 5, 3),
    ]
    .map(|(id, size, c, r)| Spot { id, size, c, r })
    .into()
}

/// The saved panel; anything that doesn't fit any more is left out.
fn read(t: &str) -> Vec<Spot> {
    let mut v: Vec<Spot> = vec![];
    for l in t.lines() {
        let p: Vec<&str> = l.split(',').collect();
        let [id, word, c, r] = p[..] else { continue };
        let Some(a) = ALL.iter().find(|a| a.0 == id) else { continue };
        let Some(&size) = a.2.iter().find(|s| s.word() == word) else { continue };
        let (Ok(c), Ok(r)) = (c.parse(), r.parse()) else { continue };
        let s = Spot { id: a.0, size, c, r };
        // (small numbers only: `on_grid` adds to them)
        if c < COLS && r < ROWS && s.on_grid() && v.iter().all(|o| o.id != s.id && !o.touches(&s)) {
            v.push(s);
        }
    }
    v
}

fn write(v: &[Spot]) -> String {
    v.iter().map(|s| format!("{},{},{},{}\n", s.id, s.size.word(), s.c, s.r)).collect()
}

static PANEL: Mutex<Option<Vec<Spot>>> = Mutex::new(None);

fn panel() -> Vec<Spot> {
    PANEL
        .lock()
        .unwrap()
        .get_or_insert_with(|| {
            let v = read(&std::fs::read_to_string(conf::settings(FILE)).unwrap_or_default());
            if v.is_empty() { usual() } else { v }
        })
        .clone()
}

fn set_panel(v: Vec<Spot>) {
    let _ = conf::write(FILE, &write(&v));
    *PANEL.lock().unwrap() = Some(v);
}

/// The free place nearest to where `s` is, the sizes as they are.
fn nearest(others: &[Spot], s: &Spot) -> Option<Spot> {
    (0..ROWS)
        .flat_map(|r| (0..COLS).map(move |c| (c, r)))
        .map(|(c, r)| Spot { c, r, ..s.clone() })
        .filter(|t| t.on_grid() && !others.iter().any(|o| o.touches(t)))
        .min_by_key(|t| t.c.abs_diff(s.c).pow(2) + t.r.abs_diff(s.r).pow(2))
}

/// Put `to` in place `i`; the ones in the way each take the free place nearest to them.
fn put(v: &[Spot], i: usize, to: Spot) -> Option<Vec<Spot>> {
    if !to.on_grid() {
        return None;
    }
    let free = |j: usize, s: &Spot| j != i && !s.touches(&to);
    let mut now: Vec<Spot> = v.iter().enumerate().filter(|(j, s)| free(*j, s)).map(|(_, s)| s.clone()).collect();
    now.push(to.clone());
    let mut out = v.to_vec();
    out[i] = to.clone();
    // the big ones first: they are the hardest to place
    let mut away: Vec<usize> = (0..v.len()).filter(|&j| j != i && v[j].touches(&to)).collect();
    away.sort_by_key(|&j| std::cmp::Reverse(v[j].size.cells().0 * v[j].size.cells().1));
    for j in away {
        let t = nearest(&now, &v[j])?;
        now.push(t.clone());
        out[j] = t;
    }
    Some(out)
}

/// Move control `i` a step; over what can't step aside, further on.
fn step(v: &[Spot], i: usize, dx: i32, dy: i32) -> Option<Vec<Spot>> {
    (1..COLS as i32).find_map(|n| {
        let (c, r) = (v[i].c as i32 + n * dx, v[i].r as i32 + n * dy);
        (c >= 0 && r >= 0).then(|| put(v, i, Spot { c: c as usize, r: r as usize, ..v[i].clone() })).flatten()
    })
}

/// Editing the panel: is one carried, and is the list of controls to add open (at which one)?
#[derive(Default)]
pub struct Edit {
    on: bool,
    carry: bool,
    add: Option<usize>,
}

pub fn start_edit(app: &mut App) {
    app.ctl = Edit { on: true, ..Default::default() };
    app.cc_confirm = None;
}

/// Is A free for a hold (nothing is being edited yet)?
pub fn can_hold(app: &App) -> bool {
    app.cc.is_some() && !app.ctl.on
}

fn to_add() -> Vec<(&'static str, &'static str, &'static [Size])> {
    let on = panel();
    ALL.iter().filter(|a| on.iter().all(|s| s.id != a.0)).copied().collect()
}

/// A button while the panel is edited: the same ones as on Home.
fn edit_button(app: &mut App, sel: usize, b: u8) {
    let mut v = panel();
    if let Some(k) = app.ctl.add {
        let list = to_add();
        match b {
            B_A => {
                let Some(a) = list.get(k) else { return app.ctl.add = None };
                let new = a.2.iter().find_map(|&size| nearest(&v, &Spot { id: a.0, size, c: v.get(sel).map_or(0, |s| s.c), r: v.get(sel).map_or(0, |s| s.r) }));
                match new {
                    Some(s) => {
                        v.push(s);
                        app.cc = Some(v.len() - 1);
                        set_panel(v);
                        app.ctl.add = None;
                    }
                    None => app.toast("No room: remove one or make one smaller"),
                }
            }
            B_X => {
                set_panel(usual());
                app.cc = Some(0);
                app.ctl.add = None;
                app.toast("Control Centre is as it came");
            }
            B_B | B_Y | B_MENU => app.ctl.add = None,
            _ => {}
        }
        return;
    }
    match b {
        B_A => app.ctl.carry = !app.ctl.carry,
        B_B | B_MENU if app.ctl.carry => app.ctl.carry = false,
        B_B | B_MENU | B_SELECT => app.ctl = Edit::default(),
        B_X => {
            let sizes = ALL.iter().find(|a| a.0 == v[sel].id).map_or(&[][..], |a| a.2);
            let at = sizes.iter().position(|s| *s == v[sel].size).unwrap_or(0);
            if sizes.len() < 2 {
                return app.toast("This one has one size");
            }
            let to = Spot { size: sizes[(at + 1) % sizes.len()], ..v[sel].clone() };
            // (at the right or bottom edge it grows the other way)
            let ((w, h), s) = (to.size.cells(), to);
            let to = Spot { c: s.c.min(COLS - w), r: s.r.min(ROWS - h), ..s };
            match put(&v, sel, to) {
                Some(n) => set_panel(n),
                None => app.toast("No room to make it bigger"),
            }
        }
        B_Y => {
            app.ctl.carry = false;
            if to_add().is_empty() {
                app.toast("Every control is here already");
            } else {
                app.ctl.add = Some(0);
            }
        }
        B_START if v.len() > 1 => {
            let gone = v.remove(sel);
            app.cc = Some(sel.min(v.len() - 1));
            app.ctl.carry = false;
            set_panel(v);
            app.toast(&format!("{} removed · Y brings it back", name_of(gone.id)));
        }
        _ => {}
    }
}

fn name_of(id: &str) -> &'static str {
    ALL.iter().find(|a| a.0 == id).map_or("", |a| a.1)
}

fn sure(app: &App, sel: usize) -> bool {
    app.cc_confirm.is_some_and(|(i, t)| i == sel && t.elapsed() < SURE)
}

fn airplay_on() -> bool {
    std::fs::read_to_string(conf::settings("airplay")).map(|s| s.trim() != "0").unwrap_or(true)
}

/// The Settings page behind a control (X).
fn page_of(id: &str) -> Option<&'static str> {
    Some(match id {
        "wifi" => "Wi-Fi",
        "bluetooth" => "Bluetooth",
        "audio" | "vol" => "Sound",
        "bright" => "Display",
        "look" => "Appearance",
        "airplay" => "Sharing",
        _ => return None,
    })
}

pub(crate) fn open_page(app: &mut App, page: &str) {
    app.cc = None;
    app.set = Some(settings::SetUi::at(page));
}

pub fn button(app: &mut App, b: u8) {
    let v = panel();
    let sel = app.cc.unwrap_or(0).min(v.len() - 1);
    if app.ctl.on {
        return edit_button(app, sel, b);
    }
    let id = v[sel].id;
    match b {
        B_B | B_SELECT => crate::close_cc(app),
        // the open apps, as everywhere on Home
        B_MENU => app.led_button(0),
        B_L1 => {
            media::send("prev");
        }
        B_R1 => {
            media::send("next");
        }
        B_START => {
            media::send("toggle");
        }
        B_X => {
            if let Some(p) = page_of(id) {
                open_page(app, p);
            }
        }
        B_A => press(app, sel, id),
        _ => {}
    }
}

fn press(app: &mut App, sel: usize, id: &'static str) {
    match id {
        "wifi" | "bluetooth" => settings::toggle(app, id),
        "airplay" => settings::toggle(app, "airplay-rx"),
        "media" if app.music.song.is_some() => {
            media::send("toggle");
        }
        "media" => {
            app.cc = None;
            app.act(Act::Music);
        }
        "audio" => open_page(app, "Bluetooth"),
        "settings" => {
            app.cc = None;
            app.act(Act::Settings);
        }
        "sleep" => app.sleep_req = true,
        "torch" | "notifs" | "clockapp" | "tv" | "notes" => {
            app.cc = None;
            app.cc_return = Some((sel, id));
            app.apps.open(id);
        }
        "home" => {
            let on = !homemode_on();
            set_homemode(on);
            app.toast(if on { "Home mode on: the time and reminders, spoken at home" } else { "Home mode off" });
        }
        "look" => {
            mode::set_choice((mode::choice() + 1) % mode::MODES.len());
            crate::pak_colours();
        }
        "shot" => {
            // the panel goes first, so the picture is of what was under it
            crate::close_cc(app);
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(700));
                sysd(&["shot"]);
            });
        }
        "restart" | "power" => {
            if sure(app, sel) {
                app.act(if id == "restart" { Act::Restart } else { Act::PowerOff });
            } else {
                app.cc_confirm = Some((sel, Instant::now()));
            }
        }
        _ => {}
    }
}

/// The d-pad: focus moves; on a slider up and down change it; a carried control moves.
pub fn hat(app: &mut App, dx: i32, dy: i32) {
    let v = panel();
    let sel = app.cc.unwrap_or(0).min(v.len() - 1);
    if let Some(k) = app.ctl.add {
        let n = to_add().len() as i32;
        let to = k as i32 + dx + dy * COLS as i32;
        if (0..n).contains(&to) {
            app.ctl.add = Some(to as usize);
        } else if dy > 0 && k as i32 / COLS as i32 != (n - 1) / COLS as i32 {
            app.ctl.add = Some(n as usize - 1);
        }
        return;
    }
    if app.ctl.carry {
        if let Some(n) = step(&v, sel, dx, dy) {
            set_panel(n);
        }
        return;
    }
    let editing = app.ctl.on;
    let rects: Vec<Rect4> = v.iter().map(Spot::rect).collect();
    match v[sel].id {
        "vol" if dy != 0 && !editing => app.sys.set_volume(app.sys.volume() - dy * 2),
        "bright" if dy != 0 && !editing => app.sys.set_brightness(app.sys.brightness() - dy),
        _ => match geo_move(&rects, sel, dx, dy) {
            Some(n) => app.cc = Some(n),
            None if dy > 0 && !editing => crate::close_cc(app), // pushed back up, like iOS
            None => {}
        },
    }
}

/// What a control says: its symbol, what it does now, is it on, and A's word.
struct Says {
    glyph: &'static str,
    now: String,
    on: bool,
    a: &'static str,
}

fn says(app: &App, id: &str, armed: bool) -> Says {
    let st = saranpod_hw::load();
    let onoff = |on: bool| if on { "On" } else { "Off" }.to_string();
    let switch = |glyph, on: bool, now: String| Says { glyph, now, on, a: if on { "Turn off" } else { "Turn on" } };
    let opens = |glyph, now: &str| Says { glyph, now: now.into(), on: false, a: "Open" };
    match id {
        "wifi" => switch("wifi", st.wifi, if !st.wifi { "Off".into() } else if app.sys.wifi() && !app.stats.ssid.is_empty() { app.stats.ssid.clone() } else { "Not connected".into() }),
        "bluetooth" => switch("bluetooth", st.bluetooth, onoff(st.bluetooth)),
        "airplay" => switch("airplay", airplay_on(), onoff(airplay_on())),
        "home" => {
            let on = homemode_on();
            switch("house", on, if !on { "Off" } else if app.sys.audio_out().0 == "bluetooth" { "Speaking" } else { "Needs a speaker" }.into())
        }
        "media" => match &app.music.song {
            Some(s) => Says { glyph: "now", now: s.title.clone(), on: false, a: if app.music.playing { "Pause" } else { "Play" } },
            None => opens("now", "Not playing"),
        },
        "audio" => {
            let (k, n) = app.sys.audio_out();
            Says { glyph: app.sys.audio_icon(), now: if k == "speaker" { "Speaker".into() } else { n }, on: k != "speaker", a: "Change" }
        }
        "vol" => Says { glyph: "speaker", now: format!("{}%", app.sys.volume() * 5), on: false, a: "" },
        "bright" => Says { glyph: "sun", now: format!("{}%", app.sys.brightness() * 10), on: false, a: "" },
        "look" => Says { glyph: "palette", now: ["Dark", "Light", "Natural", "Automatic"][mode::choice() % 4].into(), on: false, a: "Next" },
        "notifs" => {
            let n = saranpod_ui::notify::history().len();
            opens("bell", &if n == 0 { "None".to_string() } else { format!("{n} recent") })
        }
        "torch" => opens("torch", "Off"),
        "shot" => Says { glyph: "photo", now: "Of the screen behind".into(), on: false, a: "Take" },
        "sleep" => Says { glyph: "moon", now: "Music keeps playing".into(), on: false, a: "Turn off" },
        "restart" | "power" => Says { glyph: if id == "power" { "power" } else { "restart" }, now: if armed { "Press A again" } else { "Asks once more" }.into(), on: false, a: if armed { "Yes" } else { name(id) } },
        "clockapp" => opens("recent", &saranpod_ui::clock_line()),
        "tv" => opens("remote", "Android TV"),
        "notes" => opens("memo", "Your notes"),
        _ => opens("gear", "All settings"),
    }
}

fn name(id: &str) -> &'static str {
    if id == "power" { "Power off" } else { "Restart" }
}

// ---------------------------------------------------------------- drawing

/// Where each control is drawn: it glides to its place (about 0.15 s), unless Reduce Motion is on.
static AT: Mutex<Option<(Instant, HashMap<&'static str, Rect4>)>> = Mutex::new(None);

/// Still gliding: draw again.
pub fn moving(app: &App) -> bool {
    app.cc.is_some() && app.ctl.on && AT.lock().unwrap().as_ref().is_some_and(|(_, m)| panel().iter().any(|s| m.get(s.id).is_some_and(|r| *r != s.rect())))
}

fn glide(v: &[Spot]) -> Vec<Rect4> {
    let mut at = AT.lock().unwrap();
    let (last, m) = at.get_or_insert_with(|| (Instant::now(), HashMap::new()));
    let dt = last.elapsed();
    *last = Instant::now();
    // (opened anew: everything is in its place)
    let k = if dt > Duration::from_millis(400) || crate::anim::reduced() { 1.0 } else { 1.0 - (-dt.as_secs_f32() / 0.045).exp() };
    m.retain(|id, _| v.iter().any(|s| s.id == *id));
    v.iter()
        .map(|s| {
            let to = s.rect();
            let r = m.entry(s.id).or_insert(to);
            let go = |a: f32, b: f32| if (b - a).abs() < 1.0 { b } else { a + (b - a) * k };
            *r = (go(r.0, to.0), go(r.1, to.1), go(r.2, to.2), go(r.3, to.3));
            *r
        })
        .collect()
}

/// A round of glass; lit (the accent, white in Noir) when it is on. Returns the ink on it.
fn disc(g: &mut Gfx, cx: f32, cy: f32, r: f32, on: bool, glass: bool) -> u32 {
    let noir = gfx::noir();
    if on {
        g.circle(cx, cy, r, if noir { color::WHITE } else { saranpod_ui::theme::accent() });
        return if noir { color::BLACK } else { saranpod_ui::design::on_accent(saranpod_ui::theme::accent()) };
    }
    if glass {
        g.glass(cx - r, cy - r, 2.0 * r, 2.0 * r, r);
    } else {
        g.circle(cx, cy, r, color::FILL2);
    }
    color::WHITE
}

pub fn draw(g: &mut Gfx, app: &mut App) {
    let v = panel();
    let sel = app.cc.unwrap_or(0).min(v.len() - 1);
    if gfx::noir() {
        g.rect(0.0, 0.0, W as f32, H as f32, color::NOIR_VEIL);
    } else {
        g.frost_behind();
        g.rect(0.0, 0.0, W as f32, H as f32, color::SHADOW);
    }
    if let Some(k) = app.ctl.add {
        return draw_add(g, k);
    }
    // what is in focus, and what it does now
    let right = X0 + COLS as f32 * U + (COLS as f32 - 1.0) * GAP;
    let (pct, chg) = app.sys.battery();
    g.battery(right - 56.0, 62.0, pct, chg, color::WHITE);
    let id = v[sel].id;
    let s = says(app, id, sure(app, sel));
    let title = name_of(id);
    let tx = X0 + 6.0 + g.fonts.width(F::Bold, size::TITLE3, title) + 18.0;
    let now = g.fit(F::Med, size::BODY, &s.now, right - 90.0 - tx);
    // one line, one ink: both parts dark or both light, whatever is behind each
    let end = tx + g.fonts.width(F::Med, size::BODY, &now);
    let (ink, soft) = g.ink_line(X0 + 6.0, 45.0, end - X0 - 6.0, 36.0);
    let _keep = mode::as_is();
    g.text(F::Bold, size::TITLE3, title, X0 + 6.0, 75.0, ink, Align::Left);
    g.text(F::Med, size::BODY, &now, tx, 75.0, soft, Align::Left);
    drop(_keep);

    let rects = glide(&v);
    if app.ctl.on {
        // the free places, faintly
        for (c, r) in (0..ROWS).flat_map(|r| (0..COLS).map(move |c| (c, r))) {
            let e = Spot { id: "", size: Size::Round, c, r };
            if !v.iter().any(|s| s.touches(&e)) {
                let (x, y, w, _) = e.rect();
                g.ring(x + w / 2.0, y + w / 2.0, w / 2.0 - 10.0, 2.0, color::TEXT3);
            }
        }
    }
    // the carried one last, over the others
    let order = (0..v.len()).filter(|&i| i != sel).chain([sel]);
    for i in order {
        let (s, r) = (&v[i], rects[i]);
        let armed = i == sel && sure(app, sel);
        let lift = if i == sel && app.ctl.carry { 6.0 } else { 0.0 };
        let r = (r.0 - lift, r.1 - lift, r.2 + 2.0 * lift, r.3 + 2.0 * lift);
        control(g, app, s, r, armed);
        if i == sel {
            g.focus_card(r.0, r.1, r.2, r.3, corner(s.size, r));
        }
    }
    let y = Y0 + ROWS as f32 * U + (ROWS as f32 - 1.0) * GAP + 58.0;
    if app.ctl.carry {
        wd::hints_center(g, y, &[("D-pad", "Move"), ("A", "Put down")]);
    } else if app.ctl.on {
        wd::hints_center(g, y, &[("A", "Move"), ("X", "Size"), ("Y", "Add"), ("START", "Remove"), ("B", "Done")]);
    } else {
        let mut h: Vec<(&str, &str)> = vec![if s.a.is_empty() { ("↕", "Adjust") } else { ("A", s.a) }];
        if page_of(id).is_some() {
            h.push(("X", "Settings"));
        }
        h.push(("HOLD A", "Edit"));
        wd::hints_center(g, y, &h);
    }
}

fn corner(size: Size, r: Rect4) -> f32 {
    if size == Size::Card { 44.0 } else { r.2.min(r.3) / 2.0 }
}

fn control(g: &mut Gfx, app: &App, s: &Spot, (x, y, w, h): Rect4, armed: bool) {
    let r = corner(s.size, (x, y, w, h));
    let t = says(app, s.id, armed);
    match (s.size, s.id) {
        (Size::Tall, id) => slider(g, app, id == "vol", x, y, w, h),
        (Size::Card, _) => player(g, app, x, y, w, h, r),
        (Size::Round, _) => {
            let ink = if armed {
                g.circle(x + r, y + r, r, color::RED);
                color::WHITE
            } else {
                disc(g, x + r, y + r, r, t.on, true)
            };
            g.glyph(t.glyph, x + r, y + r - if t.glyph == "wifi" { 4.0 } else { 0.0 }, 52.0, ink);
        }
        (Size::Wide, id) => {
            g.glass(x, y, w, h, r);
            let cy = y + h / 2.0;
            let d = 41.0;
            let cx = x + 20.0 + d;
            let art = app.art.clone().filter(|_| id == "media" && app.music.song.is_some());
            if let Some(a) = art {
                g.image(&a, cx - d, cy - d, 2.0 * d, 2.0 * d, d, 1.0);
            } else {
                let ink = if armed {
                    g.circle(cx, cy, d, color::RED);
                    color::WHITE
                } else {
                    disc(g, cx, cy, d, t.on, false)
                };
                g.glyph(t.glyph, cx, cy - if t.glyph == "wifi" { 3.0 } else { 0.0 }, 40.0, ink);
            }
            let (tx, room) = (cx + d + 16.0, x + w - 24.0 - (cx + d + 16.0));
            let n = g.fit(F::Semi, size::CAPTION, short(id), room);
            g.text(F::Semi, size::CAPTION, &n, tx, cy - 5.0, color::WHITE, Align::Left);
            // (the whole of it is at the top when this one is in focus)
            let now = match t.now.as_str() {
                "Not connected" => "On",
                "Not playing" => "Open",
                "Needs a speaker" => "On",
                "Asks once more" => "Press A",
                "Press A again" => "Sure?",
                "Music keeps playing" => "Turn off",
                "Of the screen behind" => "Take one",
                now => now,
            };
            let n = g.fit(F::Med, size::CAPTION, now, room);
            g.text(F::Med, size::CAPTION, &n, tx, cy + 27.0, color::TEXT2, Align::Left);
        }
    }
}

/// A tall slider, filled from the bottom.
fn slider(g: &mut Gfx, app: &App, vol: bool, x: f32, y: f32, w: f32, h: f32) {
    let r = w / 2.0;
    let v = if vol { app.sys.volume() as f32 / 20.0 } else { app.sys.brightness() as f32 / 10.0 };
    g.glass(x, y, w, h, r);
    if let Some(p) = gfx::rrect(x, y, w, h, r) {
        let mut mask = tiny_skia::Mask::new(W, H).unwrap();
        mask.fill_path(&p, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
        let fh = h * v.clamp(0.0, 1.0);
        if let Some(rc) = tiny_skia::Rect::from_xywh(x, y + h - fh, w, fh.max(1.0)) {
            let _keep = mode::as_is(); // filled white in both modes
            g.px.fill_rect(rc, &gfx::paint(color::WHITE), tiny_skia::Transform::identity(), Some(&mask));
        }
    }
    if mode::light() {
        g.ring_rrect(x, y, w, h, r, 1.5, color::FILL); // white on a light page needs an edge
    }
    let full = v > 0.2;
    let _keep = full.then(mode::as_is); // dark on the white
    g.glyph(if vol { "speaker" } else { "sun" }, x + r, y + h - 50.0, 46.0, if full { color::BLACK } else { color::WHITE });
}

/// The song: its cover and name, and the keys (they only show; A, L1 and R1 are the buttons).
fn player(g: &mut Gfx, app: &App, x: f32, y: f32, w: f32, h: f32, r: f32) {
    g.glass(x, y, w, h, r);
    let ms = &app.music;
    let (ax, ay, s) = (x + 24.0, y + 24.0, 104.0);
    match app.art.clone().filter(|_| ms.song.is_some()) {
        Some(img) => g.image(&img, ax, ay, s, s, 20.0, 1.0),
        None => {
            g.pill(ax, ay, s, s, 20.0, color::FILL2);
            g.glyph("now", ax + s / 2.0, ay + s / 2.0, 48.0, color::TEXT2);
        }
    }
    let k = if app.music.playing { "pause" } else { "play" };
    let (cx, cy) = (x + w - 24.0 - 41.0, ay + s / 2.0);
    g.circle(cx, cy, 41.0, color::SELECTED);
    if k == "pause" {
        g.pause(cx, cy, 32.0, color::ON_SELECTED);
    } else {
        g.play(cx + 3.0, cy, 34.0, color::ON_SELECTED);
    }
    let (t, a) = match &ms.song {
        Some(sg) => (sg.title.clone(), sg.artist.clone()),
        None => ("Not Playing".into(), "A opens Music".into()),
    };
    let t = g.fit(F::Semi, size::BODY, &t, w - 48.0);
    g.text(F::Semi, size::BODY, &t, x + 24.0, y + h - 78.0, color::WHITE, Align::Left);
    let a = g.fit(F::Med, size::CAPTION, &a, w - 48.0);
    g.text(F::Med, size::CAPTION, &a, x + 24.0, y + h - 38.0, color::TEXT2, Align::Left);
}

/// The controls that can be added: rounds with their names.
fn draw_add(g: &mut Gfx, k: usize) {
    let list = to_add();
    g.text(F::Bold, size::TITLE3, "Add a control", X0 + 6.0, 75.0, color::WHITE, Align::Left);
    for (i, a) in list.iter().enumerate() {
        let (c, r) = (i % COLS, i / COLS);
        let (x, y) = (X0 + c as f32 * (U + GAP), Y0 + 10.0 + r as f32 * (U + 66.0));
        let ink = disc(g, x + U / 2.0, y + U / 2.0, U / 2.0, false, true);
        g.glyph(icon(a.0), x + U / 2.0, y + U / 2.0, 52.0, ink);
        if i == k {
            g.focus_card(x, y, U, U, U / 2.0);
        }
        let n = g.fit(F::Med, size::CAPTION, short(a.0), U + GAP - 6.0);
        g.text(F::Med, size::CAPTION, &n, x + U / 2.0, y + U + 34.0, if i == k { color::WHITE } else { color::TEXT2 }, Align::Center);
    }
    wd::hints_center(g, H as f32 - 50.0, &[("A", "Add"), ("X", "Reset all"), ("B", "Back")]);
}

fn icon(id: &str) -> &'static str {
    match id {
        "wifi" => "wifi",
        "bluetooth" => "bluetooth",
        "media" => "now",
        "bright" => "sun",
        "vol" | "audio" => "speaker",
        "torch" => "torch",
        "home" => "house",
        "look" => "palette",
        "shot" => "photo",
        "notifs" => "bell",
        "sleep" => "moon",
        "restart" => "restart",
        "power" => "power",
        "clockapp" => "recent",
        "tv" => "remote",
        "notes" => "memo",
        "airplay" => "airplay",
        _ => "gear",
    }
}

/// A name that fits under a round or in a capsule.
fn short(id: &str) -> &'static str {
    match id {
        "media" => "Music",
        "bright" => "Light",
        "audio" => "Sound",
        "torch" => "Torch",
        "home" => "Home",
        "look" => "Look",
        "shot" => "Picture",
        "notifs" => "Alerts",
        "airplay" => "AirPlay",
        "tv" => "TV",
        "sleep" => "Screen",
        "power" => "Power",
        _ => name_of(id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(v: &[Spot]) -> bool {
        v.iter().enumerate().all(|(i, a)| a.on_grid() && v[i + 1..].iter().all(|b| !a.touches(b) && a.id != b.id))
    }

    #[test]
    fn the_usual_panel_is_full_and_comes_back_from_its_file() {
        let v = usual();
        assert!(whole(&v));
        assert_eq!(v.iter().map(|s| s.size.cells().0 * s.size.cells().1).sum::<usize>(), COLS * ROWS);
        assert_eq!(read(&write(&v)), v);
    }

    #[test]
    fn a_broken_file_gives_no_overlaps() {
        assert!(read("wifi,wide,5,0\nnope,round,0,0\nvol,round,0,0\nmedia,card,99999999999999999999,1\nx").is_empty());
        assert_eq!(read("wifi,wide,0,0\nbluetooth,wide,1,0\nwifi,round,4,0").len(), 1);
    }

    #[test]
    fn moving_anything_anywhere_never_overlaps_or_loses_one() {
        let mut v = usual();
        v.truncate(12);
        for n in 0..4000usize {
            let (dx, dy) = [(1, 0), (0, 1), (-1, 0), (0, -1)][(n / 3 + n % 7) % 4];
            if let Some(t) = step(&v, (n * 5 + n / 11) % v.len(), dx, dy) {
                assert!(whole(&t) && t.len() == v.len(), "{t:?}");
                v = t;
            }
        }
    }
}
