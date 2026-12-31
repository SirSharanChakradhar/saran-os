//! Stock apps that come with Saran: Clock (world clocks, stopwatch, timer), Calculator and
//! Weather. They open as pop-up sheets like the other small apps (apps.rs) and are listed
//! in the App Library under "Saran". Weather asks Open-Meteo (free, no account) on a worker
//! thread; nothing here blocks the screen.
use saranpod_ui::design::{color, size};
use crate::{B_A, B_B, B_L1, B_MENU, B_R1, B_START, B_SELECT, B_X, B_Y};
use saranpod_ui::gfx::{Align, F, Gfx, H, W};
use saranpod_ui::alarm::{self, Alarm};
use saranpod_ui::widgets as wd;
use serde_json::json;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// The stock apps: (key, name, icon in res/cuscon).
pub const STOCK: [(&str, &str, &str); 14] = [
    ("storeapp", "Store", "galaxy_store"), // first: the folder's preview shows it
    ("clockapp", "Clock", "clock"),
    ("calc", "Calculator", "calculator"),
    ("weather", "Weather", "weather_google"),
    ("notes", "Notes", "samsung_notes"),
    ("panchang", "Panchang", "moon"),
    ("torch", "Flashlight", "torch"),
    ("calapp", "Calendar", "calendar"),
    ("batteryapp", "Battery", "accubattery"),
    ("files", "Files", "files"),
    ("fitapp", "Fitness", "samsung_health"), // its own program (saran-fit), not a sheet
    ("notifs", "Notifications", "autonotification"),
    ("homeapp", "Smart Home", "home_assistant"),
    ("gallery", "Gallery", "photos"),
];

/// Apps whose buttons sit in a dock along the bottom, so their content can use the full width.
pub fn horizontal(key: &str) -> bool {
    key == "calapp"
}

/// Full-screen content: the buttons fold away while you move (see widgets::rail_immersive).
pub fn immersive(key: &str) -> bool {
    matches!(key, "calapp" | "gallery")
}

/// Its name, by key.
pub fn name(key: &str) -> &'static str {
    STOCK.iter().find(|s| s.0 == key).map(|s| s.1).unwrap_or("")
}

pub fn is_stock(key: &str) -> bool {
    STOCK.iter().any(|s| s.0 == key)
}

const TABS: [&str; 4] = ["World", "Alarm", "Stopwatch", "Timer"];
const ALARM: usize = 1;
const WATCH: usize = 2;
const TIMER: usize = 3;

#[derive(Default)]
pub struct Clock {
    tab: usize,
    sel: usize,
    picking: Option<usize>, // adding a city: highlighted row of ZONES
    // alarms
    alarms: Vec<Alarm>,
    asel: usize,               // the row; after the last alarm comes "Add Alarm"
    edit: Option<Edit>,        // setting one
    sure: Option<Instant>,     // X pressed once: again deletes it
    // stopwatch
    sw_start: Option<Instant>,
    sw_kept: Duration,
    laps: Vec<Duration>,
    // timer
    t_set: u64, // seconds
    t_end: Option<Instant>,
    t_left: Option<Duration>, // paused with this much left
    t_sleep: bool,            // at its end the music stops (else it rings)
}

/// Setting an alarm: which one (none = new), as it is now, and the part being changed
/// (0 the hour, 1 the minutes, 2 to 8 the days from Monday).
struct Edit {
    which: Option<usize>,
    alarm: Alarm,
    at: usize,
}

#[derive(Default)]
pub struct Calc {
    expr: String,
    result: Option<String>, // the last answer (shown big until a new key)
    key: usize,
    pub last: Option<(String, String)>, // the last sum and its answer, for the widget
    hist: Vec<(String, String)>,        // the tape: recent sums, newest first
}

#[derive(Clone, Default)]
pub struct Weather {
    pub place: String,
    pub now: Option<(f32, f32, i32, i32, f32)>, // temp, feels like, code, humidity, wind
    pub days: Vec<(String, i32, f32, f32, i32)>, // weekday, code, max, min, rain %
    pub hours: Vec<(String, i32, f32, bool)>,    // "Now"/"4 PM", code, temp, daytime
    pub day: bool,                               // daytime now (the sky colour)
    pub sun: (String, String),                   // today's sunrise, sunset ("5:12 AM")
    pub uv: f32,
    pub coords: Option<(f64, f64)>, // where (Panchang uses it for sunrise)
    pub loading: bool,
    pub error: Option<String>,
    pub when: Option<Instant>,
}

pub struct Stock {
    pub store: crate::store::Store,
    pub home: crate::homeapp::HomeApp,
    pub gallery: crate::gallery::Gallery,
    cal: Cal,
    files: Files,
    pub notes: Notes,
    pub torch: Torch,
    notifs: Vec<saranpod_ui::notify::Note>, // the Notifications app: kept ones, newest first
    nsel: usize,
    nclear: Option<Instant>, // X pressed once: press again to clear all
    pan: Option<(i64, crate::panchang::Day)>, // worked out once a minute
    ntx: Sender<NotesMsg>,
    nrx: Receiver<NotesMsg>,
    pub clock: Clock,
    pub calc: Calc,
    pub weather: Weather,
    tx: Sender<Weather>,
    rx: Receiver<Weather>,
    tick: Instant,
    tried: Option<Instant>, // the last weather fetch, so the widget refreshes on its own
    weather_at: u64,        // when the weather shown came, in seconds since the start (sleep counts)
}

