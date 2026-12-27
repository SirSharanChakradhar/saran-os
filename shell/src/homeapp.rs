//! Smart Home: your Home Assistant on the Brick, like the Home app on iPhone.
//!
//! Rooms come from Home Assistant's areas (plus Scenes and Other) on the left; the room's
//! accessories are tiles on the right. A turns a light, switch, fan, cover or lock on and off,
//! or runs a scene; temperature and humidity show as readings. It talks to Home Assistant's
//! REST API with a long-lived access token (Settings › Accounts › Home Assistant), and keeps
//! itself fresh every few seconds while open.
use saranpod_ui::design::size;
use saranpod_ui::design::color;
use saranpod_ui::gfx::{Align, F, Gfx, H, W};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const BG: u32 = 0xff0b0b0d;
const COLS: usize = 2; // two cards across, wide enough for names (like the Home app)

#[derive(Clone, Default)]
pub struct Ent {
    pub id: String,
    pub name: String,
    pub domain: String,
    pub state: String,
    pub unit: String,
    pub class: String, // device class: temperature, humidity, door…
    pub extra: String, // weather: the temperature; sun: the next change
}

#[derive(Clone, Default)]
struct Room {
    name: String,
    ents: Vec<String>,
}

enum Msg {
    Loaded(Result<(Vec<Room>, HashMap<String, Ent>), String>),
    States(Result<HashMap<String, Ent>, String>),
    Done(Result<(), String>),
}

pub struct HomeApp {
    rooms: Vec<Room>,
    ents: HashMap<String, Ent>,
    room: usize,
    tile: usize,
    in_tiles: bool, // the right pane has the focus
    loading: bool,
    error: Option<String>,
    note: Option<(String, Instant)>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    last: Option<Instant>,    // the last time states were asked for
    refetch: Option<Instant>, // ask again soon (after a change)
    wall: Option<tiny_skia::Pixmap>,
}

impl Default for HomeApp {
    fn default() -> Self {
        let (tx, rx) = channel();
        HomeApp { rooms: vec![], ents: HashMap::new(), room: 0, tile: 0, in_tiles: false, loading: false, error: None, note: None, tx, rx, last: None, refetch: None, wall: None }
    }
}

/// Home Assistant's address and token, from Settings › Accounts.
fn account() -> Option<(String, String)> {
    let t = saranpod_ui::conf::text(saranpod_ui::conf::ACCOUNTS);
    let get = |k: &str| t.lines().find_map(|l| l.split_once('=').filter(|(a, _)| a.trim() == k).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
    let (url, token) = (get("ha_url"), get("ha_token"));
    if url.is_empty() || token.is_empty() {
        return None;
    }
    let url = if url.starts_with("http") { url } else { format!("http://{url}") };
    Some((url.trim_end_matches('/').to_string(), token))
}

fn why(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(401, _) => "Home Assistant didn't accept the token".into(),
        ureq::Error::Status(c, _) => format!("Home Assistant answered {c}"),
        _ => "Can't reach Home Assistant".into(),
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(8)).build()
}

/// Every entity Saran shows, keyed by id.
fn states(url: &str, token: &str) -> Result<HashMap<String, Ent>, String> {
    let v: Value = agent().get(&format!("{url}/api/states")).set("Authorization", &format!("Bearer {token}")).call().map_err(why)?.into_json().map_err(|_| "Unexpected answer".to_string())?;
    let mut out = HashMap::new();
    for s in v.as_array().into_iter().flatten() {
        let id = s["entity_id"].as_str().unwrap_or("").to_string();
        let domain = id.split('.').next().unwrap_or("").to_string();
        let a = &s["attributes"];
        // AirPlay names reach Home Assistant with ^ for the apostrophe
        let name = a["friendly_name"].as_str().map(|n| n.replace('^', "’")).unwrap_or_else(|| id.clone());
        out.insert(
            id.clone(),
            Ent {
                id,
                name,
                domain: domain.clone(),
                state: s["state"].as_str().unwrap_or("").to_string(),
                unit: a["unit_of_measurement"].as_str().unwrap_or("").to_string(),
                class: a["device_class"].as_str().unwrap_or("").to_string(),
                extra: match domain.as_str() {
                    "weather" => a["temperature"].as_f64().map(|t| format!("{}{}", t.round(), a["temperature_unit"].as_str().unwrap_or("°"))).unwrap_or_default(),
                    "sun" => {
                        let k = if s["state"].as_str() == Some("above_horizon") { "next_setting" } else { "next_rising" };
                        a[k].as_str().map(local_hm).unwrap_or_default()
                    }
                    _ => String::new(),
                },
            },
        );
    }
    Ok(out)
}