const CLOCK_KEPT: &str = "clock.json"; // in data/state: a restart or an update keeps the timer going

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl Stock {
    pub fn new() -> Stock {
        let (tx, rx) = channel();
        let (ntx, nrx) = channel();
        Stock {
            store: crate::store::Store::default(),
            home: crate::homeapp::HomeApp::default(),
            gallery: crate::gallery::Gallery::default(),
            cal: Cal::default(),
            files: Files::default(),
            notes: Notes::default(),
            torch: Torch { level: 10, leds: app_cfg("torch_leds").as_deref() != Some("0"), ..Default::default() },
            pan: None,
            notifs: vec![],
            nsel: 0,
            nclear: None,
            ntx,
            nrx, clock: Self::clock_back(), calc: Calc::default(), weather: Weather::default(), weather_at: 0, tx, rx, tick: Instant::now(), tried: None }
    }

    /// Called every pass: weather results, the timer ending, and a redraw while a clock runs.
    /// Returns whether to draw again.
    pub fn poll(&mut self, open: Option<&str>) -> bool {
        let mut redraw = self.store.poll() && open == Some("storeapp");
        redraw |= self.home.poll(open == Some("homeapp"));
        redraw |= self.gallery.poll(open == Some("gallery"));
        while let Ok(w) = self.rx.try_recv() {
            if w.error.is_none() {
                self.weather_at = saranpod_hw::since_start();
            }
            self.weather = w;
            redraw = true;
        }
        // the widget keeps itself fresh: every 10 minutes (the rain radar has
        // a new picture that often), time asleep included (a minute after
        // a failure: Wi-Fi is seldom up at once after sleep). Until the first
        // success it tries every 20 s: right after boot Wi-Fi isn't up yet, and the widget would
        // say "No connection" for 5 minutes
        let stale = self.weather.now.is_none() || saranpod_hw::since_start() > self.weather_at + 600;
        let wait = if self.weather.now.is_none() { 20 } else { 60 };
        if stale && !self.weather.loading && self.tried.is_none_or(|t| t.elapsed() > Duration::from_secs(wait)) {
            self.fetch_weather(&Default::default());
        }
        while let Ok(m) = self.nrx.try_recv() {
            redraw = true;
            match m {
                NotesMsg::List(Ok(l)) => {
                    // on the same note, though newer ones came in above it
                    let on = self.notes.list.get(self.notes.sel).map(|m| m.created);
                    self.notes.list = l;
                    match on.and_then(|c| self.notes.list.iter().position(|m| m.created == c)) {
                        Some(i) => self.notes.sel = i,
                        None if self.notes.sel >= self.notes.list.len() => (self.notes.sel, self.notes.view) = (0, None),
                        None => {}
                    }
                    self.notes.error = None;
                    self.notes.loading = false;
                    self.notes.when = Some(Instant::now());
                }
                NotesMsg::List(Err(e)) => {
                    self.notes.error = Some(e);
                    self.notes.loading = false;
                }
                NotesMsg::Posted(ok) => {
                    self.notes.status = Some((if ok { "Saved to Memos" } else { "Couldn't save: no connection" }.into(), Instant::now()));
                    if ok {
                        self.fetch_notes();
                    }
                }
            }
        }
        // the flashlight gives the screen back when it closes, however it closed
        if self.torch.saved.is_some() && open != Some("torch") {
            self.torch.off();
        }
        if open == Some("panchang") && self.tick.elapsed() > Duration::from_secs(20) {
            self.tick = Instant::now();
            redraw = true;
        }
        // the timer ended: sysd rings it, on any screen (sysd/src/ring.rs)
        if self.clock.t_end.is_some_and(|e| Instant::now() >= e) {
            self.clock.t_end = None;
            redraw = true;
        }
        // a running clock face: about 10 frames a second
        if open == Some("clockapp") && self.tick.elapsed() > Duration::from_millis(100) {
            self.tick = Instant::now();
            redraw = true;
        }
        redraw
    }

    pub fn open(&mut self, key: &str, cfg: &std::collections::HashMap<String, String>) {
        if key == "weather" && !self.weather.loading && self.weather.when.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) {
            self.fetch_weather(cfg);
        }
        if key == "calc" {
            self.calc.key = 19; // on "="
        }
        if key == "notes" {
            self.notes.view = None;
            if self.notes.when.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
                self.fetch_notes();
            }
        }
        if key == "clockapp" {
            self.clock.alarms = alarm::load();
            (self.clock.edit, self.clock.sure) = (None, None);
        }
        if key == "torch" {
            self.torch.on();
        }
        if key == "calapp" {
            self.cal = Cal::default();
        }
        if key == "homeapp" {
            self.home.open();
        }
        if key == "gallery" {
            self.gallery.open();
        }
        if key == "storeapp" {
            self.store.open();
        }
        if key == "notifs" {
            self.notifs = saranpod_ui::notify::history();
            self.nsel = 0;
            self.nclear = None;
        }
        if key == "files" && self.files.dir.is_none() {
            self.files = Files::default();
        }
    }

    /// Where you are in an app, to carry on from later (switcher::keep).
    pub fn state(&self, key: &str) -> String {
        match key {
            "notes" => {
                let n = &self.notes;
                let list: Vec<_> = n.list.iter().map(|m| json!([m.content, m.created, m.pinned])).collect();
                json!({"sel": n.sel, "view": n.view, "draft": n.kb.as_ref().map(|k| &k.text), "list": list})
            }
            "calapp" => json!({"day": self.cal.day, "pick": self.cal.pick}),
            "calc" => json!({"expr": self.calc.expr, "result": self.calc.result, "hist": self.calc.hist, "last": self.calc.last, "key": self.calc.key}),
            "files" => json!({"dir": self.files.dir, "sel": self.files.sel, "sort": self.files.sort, "view": self.files.view}),
            "gallery" => json!({"at": self.gallery.place()}),
            _ => json!({}), // Clock keeps itself (clock_keep); Weather has nothing to keep
        }
        .to_string()
    }

    /// Left open: a new visit must not find the keyboard half open twice.
    pub fn left(&mut self, key: &str) {
        if key == "notes" {
            self.notes.kb = None;
        }
    }

    pub fn restore(&mut self, key: &str, t: &str) {
        let v: serde_json::Value = serde_json::from_str(t).unwrap_or_default();
        let n = |k: &str| v[k].as_u64().unwrap_or(0) as usize;
        let text = |k: &str| v[k].as_str().map(String::from);
        let pairs = |v: &serde_json::Value| serde_json::from_value(v.clone()).ok();
        match key {
            "notes" => {
                if self.notes.list.is_empty() {
                    self.notes.list = v["list"].as_array().into_iter().flatten().map(|m| crate::apps::Memo { content: m[0].as_str().unwrap_or("").into(), created: m[1].as_i64().unwrap_or(0), pinned: m[2].as_bool().unwrap_or(false) }).collect();
                }
                self.notes.sel = n("sel").min(self.notes.list.len().saturating_sub(1));
                self.notes.view = v["view"].as_u64().map(|l| l as usize).filter(|_| !self.notes.list.is_empty());
                self.notes.kb = text("draft").map(|t| saranpod_ui::keyboard::Keyboard::new("New Note", &t, 1000).keeps());
            }
            "gallery" => self.gallery.back_to(&text("at").unwrap_or_default()),
            "calapp" => (self.cal.day, self.cal.pick) = (n("day") as u64, v["pick"].as_bool().unwrap_or(false)),
            "calc" => {
                let c = &mut self.calc;
                (c.expr, c.result, c.key) = (text("expr").unwrap_or_default(), text("result"), n("key"));
                c.hist = pairs(&v["hist"]).unwrap_or_default();
                c.last = serde_json::from_value(v["last"].clone()).unwrap_or(None);
            }
            "files" => {
                self.files.dir = text("dir").map(Into::into);
                self.files.sort = n("sort") as u8;
                self.files.sel = n("sel");
                self.files.load();
                self.files.view = serde_json::from_value(v["view"].clone()).unwrap_or(None);
            }
            _ => {}
        }
    }

    /// Home ends while another app runs: the timer and the stopwatch go on by the clock.
    pub fn clock_keep(&self) {
        let c = &self.clock;
        let now = now_ms();
        let v = json!({
            "tab": c.tab, "set": c.t_set, "sleep": c.t_sleep,
            "end": c.t_end.map(|e| now + e.saturating_duration_since(Instant::now()).as_millis() as u64),
            "left": c.t_left.map(|d| d.as_millis() as u64),
            "sw": c.sw_start.map(|s| now - s.elapsed().as_millis() as u64),
            "sw_kept": c.sw_kept.as_millis() as u64,
            "laps": c.laps.iter().map(|d| d.as_millis() as u64).collect::<Vec<_>>(),
        });
        saranpod_hw::write_atomic(&saranpod_hw::conf::state(CLOCK_KEPT), &v.to_string());
    }

    fn clock_back() -> Clock {
        let v: serde_json::Value = std::fs::read_to_string(saranpod_hw::conf::state(CLOCK_KEPT)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let ms = |k: &str| v[k].as_u64();
        let (now, at) = (now_ms(), Instant::now());
        Clock {
            tab: ms("tab").unwrap_or(0).min(TIMER as u64) as usize,
            t_set: ms("set").unwrap_or(300),
            t_sleep: v["sleep"].as_bool().unwrap_or(false),
            t_end: ms("end").filter(|&e| e > now).map(|e| at + Duration::from_millis(e.saturating_sub(now))),
            t_left: ms("left").map(Duration::from_millis),
            sw_start: ms("sw").and_then(|s| at.checked_sub(Duration::from_millis(now.saturating_sub(s)))),
            sw_kept: Duration::from_millis(ms("sw_kept").unwrap_or(0)),
            laps: v["laps"].as_array().into_iter().flatten().filter_map(|l| l.as_u64()).map(Duration::from_millis).collect(),
            ..Default::default()
        }
    }

    pub fn fetch_weather(&mut self, cfg: &std::collections::HashMap<String, String>) {
        self.weather.loading = true;
        self.weather.error = None;
        let tx = self.tx.clone();
        let keep = self.weather.clone();
        // a place set in apps.cfg (weather=<lat>,<lon>,<name>), or the time zone's city
        let _ = cfg;
        self.tried = Some(Instant::now());
        let fixed = app_cfg("weather").or_else(|| app_cfg("weather_place"));
        let fahrenheit = app_cfg("weather_units").as_deref() == Some("f");
        let zone = crate::settings::zone_now();
        std::thread::spawn(move || {
            let mut w = keep;
            w.loading = false;
            match weather_get(fixed, &zone, fahrenheit) {
                Ok(n) => {
                    w = n;
                    w.when = Some(Instant::now());
                }
                Err(e) => w.error = Some(e),
            }
            let _ = tx.send(w);
        });
    }

    /// A button. Returns true to close the app.
    pub fn button(&mut self, key: &str, b: u8, cfg: &std::collections::HashMap<String, String>) -> bool {
        match key {
            "clockapp" => {
                let close = self.clock_button(b);
                self.clock_keep(); // (the Brick may restart before it is closed)
                close
            }
            "calc" => self.calc_button(b),
            "notes" => self.notes_button(b),
            "torch" => self.torch_button(b),
            "panchang" | "batteryapp" => matches!(b, B_B | B_MENU),
            "calapp" => self.cal_button(b),
            "files" => self.files_button(b),
            "storeapp" => self.store.button(b),
            "homeapp" => self.home.button(b),
            "gallery" => self.gallery.button(b),
            "notifs" => match b {
                B_B | B_MENU => true,
                B_X if !self.notifs.is_empty() => {
                    if self.nclear.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
                        saranpod_ui::notify::clear_history();
                        self.notifs.clear();
                        self.nclear = None;
                    } else {
                        self.nclear = Some(Instant::now());
                    }
                    false
                }
                _ => false,
            },
            "weather" => match b {
                B_B | B_MENU => true,
                B_A | B_X | B_Y => {
                    if !self.weather.loading {
                        self.fetch_weather(cfg);
                    }
                    false
                }
                _ => false,
            },
            _ => true,
        }
    }

    pub fn hat(&mut self, key: &str, dx: i32, dy: i32) {
        match key {
            "clockapp" => self.clock_hat(dx, dy),
            "notes" => self.notes_hat(dx, dy),
            "calapp" => {
                // 0 means today: start from today, not 1 January 1970
                if self.cal.day == 0 {
                    self.cal.day = Self::today().max(1) as u64;
                }
                let c = &mut self.cal;
                c.day = c.day.saturating_add_signed((dx + dy * 7) as i64);
                c.pick = true;
            }
            "files" => self.files_hat(dy),
            "storeapp" => self.store.hat(dx, dy),
            "homeapp" => self.home.hat(dx, dy),
            "gallery" => self.gallery.hat(dx, dy),
            "notifs" if !self.notifs.is_empty() => {
                self.nsel = (self.nsel as i32 + dy).clamp(0, self.notifs.len() as i32 - 1) as usize;
                self.nclear = None;
            }
            "torch" => {
                let t = &mut self.torch;
                t.level = (t.level - dy).clamp(1, 10);
                if dx != 0 {
                    t.color = (t.color as i32 + dx).rem_euclid(TORCH.len() as i32) as usize;
                }
                t.apply();
            }
            "calc" => {
                let k = self.calc.key as i32;
                let (r, c) = ((k / 4 + dy).clamp(0, 4), (k % 4 + dx).clamp(0, 3));
                self.calc.key = (r * 4 + c) as usize;
            }
            _ => {}
        }
    }

    pub fn hints(&self, key: &str) -> (Vec<(&'static str, &'static str)>, Vec<(&'static str, &'static str)>) {
        let (mut l, r) = self.hints_app(key);
        if self.notes.kb.is_some() && key == "notes" {
            return (vec![], vec![]); // (the keyboard has its own hints)
        }
        if key != "storeapp" && key != "homeapp" && key != "gallery" && self.clock.edit.is_none() && self.clock.picking.is_none() {
            l.insert(0, ("START", "Settings"));
        }
        (l, r)
    }

    fn hints_app(&self, key: &str) -> (Vec<(&'static str, &'static str)>, Vec<(&'static str, &'static str)>) {
        match key {
            "clockapp" => {
                let c = &self.clock;
                if c.edit.is_some() {
                    return (vec![], vec![("B", "Cancel"), ("A", "Save")]);
                }
                if c.picking.is_some() {
                    return (vec![], vec![("B", "Cancel"), ("A", "Add")]);
                }
                let right: Vec<(&str, &str)> = match c.tab {
                    0 => vec![("B", "Close"), ("A", "Add City")],
                    ALARM => vec![("B", "Close"), ("A", c.alarms.get(c.asel).map_or("Add", |a| if a.on { "Turn off" } else { "Turn on" }))],
                    WATCH => vec![("B", "Close"), ("A", if c.sw_start.is_some() { "Stop" } else { "Start" })],
                    _ => vec![("B", "Close"), ("A", if c.t_end.is_some() { "Pause" } else { "Start" })],
                };
                let left: Vec<(&str, &str)> = match c.tab {
                    0 if c.sel > 0 => vec![("L1/R1", "Tabs"), ("X", "Remove")],
                    ALARM if c.asel < c.alarms.len() => {
                        let del = if c.sure.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) { "Again" } else { "Delete" };
                        vec![("L1/R1", "Tabs"), ("X", del), ("Y", "Edit")]
                    }
                    WATCH if c.sw_start.is_some() => vec![("L1/R1", "Tabs"), ("X", "Lap")],
                    WATCH => vec![("L1/R1", "Tabs"), ("X", "Reset")],
                    TIMER => vec![("L1/R1", "Tabs"), ("X", "Reset"), ("Y", if c.t_sleep { "Ring" } else { "Stop music" })],
                    _ => vec![("L1/R1", "Tabs")],
                };
                (left, right)
            }
            "calc" => (vec![("X", "Clear"), ("Y", "=")], vec![("B", "Delete"), ("A", "Press")]),
            "storeapp" => self.store.hints(),
            "homeapp" => self.home.hints(),
            "gallery" => self.gallery.hints(),
            "notifs" if self.notifs.is_empty() => (vec![], vec![("B", "Close")]),
            "notifs" => {
                let clear = if self.nclear.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) { "Again" } else { "Clear all" };
                (vec![("X", clear)], vec![("B", "Close")])
            }
            "notes" if self.notes.view.is_some() => (vec![], vec![("B", "Notes")]),
            "notes" => (vec![("X", "New Note"), ("Y", "Refresh")], vec![("B", "Close"), ("A", "Open")]),
            "weather" => (vec![("Y", "Refresh")], vec![("B", "Close")]),
            "torch" => (vec![("A", if self.torch.leds { "Lights off" } else { "Lights on" })], vec![("B", "Close")]),
            "panchang" | "batteryapp" => (vec![], vec![("B", "Close")]),
            "calapp" => (vec![("L1/R1", "Month"), ("X", "Today")], vec![("B", "Close")]),
            "files" if self.files.view.is_some() => (vec![], vec![("B", "Back")]),
            "files" => {
                let del = if self.files.confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) { "Press X again" } else { "Delete" };
                let left = if self.files.dir.is_some() { vec![("X", del), ("Y", "Sort")] } else { vec![] };
                (left, vec![("B", if self.files.dir.is_some() { "Back" } else { "Close" }), ("A", "Open")])
            }
            _ => (vec![], vec![("B", "Close"), ("A", "Refresh")]),
        }
    }

    /// Full screen, like the iPhone's own apps, with the status bar on top.
    pub fn draw(&mut self, g: &mut Gfx, key: &str, sys: &saranpod_ui::sys::Sys) {
        match key {
            "clockapp" => self.draw_clock(g),
            "calc" => self.draw_calc(g),
            "weather" => self.draw_weather(g),
            "notes" => self.draw_notes(g),
            "panchang" => self.draw_panchang(g),
            "calapp" => self.draw_calendar(g),
            "batteryapp" => self.draw_battery(g),
            "files" => self.draw_files(g),
            "storeapp" => self.store.draw(g),
            "homeapp" => self.home.draw(g),
            "gallery" => self.gallery.draw(g),
            "notifs" => self.draw_notifs(g),
            "torch" => {
                self.draw_torch(g);
                return; // a plain lit screen: no status bar
            }
            _ => {}
        }
        wd::status(g, sys, 48.0, W as f32 - 48.0);
        if key == "notes" {
            if let Some(kb) = &self.notes.kb {
                kb.draw(g, color::YELLOW);
            }
        }
    }

    // ---------------------------------------------------------------- Clock

    fn cities() -> Vec<String> {
        // the person's list (even an emptied one), else Saran's default cities
        let t = saranpod_ui::conf::text(saranpod_ui::conf::APPS);
        let v = t.lines().find_map(|l| l.strip_prefix("clocks=")).unwrap_or("Asia/Kolkata,Europe/London,America/New_York");
        // the zone the Brick is in is already the first row ("Today, here"): not twice
        let here = crate::settings::zone_now();
        v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && *s != here).collect()
    }

    fn save_cities(v: &[String]) {
        // keep a saved city that is hidden only because the Brick is in its zone now
        let t = saranpod_ui::conf::text(saranpod_ui::conf::APPS);
        let here = crate::settings::zone_now();
        let had_here = t.lines().find_map(|l| l.strip_prefix("clocks=")).is_some_and(|c| c.split(',').any(|z| z.trim() == here));
        let mut v = v.to_vec();
        if had_here && !v.contains(&here) {
            v.push(here);
        }
        crate::settings::cfg_set(crate::settings::APPS_CFG, "clocks", &v.join(","));
    }

    fn clock_button(&mut self, b: u8) -> bool {
        let c = &mut self.clock;
        if let Some(e) = c.edit.as_mut() {
            match b {
                B_A => {
                    let a = Alarm { on: true, ..e.alarm };
                    let mut v = alarm::load(); // (one that just rang may have turned itself off)
                    match e.which.filter(|&i| i < v.len()) {
                        Some(i) => v[i] = a,
                        None => v.push(a),
                    }
                    alarm::save(&mut v);
                    c.asel = v.iter().position(|x| *x == a).unwrap_or(0);
                    (c.alarms, c.edit) = (v, None);
                }
                B_B | B_MENU => c.edit = None,
                _ => {}
            }
            return false;
        }
        let sure = c.sure.take().is_some_and(|t| t.elapsed() < Duration::from_secs(3));
        if let Some(p) = c.picking {
            match b {
                B_A => {
                    let mut v = Self::cities();
                    let z = crate::settings::zones()[p].0.to_string();
                    if !v.contains(&z) {
                        v.push(z);
                        Self::save_cities(&v);
                        c.sel = v.len();
                    }
                    c.picking = None;
                }
                B_B | B_MENU => c.picking = None,
                _ => {}
            }
            return false;
        }
        match b {
            B_B | B_MENU => return true,
            B_L1 => c.tab = (c.tab + TABS.len() - 1) % TABS.len(),
            B_R1 => c.tab = (c.tab + 1) % TABS.len(),
            B_A => match c.tab {
                0 => c.picking = Some(0),
                ALARM => {
                    c.alarms = alarm::load();
                    match c.alarms.get_mut(c.asel) {
                        Some(a) => {
                            a.on = !a.on;
                            alarm::save(&mut c.alarms);
                        }
                        None => c.edit = Some(Edit { which: None, alarm: Alarm { h: 7, m: 0, days: 0, on: true }, at: 0 }),
                    }
                }
                WATCH => match c.sw_start.take() {
                    Some(s) => c.sw_kept += s.elapsed(),
                    None => c.sw_start = Some(Instant::now()),
                },
                _ => match c.t_end.take() {
                    Some(e) => c.t_left = Some(e.saturating_duration_since(Instant::now())),
                    None => {
                        let left = c.t_left.take().unwrap_or(Duration::from_secs(c.t_set));
                        if !left.is_zero() {
                            c.t_end = Some(Instant::now() + left);
                        }
                    }
                },
            },
            B_Y if c.tab == TIMER => c.t_sleep = !c.t_sleep,
            B_Y if c.tab == ALARM => {
                if let Some(a) = c.alarms.get(c.asel) {
                    c.edit = Some(Edit { which: Some(c.asel), alarm: *a, at: 0 });
                }
            }
            B_X => match c.tab {
                0 if c.sel > 0 => {
                    let mut v = Self::cities();
                    if c.sel - 1 < v.len() {
                        v.remove(c.sel - 1);
                        Self::save_cities(&v);
                        c.sel = c.sel.min(v.len());
                    }
                }
                ALARM if c.asel < c.alarms.len() => {
                    if sure {
                        c.alarms = alarm::load();
                        c.alarms.remove(c.asel.min(c.alarms.len() - 1));
                        alarm::save(&mut c.alarms);
                    } else {
                        c.sure = Some(Instant::now());
                    }
                }
                WATCH => match c.sw_start {
                    Some(s) => {
                        let t = c.sw_kept + s.elapsed();
                        c.laps.insert(0, t);
                        c.laps.truncate(20);
                    }
                    None => {
                        c.sw_kept = Duration::ZERO;
                        c.laps.clear();
                    }
                },
                TIMER => {
                    c.t_end = None;
                    c.t_left = None;
                }
                _ => {}
            },
            _ => {}
        }
        if c.tab == TIMER {
            // sysd rings it at that time, whatever is open then
            alarm::set_timer(c.t_end.map(|e| now_ms() + e.saturating_duration_since(Instant::now()).as_millis() as u64), c.t_sleep);
        }
        false
    }

    fn clock_hat(&mut self, dx: i32, dy: i32) {
        let c = &mut self.clock;
        if let Some(p) = c.picking.as_mut() {
            *p = (*p as i32 + dy + dx * 6).clamp(0, crate::settings::zones().len() as i32 - 1) as usize;
            return;
        }
        if let Some(e) = c.edit.as_mut() {
            e.at = (e.at as i32 + dx).clamp(0, 8) as usize;
            match e.at {
                _ if dy == 0 => {}
                0 => e.alarm.h = (e.alarm.h - dy).rem_euclid(24),
                1 => e.alarm.m = (e.alarm.m - dy).rem_euclid(60),
                d => e.alarm.days ^= 1 << (d - 2),
            }
            return;
        }
        c.sure = None;
        if dx != 0 {
            c.tab = ((c.tab as i32 + dx).rem_euclid(TABS.len() as i32)) as usize;
            return;
        }
        match c.tab {
            0 => c.sel = (c.sel as i32 + dy).clamp(0, Self::cities().len() as i32) as usize,
            ALARM => c.asel = (c.asel as i32 + dy).clamp(0, c.alarms.len() as i32) as usize,
            TIMER if c.t_end.is_none() && c.t_left.is_none() => {
                // up adds a minute, down takes one away (1 min to 3 h)
                c.t_set = (c.t_set as i64 - dy as i64 * 60).clamp(60, 3 * 3600) as u64;
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------- Calculator

    const KEYS: [&'static str; 20] = ["C", "(", ")", "÷", "7", "8", "9", "×", "4", "5", "6", "−", "1", "2", "3", "+", "0", ".", "Del", "="];

    fn calc_button(&mut self, b: u8) -> bool {
        let k = match b {
            B_A => Self::KEYS[self.calc.key],
            B_B if self.calc.expr.is_empty() && self.calc.result.is_none() => return true,
            B_B => "Del",
            B_X => "C",
            B_Y => "=",
            B_MENU => return true,
            _ => return false,
        };
        let c = &mut self.calc;
        match k {
            "C" => {
                c.expr.clear();
                c.result = None;
            }
            "Del" => {
                c.result = None;
                c.expr.pop();
            }
            "=" => {
                if !c.expr.is_empty() {
                    c.result = Some(match eval(&c.expr) {
                        Some(v) => fmt_num(v),
                        None => "Error".into(),
                    });
                    c.last = c.result.clone().filter(|r| r != "Error").map(|r| (c.expr.clone(), r));
                    if let Some(l) = c.last.clone() {
                        c.hist.insert(0, l);
                        c.hist.truncate(6);
                    }
                }
            }
            _ => {
                // after an answer, an operator carries on from it; a digit starts over
                if let Some(r) = c.result.take() {
                    c.expr = if matches!(k, "+" | "−" | "×" | "÷") && r != "Error" { r } else { String::new() };
                }
                if c.expr.chars().count() < 40 {
                    c.expr.push_str(k);
                }
            }
        }
        false
    }

    // ---------------------------------------------------------------- Weather

}

#[allow(dead_code)]
/// The apps' width: they end where the side rail begins (plus the usual 48 px margin).
const APP_W: f32 = wd::RAIL_EDGE + 48.0;

thread_local! {
    static WALL: std::cell::RefCell<Option<(u32, Option<tiny_skia::Pixmap>)>> = const { std::cell::RefCell::new(None) };
}

/// The person's wallpaper, dimmed for reading, behind the apps (loaded again when it changes).
fn app_bg(g: &mut Gfx) {
    WALL.with(|w| {
        let mut w = w.borrow_mut();
        let now = wd::wallpaper_gen();
        if w.as_ref().is_none_or(|(g0, _)| *g0 != now) {
            *w = Some((now, wd::app_wallpaper()));
        }
        let p = &w.as_ref().unwrap().1;
        match p {
            Some(p) => {
                g.backdrop_layer(p, 0xb3000000); // darkened once, then copied
            }
            None => g.rect(0.0, 0.0, W as f32, H as f32, color::BLACK),
        }
    });
}

fn title(g: &mut Gfx, x: f32, y: f32, glyph: &str, name: &str, sub: &str, c: u32) {
    g.circle(x + 40.0, y + 52.0, 24.0, c);
    g.glyph(glyph, x + 40.0, y + 52.0, 26.0, color::WHITE);
    g.text(F::Bold, 30.0, name, x + 78.0, y + 48.0, color::WHITE, Align::Left);
    let s = g.fit(F::Med, saranpod_ui::design::size::CAPTION, sub, 380.0);
    g.text(F::Med, saranpod_ui::design::size::CAPTION, &s, x + 78.0, y + 82.0, color::TEXT2, Align::Left);
}

fn stopwatch(t: Duration) -> String {
    let ms = t.as_millis();
    let (m, s, cs) = (ms / 60_000, ms / 1000 % 60, ms / 10 % 100);
    if m >= 60 { format!("{}:{:02}:{:02}.{cs:02}", m / 60, m % 60, s) } else { format!("{m:02}:{s:02}.{cs:02}") }
}

/// A number for the display: no float noise, up to 10 decimals (or as set in Settings › Apps).
fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "Error".into();
    }
    if let Some(d) = app_cfg("calc_decimals").and_then(|d| d.parse::<usize>().ok()) {
        return format!("{v:.d$}").replace('-', "−");
    }
    if v != 0.0 && (v.abs() >= 1e12 || v.abs() < 1e-9) {
        return format!("{v:.6e}");
    }
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s.replace('-', "−") }
}

/// + − × ÷ with brackets, the usual order (× ÷ before + −).
fn eval(src: &str) -> Option<f64> {
    let t: Vec<char> = src.replace('−', "-").replace('×', "*").replace('÷', "/").chars().collect();
    let mut p = 0;
    let v = expr(&t, &mut p)?;
    (p == t.len()).then_some(v)
}

fn expr(t: &[char], p: &mut usize) -> Option<f64> {
    let mut v = term(t, p)?;
    while *p < t.len() && (t[*p] == '+' || t[*p] == '-') {
        let op = t[*p];
        *p += 1;
        let r = term(t, p)?;
        v = if op == '+' { v + r } else { v - r };
    }
    Some(v)
}

fn term(t: &[char], p: &mut usize) -> Option<f64> {
    let mut v = factor(t, p)?;
    while *p < t.len() && (t[*p] == '*' || t[*p] == '/') {
        let op = t[*p];
        *p += 1;
        let r = factor(t, p)?;
        v = if op == '*' { v * r } else { v / r };
    }
    Some(v)
}

fn factor(t: &[char], p: &mut usize) -> Option<f64> {
    match t.get(*p)? {
        '-' => {
            *p += 1;
            Some(-factor(t, p)?)
        }
        '(' => {
            *p += 1;
            let v = expr(t, p)?;
            // a bracket left open closes at the end
            if t.get(*p) == Some(&')') {
                *p += 1;
            }
            Some(v)
        }
        _ => {
            let s = *p;
            while *p < t.len() && (t[*p].is_ascii_digit() || t[*p] == '.') {
                *p += 1;
            }
            t[s..*p].iter().collect::<String>().parse().ok()
        }
    }
}

// ---------------------------------------------------------------- weather data

/// What really falls on a place now, as a weather code, from the rain radar (RainViewer: a new
/// picture every 10 minutes, no key). The forecast can say "clear" under a storm. None: dry, no
/// radar there, or no answer. The place is sent to about a kilometre.
fn radar(agent: &ureq::Agent, lat: f64, lon: f64) -> Option<i32> {
    let j: serde_json::Value = agent.get("https://api.rainviewer.com/public/weather-maps.json").call().ok()?.into_json().ok()?;
    let last = j["radar"]["past"].as_array()?.last()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    if last["time"].as_u64()? + 1800 < now {
        return None;
    }
    // 256 pixels of about a kilometre with the place in the middle, in "Universal Blue"
    let url = format!("{}{}/256/7/{lat:.2}/{lon:.2}/2/0_0.png", j["host"].as_str()?, last["path"].as_str()?);
    let mut b = vec![];
    std::io::Read::read_to_end(&mut std::io::Read::take(agent.get(&url).call().ok()?.into_reader(), 1 << 20), &mut b).ok()?;
    let p = image::load_from_memory(&b).ok()?.to_rgba8();
    rain_at_middle(&p)
}

/// The nine pixels in the middle: grey is a trace that doesn't reach the ground, blue is rain (the
/// darker the more), yellow and red are heavy.
fn rain_at_middle(p: &image::RgbaImage) -> Option<i32> {
    let (cx, cy) = (p.width() / 2, p.height() / 2);
    if cx == 0 || cy == 0 {
        return None;
    }
    let mut v: Vec<i32> = (0..9).map(|i| {
        let [r, g, b, a] = p.get_pixel(cx - 1 + i % 3, cy - 1 + i / 3).0.map(i32::from);
        match () {
            _ if a < 128 => 0,
            _ if r > b + 80 => 65,
            _ if b > r + 50 && g < 150 => 63,
            _ if b > r + 50 => 61,
            _ => 0,
        }
    }).collect();
    v.sort();
    Some(v[4]).filter(|c| *c > 0) // (most of them wet, not a speck beside it)
}

fn weather_get(fixed: Option<String>, zone: &str, fahrenheit: bool) -> Result<Weather, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).build();
    let (lat, lon, place) = match fixed.as_deref().map(|f| f.split(',').map(str::trim).collect::<Vec<_>>()) {
        Some(v) if v.len() >= 2 && v[0].parse::<f64>().is_ok() && v[1].parse::<f64>().is_ok() => (v[0].to_string(), v[1].to_string(), v.get(2).map(|s| s.to_string()).unwrap_or_default()),
        other => {
            // a place by name (Settings › Apps), or the time zone's city ("Australia/Brisbane")
            let city = match other {
                Some(v) if !v.is_empty() && !v[0].is_empty() => v.join(", "),
                // India's one time zone is named after Kolkata: Saran's home default is Tirupati
                _ if matches!(zone, "Asia/Kolkata" | "Asia/Calcutta") => "Tirupati".to_string(),
                _ => zone.rsplit('/').next().unwrap_or("London").replace('_', " "),
            };
            let city = city.split(',').next().unwrap_or(&city).trim().to_string();
            let j: serde_json::Value = agent
                .get("https://geocoding-api.open-meteo.com/v1/search")
                .query("name", &city)
                .query("count", "1")
                .call()
                .map_err(|_| "No connection".to_string())?
                .into_json()
                .map_err(|_| "Unexpected answer".to_string())?;
            let r = &j["results"][0];
            let (Some(la), Some(lo)) = (r["latitude"].as_f64(), r["longitude"].as_f64()) else { return Err(format!("Couldn't find {city}")) };
            (la.to_string(), lo.to_string(), r["name"].as_str().unwrap_or(&city).to_string())
        }
    };
    let j: serde_json::Value = agent
        .get("https://api.open-meteo.com/v1/forecast")
        .query("latitude", &lat)
        .query("longitude", &lon)
        .query("current", "temperature_2m,apparent_temperature,weather_code,relative_humidity_2m,wind_speed_10m,is_day")
        .query("hourly", "temperature_2m,weather_code,is_day")
        .query("forecast_hours", "30")
        .query("daily", "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset,uv_index_max")
        .query("timezone", "auto")
        .query("temperature_unit", if fahrenheit { "fahrenheit" } else { "celsius" })
        .call()
        .map_err(|_| "No connection".to_string())?
        .into_json()
        .map_err(|_| "Unexpected answer".to_string())?;
    let c = &j["current"];
    let f = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0) as f32;
    let mut now = Some((f(&c["temperature_2m"]), f(&c["apparent_temperature"]), c["weather_code"].as_i64().unwrap_or(0) as i32, c["relative_humidity_2m"].as_i64().unwrap_or(0) as i32, f(&c["wind_speed_10m"])));
    let d = &j["daily"];
    let mut days = vec![];
    for i in 0..d["time"].as_array().map(|a| a.len()).unwrap_or(0) {
        let date = d["time"][i].as_str().unwrap_or("");
        days.push((weekday(date), d["weather_code"][i].as_i64().unwrap_or(0) as i32, f(&d["temperature_2m_max"][i]), f(&d["temperature_2m_min"][i]), d["precipitation_probability_max"][i].as_i64().unwrap_or(0) as i32));
    }
    // the hours from this one on ("2026-12-17T15:00" sorts as text)
    let cur = c["time"].as_str().unwrap_or("").get(..13).unwrap_or("").to_string();
    let hr = &j["hourly"];
    let mut hours = vec![];
    for i in 0..hr["time"].as_array().map(|a| a.len()).unwrap_or(0) {
        let t = hr["time"][i].as_str().unwrap_or("");
        if t.get(..13).unwrap_or("") < cur.as_str() {
            continue;
        }
        let label = if hours.is_empty() { "Now".to_string() } else { hour12(t) };
        hours.push((label, hr["weather_code"][i].as_i64().unwrap_or(0) as i32, f(&hr["temperature_2m"][i]), hr["is_day"][i].as_i64().unwrap_or(1) == 1));
        if hours.len() >= 8 {
            break;
        }
    }
    let day = c["is_day"].as_i64().unwrap_or(1) == 1;
    let sun = (clock_of(d["sunrise"][0].as_str().unwrap_or("")), clock_of(d["sunset"][0].as_str().unwrap_or("")));
    let uv = f(&d["uv_index_max"][0]);
    let coords = lat.parse().ok().zip(lon.parse().ok());
    // rain on the radar is truer than a forecast (which may know it as snow or thunder)
    if let (Some((_, _, code, ..)), Some((a, b))) = (now.as_mut(), coords) {
        if let Some(rain) = radar(&agent, a, b).filter(|_| *code < 71 || matches!(*code, 80..=82)) {
            *code = rain;
            if let Some(h) = hours.first_mut() {
                h.1 = rain;
            }
        }
    }
    // Home mode works out Rahu Kalam for the same place
    if let Some((a, b)) = coords {
        let _ = std::fs::create_dir_all(saranpod_ui::conf::CACHE);
        let _ = std::fs::write(saranpod_ui::conf::cache(saranpod_ui::conf::PLACE), format!("coords={a:.4},{b:.4}\nname={}\n", place.replace('\n', " ")));
    }
    Ok(Weather { place, now, days, hours, day, sun, uv, coords, ..Default::default() })
}

/// "Mon" from "2026-12-17".
fn weekday(date: &str) -> String {
    let v: Vec<i32> = date.split('-').filter_map(|s| s.parse().ok()).collect();
    if v.len() != 3 {
        return String::new();
    }
    // Sakamoto's method
    let (mut y, m, d) = (v[0], v[1], v[2]);
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    if m < 3 {
        y -= 1;
    }
    let w = (y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d) % 7;
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][w as usize].into()
}

/// WMO weather codes, in words.
fn describe(code: i32) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Cloudy",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61 => "Light rain",
        65 => "Heavy rain",
        62..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "Snow showers",
        95..=99 => "Thunderstorm",
        _ => "",
    }
}

/// A small drawn weather picture: sun (at night the moon), cloud, rain, storm, snow or fog.
fn weather_icon(g: &mut Gfx, code: i32, up: bool, cx: f32, cy: f32, s: f32) {
    let sun = |g: &mut Gfx, x: f32, y: f32, r: f32| {
        if !up {
            return g.glyph("moon", x, y, r * 2.8, color::YELLOW);
        }
        for k in 0..8 {
            let a = k as f32 * std::f32::consts::TAU / 8.0;
            g.line(&[(x + a.cos() * r * 1.35, y + a.sin() * r * 1.35), (x + a.cos() * r * 1.75, y + a.sin() * r * 1.75)], r * 0.18, color::YELLOW);
        }
        g.circle(x, y, r, color::YELLOW);
    };
    // white clouds; grey ones on light mode's white cards
    let day = saranpod_ui::mode::light() && !saranpod_ui::mode::kept();
    let _keep = saranpod_ui::mode::as_is();
    let cloud = |g: &mut Gfx, x: f32, y: f32, k: f32, c: u32| {
        let c = if day { color::GRAY } else { c };
        g.circle(x - k * 0.22, y, k * 0.22, c);
        g.circle(x + k * 0.05, y - k * 0.1, k * 0.28, c);
        g.circle(x + k * 0.28, y + k * 0.02, k * 0.2, c);
        g.pill(x - k * 0.44, y, k * 0.92, k * 0.22, k * 0.11, c);
    };
    match code {
        0 | 1 => sun(g, cx, cy, s * 0.26),
        2 => {
            sun(g, cx - s * 0.14, cy - s * 0.12, s * 0.2);
            cloud(g, cx + s * 0.06, cy + s * 0.08, s * 0.8, color::WHITE);
        }
        3 | 45 | 48 => {
            cloud(g, cx, cy - s * 0.04, s * 0.9, 0xffd1d1d6);
            if code != 3 {
                for i in 0..2 {
                    let y = cy + s * 0.26 + i as f32 * s * 0.12;
                    g.pill(cx - s * 0.36, y, s * 0.72, s * 0.06, s * 0.03, color::TEXT2);
                }
            }
        }
        _ => {
            let storm = code >= 95;
            let snow = (71..=77).contains(&code) || code == 85 || code == 86;
            cloud(g, cx, cy - s * 0.14, s * 0.9, if storm { color::GRAY } else { 0xffd1d1d6 });
            for i in 0..3 {
                let x = cx - s * 0.22 + i as f32 * s * 0.22;
                let y = cy + s * 0.2;
                if snow {
                    g.circle(x, y + s * 0.06, s * 0.05, color::WHITE);
                } else {
                    g.line(&[(x + s * 0.04, y), (x - s * 0.04, y + s * 0.18)], s * 0.05, 0xff64d2ff);
                }
            }
            if storm {
                g.line(&[(cx + s * 0.04, cy + s * 0.08), (cx - s * 0.06, cy + s * 0.26), (cx + s * 0.06, cy + s * 0.26), (cx - s * 0.04, cy + s * 0.44)], s * 0.06, color::YELLOW);
            }
        }
    }
}

/// An app option (settings/apps.cfg, else Saran's default), or an account value
/// (private/accounts.cfg) for the account keys. Empty counts as unset.
pub fn app_cfg(key: &str) -> Option<String> {
    use saranpod_ui::conf;
    if conf::ACCOUNT_KEYS.contains(&key) { conf::account(key) } else { conf::get(conf::APPS, key) }
}

/// The rounds: key ("round:<key>" on Home), name, and the app A opens. In the order the Rounds
/// widget shows them.
pub const ROUNDS: [(&str, &str, &str); 8] = [
    ("battery", "Battery", "batteryapp"),
    ("weather", "Weather", "weather"),
    ("date", "Date", "calapp"),
    ("moon", "Moon", "panchang"),
    ("uv", "UV", "weather"),
    ("humidity", "Humidity", "weather"),
    ("sd", "SD card", "files"),
    ("alarm", "Next alarm", "clockapp"),
];

/// The round a place on Home holds ("round:battery").
pub fn round_of(launch: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    let k = launch.strip_prefix("round:")?;
    ROUNDS.iter().find(|r| r.0 == k)
}

impl Stock {
    /// The apps' widgets (Home and the Widgets page). A opens the app.
    /// The Rounds widget: as many short facts as its box holds, each in a circle of its own.
    pub fn rounds(&self, g: &mut Gfx, card: (f64, f64), x: f32, y: f32, w: f32, h: f32) {
        use saranpod_ui::design;
        for ((x, y), r) in design::rounds(x, y, w, h).into_iter().zip(ROUNDS) {
            self.one_round(g, r.0, card, x, y, design::ROUND);
        }
    }

    /// One of them, by its key in ROUNDS, `d` across.
    pub fn one_round(&self, g: &mut Gfx, key: &str, card: (f64, f64), x: f32, y: f32, d: f32) {
        use saranpod_ui::design::{self, Round};
        let noir = saranpod_ui::gfx::noir();
        let c = |col: u32| if noir { color::WHITE } else { col };
        let wt = &self.weather;
        let (cx, cy, k) = (x + d / 2.0, y + d / 2.0, d / design::ROUND);
        match key {
            "battery" => design::battery_round(g, x, y, d),
            "weather" => {
                let t = wt.now.map(|n| format!("{}°", n.0.round() as i32)).unwrap_or("–".into());
                design::round(g, x, y, d, &Round::Mark("none", color::NOTHING, &t));
                weather_icon(g, wt.now.map(|n| n.2).unwrap_or(3), wt.day, cx, cy - 20.0 * k, 52.0 * k);
            }
            "date" => design::date_round(g, x, y, d, color::RED),
            "moon" => {
                // tonight's moon, as Panchang draws it
                design::glass(g, x, y, d, d, d / 2.0, design::WIDGET_TINT);
                let p = self.pan.as_ref().filter(|p| unix_now() / 60 - p.0 < 30).map(|p| p.1.clone()).unwrap_or_else(|| crate::panchang::compute(unix_now(), local_off(), wt.coords));
                moon_phase(g, cx, cy, d * 0.27, p.lit, p.waxing ^ wt.coords.is_some_and(|c| c.0 < 0.0));
            }
            "uv" => design::round(g, x, y, d, &Round::Gauge(wt.uv / 11.0, c(uv_colour(wt.uv)), "UV", &format!("{:.0}", wt.uv))),
            "humidity" => {
                let hum = wt.now.map(|n| format!("{}%", n.3)).unwrap_or("–".into());
                design::round(g, x, y, d, &Round::Mark("drop", c(color::BLUE), &hum));
            }
            "sd" => {
                let used = if card.1 > 0.0 { (1.0 - card.0 / card.1) as f32 } else { 0.0 };
                let t = if card.1 > 0.0 { format!("{:.0}%", used * 100.0) } else { "–".into() };
                design::round(g, x, y, d, &Round::Gauge(used, c(if used > 0.9 { color::ORANGE } else { color::BLUE }), "SD", &t));
            }
            _ => {
                let t = saranpod_hw::alarm::next().map(at).unwrap_or("Off".into());
                design::round(g, x, y, d, &Round::Mark("bell", c(color::ORANGE), t.split(' ').next().unwrap_or("")));
            }
        }
    }