/// The areas and what is in each (Home Assistant only gives these through a template).
fn areas(url: &str, token: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let tpl = "{% set ns = namespace(o=[]) %}{% for a in areas() %}{% set ns.o = ns.o + [[area_name(a), area_entities(a)]] %}{% endfor %}{{ ns.o | tojson }}";
    let text = agent().post(&format!("{url}/api/template")).set("Authorization", &format!("Bearer {token}")).send_json(json!({ "template": tpl })).map_err(why)?.into_string().map_err(|_| "Unexpected answer".to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|_| "Unexpected answer".to_string())?;
    Ok(v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some((p[0].as_str()?.to_string(), p[1].as_array()?.iter().filter_map(|e| e.as_str().map(str::to_string)).collect())))
        .collect())
}

/// "2026-12-26T08:44:00+00:00" as local hours and minutes ("6:44 pm").
fn local_hm(iso: &str) -> String {
    let Some((d, t)) = iso.split_once('T') else { return String::new() };
    let n = |s: &str| s.parse::<i64>().unwrap_or(0);
    let dp: Vec<i64> = d.split('-').map(n).collect();
    let tp: Vec<i64> = t.get(..8).unwrap_or("").split(':').map(n).collect();
    if dp.len() < 3 || tp.len() < 2 {
        return String::new();
    }
    // days since 1970 (civil calendar), then the time in this Brick's zone
    let (y, m, day) = (if dp[1] <= 2 { dp[0] - 1 } else { dp[0] }, dp[1], dp[2]);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    let mut off = tp[0] * 3600 + tp[1] * 60;
    // the zone comes after the seconds and any fraction ("08:44:12.123456+00:00", "...Z"):
    // find its sign, not the first characters after the seconds
    let rest = t.get(8..).unwrap_or("");
    if let Some(i) = rest.find(['+', '-']) {
        let z = &rest[i..];
        if z.len() >= 6 {
            let sign = if z.starts_with('-') { -1 } else { 1 };
            off -= sign * (n(&z[1..3]) * 3600 + n(&z[4..6]) * 60);
        }
    }
    let unix = days * 86400 + off;
    let tt = unix as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&tt, &mut tm) };
    let h = tm.tm_hour % 12;
    format!("{}:{:02} {}", if h == 0 { 12 } else { h }, tm.tm_min, if tm.tm_hour < 12 { "am" } else { "pm" })
}

/// What the Home overview shows even with no accessories: weather, who is home, the sun.
fn overview(e: &Ent) -> bool {
    matches!(e.domain.as_str(), "weather" | "person" | "sun")
}

/// Things you can press.
fn controllable(e: &Ent) -> bool {
    matches!(e.domain.as_str(), "light" | "switch" | "fan" | "cover" | "input_boolean" | "lock" | "media_player" | "scene" | "script" | "climate")
}

/// Readings worth a tile in a room.
fn reading(e: &Ent) -> bool {
    (e.domain == "sensor" && matches!(e.class.as_str(), "temperature" | "humidity")) || (e.domain == "binary_sensor" && matches!(e.class.as_str(), "door" | "window" | "motion" | "occupancy"))
}