    pub fn tile(&self, g: &mut Gfx, key: &str, x: f32, y: f32, w: f32, h: f32) {
        use saranpod_ui::design::{size::CAPTION, widget_head, WPAD as pad};
        let wide = w > h * 1.5;
        let xs = h < 200.0; // the extra-small capsule
        match key {
            "weather" => {
                let wt = &self.weather;
                match wt.now {
                    Some((t, _, code, _, _)) => {
                        // left: where, the temperature, today's high and low, and UV
                        let lw = if wide { w * 0.5 } else { w };
                        let s = (h * 0.34).min(lw * 0.36);
                        weather_icon(g, code, self.weather.day, x + lw - pad - s * 0.5, y + pad + s * 0.5, s);
                        let place = g.fit(F::Semi, CAPTION, &wt.place, lw - 2.0 * pad - s);
                        g.text(F::Semi, CAPTION, &place, x + pad, y + pad + 24.0, color::WHITE, Align::Left);
                        g.text(F::Bold, (h * 0.3).min(88.0), &format!("{}°", t.round() as i32), x + pad - 4.0, y + h * 0.53, color::WHITE, Align::Left);
                        let today = wt.days.first().map(|d| format!("H {}°  L {}°", d.2.round() as i32, d.3.round() as i32)).unwrap_or_default();
                        g.text(F::Semi, CAPTION, &today, x + pad, y + h - pad - 42.0, color::GLYPH_DIM, Align::Left);
                        // UV: the number, its word in its own colour
                        let uv = format!("UV {:.0}", wt.uv);
                        g.text(F::Semi, CAPTION, &uv, x + pad, y + h - pad, color::GLYPH_DIM, Align::Left);
                        let ux = x + pad + g.fonts.width(F::Semi, CAPTION, &uv) + 10.0;
                        let word = g.fit(F::Bold, CAPTION, uv_word(wt.uv), x + lw - pad - ux);
                        g.text(F::Bold, CAPTION, &word, ux, y + h - pad, uv_colour(wt.uv), Align::Left);
                        if wide {
                            // right: the next hours, each its time, picture and temperature
                            let rx = x + lw;
                            g.rect(rx, y + pad, 1.0, h - 2.0 * pad, color::TEXT4);
                            let n = wt.hours.len().min(4);
                            let cw = (w - lw - pad) / 4.0;
                            for (i, (when, c, tt, up)) in wt.hours.iter().take(n).enumerate() {
                                let cx = rx + pad / 2.0 + cw * (i as f32 + 0.5);
                                g.text(F::Semi, CAPTION, when, cx, y + pad + 24.0, color::TEXT2, Align::Center);
                                weather_icon(g, *c, *up, cx, y + h / 2.0, cw * 0.5);
                                g.text(F::Bold, CAPTION, &format!("{}°", tt.round() as i32), cx, y + h - pad, color::WHITE, Align::Center);
                            }
                        }
                    }
                    None => {
                        widget_head(g, x, y, w, "sun", "Weather", color::BLUE);
                        let msg = if wt.loading { "Updating…" } else if wt.error.is_some() { "No connection" } else { "Open to look" };
                        g.text(F::Semi, CAPTION, msg, x + pad, y + h - pad, color::TEXT2, Align::Left);
                    }
                }
            }
            "clockapp" => {
                let c = &self.clock;
                let (label, value) = if let Some(e) = c.t_end {
                    let s = e.saturating_duration_since(Instant::now()).as_secs() + 1;
                    ("Timer", format!("{:02}:{:02}", s / 60, s % 60))
                } else if c.sw_start.is_some() || !c.sw_kept.is_zero() {
                    let t = c.sw_kept + c.sw_start.map(|s| s.elapsed()).unwrap_or_default();
                    ("Stopwatch", format!("{:02}:{:02}", t.as_secs() / 60, t.as_secs() % 60))
                } else if c.t_left.is_some() {
                    let s = c.t_left.unwrap_or_default().as_secs();
                    ("Paused", format!("{:02}:{:02}", s / 60, s % 60))
                } else {
                    ("Timer", format!("{:02}:00", c.t_set / 60))
                };
                widget_head(g, x, y, w, "recent", label, color::ORANGE);
                g.text(F::Bold, (h * 0.28).min(w * 0.26), &value, x + w / 2.0, y + h * 0.66, color::WHITE, Align::Center);
                let sub = if c.t_end.is_some() || c.sw_start.is_some() { "Running" } else { "A to start" };
                g.text(F::Semi, CAPTION, sub, x + w / 2.0, y + h - pad, color::TEXT2, Align::Center);
            }
            "notes" => {
                let top = widget_head(g, x, y, w, "memo", "Notes", color::YELLOW);
                let rows = ((y + h - pad - top) / 72.0).max(1.0) as usize;
                for (i, m) in self.notes.list.iter().take(rows).enumerate() {
                    let (t, _, _) = note_parts(&m.content);
                    let ry = top + 42.0 + i as f32 * 72.0;
                    let tf = g.fit(F::Semi, CAPTION, &t, w - 2.0 * pad);
                    g.text(F::Semi, CAPTION, &tf, x + pad, ry, color::WHITE, Align::Left);
                    g.text(F::Med, CAPTION, &note_date(m.created), x + pad, ry + 30.0, color::TEXT2, Align::Left);
                }
                if self.notes.list.is_empty() {
                    g.text(F::Semi, CAPTION, "No notes yet", x + pad, y + h - pad, color::TEXT2, Align::Left);
                }
            }
            "panchang" if !wide => crate::alive::panchang_face(g, x, y, w, h),
            "panchang" => {
                // tithi and nakshatra, and the next Rahu Kalam
                let d = match &self.pan {
                    Some((_, d)) => d.clone(),
                    None => {
                        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
                        let off = crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0);
                        crate::panchang::compute(now, off, self.weather.coords)
                    }
                };
                let s = (h * 0.34).min(w * 0.26).min(64.0);
                moon_phase(g, x + w - pad - s * 0.6, y + pad + s * 0.6, s * 0.5, d.lit, d.waxing ^ self.weather.coords.map(|c| c.0 < 0.0).unwrap_or(false));
                let tw = w - 2.0 * pad - s * 1.2 - 8.0;
                let pk = g.fit(F::Bold, CAPTION, &d.paksha.to_uppercase(), tw);
                g.text(F::Bold, CAPTION, &pk, x + pad, y + pad + 22.0, color::SAFFRON, Align::Left);
                let mut ts = 52.0;
                while ts > 30.0 && g.fonts.width(F::Bold, ts, &d.tithi.0) > tw {
                    ts -= 2.0;
                }
                let tt = g.fit(F::Bold, ts, &d.tithi.0, tw);
                g.text(F::Bold, ts, &tt, x + pad, y + pad + 22.0 + ts * 1.25, color::WHITE, Align::Left);
                let nf = g.fit(F::Semi, CAPTION, &format!("{} · {}", d.nakshatra.0, d.vara), w - 2.0 * pad);
                g.text(F::Semi, CAPTION, &nf, x + pad, y + h - pad - 40.0, color::GLYPH_DIM, Align::Left);
                if let Some(k) = d.kalam.iter().find(|k| k.0 == "Rahu Kalam") {
                    let line = g.fit(F::Semi, CAPTION, &format!("Rahu Kalam {} – {}", at(k.1), at(k.2)), w - 2.0 * pad);
                    g.text(F::Semi, CAPTION, &line, x + pad, y + h - pad, color::RED, Align::Left);
                }
            }
            "torch" if xs => {
                // extra small: a round switch and the name, like a Control Centre button
                let r = (h * 0.32).min(40.0);
                let (cx, cy) = (x + pad + r, y + h / 2.0);
                g.circle(cx, cy, r, color::FILL);
                g.glyph("power", cx, cy, r * 0.9, color::WHITE);
                let t = g.fit(F::Semi, CAPTION, "Flashlight", w - 3.0 * pad - 2.0 * r);
                g.text(F::Semi, CAPTION, &t, cx + r + 18.0, cy + 9.0, color::WHITE, Align::Left);
            }
            "torch" => {
                widget_head(g, x, y, w, "sparkle", "Flashlight", color::PRESSED);
                let r = (h * 0.2).min(w * 0.2);
                g.circle(x + w / 2.0, y + h * 0.58, r, color::FILL);
                g.glyph("power", x + w / 2.0, y + h * 0.58, r * 0.9, color::WHITE);
                g.text(F::Semi, CAPTION, "A to light", x + w / 2.0, y + h - pad, color::TEXT2, Align::Center);
            }
            "calc" => {
                widget_head(g, x, y, w, "plus", "Calculator", color::GRAY);
                match &self.calc.last {
                    Some((e, r)) => {
                        let ef = g.fit(F::Med, CAPTION, &format!("{e} ="), w - 2.0 * pad);
                        g.text(F::Med, CAPTION, &ef, x + w - pad, y + h - pad - 64.0, color::TEXT2, Align::Right);
                        let mut size = (h * 0.24).min(60.0);
                        while size > 30.0 && g.fonts.width(F::Bold, size, r) > w - 2.0 * pad {
                            size -= 2.0;
                        }
                        let rf = g.fit(F::Bold, size, r, w - 2.0 * pad);
                        g.text(F::Bold, size, &rf, x + w - pad, y + h - pad, color::WHITE, Align::Right);
                    }
                    None => {
                        g.text(F::Bold, (h * 0.28).min(60.0), "0", x + w - pad, y + h - pad, color::TEXT3, Align::Right);
                    }
                }
            }
            _ => {}
        }
    }
}

/// A UV index's colour: green, yellow, orange, red, purple (WHO).
fn uv_colour(uv: f32) -> u32 {
    match uv.round() as i32 {
        ..=2 => color::GREEN,
        3..=5 => color::YELLOW,
        6..=7 => color::ORANGE,
        8..=10 => color::RED,
        _ => color::PURPLE,
    }
}