fn build(areas: Vec<(String, Vec<String>)>, ents: &HashMap<String, Ent>) -> Vec<Room> {
    let mut placed = std::collections::HashSet::new();
    let mut rooms: Vec<Room> = vec![];
    // first, like the Home app's summary: weather, people, the sun, and any temperature readings
    let mut home: Vec<String> = ents.values().filter(|e| overview(e) || (e.domain == "sensor" && e.class == "temperature")).map(|e| e.id.clone()).collect();
    home.sort_by_key(|id| (["weather", "person", "sun", "sensor"].iter().position(|d| *d == ents[id].domain).unwrap_or(9), ents[id].name.to_lowercase()));
    if !home.is_empty() {
        rooms.push(Room { name: "Home".into(), ents: home });
    }
    for (name, list) in areas {
        let mut keep: Vec<String> = list.into_iter().filter(|id| ents.get(id).is_some_and(|e| (controllable(e) && !matches!(e.domain.as_str(), "scene" | "script")) || reading(e))).collect();
        if keep.is_empty() {
            continue;
        }
        // things to press first, then readings; each by name
        keep.sort_by_key(|id| (!controllable(&ents[id]), ents[id].name.to_lowercase()));
        placed.extend(keep.iter().cloned());
        rooms.push(Room { name, ents: keep });
    }
    let mut scenes: Vec<String> = ents.values().filter(|e| matches!(e.domain.as_str(), "scene" | "script")).map(|e| e.id.clone()).collect();
    scenes.sort_by_key(|id| ents[id].name.to_lowercase());
    let mut other: Vec<String> = ents.values().filter(|e| controllable(e) && !matches!(e.domain.as_str(), "scene" | "script") && !placed.contains(&e.id)).map(|e| e.id.clone()).collect();
    other.sort_by_key(|id| ents[id].name.to_lowercase());
    if !scenes.is_empty() {
        rooms.push(Room { name: "Scenes".into(), ents: scenes });
    }
    if !other.is_empty() {
        rooms.push(Room { name: if rooms.is_empty() { "Accessories".into() } else { "Other".into() }, ents: other });
    }
    rooms
}

/// The service A calls, and the state it is expected to leave.
fn action(e: &Ent) -> Option<(&'static str, &'static str, Option<&'static str>)> {
    let on = is_on(e);
    Some(match e.domain.as_str() {
        "light" | "switch" | "fan" | "input_boolean" | "media_player" => (domain_static(&e.domain), "toggle", Some(if on { "off" } else { "on" })),
        "cover" => ("cover", "toggle", None),
        "lock" => ("lock", if e.state == "locked" { "unlock" } else { "lock" }, Some(if e.state == "locked" { "unlocked" } else { "locked" })),
        "scene" => ("scene", "turn_on", None),
        "script" => ("script", "turn_on", None),
        _ => return None,
    })
}

fn domain_static(d: &str) -> &'static str {
    match d {
        "light" => "light",
        "switch" => "switch",
        "fan" => "fan",
        "input_boolean" => "input_boolean",
        _ => "media_player",
    }
}

fn is_on(e: &Ent) -> bool {
    matches!(e.state.as_str(), "on" | "open" | "opening" | "playing" | "unlocked" | "heat" | "cool" | "heat_cool" | "auto")
}

/// (symbol, words under the name)
fn look(e: &Ent) -> (&'static str, String) {
    let st = |on: &str, off: &str| if is_on(e) { on.to_string() } else { off.to_string() };
    let unav = matches!(e.state.as_str(), "unavailable" | "unknown");
    let glyph = match e.domain.as_str() {
        "light" => "sun",
        "switch" | "input_boolean" => "power",
        "fan" => "sliders",
        "cover" => "up",
        "lock" => "check",
        "media_player" => "speaker",
        "scene" | "script" => "sparkle",
        "climate" => "sun",
        "binary_sensor" => "dot",
        "weather" => "sun",
        "person" => "house",
        "sun" => if e.state == "above_horizon" { "sun" } else { "moon" },
        _ if e.class == "humidity" => "dot",
        _ => "info",
    };
    if unav {
        return (glyph, "Not responding".into());
    }
    let words = match e.domain.as_str() {
        "light" | "switch" | "fan" | "input_boolean" => st("On", "Off"),
        "cover" => st("Open", "Closed"),
        "lock" => st("Unlocked", "Locked"),
        "media_player" => capital(&e.state),
        "scene" | "script" => "Run".into(),
        "climate" => capital(&e.state),
        // the temperature first: it is what gets cut when the words are long
        "weather" => if e.extra.is_empty() { weather_words(&e.state) } else { format!("{} · {}", e.extra, weather_words(&e.state)) },
        "person" => match e.state.as_str() {
            "home" => "Home".into(),
            "not_home" => "Away".into(),
            z => capital(z),
        },
        "sun" => if e.state == "above_horizon" { format!("Sets {}", e.extra) } else { format!("Rises {}", e.extra) },
        "binary_sensor" => match e.class.as_str() {
            "door" | "window" => st("Open", "Closed"),
            _ => st("Detected", "Clear"),
        },
        _ => {
            let n = e.state.parse::<f64>().map(|v| format!("{:.1}", v).trim_end_matches(".0").to_string()).unwrap_or(e.state.clone());
            format!("{n}{}{}", if e.unit.starts_with('°') || e.unit == "%" { "" } else { " " }, e.unit)
        }
    };
    (glyph, words)
}

/// Home Assistant's weather codes in plain words.
fn weather_words(s: &str) -> String {
    match s {
        "partlycloudy" => "Partly cloudy".into(),
        "clear-night" => "Clear".into(),
        "lightning" => "Storms".into(),
        "lightning-rainy" => "Storms and rain".into(),
        "snowy-rainy" => "Sleet".into(),
        "windy-variant" => "Windy".into(),
        "pouring" => "Heavy rain".into(),
        "rainy" => "Rain".into(),
        "snowy" => "Snow".into(),
        "exceptional" => "Unusual weather".into(),
        z => capital(z),
    }
}