/// "4 PM" from "2026-12-17T16:00".
fn hour12(t: &str) -> String {
    let h: i32 = t.get(11..13).and_then(|v| v.parse().ok()).unwrap_or(0);
    if !saranpod_ui::ampm().is_empty() {
        format!("{} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
    } else {
        format!("{h:02}")
    }
}

/// "5:12 AM" (or "05:12") from "2026-12-17T05:12".
fn clock_of(t: &str) -> String {
    let h: i32 = t.get(11..13).and_then(|v| v.parse().ok()).unwrap_or(0);
    let m = t.get(14..16).unwrap_or("00");
    if !saranpod_ui::ampm().is_empty() {
        format!("{}:{m} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
    } else {
        format!("{h:02}:{m}")
    }
}

fn hm(h: i32, m: i32) -> (String, &'static str) {
    if !saranpod_ui::ampm().is_empty() {
        (format!("{}:{m:02}", if h % 12 == 0 { 12 } else { h % 12 }), if h < 12 { "AM" } else { "PM" })
    } else {
        (format!("{h:02}:{m:02}"), "")
    }
}

const ORANGE: u32 = color::ORANGE;
const GREY_TXT: u32 = color::GRAY;
const HAIR: u32 = color::FILL;

/// A round iPhone-style button with its label; a white ring when the d-pad is on it.
fn round_button(g: &mut Gfx, cx: f32, cy: f32, r: f32, fill: u32, label: &str, ink: u32, size: f32, focus: bool) {
    g.circle(cx, cy, r, fill);
    // the thin inner ring iOS draws on the Clock buttons
    g.ring(cx, cy, r - 4.0, 2.0, color::BLACK);
    if focus {
        g.ring(cx, cy, r + 5.0, 3.0, saranpod_ui::design::ring_ink());
    }
    g.text(F::Med, size, label, cx, cy + size * 0.36, ink, Align::Center);
}

/// The Clock's buttons as rounds down the right edge, the first on top.
fn edge_button(g: &mut Gfx, i: usize, fill: u32, label: &str, ink: u32) {
    use saranpod_ui::design::{EDGE_ROUND as D, EDGE_X};
    round_button(g, EDGE_X + D / 2.0, 270.0 + i as f32 * (D + 32.0), D / 2.0, fill, label, ink, size::BODY, false);
}

/// A small analog face (the World Clock rows).
fn mini_clock(g: &mut Gfx, cx: f32, cy: f32, r: f32, h: i32, m: i32, day: bool) {
    let _keep = saranpod_ui::mode::as_is();
    let (face, hand) = if day { (color::WHITE, color::BLACK) } else { (color::BG, color::WHITE) };
    g.circle(cx, cy, r, face);
    for k in 0..12 {
        let a = k as f32 / 12.0 * std::f32::consts::TAU;
        let (c, s) = (a.cos(), a.sin());
        g.line(&[(cx + c * r * 0.78, cy + s * r * 0.78), (cx + c * r * 0.9, cy + s * r * 0.9)], 1.6, if day { 0x99000000 } else { color::TEXT2 });
    }
    let am = (m as f32 / 60.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    let ah = ((h % 12) as f32 + m as f32 / 60.0) / 12.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    g.line(&[(cx, cy), (cx + ah.cos() * r * 0.5, cy + ah.sin() * r * 0.5)], 3.2, hand);
    g.line(&[(cx, cy), (cx + am.cos() * r * 0.75, cy + am.sin() * r * 0.75)], 2.2, hand);
    g.circle(cx, cy, 3.0, ORANGE);
}

/// Room for the large thing on the left of a Clock page.
const HERO: f32 = 540.0;

/// A time as large as the left side takes, AM or PM after it.
fn big_time(g: &mut Gfx, t: &str, ap: &str, y: f32, ink: u32) {
    let room = HERO - if ap.is_empty() { 0.0 } else { 70.0 };
    let s = size::CLOCK_L * (room / g.fonts.width(F::Bold, size::CLOCK_L, t)).min(1.0);
    g.text(F::Bold, s, t, 42.0, y, ink, Align::Left);
    let x = 42.0 + g.fonts.width(F::Bold, s, t) + 14.0;
    g.text(F::Semi, size::TITLE3, ap, x, y, ink, Align::Left);
}

/// The next alarm large on the left; on the right all of them, a row each: the time, when it
/// repeats, its switch. Last comes "Add Alarm".
fn draw_alarms(g: &mut Gfx, c: &Clock, w: f32, bottom: f32) {
    let now = unix_now();
    match c.alarms.iter().filter_map(|a| Some((a.next(now)?, a))).min_by_key(|x| x.0) {
        Some((when, a)) => {
            g.text(F::Semi, size::TITLE2, "Next alarm", 48.0, 250.0, color::WHITE, Align::Left);
            let (t, ap) = hm(a.h, a.m);
            big_time(g, &t, ap, 420.0, color::WHITE);
            let min = (when - now + 59) / 60;
            let left = match (min / 60, min % 60) {
                (h, _) if h >= 24 => format!("In {} day{}", h / 24, if h >= 48 { "s" } else { "" }),
                (0, m) => format!("In {m} min"),
                (h, 0) => format!("In {h} h"),
                (h, m) => format!("In {h} h {m} min"),
            };
            g.text(F::Med, size::BODY, &left, 52.0, 482.0, GREY_TXT, Align::Left);
        }
        None => {
            g.text(F::Semi, size::TITLE2, "No alarm is on", 48.0, 250.0, GREY_TXT, Align::Left);
        }
    }
    let (rh, top, x) = (104.0, 96.0, 620.0);
    let fit = ((bottom - top) / rh) as usize;
    let first = c.asel.saturating_sub(fit - 1);
    for i in (first..=c.alarms.len()).take(fit) {
        let ry = top + (i - first) as f32 * rh;
        if i == c.asel {
            g.pill(x - 8.0, ry + 4.0, w - 16.0 - x, rh - 8.0, (rh - 8.0) / 2.0, color::BG);
        }
        let Some(a) = c.alarms.get(i) else {
            g.glyph("plus", x + 34.0, ry + rh / 2.0, 30.0, ORANGE);
            g.text(F::Semi, size::BODY, "Add Alarm", x + 68.0, ry + rh / 2.0 + 11.0, ORANGE, Align::Left);
            break;
        };
        let ink = if a.on { color::WHITE } else { GREY_TXT };
        let (t, ap) = hm(a.h, a.m);
        g.text(F::Semi, size::TITLE2, &t, x + 30.0, ry + 50.0, ink, Align::Left);
        let ax = x + 30.0 + g.fonts.width(F::Semi, size::TITLE2, &t) + 8.0;
        g.text(F::Med, size::CAPTION, ap, ax, ry + 50.0, ink, Align::Left);
        g.text(F::Med, size::CAPTION, &a.repeat(), x + 30.0, ry + 84.0, GREY_TXT, Align::Left);
        crate::settings::switch(g, w - 56.0, ry + rh / 2.0, a.on);
    }
}

/// Setting an alarm: the hour, the minutes and the days in one row of stops for the d-pad;
/// up and down change the one that is lit.
fn draw_alarm_edit(g: &mut Gfx, e: &Edit, w: f32) {
    g.text(F::Bold, size::TITLE2, if e.which.is_some() { "Edit Alarm" } else { "New Alarm" }, 48.0, 130.0, color::WHITE, Align::Left);
    let (t, ap) = hm(e.alarm.h, e.alarm.m);
    let (h, m) = t.split_once(':').unwrap_or((&t, ""));
    let (cx, y, half) = (w / 2.0, 320.0, 105.0);
    for (i, (txt, x)) in [(h, cx - half - 20.0), (m, cx + half + 20.0)].into_iter().enumerate() {
        let on = e.at == i;
        if on {
            g.pill(x - half, y - 80.0, half * 2.0, 160.0, 28.0, color::RAISED);
            g.glyph("up", x, y - 112.0, 30.0, GREY_TXT);
            g.glyph("down", x, y + 112.0, 30.0, GREY_TXT);
        }
        g.text(F::Med, size::CLOCK_M, txt, x, y + 43.0, if on { ORANGE } else { color::WHITE }, Align::Center);
    }
    g.text(F::Med, size::CLOCK_M, ":", cx, y + 36.0, color::WHITE, Align::Center);
    g.text(F::Med, size::HEADLINE, ap, cx + half * 2.0 + 44.0, y + 43.0, GREY_TXT, Align::Left);
    let step = 92.0;
    for (i, d) in ["M", "T", "W", "T", "F", "S", "S"].into_iter().enumerate() {
        let (x, y) = (cx + (i as f32 - 3.0) * step, 510.0);
        let (set, on) = (e.alarm.days & (1 << i) != 0, e.at == i + 2);
        round_button(g, x, y, 36.0, if set { ORANGE } else { color::RAISED }, d, if set { color::BLACK } else { color::WHITE }, size::CAPTION, on);
    }
    let when = match e.alarm.days {
        0 => "Rings once".into(),
        _ => format!("Repeats: {}", e.alarm.repeat()),
    };
    g.text(F::Med, size::BODY, &when, cx, 595.0, GREY_TXT, Align::Center);
}

/// Over everything while an alarm or the timer rings.
pub fn draw_ringing(g: &mut Gfx, what: &alarm::What) {
    app_bg(g);
    let cx = W as f32 / 2.0;
    let (head, glyph) = match what {
        alarm::What::Alarm(_) => ("Alarm", "bell"),
        alarm::What::Find => ("Here I am", "bell"),
        _ => ("Timer done", "bolt"),
    };
    g.glyph(glyph, cx, 150.0, 64.0, ORANGE);
    g.text(F::Semi, size::TITLE2, head, cx, 240.0, ORANGE, Align::Center);
    let (h, m, _, _) = crate::time_at(None);
    let (t, ap) = hm(h, m);
    g.text(F::Semi, size::CLOCK_L, &t, cx, 440.0, color::WHITE, Align::Center);
    g.text(F::Med, size::TITLE3, ap, cx, 495.0, GREY_TXT, Align::Center);
    if let alarm::What::Alarm(_) = what {
        round_button(g, cx - 130.0, 620.0, 64.0, color::RAISED, "Snooze", color::WHITE, size::CAPTION, false);
        round_button(g, cx + 130.0, 620.0, 64.0, ORANGE, "Stop", color::BLACK, size::CAPTION, false);
        g.text(F::Med, size::CAPTION, "Any button", cx - 130.0, 724.0, GREY_TXT, Align::Center);
        g.text(F::Med, size::CAPTION, "A", cx + 130.0, 724.0, GREY_TXT, Align::Center);
    } else {
        round_button(g, cx, 620.0, 64.0, ORANGE, "Stop", color::BLACK, size::CAPTION, false);
        g.text(F::Med, size::CAPTION, "Any button", cx, 724.0, GREY_TXT, Align::Center);
    }
}

impl Stock {
    // ---------------------------------------------------------------- Clock (iOS look)

    fn draw_clock(&mut self, g: &mut Gfx) {
        let c = &self.clock;
        let (w, h) = (APP_W, H as f32);
        app_bg(g);
        const TITLES: [&str; 4] = ["World Clock", "Alarms", "Stopwatch", "Timer"];
        const ICONS: [&str; 4] = ["recent", "bell", "now", "bolt"];
        // the tab bar along the bottom, like iOS
        let tb = h - 150.0;
        g.rect(0.0, tb, w, 1.0, HAIR);
        let tw = 180.0;
        let tx0 = w / 2.0 - tw * TABS.len() as f32 / 2.0;
        for i in 0..TABS.len() {
            let on = i == c.tab;
            let cx = tx0 + tw * (i as f32 + 0.5);
            let col = if on { ORANGE } else { GREY_TXT };
            g.glyph(ICONS[i], cx, tb + 28.0, 28.0, col);
            g.text(F::Semi, size::CAPTION, TABS[i], cx, tb + 72.0, col, Align::Center);
        }
        if let Some(e) = &c.edit {
            return draw_alarm_edit(g, e, w);
        }
        if let Some(p) = c.picking {
            g.text(F::Bold, 44.0, "Choose a City", 48.0, 130.0, color::WHITE, Align::Left);
            let zones = crate::settings::zones();
            let (cols, rows) = (3usize, 8usize);
            let first = (p / (cols * rows)) * cols * rows;
            let cw = (w - 96.0) / cols as f32;
            for (k, z) in zones.iter().enumerate().skip(first).take(cols * rows) {
                let i = k - first;
                let (cx, cy) = (48.0 + (i / rows) as f32 * cw, 160.0 + (i % rows) as f32 * 54.0);
                if k == p {
                    g.pill(cx - 8.0, cy, cw - 16.0, 48.0, 12.0, color::RAISED);
                }
                let l = g.fit(F::Med, size::CAPTION, z.1, cw - 40.0);
                g.text(F::Med, size::CAPTION, &l, cx + 10.0, cy + 32.0, if k == p { ORANGE } else { color::WHITE }, Align::Left);
            }
            return;
        }
        g.text(F::Bold, size::TITLE2, TITLES[c.tab], 48.0, 130.0, color::WHITE, Align::Left);
        match c.tab {
            0 => {
                let local = crate::settings::zone_now();
                let mut rows = vec![local.clone()];
                rows.extend(Self::cities());
                let here = crate::zone_offset(&local).unwrap_or(0);
                let (lh, lm, _, _) = crate::time_at(Some(here));
                let (rh, top) = (112.0, 96.0);
                let fit = ((tb - top) / rh) as usize;
                let first = c.sel.saturating_sub(fit.saturating_sub(1));
                for (i, z) in rows.iter().enumerate().skip(first).take(fit) {
                    let ry = top + (i - first) as f32 * rh;
                    let off = crate::zone_offset(z).unwrap_or(0);
                    let (hh, mm, _, _) = crate::time_at(Some(off));
                    let name = crate::settings::ALL_ZONES.iter().find(|q| q.0 == z).map(|q| q.1.to_string()).unwrap_or_else(|| z.rsplit('/').next().unwrap_or(z).replace('_', " "));
                    let (t, ap) = hm(hh, mm);
                    if i == c.sel {
                        let diff = off - here;
                        let sub = if i == 0 {
                            "Today, here".to_string()
                        } else {
                            let day = (hh * 60 + mm) - (lh * 60 + lm);
                            let when = if diff > 0 && day < 0 { "Tomorrow" } else if diff < 0 && day > 0 { "Yesterday" } else { "Today" };
                            let (a, m) = (diff.abs() / 3600, (diff.abs() % 3600) / 60);
                            let sign = if diff >= 0 { "+" } else { "−" };
                            if m > 0 { format!("{when}, {sign}{a}:{m:02} hours") } else { format!("{when}, {sign}{a} hours") }
                        };
                        let n = g.fit(F::Semi, size::TITLE2, &name, HERO);
                        g.text(F::Semi, size::TITLE2, &n, 48.0, 250.0, color::WHITE, Align::Left);
                        big_time(g, &t, ap, 420.0, color::WHITE);
                        g.text(F::Med, size::BODY, &sub, 52.0, 482.0, GREY_TXT, Align::Left);
                    }
                    let x = 640.0;
                    if i == c.sel {
                        g.pill(x - 12.0, ry + 4.0, w - 24.0 - x + 12.0, rh - 8.0, (rh - 8.0) / 2.0, color::BG);
                    }
                    mini_clock(g, x + 40.0, ry + rh / 2.0, 40.0, hh, mm, (6..18).contains(&hh));
                    let n = g.fit(F::Semi, size::BODY, &name, w - 48.0 - x - 96.0);
                    g.text(F::Semi, size::BODY, &n, x + 96.0, ry + 50.0, color::WHITE, Align::Left);
                    g.text(F::Med, size::CAPTION, format!("{t} {ap}").trim(), x + 96.0, ry + 84.0, GREY_TXT, Align::Left);
                }
            }
            ALARM => draw_alarms(g, c, w, tb),
            WATCH => {
                let t = c.sw_kept + c.sw_start.map(|s| s.elapsed()).unwrap_or_default();
                let (text, room) = (stopwatch(t), 700.0);
                let s = 170.0 * (room / g.fonts.width(F::Bold, 170.0, &text)).min(1.0);
                g.text(F::Bold, s, &text, 42.0, 330.0, color::WHITE, Align::Left);
                let running = c.sw_start.is_some();
                let (ll, li) = if running || t.is_zero() { ("Lap", if t.is_zero() { color::GRAY } else { color::WHITE }) } else { ("Reset", color::WHITE) };
                let (rl, rf, ri) = if running { ("Stop", 0xff3a0f0d, color::RED) } else { ("Start", 0xff0b2a12, color::GREEN) };
                edge_button(g, 0, rf, rl, ri);
                edge_button(g, 1, 0xff333333, ll, li);
                // laps: each lap's own time; fastest green, slowest red (like iOS)
                let mut splits: Vec<Duration> = vec![];
                let mut prev = Duration::ZERO;
                for l in c.laps.iter().rev() {
                    splits.push(*l - prev);
                    prev = *l;
                }
                let cur = t - prev;
                let (fast, slow) = if splits.len() >= 2 { (splits.iter().min().copied(), splits.iter().max().copied()) } else { (None, None) };
                let mut rows: Vec<(String, Duration, u32)> = vec![];
                if running || !c.laps.is_empty() {
                    rows.push((format!("Lap {}", splits.len() + 1), cur, color::WHITE));
                }
                for (n, sp) in splits.iter().enumerate().rev() {
                    let col = if Some(*sp) == fast { color::GREEN } else if Some(*sp) == slow { color::RED } else { color::WHITE };
                    rows.push((format!("Lap {}", n + 1), *sp, col));
                }
                for (i, (name, d, col)) in rows.iter().take(3).enumerate() {
                    let ly = 430.0 + i as f32 * 54.0;
                    g.text(F::Med, size::BODY, name, 48.0, ly, *col, Align::Left);
                    g.text(F::Med, size::BODY, &stopwatch(*d), 420.0, ly, *col, Align::Right);
                }
            }
            _ => {
                let left = match (c.t_end, c.t_left) {
                    (Some(e), _) => e.saturating_duration_since(Instant::now()),
                    (None, Some(l)) => l,
                    _ => Duration::from_secs(c.t_set),
                };
                let set = c.t_end.is_none() && c.t_left.is_none();
                let (cx, cy, r) = (330.0, 366.0, 210.0);
                g.arc(cx, cy, r, 0.0, std::f32::consts::TAU, 12.0, color::RAISED);
                if !set {
                    let f = (left.as_secs_f32() / c.t_set.max(1) as f32).clamp(0.0, 1.0);
                    let a0 = -std::f32::consts::FRAC_PI_2;
                    g.arc(cx, cy, r, a0, a0 + std::f32::consts::TAU * f, 12.0, ORANGE);
                }
                let s = left.as_secs() + if left.subsec_millis() > 0 && c.t_end.is_some() { 1 } else { 0 };
                let txt = if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) };
                g.text(F::Bold, if s >= 3600 { size::CLOCK_S } else { size::CLOCK_M }, &txt, cx, cy + 40.0, color::WHITE, Align::Center);
                if set {
                    g.glyph("up", cx, cy - 116.0, 34.0, GREY_TXT);
                    g.glyph("down", cx, cy + 132.0, 34.0, GREY_TXT);
                } else if let Some(e) = c.t_end {
                    // when it will ring, in local time
                    let end = std::time::SystemTime::now() + e.saturating_duration_since(Instant::now());
                    let secs = end.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
                    let here = crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0);
                    let lt = (secs + here).rem_euclid(86400);
                    let (t, ap) = hm((lt / 3600) as i32, (lt / 60 % 60) as i32);
                    g.text(F::Med, size::BODY, &format!("Ends {t} {ap}").trim().to_string(), cx, cy + 92.0, GREY_TXT, Align::Center);
                }
                g.text(F::Med, size::BODY, if c.t_sleep { "Then music stops" } else { "Then it rings" }, cx, cy + if c.t_end.is_some() { 134.0 } else { 92.0 }, GREY_TXT, Align::Center);
                let (rl, rf, ri) = if c.t_end.is_some() { ("Pause", 0xff3a2600, ORANGE) } else if c.t_left.is_some() { ("Resume", 0xff0b2a12, color::GREEN) } else { ("Start", 0xff0b2a12, color::GREEN) };
                edge_button(g, 0, rf, rl, ri);
                edge_button(g, 1, 0xff333333, "Cancel", if set { color::GRAY } else { color::WHITE });
            }
        }
    }

    // ---------------------------------------------------------------- Calculator (iOS look)

    fn draw_calc(&mut self, g: &mut Gfx) {
        let c = &self.calc;
        let (w, h) = (APP_W, H as f32);
        app_bg(g);
        // keypad on the right, round keys
        let (cols, rows) = (4.0f32, 5.0f32);
        let kx0 = w - 48.0 - cols * 112.0;
        let ky0 = 116.0;
        let pitch_y = (h - 70.0 - ky0) / rows;
        let r = (pitch_y / 2.0 - 6.0).min(50.0);
        for (i, k) in Self::KEYS.iter().enumerate() {
            let (cx, cy) = (kx0 + (i % 4) as f32 * 112.0 + 56.0, ky0 + (i / 4) as f32 * pitch_y + pitch_y / 2.0);
            let op = i % 4 == 3 || *k == "=";
            let func = i < 3;
            let focus = i == c.key;
            let (fill, ink) = if op {
                if focus { (color::WHITE, ORANGE) } else { (ORANGE, color::WHITE) }
            } else if func {
                (if focus { 0xffd4d4d2 } else { 0xffa5a5a5 }, color::BLACK)
            } else {
                (if focus { 0xff737373 } else { 0xff333333 }, color::WHITE)
            };
            g.circle(cx, cy, r, fill);
            if focus {
                g.ring(cx, cy, r + 5.0, 3.0, saranpod_ui::design::ring_ink());
            }
            let label = if *k == "C" && c.expr.is_empty() && c.result.is_none() { "AC" } else { k };
            let size = if label.len() > 2 { 26.0 } else { 38.0 };
            g.text(F::Med, size, label, cx, cy + size * 0.36, ink, Align::Center);
        }
        // the display on the left, as one card: the sum, the answer big under it, then the
        // history (the tape) filling the rest
        let (px, py) = (48.0f32, ky0 + 6.0);
        let pw = kx0 - 36.0 - px;
        let ph = ky0 + rows * pitch_y - 6.0 - py;
        g.pill(px, py, pw, ph, 32.0, color::FILL2);
        let (ix0, ix1) = (px + 28.0, px + pw - 28.0);
        let dw = ix1 - ix0;
        let big = c.result.clone().unwrap_or_else(|| if c.expr.is_empty() { "0".into() } else { c.expr.clone() });
        let mut fs = 96.0;
        while fs > 40.0 && g.fonts.width(F::Med, fs, &big) > dw {
            fs -= 4.0;
        }
        let shown = g.fit(F::Med, fs, &big, dw);
        if c.result.is_some() {
            let e = g.fit(F::Med, saranpod_ui::design::size::BODY, &format!("{} =", c.expr), dw);
            g.text(F::Med, saranpod_ui::design::size::BODY, &e, ix1, py + 56.0, GREY_TXT, Align::Right);
        }
        g.text(F::Med, fs, &shown, ix1, py + 160.0, color::WHITE, Align::Right);
        let hy = py + 200.0;
        g.rect(ix0, hy, dw, 1.0, HAIR);
        g.text(F::Semi, saranpod_ui::design::size::CAPTION, "History", ix0, hy + 40.0, GREY_TXT, Align::Left);
        if c.hist.is_empty() {
            g.text(F::Med, saranpod_ui::design::size::CAPTION, "No calculations yet", ix0 + dw / 2.0, hy + (py + ph - hy) / 2.0 + 20.0, color::TEXT3, Align::Center);
        }
        let row = 52.0;
        let fit_rows = ((py + ph - 20.0 - (hy + 56.0)) / row).max(0.0) as usize;
        for (i, (e, r)) in c.hist.iter().take(fit_rows).enumerate() {
            let y = hy + 92.0 + i as f32 * row;
            let ef = g.fit(F::Med, saranpod_ui::design::size::CAPTION, e, dw * 0.55);
            g.text(F::Med, saranpod_ui::design::size::CAPTION, &ef, ix0, y, GREY_TXT, Align::Left);
            let rf = g.fit(F::Semi, saranpod_ui::design::size::BODY, r, dw * 0.42);
            g.text(F::Semi, saranpod_ui::design::size::BODY, &rf, ix1, y, color::WHITE, Align::Right);
        }
    }

    // ---------------------------------------------------------------- Weather (iOS look)

    fn draw_weather(&mut self, g: &mut Gfx) {
    let _keep = saranpod_ui::mode::as_is();
        let wt = &self.weather;
        let (w, h) = (APP_W, H as f32);
        let code = wt.now.map(|n| n.2).unwrap_or(2);
        // the sky: colour by the weather and the time of day
        let (top, bottom) = if !wt.day {
            (0xff0b1026, 0xff2b3a67)
        } else {
            match code {
                0 | 1 => (0xff1f6fc5, 0xff6fb1e6),
                2 => (0xff3a78b8, 0xff8bb4d8),
                3 | 45 | 48 => (0xff4f5d6e, 0xff8a98a8),
                95..=99 => (0xff23262f, 0xff4a4e63),
                _ => (0xff364354, 0xff667589),
            }
        };
        g.vgradient(0.0, 0.0, W as f32, h, top, bottom);
        let Some((t, feels, code, hum, wind)) = wt.now else {
            let msg = if wt.loading { "Updating…" } else if let Some(e) = &wt.error { e.as_str() } else { "Press A to look" };
            g.text(F::Semi, 30.0, msg, w / 2.0, h / 2.0, color::WHITE, Align::Center);
            return;
        };
        // the big hero on the left
        let lx = 253.0; // the middle of the tiles under it
        let fresh = match (wt.loading, &wt.error, wt.when.map(|t| t.elapsed().as_secs() / 60)) {
            (true, ..) => "Updating…".to_string(),
            (_, Some(e), _) => e.clone(),
            (.., None | Some(0)) => "Updated just now".into(),
            (.., Some(m)) => format!("Updated {m} min ago"),
        };
        g.text(F::Med, size::CAPTION, &fresh, lx, 112.0, 0xccffffff, Align::Center);
        g.text(F::Semi, 40.0, &wt.place, lx, 160.0, color::WHITE, Align::Center);
        g.text(F::Med, 130.0, &format!("{}°", t.round() as i32), lx + 18.0, 290.0, color::WHITE, Align::Center);
        g.text(F::Semi, 26.0, describe(code), lx, 336.0, 0xe6ffffff, Align::Center);
        if let Some(d) = wt.days.first() {
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, &format!("H:{}°  L:{}°", d.2.round() as i32, d.3.round() as i32), lx, 372.0, color::WHITE, Align::Center);
        }
        // the details under it, as rounds (2 × 2)
        use saranpod_ui::design::{self, Round, ROUND, WGAP};
        let (feels, uv) = (format!("{}°", feels.round() as i32), format!("{:.0}", wt.uv));
        let (hum, wind) = (format!("{hum}%"), format!("{}", wind.round() as i32));
        let facts = [Round::Over("Feels", color::TEXT2, &feels), Round::Mark("drop", 0xff9fe0ff, &hum), Round::Over("km/h", color::TEXT2, &wind), Round::Gauge(wt.uv / 11.0, uv_colour(wt.uv), "UV", &uv)];
        for ((x, y), f) in design::rounds(lx - ROUND - WGAP / 2.0, 396.0, design::WIDGET, design::WIDGET).into_iter().zip(&facts) {
            g.circle(x + ROUND / 2.0, y + ROUND / 2.0, ROUND / 2.0, 0x2bffffff);
            design::round_in(g, x, y, ROUND, f);
        }
        // right column: hourly card, then the week
        let (cx0, cw) = (506.0, w - 506.0 - 40.0);
        g.pill(cx0, 76.0, cw, 170.0, 24.0, 0x2bffffff);
        // the sun's times and the rain chance (Sunrise left the tiles for UV)
        let line = format!("Sun {} – {} · Rain {}%", wt.sun.0, wt.sun.1, wt.days.first().map(|d| d.4).unwrap_or(0));
        let lf = g.fit(F::Med, saranpod_ui::design::size::CAPTION, &line, cw - 40.0);
        g.text(F::Med, saranpod_ui::design::size::CAPTION, &lf, cx0 + 20.0, 108.0, 0xe6ffffff, Align::Left);
        g.rect(cx0 + 20.0, 120.0, cw - 40.0, 1.0, color::FILL);
        let n = wt.hours.len().min(5); // (as many as fit with readable times)
        for (i, (lab, hc, ht, up)) in wt.hours.iter().take(n).enumerate() {
            let x = cx0 + 20.0 + (cw - 40.0) / n as f32 * (i as f32 + 0.5);
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, lab, x, 149.0, color::WHITE, Align::Center);
            weather_icon(g, *hc, *up, x, 180.0, 38.0);
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, &format!("{}°", ht.round() as i32), x, 231.0, color::WHITE, Align::Center);
        }
        // the week with temperature bars spanning the week's lowest to highest
        let (wy, wh) = (260.0, h - 70.0 - 260.0);
        g.pill(cx0, wy, cw, wh, 24.0, 0x2bffffff);
        g.text(F::Semi, saranpod_ui::design::size::CAPTION, "7-DAY FORECAST", cx0 + 20.0, wy + 32.0, color::TEXT2, Align::Left);
        g.rect(cx0 + 20.0, wy + 42.0, cw - 40.0, 1.0, color::FILL);
        let lo = wt.days.iter().map(|d| d.3).fold(f32::MAX, f32::min);
        let hi = wt.days.iter().map(|d| d.2).fold(f32::MIN, f32::max);
        let span = (hi - lo).max(1.0);
        let rows = wt.days.len().min(7);
        let rh = (wh - 50.0) / rows.max(1) as f32;
        let (bx, bw) = (cx0 + 290.0, cw - 290.0 - 82.0);
        for (i, (day, dc, dhi, dlo, rain)) in wt.days.iter().take(rows).enumerate() {
            let y = wy + 50.0 + i as f32 * rh + rh / 2.0;
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, if i == 0 { "Today" } else { day }, cx0 + 20.0, y + 8.0, color::WHITE, Align::Left);
            weather_icon(g, *dc, true, cx0 + 134.0, y, 34.0);
            if *rain >= 20 {
                g.text(F::Semi, saranpod_ui::design::size::CAPTION, &format!("{rain}%"), cx0 + 158.0, y + 8.0, 0xff9fe0ff, Align::Left);
            }
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, &format!("{}°", dlo.round() as i32), bx - 14.0, y + 8.0, color::TEXT2, Align::Right);
            g.pill(bx, y - 3.0, bw, 6.0, 3.0, 0x33000000);
            let (a, b) = ((dlo - lo) / span, (dhi - lo) / span);
            g.hgradient(bx + bw * a, y - 3.0, (bw * (b - a)).max(6.0), 6.0, 0xff5ac8fa, color::ORANGE);
            if i == 0 {
                let tx = bx + bw * ((t - lo) / span).clamp(0.0, 1.0);
                g.circle(tx, y, 6.0, color::WHITE);
            }
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, &format!("{}°", dhi.round() as i32), bx + bw + 14.0, y + 8.0, color::WHITE, Align::Left);
        }
        if wt.loading {
            g.text(F::Med, saranpod_ui::design::size::CAPTION, "Updating…", w / 2.0, h - 54.0, 0xccffffff, Align::Center);
        }
    }
}

// ==================================================================== Notes, Panchang, Flashlight

pub enum NotesMsg {
    List(Result<Vec<crate::apps::Memo>, String>),
    Posted(bool),
}

#[derive(Default)]
pub struct Notes {
    pub list: Vec<crate::apps::Memo>,
    sel: usize,
    view: Option<usize>, // reading a note: lines scrolled
    pub kb: Option<saranpod_ui::keyboard::Keyboard>,
    loading: bool,
    error: Option<String>,
    when: Option<Instant>,
    status: Option<(String, Instant)>,
}

/// Flashlight colours: (name, screen colour, light colour).
const TORCH: [(&str, u32, &str); 3] = [("White", color::WHITE, "FFFFFF"), ("Warm", 0xffffd29a, "FF9A40"), ("Night red", 0xffff2a14, "FF0000")];

#[derive(Default)]
pub struct Torch {
    level: i32, // 1..10
    color: usize,
    pub leds: bool,
    saved: Option<i32>, // the screen brightness before it opened
    since: Option<Instant>,
}

impl Torch {
    fn on(&mut self) {
        if self.saved.is_none() {
            self.saved = Some(saranpod_hw::load().brightness);
        }
        self.since = Some(Instant::now());
        self.apply();
    }
    fn apply(&self) {
        let lv = self.level;
        saranpod_hw::update(|s| s.brightness = lv.clamp(1, saranpod_hw::BRIGHTNESS_MAX));
        leds(if self.leds { Some((TORCH[self.color].2, (lv * 6) as u32)) } else { None });
    }
    fn off(&mut self) {
        if let Some(b) = self.saved.take() {
            saranpod_hw::update(|s| s.brightness = b);
        }
        leds(None);
    }
}

/// The Brick's lights: all on in one colour at a strength (0..60), or all off. The Brick has
/// 14 (the top bar's 8, F1/F2, and 4 on the shoulders): a whole frame lights every one
/// (the way LED'oh! does it), where the effect channels reach only some.
fn leds(on: Option<(&str, u32)>) {
    let on = on.map(|(h, s)| (h.to_string(), s));
    std::thread::spawn(move || {
        let l = "/sys/class/led_anim";
        let put = |k: &str, v: &str| {
            let _ = std::fs::write(format!("{l}/{k}"), v);
        };
        for k in ["l", "r", "m", "lr", "f1", "f2"] {
            put(&format!("effect_{k}"), "0");
        }
        match on {
            Some((hex, scale)) => {
                let sc = scale.min(60).to_string();
                for k in ["max_scale", "max_scale_lr", "max_scale_f1f2"] {
                    put(k, &sc);
                }
                put("effect_enable", "0");
                put("frame_hex", &format!("{} ", vec![hex.as_str(); 14].join(" ")));
                std::thread::sleep(Duration::from_millis(120));
                put("effect_enable", "1");
                put("effect_enable", "0");
            }
            None => {
                put("effect_enable", "0");
                put("frame_hex", &format!("{} ", vec!["000000"; 14].join(" ")));
                std::thread::sleep(Duration::from_millis(120));
                put("effect_enable", "1");
                put("effect_enable", "0");
                for k in ["max_scale", "max_scale_lr", "max_scale_f1f2"] {
                    put(k, "0");
                }
            }
        }
    });
}

/// A note's title (first line, tags and markdown marks taken off) and its tags.
fn note_parts(text: &str) -> (String, String, Vec<String>) {
    let tags: Vec<String> = text.split_whitespace().filter(|w| w.starts_with('#') && w.len() > 1 && !w[1..].starts_with('#')).map(|w| w.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '-').to_string()).take(3).collect();
    let clean = |l: &str| l.split_whitespace().filter(|w| !(w.starts_with('#') && w.len() > 1)).collect::<Vec<_>>().join(" ").trim_start_matches(['#', '*', '-', ' ']).to_string();
    let mut lines = text.lines().map(clean).filter(|l| !l.trim().is_empty());
    let title = lines.next().unwrap_or_else(|| "New Note".into());
    let rest = lines.collect::<Vec<_>>().join(" ");
    (title, rest, tags)
}

/// "3:40 PM", "Yesterday", "Monday", "12 Dec" — like Notes' list.
fn note_date(unix: i64) -> String {
    let off = crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (d0, d1) = ((now + off).div_euclid(86400), (unix + off).div_euclid(86400));
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let tt = (unix + off) as libc::time_t;
    unsafe { libc::gmtime_r(&tt, &mut tm) };
    match d0 - d1 {
        0 => {
            let (t, ap) = hm(tm.tm_hour, tm.tm_min);
            format!("{t} {ap}").trim().to_string()
        }
        1 => "Yesterday".into(),
        2..=6 => ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][tm.tm_wday as usize % 7].into(),
        _ => format!("{} {}", tm.tm_mday, ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][tm.tm_mon as usize % 12]),
    }
}

/// A clock time for a unix moment, in local time.
fn at(unix: i64) -> String {
    let off = crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0);
    let s = (unix + off).rem_euclid(86400);
    let (t, ap) = hm((s / 3600) as i32, (s / 60 % 60) as i32);
    format!("{t} {ap}").trim().to_string()
}

/// "until 3:57 AM" — with "tomorrow" when it runs past midnight.
fn until(end: i64) -> String {
    let off = crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = (end + off).div_euclid(86400) - (now + off).div_euclid(86400);
    match days {
        0 => format!("until {}", at(end)),
        1 => format!("until {} tomorrow", at(end)),
        _ => format!("until {} +{days}d", at(end)),
    }
}

/// "in 1 h 20 min" / "in 12 min".
/// The WHO word for a UV index.
fn uv_word(uv: f32) -> &'static str {
    match uv.round() as i32 {
        ..=2 => "Low",
        3..=5 => "Moderate",
        6..=7 => "High",
        8..=10 => "Very High",
        _ => "Extreme",
    }
}

fn in_time(secs: i64) -> String {
    let m = (secs + 59) / 60;
    if m >= 60 { format!("in {} h {} min", m / 60, m % 60) } else { format!("in {m} min") }
}

const YELLOW: u32 = color::YELLOW;

impl Stock {
    // ---------------------------------------------------------------- Notes

    pub fn fetch_notes(&mut self) {
        let (Some(url), Some(tok)) = (app_cfg("memos_url"), app_cfg("memos_token")) else {
            self.notes.error = Some("Add your Memos server in Settings › Accounts".into());
            return;
        };
        self.notes.loading = true;
        let tx = self.ntx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(NotesMsg::List(crate::apps::memos_list(url.trim_end_matches('/'), &tok)));
        });
    }

    fn post_note(&mut self, text: String) {
        let (Some(url), Some(tok)) = (app_cfg("memos_url"), app_cfg("memos_token")) else { return };
        self.notes.status = Some(("Saving…".into(), Instant::now()));
        let tx = self.ntx.clone();
        std::thread::spawn(move || {
            let ok = crate::apps::memos_post(&url, &tok, &text).is_ok();
            let _ = tx.send(NotesMsg::Posted(ok));
        });
    }

    fn notes_button(&mut self, b: u8) -> bool {
        use saranpod_ui::keyboard::Kb;
        if let Some(kb) = self.notes.kb.as_mut() {
            let r = match b {
                B_A => kb.press(),
                // nothing written: B closes the new note
                B_B if kb.text.is_empty() => {
                    self.notes.kb = None;
                    return false;
                }
                B_B => {
                    kb.backspace();
                    Kb::Typing
                }
                B_X => {
                    kb.space();
                    Kb::Typing
                }
                B_Y => {
                    kb.shift();
                    Kb::Typing
                }
                B_L1 => {
                    kb.left();
                    Kb::Typing
                }
                B_R1 => {
                    kb.right();
                    Kb::Typing
                }
                B_START => kb.done(),
                B_MENU => {
                    self.notes.kb = None;
                    return false;
                }
                _ => Kb::Typing,
            };
            if let Kb::Done(t) = r {
                self.notes.kb = None;
                if !t.trim().is_empty() {
                    self.post_note(t);
                }
            }
            return false;
        }
        let n = &mut self.notes;
        if n.view.is_some() {
            if matches!(b, B_B | B_MENU) {
                n.view = None;
            }
            return false;
        }
        match b {
            B_B | B_MENU => return true,
            B_A if !n.list.is_empty() => n.view = Some(0),
            B_X => n.kb = Some(saranpod_ui::keyboard::Keyboard::new("New Note", "", 1000).keeps()),
            B_Y => self.fetch_notes(),
            _ => {}
        }
        false
    }

    fn notes_hat(&mut self, dx: i32, dy: i32) {
        let n = &mut self.notes;
        if let Some(kb) = n.kb.as_mut() {
            kb.hat(dx, dy);
            return;
        }
        match n.view.as_mut() {
            Some(v) => *v = (*v as i32 + dy * 3).max(0) as usize,
            None if !n.list.is_empty() => n.sel = (n.sel as i32 + dy).clamp(0, n.list.len() as i32 - 1) as usize,
            None => {}
        }
    }

    fn draw_notes(&mut self, g: &mut Gfx) {
        let (w, h) = (APP_W, H as f32);
        app_bg(g);
        let n = &self.notes;
        if let Some(scroll) = n.view {
            let Some(m) = n.list.get(n.sel) else { return };
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, "‹ Notes", 40.0, 120.0, YELLOW, Align::Left);
            g.text(F::Med, saranpod_ui::design::size::CAPTION, &note_date(m.created), w / 2.0, 120.0, GREY_TXT, Align::Center);
            let (title, _, tags) = note_parts(&m.content);
            // the body: wrapped, scrolled by lines
            let body: String = m.content.lines().map(|l| l.split_whitespace().filter(|w| !(w.starts_with('#') && w.len() > 1)).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n");
            let mut lines = vec![];
            for para in body.split('\n') {
                let mut v = wd::wrap(g, F::Med, 26.0, para, w - 120.0, 200);
                if v.is_empty() {
                    v.push(String::new());
                }
                lines.extend(v);
            }
            if lines.first().map(|l| l.trim_start_matches(['#', ' ']) == title.as_str()).unwrap_or(false) {
                lines.remove(0);
            }
            let mut y = 200.0 - scroll as f32 * 38.0;
            if scroll == 0 {
                let tl = wd::wrap(g, F::Bold, 40.0, &title, w - 120.0, 3);
                for l in tl {
                    g.text(F::Bold, 40.0, &l, 60.0, y, color::WHITE, Align::Left);
                    y += 50.0;
                }
                let mut x = 60.0;
                for t in &tags {
                    let tw = g.fonts.width(F::Semi, saranpod_ui::design::size::CAPTION, t) + 24.0;
                    g.pill(x, y - 18.0, tw, 30.0, 15.0, 0x33ffd60a);
                    g.text(F::Semi, saranpod_ui::design::size::CAPTION, t, x + 12.0, y + 3.0, YELLOW, Align::Left);
                    x += tw + 8.0;
                }
                y += if tags.is_empty() { 10.0 } else { 46.0 };
            } else {
                y = 160.0;
            }
            for l in lines.iter().skip(if scroll == 0 { 0 } else { scroll }) {
                if y > h - 70.0 {
                    break;
                }
                g.text(F::Med, 26.0, l, 60.0, y, 0xf2ffffff, Align::Left);
                y += 38.0;
            }
            return;
        }
        g.text(F::Bold, 52.0, "Notes", 48.0, 140.0, color::WHITE, Align::Left);
        let sub = if n.loading && n.list.is_empty() {
            "Loading…".to_string()
        } else if let Some(e) = &n.error {
            e.clone()
        } else {
            format!("{} Notes · Memos", n.list.len())
        };
        let sub = match &n.status {
            Some((s, t)) if t.elapsed() < Duration::from_secs(4) => s.clone(),
            _ => sub,
        };
        g.text(F::Med, saranpod_ui::design::size::CAPTION, &sub, w - 48.0, 140.0, GREY_TXT, Align::Right);
        // the list: a rounded card of rows
        let (x0, y0, cw, rh) = (40.0, 168.0, w - 80.0, 104.0);
        let fit = ((h - 76.0 - y0) / rh) as usize;
        let first = n.sel.saturating_sub(fit.saturating_sub(1));
        let shown = n.list.len().saturating_sub(first).min(fit);
        if shown > 0 {
            g.pill(x0, y0, cw, shown as f32 * rh, 22.0, color::BG);
        }
        for (i, m) in n.list.iter().enumerate().skip(first).take(fit) {
            let y = y0 + (i - first) as f32 * rh;
            if i == n.sel {
                g.pill(x0 + 6.0, y + 5.0, cw - 12.0, rh - 10.0, 18.0, color::PRESSED);
            }
            let (title, rest, tags) = note_parts(&m.content);
            let pin = if m.pinned { "• " } else { "" };
            let tf = g.fit(F::Semi, saranpod_ui::design::size::BODY, &format!("{pin}{title}"), cw - 60.0);
            g.text(F::Semi, saranpod_ui::design::size::BODY, &tf, x0 + 26.0, y + 44.0, color::WHITE, Align::Left);
            let date = note_date(m.created);
            let dw = g.text(F::Semi, saranpod_ui::design::size::CAPTION, &date, x0 + 26.0, y + 82.0, 0xccffffff, Align::Left);
            let mut tx = x0 + 26.0 + dw + 14.0;
            for t in tags.iter().take(2) {
                let w2 = g.fonts.width(F::Semi, saranpod_ui::design::size::CAPTION, t) + 22.0;
                g.pill(tx, y + 60.0, w2, 32.0, 16.0, 0x33ffd60a);
                g.text(F::Semi, saranpod_ui::design::size::CAPTION, t, tx + 11.0, y + 85.0, YELLOW, Align::Left);
                tx += w2 + 6.0;
            }
            let pf = g.fit(F::Med, saranpod_ui::design::size::CAPTION, if rest.is_empty() { "No additional text" } else { &rest }, x0 + cw - 30.0 - tx);
            g.text(F::Med, saranpod_ui::design::size::CAPTION, &pf, tx + 4.0, y + 82.0, GREY_TXT, Align::Left);
            if i + 1 < first + shown && i != n.sel && i + 1 != n.sel {
                g.rect(x0 + 26.0, y + rh - 1.0, cw - 52.0, 1.0, HAIR);
            }
        }
        if n.list.is_empty() && !n.loading && n.error.is_none() {
            g.text(F::Med, saranpod_ui::design::size::CAPTION, "No notes yet · X writes one", w / 2.0, h / 2.0, GREY_TXT, Align::Center);
        }
    }

    // ---------------------------------------------------------------- Panchang

    /// Today's panchang, worked out at most once a minute.
    pub fn panchang(&mut self) -> &crate::panchang::Day {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let min = now / 60;
        let stale = self.pan.as_ref().is_none_or(|(m, d)| *m != min || (d.sun.is_none() && self.weather.coords.is_some()));
        if stale {
            let off = crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0);
            self.pan = Some((min, crate::panchang::compute(now, off, self.weather.coords)));
        }
        &self.pan.as_ref().unwrap().1
    }

    fn draw_panchang(&mut self, g: &mut Gfx) {
        let _keep = saranpod_ui::mode::as_is(); // its own colours in both modes
        let (w, h) = (APP_W, H as f32);
        let south = self.weather.coords.map(|c| c.0 < 0.0).unwrap_or(false);
        let place = self.weather.place.clone();
        let d = self.panchang().clone();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        g.vgradient(0.0, 0.0, W as f32, h, 0xff120a24, 0xff3a1424);
        const SAFFRON: u32 = 0xffffa53d;
        // left: the moon, the tithi, the year and month
        let (lx, lw) = (40.0, 300.0);
        let (mx, my, r) = (lx + lw / 2.0, 210.0, 80.0);
        moon_phase(g, mx, my, r, d.lit, d.waxing ^ south);
        let day = format!("{} · {}", d.vara, place).trim_end_matches(" · ").to_string();
        let day = g.fit(F::Semi, saranpod_ui::design::size::CAPTION, &day, lw);
        g.text(F::Semi, saranpod_ui::design::size::CAPTION, &day, mx, 106.0, color::TEXT2, Align::Center);
        let tf = g.fit(F::Bold, 44.0, &d.tithi.0, lw);
        g.text(F::Bold, 44.0, &tf, mx, my + r + 62.0, color::WHITE, Align::Center);
        g.text(F::Semi, saranpod_ui::design::size::CAPTION, &d.paksha, mx, my + r + 98.0, SAFFRON, Align::Center);
        g.text(F::Med, saranpod_ui::design::size::CAPTION, &until(d.tithi.1), mx, my + r + 130.0, 0xb3ffffff, Align::Center);
        // the year and the month, one over the other
        let py = my + r + 154.0;
        g.pill(lx, py, lw, 176.0, 22.0, 0x1fffffff);
        for (k, (label, val)) in [("Samvatsara", &d.samvatsara), ("Masa", &d.masa)].iter().enumerate() {
            let y = py + 36.0 + k as f32 * 82.0;
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, label, lx + 20.0, y, color::TEXT2, Align::Left);
            let vf = g.fit(F::Semi, saranpod_ui::design::size::BODY, val, lw - 40.0);
            g.text(F::Semi, saranpod_ui::design::size::BODY, &vf, lx + 20.0, y + 36.0, color::WHITE, Align::Left);
        }
        // right: the other limbs
        let cx0 = lx + lw + 20.0;
        let cw = w - cx0 - 40.0;
        g.pill(cx0, 76.0, cw, 166.0, 24.0, 0x1fffffff);
        let cells = [("Nakshatra", &d.nakshatra), ("Yoga", &d.yoga), ("Karana", &d.karana)];
        let colw = cw / 3.0;
        for (i, (k, (name, end))) in cells.iter().enumerate() {
            let x = cx0 + 22.0 + colw * i as f32;
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, k, x, 110.0, color::TEXT2, Align::Left);
            let lines = wd::wrap(g, F::Semi, saranpod_ui::design::size::CAPTION, name, colw - 24.0, 2);
            for (j, l) in lines.iter().enumerate() {
                g.text(F::Semi, saranpod_ui::design::size::CAPTION, l, x, 148.0 + j as f32 * 30.0, color::WHITE, Align::Left);
            }
            let u = until(*end).replace("until ", "till ").replace(" tomorrow", " ›");
            let uf = g.fit(F::Med, saranpod_ui::design::size::CAPTION, &u, colw - 6.0);
            g.text(F::Med, saranpod_ui::design::size::CAPTION, &uf, x, 222.0, 0xb3ffffff, Align::Left);
        }
        // the sun's day: an arc from sunrise to sunset with the sun on it
        let sy = 254.0;
        g.pill(cx0, sy, cw, 104.0, 24.0, 0x1fffffff);
        match d.sun {
            Some((rise, set)) => {
                let (ax0, ax1, base) = (cx0 + 180.0, cx0 + cw - 180.0, sy + 84.0);
                let (acx, ar) = ((ax0 + ax1) / 2.0, (ax1 - ax0) / 2.0);
                g.rect(ax0 - 12.0, base, ax1 - ax0 + 24.0, 1.0, color::FILL);
                let mut pts = vec![];
                for k in 0..=40 {
                    let a = std::f32::consts::PI * k as f32 / 40.0;
                    pts.push((acx - ar * a.cos(), base - 60.0 * a.sin()));
                }
                g.line(&pts, 2.0, 0x55ffffff);
                let f = ((now - rise) as f32 / (set - rise).max(1) as f32).clamp(0.0, 1.0);
                let a = std::f32::consts::PI * f;
                let (sx, syy) = (acx - ar * a.cos(), base - 60.0 * a.sin());
                if now > rise && now < set {
                    g.circle(sx, syy, 16.0, 0x44ffd60a);
                    g.circle(sx, syy, 10.0, color::YELLOW);
                }
                g.text(F::Semi, saranpod_ui::design::size::CAPTION, "Sunrise", cx0 + 24.0, sy + 38.0, color::TEXT2, Align::Left);
                g.text(F::Semi, saranpod_ui::design::size::BODY, &at(rise), cx0 + 24.0, sy + 80.0, color::WHITE, Align::Left);
                g.text(F::Semi, saranpod_ui::design::size::CAPTION, "Sunset", cx0 + cw - 24.0, sy + 38.0, color::TEXT2, Align::Right);
                g.text(F::Semi, saranpod_ui::design::size::BODY, &at(set), cx0 + cw - 24.0, sy + 80.0, color::WHITE, Align::Right);
            }
            None => {
                g.text(F::Med, saranpod_ui::design::size::CAPTION, "Open Weather once for sunrise", cx0 + cw / 2.0, sy + 62.0, 0xb3ffffff, Align::Center);
            }
        }
        // the day's times, with what's on now
        let ky = sy + 116.0;
        let rows = d.kalam.len().max(1);
        let rh = 64.0;
        g.pill(cx0, ky, cw, 18.0 + rows as f32 * rh, 24.0, 0x1fffffff);
        for (i, (name, a, b, good)) in d.kalam.iter().enumerate() {
            let y = ky + 9.0 + i as f32 * rh;
            let dot = if *good { color::GREEN } else { color::RED };
            g.circle(cx0 + 30.0, y + rh / 2.0, 6.0, dot);
            // the name over its times: the column beside the rail is too narrow for both in a row
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, name, cx0 + 48.0, y + 28.0, color::WHITE, Align::Left);
            g.text(F::Med, saranpod_ui::design::size::CAPTION, &format!("{} – {}", at(*a), at(*b)), cx0 + 48.0, y + 56.0, 0xb3ffffff, Align::Left);
            let (chip, col) = if now >= *a && now < *b {
                ("Now".to_string(), dot)
            } else if now < *a {
                (in_time(*a - now), color::TEXT2)
            } else {
                ("Done".to_string(), 0x55ffffff)
            };
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, &chip, cx0 + cw - 24.0, y + 42.0, col, Align::Right);
            if i + 1 < rows {
                g.rect(cx0 + 48.0, y + rh, cw - 72.0, 1.0, 0x22ffffff);
            }
        }
    }

    // ---------------------------------------------------------------- Flashlight

    fn torch_button(&mut self, b: u8) -> bool {
        match b {
            B_B | B_MENU => true,
            B_A => {
                self.torch.leds = !self.torch.leds;
                crate::settings::cfg_set(crate::settings::APPS_CFG, "torch_leds", if self.torch.leds { "1" } else { "0" });
                self.torch.apply();
                false
            }
            B_X | B_Y | B_SELECT => {
                self.torch.color = (self.torch.color + 1) % TORCH.len();
                self.torch.apply();
                false
            }
            _ => false,
        }
    }

    fn draw_torch(&mut self, g: &mut Gfx) {
        let _keep = saranpod_ui::mode::as_is(); // its own colours in both modes
        let (w, h) = (W as f32, H as f32);
        let t = &self.torch;
        g.rect(0.0, 0.0, w, h, TORCH[t.color].1);
        // a quiet label that fades after a few seconds
        if t.since.is_some_and(|s| s.elapsed() < Duration::from_secs(4)) {
            let ink = if t.color == 2 { 0x99000000 } else { 0x80000000 };
            g.text(F::Semi, 26.0, &format!("{} · {}0%{}", TORCH[t.color].0, t.level, if t.leds { " · lights on" } else { "" }), w / 2.0, h / 2.0, ink, Align::Center);
            g.text(F::Med, saranpod_ui::design::size::CAPTION, "Up/down brightness · left/right colour", w / 2.0, h / 2.0 + 36.0, ink, Align::Center);
        }
    }
}