fn capital(s: &str) -> String {
    let s = s.replace('_', " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

impl HomeApp {
    pub fn open(&mut self) {
        self.in_tiles = false;
        self.wall = saranpod_ui::widgets::app_wallpaper(); // the current one, if it changed
        if self.last.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) || self.rooms.is_empty() {
            self.load();
        }
    }

    /// Rooms and everything in them.
    fn load(&mut self) {
        let Some((url, token)) = account() else {
            self.error = Some("Set up Home Assistant in Settings › Accounts".into());
            return;
        };
        self.loading = true;
        self.last = Some(Instant::now());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = states(&url, &token).and_then(|ents| {
                let a = areas(&url, &token).unwrap_or_default(); // no areas: everything goes under Accessories
                Ok((build(a, &ents), ents))
            });
            let _ = tx.send(Msg::Loaded(r));
        });
    }

    /// Just the states (every few seconds while open).
    fn refresh(&mut self) {
        let Some((url, token)) = account() else { return };
        self.last = Some(Instant::now());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::States(states(&url, &token)));
        });
    }

    /// Answers from Home Assistant, and keeping fresh. True = redraw.
    pub fn poll(&mut self, open: bool) -> bool {
        let mut redraw = false;
        while let Ok(m) = self.rx.try_recv() {
            redraw = open;
            match m {
                Msg::Loaded(Ok((rooms, ents))) => {
                    self.rooms = rooms;
                    self.ents = ents;
                    self.loading = false;
                    self.error = None;
                    self.room = self.room.min(self.rooms.len().saturating_sub(1));
                    self.tile = 0;
                }
                Msg::Loaded(Err(e)) => {
                    self.loading = false;
                    self.error = Some(e);
                }
                Msg::States(Ok(ents)) => {
                    self.ents = ents;
                    self.error = None;
                }
                Msg::States(Err(e)) => self.error = Some(e),
                Msg::Done(Err(e)) => {
                    self.note = Some((e, Instant::now()));
                    self.refetch = Some(Instant::now()); // undo the guess: ask for the real state
                }
                Msg::Done(Ok(())) => self.refetch = Some(Instant::now() + Duration::from_millis(700)),
            }
        }
        if open && !self.loading {
            let soon = self.refetch.is_some_and(|t| Instant::now() >= t);
            if soon || (!self.rooms.is_empty() && self.last.is_some_and(|t| t.elapsed() > Duration::from_secs(5))) {
                self.refetch = None;
                self.refresh();
            }
        }
        if self.note.as_ref().is_some_and(|n| n.1.elapsed() > Duration::from_secs(4)) {
            self.note = None;
            redraw = open;
        }
        redraw
    }

    fn cur_ents(&self) -> Vec<&Ent> {
        self.rooms.get(self.room).map(|r| r.ents.iter().filter_map(|id| self.ents.get(id)).collect()).unwrap_or_default()
    }

    /// A button. True = close the app.
    pub fn button(&mut self, b: u8) -> bool {
        use crate::{B_A, B_B, B_MENU, B_Y};
        match b {
            B_MENU => return true,
            B_B if self.in_tiles => self.in_tiles = false,
            B_B => return true,
            B_Y => self.load(),
            B_A if !self.in_tiles => {
                if !self.cur_ents().is_empty() {
                    self.in_tiles = true;
                    self.tile = 0;
                }
            }
            B_A => self.press(),
            _ => {}
        }
        false
    }

    fn press(&mut self) {
        let Some(e) = self.cur_ents().get(self.tile).map(|e| (*e).clone()) else { return };
        let Some((domain, service, after)) = action(&e) else { return };
        let Some((url, token)) = account() else { return };
        // show the change at once; Home Assistant's answer follows
        if let (Some(s), Some(x)) = (after, self.ents.get_mut(&e.id)) {
            x.state = s.to_string();
        }
        if matches!(e.domain.as_str(), "scene" | "script") {
            self.note = Some((format!("{} running", e.name), Instant::now()));
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = agent().post(&format!("{url}/api/services/{domain}/{service}")).set("Authorization", &format!("Bearer {token}")).send_json(json!({ "entity_id": e.id })).map(|_| ()).map_err(|err| match err {
                // e.g. a TV that sleeps off the network can be turned off but not on
                ureq::Error::Status(400, _) => format!("{} can't be {} from here", e.name, if is_on(&e) { "switched off" } else { "turned on" }),
                other => why(other),
            });
            let _ = tx.send(Msg::Done(r));
        });
    }

    pub fn hat(&mut self, dx: i32, dy: i32) {
        if !self.in_tiles {
            if dx > 0 && !self.cur_ents().is_empty() {
                self.in_tiles = true;
                self.tile = 0;
            } else if !self.rooms.is_empty() {
                self.room = (self.room as i32 + dy).clamp(0, self.rooms.len() as i32 - 1) as usize;
            }
            return;
        }
        let n = self.cur_ents().len() as i32;
        let t = self.tile as i32;
        if dx < 0 && t % COLS as i32 == 0 {
            self.in_tiles = false; // off the left edge: back to the rooms
            return;
        }
        let next = t + dx + dy * COLS as i32;
        if (0..n).contains(&next) {
            self.tile = next as usize;
        }
    }

    pub fn hints(&self) -> (Vec<(&'static str, &'static str)>, Vec<(&'static str, &'static str)>) {
        (vec![], vec![])
    }

    pub fn draw(&mut self, g: &mut Gfx) {
        use saranpod_ui::widgets::{side_rail, RailItem, RAIL_EDGE};
        match &self.wall {
            Some(p) => g.backdrop_layer(p, 0x8a000000),
            None => g.rect(0.0, 0.0, W as f32, H as f32, BG),
        }
        let (x0, right) = (44.0f32, RAIL_EDGE);
        g.text(F::Bold, 68.0, "Smart Home", x0, 140.0, color::WHITE, Align::Left);
        let tw = g.fonts.width(F::Bold, 68.0, "Smart Home");
        let on = self.ents.values().filter(|e| controllable(e) && !matches!(e.domain.as_str(), "scene" | "script") && is_on(e)).count();
        let sub = match (&self.note, &self.error) {
            (Some((n, _)), _) => n.clone(),
            (_, Some(_)) if self.rooms.is_empty() => String::new(), // said in the middle already
            (_, Some(e)) => e.clone(),
            _ if self.loading => "Loading…".into(),
            _ => {
                let n = self.rooms.iter().filter(|r| !matches!(r.name.as_str(), "Scenes" | "Home")).count();
                if n == 0 { "No accessories yet".into() } else { format!("{n} room{} · {on} on", if n == 1 { "" } else { "s" }) }
            }
        };
        let sub = g.fit(F::Med, size::CAPTION, &sub, right - x0 - tw - 30.0);
        g.text(F::Med, size::CAPTION, &sub, x0 + tw + 24.0, 136.0, if self.error.is_some() && self.note.is_none() { 0xffff6961 } else { 0xa6ffffff }, Align::Left);

        let press = self.cur_ents().get(self.tile).and_then(|e| action(e)).map(|a| if a.1 == "turn_on" { "Run" } else { "Turn" }).unwrap_or("Open");
        let rail = [
            RailItem { glyph: "back", key: "B", name: if self.in_tiles { "Rooms" } else { "Close" }, tint: false },
            RailItem { glyph: if self.in_tiles { "power" } else { "check" }, key: "A", name: if self.in_tiles { press } else { "Open" }, tint: true },
            RailItem { glyph: "restart", key: "Y", name: "Refresh", tint: false },
        ];
        if self.rooms.is_empty() {
            let (big, small) = match &self.error {
                Some(e) if e.starts_with("Set up") => ("Connect your Home Assistant", "Settings › Accounts › Home Assistant: its address and a long-lived token"),
                Some(e) => (e.as_str(), "Y to try again"),
                None if self.loading => ("Finding your home…", ""),
                None => ("No accessories yet", "Add them to rooms in Home Assistant"),
            };
            let cx = (x0 + right) / 2.0;
            g.glyph("house", cx, H as f32 / 2.0 - 70.0, 72.0, 0x80ffffff);
            g.text(F::Semi, size::HEADLINE, big, cx, H as f32 / 2.0 + 20.0, color::WHITE, Align::Center);
            let s = g.fit(F::Med, size::CAPTION, small, right - x0 - 40.0);
            g.text(F::Med, size::CAPTION, &s, cx, H as f32 / 2.0 + 60.0, 0xa6ffffff, Align::Center);
            side_rail(g, &rail[..1], None);
            return;
        }
        // rooms, left
        let (lw, top) = (236.0f32, 180.0f32);
        let rh = 62.0;
        let first = self.room.saturating_sub(((H as f32 - top - 40.0) / rh) as usize - 1);
        for (k, r) in self.rooms.iter().enumerate().skip(first) {
            let y = top + (k - first) as f32 * rh;
            if y + rh > H as f32 - 20.0 {
                break;
            }
            let sel = k == self.room;
            if sel {
                if self.in_tiles {
                    g.pill(x0 - 14.0, y, lw, rh - 8.0, (rh - 8.0) / 2.0, color::FILL);
                } else {
                    g.glass(x0 - 14.0, y, lw, rh - 8.0, (rh - 8.0) / 2.0);
                }
            }
            let n = g.fit(F::Semi, size::BODY, &r.name, lw - 30.0);
            g.text(F::Semi, size::BODY, &n, x0 + 6.0, y + 37.0, if sel { color::WHITE } else { 0xb3ffffff }, Align::Left);
        }
        // the room's tiles, right
        let gx = x0 + lw + 24.0;
        let gap = 18.0;
        let tw = (right - 12.0 - gx - gap * (COLS as f32 - 1.0)) / COLS as f32;
        let th = 132.0;
        let ents: Vec<Ent> = self.cur_ents().into_iter().cloned().collect();
        let rows_fit = ((H as f32 - top - 20.0) / (th + gap)) as usize;
        let sel_row = if self.in_tiles { self.tile / COLS } else { 0 };
        let first_row = sel_row.saturating_sub(rows_fit.saturating_sub(1));
        for (i, e) in ents.iter().enumerate() {
            let (r, c) = (i / COLS, i % COLS);
            if r < first_row || r >= first_row + rows_fit {
                continue;
            }
            let (x, y) = (gx + c as f32 * (tw + gap), top + (r - first_row) as f32 * (th + gap));
            let focus = self.in_tiles && i == self.tile;
            let lit = is_on(e) && controllable(e) && !matches!(e.domain.as_str(), "scene" | "script");
            // on: a bright tile, like the Home app; off: glass
            if focus {
                g.pill(x - 5.0, y - 5.0, tw + 10.0, th + 10.0, 30.0, color::WHITE);
                g.pill(x - 2.0, y - 2.0, tw + 4.0, th + 4.0, 27.0, color::BG);
            }
            if lit {
                g.pill(x, y, tw, th, 26.0, 0xf2f2f2f7);
            } else {
                g.pill(x, y, tw, th, 26.0, 0x591c1c1e);
                g.ring_rrect(x, y, tw, th, 26.0, 1.0, color::FILL);
            }
            let (glyph, words) = look(e);
            let (ink, dim) = if lit { (color::BG, 0x991c1c1e) } else { (color::WHITE, color::TEXT2) };
            let icon_bg = if lit { if e.domain == "light" { 0xffffcc00 } else { color::BLUE } } else { color::FILL2 };
            g.circle(x + 40.0, y + 40.0, 24.0, icon_bg);
            g.glyph(glyph, x + 40.0, y + 40.0, 26.0, if lit { color::WHITE } else { 0xccffffff });
            let n = g.fit(F::Semi, size::CAPTION, &e.name, tw - 28.0);
            g.text(F::Semi, size::CAPTION, &n, x + 18.0, y + 94.0, ink, Align::Left);
            let w = g.fit(F::Med, size::CAPTION, &words, tw - 28.0);
            g.text(F::Med, size::CAPTION, &w, x + 18.0, y + 120.0, dim, Align::Left);
        }
        if ents.is_empty() {
            g.text(F::Med, size::CAPTION, "Nothing here yet", (gx + right) / 2.0, top + 60.0, 0x80ffffff, Align::Center);
        }
        side_rail(g, &rail, None);
    }
}

#[cfg(test)]
mod tests {
    use super::local_hm;
    #[test]
    fn sun_times_with_fractions_and_zones() {
        // SAFETY: set once before any time call in this test
        unsafe { std::env::set_var("TZ", "AEST-10") };
        // 08:44 UTC is 6:44 pm in Brisbane, however Home Assistant writes it
        assert_eq!(local_hm("2026-12-27T08:44:12.123456+00:00"), "6:44 pm");
        assert_eq!(local_hm("2026-12-27T08:44:12+00:00"), "6:44 pm");
        assert_eq!(local_hm("2026-12-27T18:44:12.5+10:00"), "6:44 pm");
        assert_eq!(local_hm("2026-12-27T08:44:12Z"), "6:44 pm");
    }
}