/// The Moon as it looks tonight: lit part from the phase, terminator as an ellipse.
fn moon_phase(g: &mut Gfx, cx: f32, cy: f32, r: f32, lit: f32, right: bool) {
    g.circle(cx, cy, r + 18.0, 0x14ffe9c2);
    g.circle(cx, cy, r, 0xff2a2638);
    let side = if right { 1.0 } else { -1.0 };
    let k = 1.0 - 2.0 * lit; // 1 = new, -1 = full
    let mut pts = vec![];
    for i in 0..=48 {
        let th = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 48.0;
        pts.push((cx + side * r * th.cos(), cy + r * th.sin()));
    }
    for i in (0..=48).rev() {
        let th = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 48.0;
        pts.push((cx + side * k * r * th.cos(), cy + r * th.sin()));
    }
    g.polygon(&pts, 0xfff3e7c6);
}

// ==================================================================== Calendar, Battery, Files

const RED: u32 = color::RED;
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
fn local_off() -> i64 {
    crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0)
}
/// Days since 1970-01-01 → (year, month 1-12, day)
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
/// (year, month, day) → days since 1970-01-01
fn days_of(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

#[derive(Default)]
pub struct Cal {
    day: u64,  // the highlighted day (days since 1970); 0 = today
    pick: bool,
    cache: Option<(i64, Vec<i32>)>, // month start day → tithi of each day of the grid
}

impl Stock {
    fn today() -> i64 {
        (unix_now() + local_off()).div_euclid(86400)
    }

    fn cal_day(&mut self) -> i64 {
        if self.cal.day == 0 {
            self.cal.day = Self::today() as u64;
        }
        self.cal.day as i64
    }

    fn cal_button(&mut self, b: u8) -> bool {
        let d = self.cal_day();
        let (y, m, dd) = civil(d);
        match b {
            B_B | B_MENU => return true,
            B_L1 | B_R1 => {
                let (ny, nm) = if b == B_R1 { if m == 12 { (y + 1, 1) } else { (y, m + 1) } } else if m == 1 { (y - 1, 12) } else { (y, m - 1) };
                let last = civil(days_of(if nm == 12 { ny + 1 } else { ny }, if nm == 12 { 1 } else { nm + 1 }, 1) - 1).2;
                self.cal.day = days_of(ny, nm, dd.min(last)) as u64;
            }
            B_X => self.cal.day = Self::today() as u64,
            _ => {}
        }
        false
    }

    fn draw_calendar(&mut self, g: &mut Gfx) {
        // the full width: Calendar's buttons are a dock along the bottom
        use saranpod_ui::design;
        let (w, h) = (W as f32, H as f32);
        app_bg(g);
        let sel = self.cal_day();
        let today = Self::today();
        let (y, m, _) = civil(sel);
        let first = days_of(y, m, 1);
        let start = first - (first + 4).rem_euclid(7); // the Sunday on or before the 1st
        // the tithi of each day in the grid (worked out once per month)
        let coords = self.weather.coords;
        let off = local_off();
        if self.cal.cache.as_ref().is_none_or(|c| c.0 != start) {
            let v = (0..42).map(|i| crate::panchang::day_tithi((start + i) * 86400 - off, coords)).collect();
            self.cal.cache = Some((start, v));
        }
        let tithis = self.cal.cache.as_ref().unwrap().1.clone();
        g.text(F::Bold, 44.0, MONTHS[(m - 1) as usize], 40.0, 130.0, color::WHITE, Align::Left);
        let mw = g.fonts.width(F::Bold, 44.0, MONTHS[(m - 1) as usize]);
        g.text(F::Bold, 44.0, &y.to_string(), 52.0 + mw, 130.0, RED, Align::Left);
        let (gx, gy, cw, ch) = (32.0, 186.0, 92.0, 78.0);
        for (i, dn) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
            g.text(F::Semi, size::CAPTION, dn, gx + cw * (i as f32 + 0.5), gy - 14.0, GREY_TXT, Align::Center);
        }
        g.rect(gx, gy - 4.0, cw * 7.0, 1.0, HAIR);
        for i in 0..42i64 {
            let day = start + i;
            let (_, dm, dd) = civil(day);
            let (cx, cy) = (gx + cw * ((i % 7) as f32 + 0.5), gy + ch * (i / 7) as f32 + 30.0);
            let inmonth = dm == m;
            if day == sel {
                g.circle(cx, cy, 29.0, if day == today { RED } else { color::WHITE });
            } else if day == today {
                g.circle(cx, cy, 29.0, 0x33ff453a);
            }
            let ink = if day == sel { if day == today { color::WHITE } else { color::BLACK } } else if day == today { RED } else if inmonth { color::WHITE } else { 0x55ffffff };
            g.text(F::Semi, size::BODY, &dd.to_string(), cx, cy + 11.0, ink, Align::Center);
            let t = tithis[i as usize];
            // Ekadashi, Purnima and Amavasya marked under the date
            let (mark, col) = match t {
                10 | 25 => ("Ekadashi", 0xffffa53d),
                14 => ("Purnima", 0xfff3e7c6),
                29 => ("Amavasya", 0xff8e8ec8),
                _ => ("", 0),
            };
            if !mark.is_empty() && inmonth {
                g.circle(cx, cy + 36.0, 4.0, col);
            }
        }
        // the day on the right: the date and that night's moon as rounds, then the words
        let (px, pw) = (700.0, design::WIDGET);
        let card_end = h - 32.0;
        let (_, _, dd) = civil(sel);
        let wd = ((sel + 4).rem_euclid(7)) as usize;
        // that day's panchang at sunrise
        let d = crate::panchang::compute(sel * 86400 - off + 6 * 3600, off, coords);
        let rows: [(&str, String); 4] = [
            ("Tithi", format!("{} · {}", d.tithi.0, d.paksha.replace(" Paksha", ""))),
            ("Nakshatra", d.nakshatra.0.clone()),
            ("Masa", d.masa.clone()),
            ("Rahu Kalam", d.kalam.iter().find(|k| k.0 == "Rahu Kalam").map(|k| format!("{} – {}", at(k.1), at(k.2))).unwrap_or_else(|| "—".into())),
        ];
        let r = design::rounds(px, 96.0, design::WIDGET, design::ROUND);
        let day = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"][wd];
        for (x, y) in &r[..2] {
            g.circle(x + design::ROUND / 2.0, y + design::ROUND / 2.0, design::ROUND / 2.0, 0x2bffffff);
        }
        design::round_in(g, r[0].0, r[0].1, design::ROUND, &design::Round::Over(day, if sel == today { RED } else { color::TEXT2 }, &dd.to_string()));
        moon_phase(g, r[1].0 + design::ROUND / 2.0, r[1].1 + design::ROUND / 2.0, design::ROUND * 0.27, d.lit, d.waxing ^ coords.is_some_and(|c| c.0 < 0.0));
        let px = px - 20.0; // (the words keep the rounds' left edge)
        for (i, (k, v)) in rows.iter().enumerate() {
            let ry = 306.0 + i as f32 * 90.0;
            g.text(F::Semi, size::CAPTION, k, px + 24.0, ry, GREY_TXT, Align::Left);
            // as big as fits: reading size, else the smallest size
            let vs = if g.fonts.width(F::Semi, size::BODY, v) <= pw { size::BODY } else { size::CAPTION };
            let vf = g.fit(F::Semi, vs, v, pw);
            g.text(F::Semi, vs, &vf, px + 24.0, ry + 36.0, color::WHITE, Align::Left);
        }
        let t = tithis[(sel - start).clamp(0, 41) as usize];
        let note = match t {
            10 | 25 => "Ekadashi fast",
            14 => "Purnima · full moon",
            29 => "Amavasya · new moon",
            _ => "",
        };
        if !note.is_empty() {
            g.pill(px + 24.0, card_end - 56.0, pw, 52.0, 26.0, 0x26ffa53d);
            g.text(F::Semi, size::CAPTION, note, px + 24.0 + pw / 2.0, card_end - 21.0, 0xffffa53d, Align::Center);
        }
    }

    // ---------------------------------------------------------------- Battery

    /// Notifications: the kept ones as glass cards, newest first, like Notification Centre.
    fn draw_notifs(&mut self, g: &mut Gfx) {
        use saranpod_ui::notify::{ago, colour};
        app_bg(g);
        let n = self.notifs.len();
        let sub = match n {
            0 => "You're all caught up".to_string(),
            1 => "1 notification".to_string(),
            _ => format!("{n} notifications"),
        };
        g.text(F::Bold, 56.0, "Notifications", 44.0, 118.0, color::WHITE, Align::Left);
        g.text(F::Med, saranpod_ui::design::size::CAPTION, &sub, 46.0, 154.0, color::TEXT2, Align::Left);
        if self.nclear.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, "Press X again to clear all", wd::RAIL_EDGE - 10.0, 154.0, color::RED, Align::Right);
        }
        let (x, w) = (40.0f32, wd::RAIL_EDGE - 40.0);
        let top = 172.0f32;
        let ch = 120.0f32;
        let step = ch + 10.0;
        if n == 0 {
            g.circle(x + w / 2.0, 420.0, 54.0, color::FILL2);
            g.glyph("check", x + w / 2.0, 420.0, 52.0, 0xccffffff);
            g.text(F::Semi, 28.0, "No notifications", x + w / 2.0, 520.0, 0xccffffff, Align::Center);
            return;
        }
        let vis = ((H as f32 - top - 16.0) / step).floor().max(1.0) as usize;
        let first = self.nsel.saturating_sub(vis.saturating_sub(1)).min(n.saturating_sub(vis));
        for (k, i) in (first..n).take(vis).enumerate() {
            let it = &self.notifs[i];
            let y = top + k as f32 * step;
            let on = i == self.nsel;
            g.glass(x, y, w, ch, 30.0);
            if on {
                saranpod_ui::design::focus(g, x, y, w, ch, 30.0);
            }
            let ic = 64.0;
            g.pill(x + 20.0, y + (ch - ic) / 2.0, ic, ic, ic * 0.26, colour(&it.app));
            let gl = if it.glyph.is_empty() { "info" } else { it.glyph.as_str() };
            if gl == "note" {
                g.note(x + 20.0 + ic / 2.0, y + ch / 2.0, ic * 0.55, color::WHITE);
            } else {
                g.glyph(gl, x + 20.0 + ic / 2.0, y + ch / 2.0, ic * 0.56, color::WHITE);
            }
            let tx = x + 20.0 + ic + 18.0;
            let tw = x + w - 24.0 - tx;
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, &it.app.to_uppercase(), tx, y + 36.0, color::TEXT2, Align::Left);
            g.text(F::Med, saranpod_ui::design::size::CAPTION, &ago(it.t), x + w - 24.0, y + 36.0, 0x8cffffff, Align::Right);
            let t = g.fit(F::Bold, 26.0, &it.title, tw);
            g.text(F::Bold, 26.0, &t, tx, y + 70.0, color::WHITE, Align::Left);
            if !it.body.is_empty() {
                let b = g.fit(F::Med, saranpod_ui::design::size::CAPTION, &it.body, tw);
                g.text(F::Med, saranpod_ui::design::size::CAPTION, &b, tx, y + 103.0, 0xccffffff, Align::Left);
            }
        }
    }

    fn draw_battery(&mut self, g: &mut Gfx) {
        let (w, h) = (APP_W, H as f32);
        let rd = |f: &str| std::fs::read_to_string(format!("/sys/class/power_supply/axp2202-battery/{f}")).unwrap_or_default().trim().to_string();
        let pct: i32 = rd("capacity").parse().unwrap_or(0);
        let chg = std::fs::read_to_string("/sys/class/power_supply/axp2202-usb/online").map(|s| s.trim() == "1").unwrap_or(false);
        let temp = rd("temp").parse::<f32>().map(|t| t / 10.0).ok();
        let volt = rd("voltage_now").parse::<f32>().map(|v| v / 1e6).ok();
        let health = rd("health");
        let now = unix_now();
        let log = std::fs::read_to_string(saranpod_ui::conf::state(saranpod_ui::conf::BATTERY_LOG)).unwrap_or_default();
        let pts: Vec<(i64, i32, bool)> = log
            .lines()
            .filter_map(|l| {
                let v: Vec<&str> = l.split(' ').collect();
                Some((v.first()?.parse().ok()?, v.get(1)?.parse().ok()?, v.get(2) == Some(&"1")))
            })
            .filter(|p: &(i64, i32, bool)| p.0 > now - 86400)
            .collect();
        // the colour of the moment: green, amber under 30, red under 15 (charging: green)
        let col = if chg { color::GREEN } else if pct < 15 { RED } else if pct < 30 { 0xffffb340 } else { color::GREEN };
        let top = if saranpod_ui::mode::light() { 0xffd9f5e2 } else { 0xff05120a };
        g.vgradient(0.0, 0.0, W as f32, h, top, color::BLACK);
        // the ring: level all the way round, a glow behind it
        let (rx, ry, rr) = (220.0, 330.0, 150.0);
        g.circle(rx, ry, rr + 30.0, (col & 0x00ffffff) | 0x14000000);
        g.arc(rx, ry, rr, 0.0, std::f32::consts::TAU, 26.0, 0xff1f1f22);
        let a0 = -std::f32::consts::FRAC_PI_2;
        g.arc(rx, ry, rr, a0, a0 + std::f32::consts::TAU * pct.clamp(1, 100) as f32 / 100.0, 26.0, col);
        g.text(F::Bold, 92.0, &pct.to_string(), rx - 14.0, ry + 30.0, color::WHITE, Align::Center);
        let nw = g.fonts.width(F::Bold, 92.0, &pct.to_string());
        g.text(F::Semi, 34.0, "%", rx - 14.0 + nw / 2.0 + 4.0, ry + 30.0, color::TEXT2, Align::Left);
        if chg {
            g.glyph("bolt", rx, ry - 72.0, 34.0, col);
        }
        // how long: from the last few hours of the log
        let recent: Vec<&(i64, i32, bool)> = pts.iter().filter(|p| p.0 > now - 3 * 3600 && p.2 == chg).collect();
        let est = match (recent.first(), recent.last()) {
            (Some(a), Some(b)) if b.0 - a.0 >= 1800 => {
                let rate = (b.1 - a.1) as f32 / (b.0 - a.0) as f32; // % per second
                if chg && rate > 0.0 {
                    Some(format!("Full in about {}", dur(((100 - pct) as f32 / rate) as i64)))
                } else if !chg && rate < 0.0 {
                    Some(format!("About {} left", dur((pct as f32 / -rate) as i64)))
                } else {
                    None
                }
            }
            _ => None,
        };
        let state = if chg { "Charging" } else { "On battery" };
        g.text(F::Bold, size::HEADLINE, state, rx, ry + rr + 78.0, color::WHITE, Align::Center);
        g.text(F::Med, size::BODY, est.as_deref().unwrap_or("Learning how you use it…"), rx, ry + rr + 120.0, 0xb3ffffff, Align::Center);
        // the day: a filled curve, plug-ins marked
        let (cx, cy, cw2, ch) = (440.0, 86.0, w - 440.0 - 36.0, 300.0);
        g.pill(cx, cy, cw2, ch, 30.0, 0x0fffffff);
        g.text(F::Semi, size::HEADLINE, "Today's energy", cx + 26.0, cy + 48.0, color::WHITE, Align::Left);
        g.text(F::Med, size::CAPTION, "last 24 hours", cx + cw2 - 26.0, cy + 48.0, 0x80ffffff, Align::Right);
        let (gx0, gy0, gw, gh) = (cx + 26.0, cy + 80.0, cw2 - 52.0, ch - 136.0);
        let xy = |p: &(i64, i32, bool)| (gx0 + gw * ((p.0 - (now - 86400)) as f32 / 86400.0), gy0 + gh * (1.0 - p.1.clamp(0, 100) as f32 / 100.0));
        if pts.len() >= 2 {
            let line: Vec<(f32, f32)> = pts.iter().map(xy).collect();
            let mut area = line.clone();
            area.push((line.last().unwrap().0, gy0 + gh));
            area.push((line[0].0, gy0 + gh));
            g.polygon(&area, (col & 0x00ffffff) | 0x33000000);
            g.line(&line, 3.0, col);
            // a lightning mark where it was plugged in
            for win in pts.windows(2) {
                if win[1].2 && !win[0].2 {
                    let (x, _) = xy(&win[1]);
                    g.glyph("bolt", x, gy0 + gh + 22.0, 18.0, color::GREEN);
                }
            }
            let (lx, ly) = *line.last().unwrap();
            g.circle(lx, ly, 7.0, color::WHITE);
        } else {
            g.text(F::Med, size::CAPTION, "Your day shows here as you use it", gx0 + gw / 2.0, gy0 + gh / 2.0, 0x80ffffff, Align::Center);
        }
        g.rect(gx0, gy0 + gh, gw, 1.0, color::FILL);
        g.text(F::Med, size::CAPTION, "yesterday", gx0, gy0 + gh + 40.0, 0x66ffffff, Align::Left);
        g.text(F::Med, size::CAPTION, "now", gx0 + gw, gy0 + gh + 40.0, 0x66ffffff, Align::Right);
        // recent moments: plugged in / unplugged
        let mut evs: Vec<String> = vec![];
        for win in pts.windows(2).rev() {
            if win[1].2 != win[0].2 {
                evs.push(if win[1].2 { format!("Plugged in at {} · {}%", at(win[1].0), win[1].1) } else { format!("Unplugged at {} · {}%", at(win[1].0), win[1].1) });
            }
            if evs.len() == 2 {
                break;
            }
        }
        let ey = cy + ch + 22.0;
        for (i, e) in evs.iter().enumerate() {
            g.circle(cx + 14.0, ey + 18.0 + i as f32 * 42.0, 6.0, if e.starts_with("Plugged") { color::GREEN } else { color::TEXT2 });
            g.text(F::Med, size::CAPTION, e, cx + 32.0, ey + 27.0 + i as f32 * 42.0, 0xccffffff, Align::Left);
        }
        // its health, as rounds along the bottom
        let cycles = std::fs::read_to_string(saranpod_ui::conf::state(saranpod_ui::conf::BATTERY_CYCLES)).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("percent=")).and_then(|v| v.trim().parse::<f32>().ok())).map(|p| format!("{:.1}", p / 100.0)).unwrap_or_else(|| "—".into());
        let none = || "–".to_string();
        let cells = [
            ("Health", if health.is_empty() { none() } else { health }),
            ("Cycles", cycles),
            ("Temp", temp.map(|t| format!("{t:.0}°")).unwrap_or_else(none)),
            ("Volts", volt.map(|v| format!("{v:.2}")).unwrap_or_else(none)),
        ];
        let d = 124.0;
        for (i, (k, v)) in cells.iter().enumerate() {
            let (x, y) = (cx + (cw2 - d) / 3.0 * i as f32, h - 36.0 - d);
            g.circle(x + d / 2.0, y + d / 2.0, d / 2.0, 0x0fffffff);
            saranpod_ui::design::round_in(g, x, y, d, &saranpod_ui::design::Round::Over(k, color::TEXT2, v));
        }
    }
}

// ---------------------------------------------------------------- Files

#[derive(Default)]
pub struct Files {
    dir: Option<std::path::PathBuf>, // None = the locations list
    list: Vec<(String, bool, u64, i64)>, // name, folder, size, modified
    sel: usize,
    sort: u8, // 0 name, 1 size, 2 date
    confirm: Option<Instant>,
    view: Option<(Vec<String>, usize)>, // a text file open: lines, scroll
    msg: Option<(String, Instant)>,
}

const LOCATIONS: [(&str, &str); 2] = [("SD Card", "/mnt/SDCARD"), ("On My Brick", "/mnt/UDISK")];

impl Files {
    fn load(&mut self) {
        self.list.clear();
        let Some(d) = &self.dir else { return };
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let md = e.metadata().ok();
                let folder = md.as_ref().is_some_and(|m| m.is_dir());
                let size = md.as_ref().map(|m| m.len()).unwrap_or(0);
                let mt = md.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
                self.list.push((name, folder, size, mt));
            }
        }
        match self.sort {
            1 => self.list.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2))),
            2 => self.list.sort_by(|a, b| b.3.cmp(&a.3)),
            _ => self.list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase()))),
        }
        self.sel = self.sel.min(self.list.len().saturating_sub(1));
    }
}

fn human(n: u64) -> String {
    let f = n as f64;
    if f >= 1e9 { format!("{:.1} GB", f / 1e9) } else if f >= 1e6 { format!("{:.1} MB", f / 1e6) } else if f >= 1e3 { format!("{:.0} KB", f / 1e3) } else { format!("{n} bytes") }
}

fn file_kind(name: &str) -> (&'static str, u32) {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "flac" | "mp3" | "m4a" | "ogg" | "wav" | "opus" => ("♪", 0xffff2d55),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" => ("IMG", color::GREEN),
        "txt" | "md" | "cfg" | "log" | "ini" | "json" | "sh" | "conf" | "xml" => ("TXT", color::GRAY),
        "zip" | "7z" | "gz" | "tar" => ("ZIP", 0xffbf5af2),
        "pdf" | "epub" | "cbz" => ("DOC", color::ORANGE),
        _ if name.contains(".") => ("ROM", 0xff5e5ce6),
        _ => ("FILE", 0xff636366),
    }
}

impl Stock {
    fn files_hat(&mut self, dy: i32) {
        let f = &mut self.files;
        if let Some((_, sc)) = f.view.as_mut() {
            *sc = (*sc as i32 + dy * 5).max(0) as usize;
            return;
        }
        let n = if f.dir.is_some() { f.list.len() } else { LOCATIONS.len() };
        if n > 0 {
            f.sel = (f.sel as i32 + dy).clamp(0, n as i32 - 1) as usize;
        }
        f.confirm = None;
    }

    fn files_button(&mut self, b: u8) -> bool {
        let f = &mut self.files;
        if f.view.is_some() {
            if matches!(b, B_B | B_MENU) {
                f.view = None;
            }
            return false;
        }
        match b {
            B_MENU => return true,
            B_B => match f.dir.clone() {
                None => return true,
                Some(d) => {
                    let up = d.parent().map(|p| p.to_path_buf());
                    let at_root = LOCATIONS.iter().any(|l| std::path::Path::new(l.1) == d);
                    let name = d.file_name().map(|n| n.to_string_lossy().into_owned());
                    f.dir = if at_root { None } else { up };
                    f.load();
                    // land on the folder we came out of
                    f.sel = match (&f.dir, name) {
                        (None, _) => LOCATIONS.iter().position(|l| std::path::Path::new(l.1) == d).unwrap_or(0),
                        (Some(_), Some(n)) => f.list.iter().position(|e| e.0 == n).unwrap_or(0),
                        _ => 0,
                    };
                }
            },
            B_A => match f.dir.clone() {
                None => {
                    f.dir = Some(LOCATIONS[f.sel.min(1)].1.into());
                    f.sel = 0;
                    f.load();
                }
                Some(d) => {
                    if let Some((name, folder, size, _)) = f.list.get(f.sel).cloned() {
                        let p = d.join(&name);
                        if folder {
                            f.dir = Some(p);
                            f.sel = 0;
                            f.load();
                        } else if file_kind(&name).0 == "TXT" && size < 512 * 1024 {
                            let t = std::fs::read(&p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                            f.view = Some((t.lines().map(|l| l.chars().take(300).collect()).collect(), 0));
                        } else {
                            f.msg = Some(("Open it from its app".into(), Instant::now()));
                        }
                    }
                }
            },
            B_Y if f.dir.is_some() => {
                f.sort = (f.sort + 1) % 3;
                f.load();
                f.msg = Some((["Sorted by name", "Sorted by size", "Sorted by date"][f.sort as usize].into(), Instant::now()));
            }
            B_X if f.dir.is_some() => {
                // files only, and only on a second press
                let Some((name, folder, _, _)) = f.list.get(f.sel).cloned() else { return false };
                if folder {
                    f.msg = Some(("Folders can't be deleted here".into(), Instant::now()));
                } else if f.confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
                    let p = f.dir.as_ref().unwrap().join(&name);
                    let ok = std::fs::remove_file(&p).is_ok();
                    f.confirm = None;
                    f.msg = Some((if ok { format!("Deleted {name}") } else { "Couldn't delete it".into() }, Instant::now()));
                    f.load();
                } else {
                    f.confirm = Some(Instant::now());
                }
            }
            _ => {}
        }
        false
    }

    fn draw_files(&mut self, g: &mut Gfx) {
        let (w, h) = (APP_W, H as f32);
        app_bg(g);
        const BLUE: u32 = color::BLUE;
        let f = &self.files;
        if let Some((lines, sc)) = &f.view {
            let name = f.list.get(f.sel).map(|e| e.0.clone()).unwrap_or_default();
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, "‹ Back", 40.0, 120.0, BLUE, Align::Left);
            let nf = g.fit(F::Semi, saranpod_ui::design::size::CAPTION, &name, w * 0.6);
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, &nf, w / 2.0, 120.0, color::WHITE, Align::Center);
            for (i, l) in lines.iter().skip(*sc).take(15).enumerate() {
                let lf = g.fit(F::Med, saranpod_ui::design::size::CAPTION, l, w - 100.0);
                g.text(F::Med, saranpod_ui::design::size::CAPTION, &lf, 50.0, 172.0 + i as f32 * 34.0, 0xe6ffffff, Align::Left);
            }
            return;
        }
        let title = match &f.dir {
            None => "Browse".to_string(),
            Some(d) => {
                let root = LOCATIONS.iter().find(|l| std::path::Path::new(l.1) == d.as_path());
                root.map(|l| l.0.to_string()).unwrap_or_else(|| d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
            }
        };
        let tf = g.fit(F::Bold, 44.0, &title, w - 300.0);
        g.text(F::Bold, 44.0, &tf, 40.0, 130.0, color::WHITE, Align::Left);
        let sub = match &f.msg {
            Some((m, t)) if t.elapsed() < Duration::from_secs(3) => m.clone(),
            _ if f.confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) => "Press X again to delete".into(),
            _ => f.dir.as_ref().map(|_| format!("{} items", f.list.len())).unwrap_or_default(),
        };
        g.text(F::Med, saranpod_ui::design::size::CAPTION, &sub, w - 40.0, 130.0, if f.confirm.is_some() { RED } else { GREY_TXT }, Align::Right);
        let (x0, y0, cw, rh) = (40.0, 160.0, w - 80.0, 90.0);
        if f.dir.is_none() {
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, "Locations", x0 + 8.0, y0 + 14.0, GREY_TXT, Align::Left);
            g.pill(x0, y0 + 28.0, cw, rh * 2.0, 22.0, color::BG);
            for (i, (name, path)) in LOCATIONS.iter().enumerate() {
                let y = y0 + 28.0 + i as f32 * rh;
                if i == f.sel {
                    g.pill(x0 + 6.0, y + 5.0, cw - 12.0, rh - 10.0, 18.0, color::PRESSED);
                }
                g.pill(x0 + 22.0, y + 23.0, 44.0, 44.0, 11.0, BLUE);
                g.glyph(if i == 0 { "server" } else { "phone" }, x0 + 44.0, y + 45.0, 26.0, color::WHITE);
                g.text(F::Semi, saranpod_ui::design::size::BODY, name, x0 + 84.0, y + 56.0, color::WHITE, Align::Left);
                // free space, as a thin bar
                let st = unsafe {
                    let c = std::ffi::CString::new(*path).unwrap();
                    let mut s: libc::statvfs = std::mem::zeroed();
                    (libc::statvfs(c.as_ptr(), &mut s) == 0).then(|| (s.f_blocks as f64 * s.f_frsize as f64, s.f_bavail as f64 * s.f_frsize as f64))
                };
                if let Some((tot, free)) = st.filter(|s| s.0 > 0.0) {
                    let txt = format!("{:.1} GB free of {:.0} GB", free / 1e9, tot / 1e9);
                    g.text(F::Med, saranpod_ui::design::size::CAPTION, &txt, x0 + cw - 70.0, y + 40.0, GREY_TXT, Align::Right);
                    let (bx, bw) = (x0 + cw - 330.0, 260.0);
                    g.pill(bx, y + 56.0, bw, 6.0, 3.0, color::PRESSED);
                    g.pill(bx, y + 56.0, bw * ((tot - free) / tot) as f32, 6.0, 3.0, BLUE);
                }
                g.chevron(x0 + cw - 30.0, y + rh / 2.0, 0x66ffffff);
            }
            return;
        }
        let fit = ((h - 76.0 - y0) / rh) as usize;
        let first = f.sel.saturating_sub(fit.saturating_sub(1));
        let shown = f.list.len().saturating_sub(first).min(fit);
        if shown > 0 {
            g.pill(x0, y0, cw, shown as f32 * rh, 22.0, color::BG);
        } else {
            g.text(F::Med, saranpod_ui::design::size::CAPTION, "Empty folder", w / 2.0, h / 2.0, GREY_TXT, Align::Center);
        }
        for (i, (name, folder, size, mt)) in f.list.iter().enumerate().skip(first).take(fit) {
            let y = y0 + (i - first) as f32 * rh;
            if i == f.sel {
                let col = if f.confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) { 0x66ff453a } else { color::PRESSED };
                g.pill(x0 + 6.0, y + 5.0, cw - 12.0, rh - 10.0, 18.0, col);
            }
            if *folder {
                g.pill(x0 + 22.0, y + 29.0, 44.0, 34.0, 7.0, 0xff4aa3ff);
                g.pill(x0 + 22.0, y + 24.0, 20.0, 10.0, 4.0, 0xff4aa3ff);
            } else {
                let (lab, col) = file_kind(name);
                g.pill(x0 + 20.0, y + 19.0, 48.0, 52.0, 8.0, col);
                let lf = g.fit(F::Bold, saranpod_ui::design::size::BADGE, lab, 44.0);
                g.text(F::Bold, saranpod_ui::design::size::BADGE, &lf, x0 + 44.0, y + 52.0, color::WHITE, Align::Center);
            }
            let nf = g.fit(F::Semi, saranpod_ui::design::size::CAPTION, name, cw - 150.0);
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, &nf, x0 + 84.0, y + 40.0, color::WHITE, Align::Left);
            let meta = format!("{}{}", note_date(*mt), if *folder { String::new() } else { format!(" · {}", human(*size)) });
            g.text(F::Med, saranpod_ui::design::size::CAPTION, &meta, x0 + 84.0, y + 72.0, GREY_TXT, Align::Left);
            if *folder {
                g.chevron(x0 + cw - 30.0, y + rh / 2.0, 0x66ffffff);
            }
            if i + 1 < first + shown && i != f.sel && i + 1 != f.sel {
                g.rect(x0 + 84.0, y + rh - 1.0, cw - 108.0, 1.0, HAIR);
            }
        }
    }
}

/// "3 h 20 min" / "45 min".
fn dur(secs: i64) -> String {
    let m = (secs.max(0) + 59) / 60;
    if m >= 60 { format!("{} h {} min", m / 60, m % 60) } else { format!("{m} min") }
}

#[cfg(test)]
mod radar_tests {
    use super::rain_at_middle;

    #[test]
    fn the_radar_in_the_middle() {
        let of = |c: [u8; 4]| rain_at_middle(&image::RgbaImage::from_pixel(256, 256, image::Rgba(c)));
        assert_eq!([of([0, 0, 0, 0]), of([136, 128, 112, 255])], [None, None]);
        assert_eq!([of([54, 186, 229, 255]), of([0, 98, 149, 255])], [Some(61), Some(63)]);
        assert_eq!([of([255, 210, 0, 255]), of([200, 0, 0, 255])], [Some(65), Some(65)]);
        // a speck beside the place is not rain on it
        let mut p = image::RgbaImage::new(256, 256);
        p.put_pixel(128, 128, image::Rgba([255, 210, 0, 255]));
        assert_eq!(rain_at_middle(&p), None);
    }
}
