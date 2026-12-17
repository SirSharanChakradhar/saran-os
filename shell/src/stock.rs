//! Stock apps that come with Saran: Clock (world clocks, stopwatch, timer), Calculator and
//! Weather. They open as pop-up sheets like the other small apps (apps.rs) and are listed
//! in the App Library under "Saran". Weather asks Open-Meteo (free, no account) on a worker
//! thread; nothing here blocks the screen.
use crate::{B_A, B_B, B_L1, B_MENU, B_R1, B_X, B_Y};
use saranpod_ui::gfx::{Align, F, Gfx, H, W};
use saranpod_ui::widgets as wd;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// The stock apps: (key, name, icon in res/cuscon).
pub const STOCK: [(&str, &str, &str); 3] = [("clockapp", "Clock", "clock"), ("calc", "Calculator", "calculator"), ("weather", "Weather", "weather_google")];

pub fn is_stock(key: &str) -> bool {
    STOCK.iter().any(|s| s.0 == key)
}

const TABS: [&str; 3] = ["World", "Stopwatch", "Timer"];

#[derive(Default)]
pub struct Clock {
    tab: usize,
    sel: usize,
    picking: Option<usize>, // adding a city: highlighted row of ZONES
    // stopwatch
    sw_start: Option<Instant>,
    sw_kept: Duration,
    laps: Vec<Duration>,
    // timer
    t_set: u64, // seconds
    t_end: Option<Instant>,
    t_left: Option<Duration>, // paused with this much left
    pub ringing: Option<Instant>,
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
    pub loading: bool,
    pub error: Option<String>,
    pub when: Option<Instant>,
}

pub struct Stock {
    pub clock: Clock,
    pub calc: Calc,
    pub weather: Weather,
    tx: Sender<Weather>,
    rx: Receiver<Weather>,
    tick: Instant,
    tried: Option<Instant>, // the last weather fetch, so the widget refreshes on its own
}

impl Stock {
    pub fn new() -> Stock {
        let (tx, rx) = channel();
        Stock { clock: Clock { t_set: 300, ..Default::default() }, calc: Calc::default(), weather: Weather::default(), tx, rx, tick: Instant::now(), tried: None }
    }

    /// Called every pass: weather results, the timer going off, and a redraw while a clock runs.
    /// Returns (redraw, open this app).
    pub fn poll(&mut self, open: Option<&str>) -> (bool, Option<&'static str>) {
        let mut redraw = false;
        while let Ok(w) = self.rx.try_recv() {
            self.weather = w;
            redraw = true;
        }
        // the widget keeps itself fresh: every 30 minutes (5 after a failure)
        let stale = self.weather.when.is_none_or(|t| t.elapsed() > Duration::from_secs(1800));
        if stale && !self.weather.loading && self.tried.is_none_or(|t| t.elapsed() > Duration::from_secs(300)) {
            self.fetch_weather(&Default::default());
        }
        let mut want = None;
        let c = &mut self.clock;
        if c.t_end.is_some_and(|e| Instant::now() >= e) {
            c.t_end = None;
            c.ringing = Some(Instant::now());
            c.tab = 2;
            want = Some("clockapp");
            redraw = true;
        }
        if c.ringing.is_some_and(|t| t.elapsed() > Duration::from_secs(60)) {
            c.ringing = None;
            redraw = true;
        }
        // a running clock face: about 10 frames a second
        if open == Some("clockapp") && self.tick.elapsed() > Duration::from_millis(100) {
            self.tick = Instant::now();
            redraw = true;
        }
        (redraw, want)
    }

    pub fn open(&mut self, key: &str, cfg: &std::collections::HashMap<String, String>) {
        if key == "weather" && !self.weather.loading && self.weather.when.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) {
            self.fetch_weather(cfg);
        }
        if key == "calc" {
            self.calc.key = 19; // on "="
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
            "clockapp" => self.clock_button(b),
            "calc" => self.calc_button(b),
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
        if self.clock.ringing.is_none() && self.clock.picking.is_none() {
            l.insert(0, ("START", "Settings"));
        }
        (l, r)
    }

    fn hints_app(&self, key: &str) -> (Vec<(&'static str, &'static str)>, Vec<(&'static str, &'static str)>) {
        match key {
            "clockapp" => {
                let c = &self.clock;
                if c.ringing.is_some() {
                    return (vec![], vec![("A", "Stop")]);
                }
                if c.picking.is_some() {
                    return (vec![], vec![("B", "Cancel"), ("A", "Add")]);
                }
                let right: Vec<(&str, &str)> = match c.tab {
                    0 => vec![("B", "Close"), ("A", "Add City")],
                    1 => vec![("B", "Close"), ("A", if c.sw_start.is_some() { "Stop" } else { "Start" })],
                    _ => vec![("B", "Close"), ("A", if c.t_end.is_some() { "Pause" } else { "Start" })],
                };
                let left: Vec<(&str, &str)> = match c.tab {
                    0 if c.sel > 0 => vec![("L1/R1", "Tabs"), ("X", "Remove")],
                    1 if c.sw_start.is_some() => vec![("L1/R1", "Tabs"), ("X", "Lap")],
                    1 => vec![("L1/R1", "Tabs"), ("X", "Reset")],
                    2 => vec![("L1/R1", "Tabs"), ("X", "Reset")],
                    _ => vec![("L1/R1", "Tabs")],
                };
                (left, right)
            }
            "calc" => (vec![("X", "Clear"), ("Y", "=")], vec![("B", "Delete"), ("A", "Press")]),
            _ => (vec![], vec![("B", "Close"), ("A", "Refresh")]),
        }
    }

    /// Full screen, like the iPhone's own apps, with the status bar on top.
    pub fn draw(&mut self, g: &mut Gfx, key: &str, sys: &saranpod_ui::sys::Sys) {
        match key {
            "clockapp" => self.draw_clock(g),
            "calc" => self.draw_calc(g),
            "weather" => self.draw_weather(g),
            _ => {}
        }
        wd::status(g, sys, 48.0, W as f32 - 48.0);
    }

    // ---------------------------------------------------------------- Clock

    fn cities() -> Vec<String> {
        let t = std::fs::read_to_string(crate::apps::CFG).unwrap_or_default();
        let v = t.lines().find_map(|l| l.strip_prefix("clocks=")).unwrap_or("Asia/Kolkata,Europe/London,America/New_York");
        v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
    }

    fn save_cities(v: &[String]) {
        crate::settings::cfg_set(crate::apps::CFG, "clocks", &v.join(","));
    }

    fn clock_button(&mut self, b: u8) -> bool {
        let c = &mut self.clock;
        if c.ringing.is_some() {
            c.ringing = None;
            return false;
        }
        if let Some(p) = c.picking {
            match b {
                B_A => {
                    let mut v = Self::cities();
                    let z = crate::settings::ZONES[p].0.to_string();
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
                1 => match c.sw_start.take() {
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
            B_X => match c.tab {
                0 if c.sel > 0 => {
                    let mut v = Self::cities();
                    if c.sel - 1 < v.len() {
                        v.remove(c.sel - 1);
                        Self::save_cities(&v);
                        c.sel = c.sel.min(v.len());
                    }
                }
                1 => match c.sw_start {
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
                2 => {
                    c.t_end = None;
                    c.t_left = None;
                }
                _ => {}
            },
            _ => {}
        }
        false
    }

    fn clock_hat(&mut self, dx: i32, dy: i32) {
        let c = &mut self.clock;
        if let Some(p) = c.picking.as_mut() {
            *p = (*p as i32 + dy + dx * 6).clamp(0, crate::settings::ZONES.len() as i32 - 1) as usize;
            return;
        }
        if dx != 0 {
            c.tab = ((c.tab as i32 + dx).rem_euclid(TABS.len() as i32)) as usize;
            return;
        }
        match c.tab {
            0 => c.sel = (c.sel as i32 + dy).clamp(0, Self::cities().len() as i32) as usize,
            2 if c.t_end.is_none() && c.t_left.is_none() => {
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
fn title(g: &mut Gfx, x: f32, y: f32, glyph: &str, name: &str, sub: &str, c: u32) {
    g.circle(x + 40.0, y + 52.0, 24.0, c);
    g.glyph(glyph, x + 40.0, y + 52.0, 26.0, 0xffffffff);
    g.text(F::Bold, 30.0, name, x + 78.0, y + 52.0, 0xffffffff, Align::Left);
    let s = g.fit(F::Med, 19.0, sub, 380.0);
    g.text(F::Med, 19.0, &s, x + 78.0, y + 78.0, 0x99ffffff, Align::Left);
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

fn weather_get(fixed: Option<String>, zone: &str, fahrenheit: bool) -> Result<Weather, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).build();
    let (lat, lon, place) = match fixed.as_deref().map(|f| f.split(',').map(str::trim).collect::<Vec<_>>()) {
        Some(v) if v.len() >= 2 && v[0].parse::<f64>().is_ok() && v[1].parse::<f64>().is_ok() => (v[0].to_string(), v[1].to_string(), v.get(2).map(|s| s.to_string()).unwrap_or_default()),
        other => {
            // a place by name (Settings › Apps), or the time zone's city ("Australia/Brisbane")
            let city = match other {
                Some(v) if !v.is_empty() && !v[0].is_empty() => v.join(", "),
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
    let now = Some((f(&c["temperature_2m"]), f(&c["apparent_temperature"]), c["weather_code"].as_i64().unwrap_or(0) as i32, c["relative_humidity_2m"].as_i64().unwrap_or(0) as i32, f(&c["wind_speed_10m"])));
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
    Ok(Weather { place, now, days, hours, day, sun, uv, ..Default::default() })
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
        61..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "Snow showers",
        95..=99 => "Thunderstorm",
        _ => "",
    }
}

/// A small drawn weather picture: sun, cloud, rain, storm, snow or fog.
fn weather_icon(g: &mut Gfx, code: i32, cx: f32, cy: f32, s: f32) {
    let sun = |g: &mut Gfx, x: f32, y: f32, r: f32| {
        for k in 0..8 {
            let a = k as f32 * std::f32::consts::TAU / 8.0;
            g.line(&[(x + a.cos() * r * 1.35, y + a.sin() * r * 1.35), (x + a.cos() * r * 1.75, y + a.sin() * r * 1.75)], r * 0.18, 0xffffd60a);
        }
        g.circle(x, y, r, 0xffffd60a);
    };
    let cloud = |g: &mut Gfx, x: f32, y: f32, k: f32, c: u32| {
        g.circle(x - k * 0.22, y, k * 0.22, c);
        g.circle(x + k * 0.05, y - k * 0.1, k * 0.28, c);
        g.circle(x + k * 0.28, y + k * 0.02, k * 0.2, c);
        g.pill(x - k * 0.44, y, k * 0.92, k * 0.22, k * 0.11, c);
    };
    match code {
        0 | 1 => sun(g, cx, cy, s * 0.26),
        2 => {
            sun(g, cx - s * 0.14, cy - s * 0.12, s * 0.2);
            cloud(g, cx + s * 0.06, cy + s * 0.08, s * 0.8, 0xffffffff);
        }
        3 | 45 | 48 => {
            cloud(g, cx, cy - s * 0.04, s * 0.9, 0xffd1d1d6);
            if code != 3 {
                for i in 0..2 {
                    let y = cy + s * 0.26 + i as f32 * s * 0.12;
                    g.pill(cx - s * 0.36, y, s * 0.72, s * 0.06, s * 0.03, 0x99ffffff);
                }
            }
        }
        _ => {
            let storm = code >= 95;
            let snow = (71..=77).contains(&code) || code == 85 || code == 86;
            cloud(g, cx, cy - s * 0.14, s * 0.9, if storm { 0xff8e8e93 } else { 0xffd1d1d6 });
            for i in 0..3 {
                let x = cx - s * 0.22 + i as f32 * s * 0.22;
                let y = cy + s * 0.2;
                if snow {
                    g.circle(x, y + s * 0.06, s * 0.05, 0xffffffff);
                } else {
                    g.line(&[(x + s * 0.04, y), (x - s * 0.04, y + s * 0.18)], s * 0.05, 0xff64d2ff);
                }
            }
            if storm {
                g.line(&[(cx + s * 0.04, cy + s * 0.08), (cx - s * 0.06, cy + s * 0.26), (cx + s * 0.06, cy + s * 0.26), (cx - s * 0.04, cy + s * 0.44)], s * 0.06, 0xffffd60a);
            }
        }
    }
}

/// A value from apps.cfg (empty counts as unset).
pub fn app_cfg(key: &str) -> Option<String> {
    let t = std::fs::read_to_string(crate::apps::CFG).ok()?;
    t.lines().find_map(|l| l.strip_prefix(&format!("{key}="))).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

impl Stock {
    /// The apps' widgets (Home and the Widgets page). A opens the app.
    pub fn tile(&self, g: &mut Gfx, key: &str, x: f32, y: f32, w: f32, h: f32) {
        let pad = 22.0;
        let head = |g: &mut Gfx, glyph: &str, name: &str, c: u32| {
            g.circle(x + pad + 16.0, y + pad + 16.0, 16.0, c);
            g.glyph(glyph, x + pad + 16.0, y + pad + 16.0, 17.0, 0xffffffff);
            g.text(F::Semi, 20.0, name, x + pad + 42.0, y + pad + 23.0, 0xffffffff, Align::Left);
        };
        match key {
            "weather" => {
                let wt = &self.weather;
                match wt.now {
                    Some((t, _, code, _, _)) => {
                        let place = g.fit(F::Semi, 20.0, &wt.place, w * 0.5);
                        g.text(F::Semi, 20.0, &place, x + pad, y + pad + 20.0, 0xffffffff, Align::Left);
                        g.text(F::Bold, (h * 0.34).min(64.0), &format!("{}°", t.round() as i32), x + pad, y + h * 0.62, 0xffffffff, Align::Left);
                        let today = wt.days.first().map(|d| format!("H {}°  L {}°", d.2.round() as i32, d.3.round() as i32)).unwrap_or_default();
                        g.text(F::Med, 18.0, describe(code), x + pad, y + h - 44.0, 0xccffffff, Align::Left);
                        g.text(F::Med, 18.0, &today, x + pad, y + h - 20.0, 0x99ffffff, Align::Left);
                        let s = (h * 0.5).min(w * 0.3);
                        weather_icon(g, code, x + w - pad - s * 0.55, y + h * 0.42, s);
                    }
                    None => {
                        head(g, "sun", "Weather", 0xff0a84ff);
                        let msg = if wt.loading { "Updating…" } else if wt.error.is_some() { "No connection" } else { "Open to look" };
                        g.text(F::Med, 19.0, msg, x + pad, y + h - 24.0, 0x99ffffff, Align::Left);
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
                head(g, "recent", label, 0xffff9f0a);
                g.text(F::Bold, (h * 0.26).min(w * 0.24), &value, x + w / 2.0, y + h * 0.68, 0xffffffff, Align::Center);
                let sub = if c.t_end.is_some() || c.sw_start.is_some() { "Running" } else { "Ready" };
                g.text(F::Med, 18.0, sub, x + w / 2.0, y + h - 20.0, 0x99ffffff, Align::Center);
            }
            "calc" => {
                head(g, "plus", "Calculator", 0xff8e8e93);
                match &self.calc.last {
                    Some((e, r)) => {
                        let ef = g.fit(F::Med, 18.0, &format!("{e} ="), w - 2.0 * pad);
                        g.text(F::Med, 18.0, &ef, x + w - pad, y + h - 66.0, 0x99ffffff, Align::Right);
                        let mut size = (h * 0.24).min(48.0);
                        while size > 20.0 && g.fonts.width(F::Bold, size, r) > w - 2.0 * pad {
                            size -= 2.0;
                        }
                        g.text(F::Bold, size, r, x + w - pad, y + h - 22.0, 0xffffffff, Align::Right);
                    }
                    None => {
                        g.text(F::Bold, (h * 0.28).min(52.0), "0", x + w - pad, y + h - 22.0, 0x66ffffff, Align::Right);
                    }
                }
            }
            _ => {}
        }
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

const ORANGE: u32 = 0xffff9f0a;
const GREY_TXT: u32 = 0xff8e8e93;
const HAIR: u32 = 0x33ffffff;

/// A round iPhone-style button with its label; a white ring when the d-pad is on it.
fn round_button(g: &mut Gfx, cx: f32, cy: f32, r: f32, fill: u32, label: &str, ink: u32, size: f32, focus: bool) {
    g.circle(cx, cy, r, fill);
    // the thin inner ring iOS draws on the Clock buttons
    g.ring(cx, cy, r - 4.0, 2.0, 0xff000000);
    if focus {
        g.ring(cx, cy, r + 5.0, 3.0, 0xffffffff);
    }
    g.text(F::Med, size, label, cx, cy + size * 0.36, ink, Align::Center);
}

/// A small analog face (the World Clock rows).
fn mini_clock(g: &mut Gfx, cx: f32, cy: f32, r: f32, h: i32, m: i32, day: bool) {
    let (face, hand) = if day { (0xffffffff, 0xff000000) } else { (0xff1c1c1e, 0xffffffff) };
    g.circle(cx, cy, r, face);
    for k in 0..12 {
        let a = k as f32 / 12.0 * std::f32::consts::TAU;
        let (c, s) = (a.cos(), a.sin());
        g.line(&[(cx + c * r * 0.78, cy + s * r * 0.78), (cx + c * r * 0.9, cy + s * r * 0.9)], 1.6, if day { 0x99000000 } else { 0x99ffffff });
    }
    let am = (m as f32 / 60.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    let ah = ((h % 12) as f32 + m as f32 / 60.0) / 12.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    g.line(&[(cx, cy), (cx + ah.cos() * r * 0.5, cy + ah.sin() * r * 0.5)], 3.2, hand);
    g.line(&[(cx, cy), (cx + am.cos() * r * 0.75, cy + am.sin() * r * 0.75)], 2.2, hand);
    g.circle(cx, cy, 3.0, ORANGE);
}

impl Stock {
    // ---------------------------------------------------------------- Clock (iOS look)

    fn draw_clock(&mut self, g: &mut Gfx) {
        let c = &self.clock;
        let (w, h) = (W as f32, H as f32);
        g.rect(0.0, 0.0, w, h, 0xff000000);
        const TITLES: [&str; 3] = ["World Clock", "Stopwatch", "Timer"];
        const ICONS: [&str; 3] = ["recent", "now", "bolt"];
        // the tab bar along the bottom, like iOS
        let tb = h - 150.0;
        g.rect(0.0, tb, w, 1.0, HAIR);
        let tw = 180.0;
        let tx0 = w / 2.0 - tw * 1.5;
        for i in 0..3 {
            let on = i == c.tab;
            let cx = tx0 + tw * (i as f32 + 0.5);
            let col = if on { ORANGE } else { GREY_TXT };
            g.glyph(ICONS[i], cx, tb + 28.0, 28.0, col);
            g.text(F::Semi, 16.0, TABS[i], cx, tb + 66.0, col, Align::Center);
        }
        if c.ringing.is_some() {
            let pulse = c.ringing.map(|t| (t.elapsed().as_secs_f32() * 3.0).sin() * 0.5 + 0.5).unwrap_or(1.0);
            g.circle(w / 2.0, h * 0.4, 120.0 + pulse * 18.0, 0x33ff9f0a);
            g.circle(w / 2.0, h * 0.4, 110.0, ORANGE);
            g.glyph("bolt", w / 2.0, h * 0.4, 90.0, 0xffffffff);
            g.text(F::Bold, 54.0, "Timer", w / 2.0, h * 0.4 + 190.0, 0xffffffff, Align::Center);
            g.text(F::Med, 24.0, "Press A to stop", w / 2.0, h * 0.4 + 230.0, GREY_TXT, Align::Center);
            return;
        }
        if let Some(p) = c.picking {
            g.text(F::Bold, 44.0, "Choose a City", 48.0, 130.0, 0xffffffff, Align::Left);
            let zones = crate::settings::ZONES;
            let (cols, rows) = (3usize, 8usize);
            let first = (p / (cols * rows)) * cols * rows;
            let cw = (w - 96.0) / cols as f32;
            for (k, z) in zones.iter().enumerate().skip(first).take(cols * rows) {
                let i = k - first;
                let (cx, cy) = (48.0 + (i / rows) as f32 * cw, 160.0 + (i % rows) as f32 * 54.0);
                if k == p {
                    g.pill(cx - 8.0, cy, cw - 16.0, 48.0, 12.0, 0xff2c2c2e);
                }
                let l = g.fit(F::Med, 23.0, z.1, cw - 40.0);
                g.text(F::Med, 23.0, &l, cx + 10.0, cy + 32.0, if k == p { ORANGE } else { 0xffffffff }, Align::Left);
            }
            return;
        }
        g.text(F::Bold, 44.0, TITLES[c.tab], 48.0, 130.0, 0xffffffff, Align::Left);
        match c.tab {
            0 => {
                let local = crate::settings::zone_now();
                let mut rows = vec![local.clone()];
                rows.extend(Self::cities());
                let here = crate::zone_offset(&local).unwrap_or(0);
                let (lh, lm, _, _) = crate::time_at(Some(here));
                let (rh, top) = (100.0, 150.0);
                let fit = ((tb - top) / rh) as usize;
                let first = c.sel.saturating_sub(fit.saturating_sub(1));
                for (i, z) in rows.iter().enumerate().skip(first).take(fit) {
                    let ry = top + (i - first) as f32 * rh;
                    let off = crate::zone_offset(z).unwrap_or(0);
                    let (hh, mm, _, _) = crate::time_at(Some(off));
                    let name = crate::settings::ZONES.iter().find(|q| q.0 == z).map(|q| q.1.to_string()).unwrap_or_else(|| z.rsplit('/').next().unwrap_or(z).replace('_', " "));
                    if i == c.sel {
                        g.pill(24.0, ry + 4.0, w - 48.0, rh - 8.0, 22.0, 0xff1c1c1e);
                    }
                    let diff = off - here;
                    let sub = if i == 0 {
                        "Today, here".to_string()
                    } else {
                        let day = (hh * 60 + mm) - (lh * 60 + lm);
                        let when = if diff > 0 && day < 0 { "Tomorrow" } else if diff < 0 && day > 0 { "Yesterday" } else { "Today" };
                        let (a, m) = (diff.abs() / 3600, (diff.abs() % 3600) / 60);
                        let sign = if diff >= 0 { "+" } else { "−" };
                        if m > 0 { format!("{when}, {sign}{a}:{m:02} HRS") } else { format!("{when}, {sign}{a} HRS") }
                    };
                    let daytime = (6..18).contains(&hh);
                    mini_clock(g, 84.0, ry + rh / 2.0, 30.0, hh, mm, daytime);
                    g.text(F::Med, 18.0, &sub, 134.0, ry + 40.0, GREY_TXT, Align::Left);
                    g.text(F::Semi, 32.0, &name, 134.0, ry + 76.0, 0xffffffff, Align::Left);
                    let (t, ap) = hm(hh, mm);
                    let apw = if ap.is_empty() { 0.0 } else { g.fonts.width(F::Med, 26.0, ap) + 8.0 };
                    g.text(F::Med, 64.0, &t, w - 56.0 - apw, ry + 74.0, 0xffffffff, Align::Right);
                    if !ap.is_empty() {
                        g.text(F::Med, 26.0, ap, w - 56.0, ry + 74.0, 0xffffffff, Align::Right);
                    }
                    if i + 1 < rows.len() && i != c.sel && i + 1 != c.sel {
                        g.rect(134.0, ry + rh - 1.0, w - 182.0, 1.0, HAIR);
                    }
                }
            }
            1 => {
                let t = c.sw_kept + c.sw_start.map(|s| s.elapsed()).unwrap_or_default();
                g.text(F::Med, 150.0, &stopwatch(t), w / 2.0, 300.0, 0xffffffff, Align::Center);
                let running = c.sw_start.is_some();
                let by = 380.0;
                let (ll, lf, li) = if running || t.is_zero() { ("Lap", 0xff333333, if t.is_zero() { 0xff8e8e93 } else { 0xffffffff }) } else { ("Reset", 0xff333333, 0xffffffff) };
                round_button(g, 140.0, by, 52.0, lf, ll, li, 22.0, false);
                let (rl, rf, ri) = if running { ("Stop", 0xff3a0f0d, 0xffff453a) } else { ("Start", 0xff0b2a12, 0xff30d158) };
                round_button(g, w - 140.0, by, 52.0, rf, rl, ri, 22.0, false);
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
                    rows.push((format!("Lap {}", splits.len() + 1), cur, 0xffffffff));
                }
                for (n, sp) in splits.iter().enumerate().rev() {
                    let col = if Some(*sp) == fast { 0xff30d158 } else if Some(*sp) == slow { 0xffff453a } else { 0xffffffff };
                    rows.push((format!("Lap {}", n + 1), *sp, col));
                }
                for (i, (name, d, col)) in rows.iter().take(3).enumerate() {
                    let ly = 470.0 + i as f32 * 54.0;
                    g.rect(220.0, ly - 36.0, w - 440.0, 1.0, HAIR);
                    g.text(F::Med, 24.0, name, 230.0, ly, *col, Align::Left);
                    g.text(F::Med, 24.0, &stopwatch(*d), w - 230.0, ly, *col, Align::Right);
                }
            }
            _ => {
                let left = match (c.t_end, c.t_left) {
                    (Some(e), _) => e.saturating_duration_since(Instant::now()),
                    (None, Some(l)) => l,
                    _ => Duration::from_secs(c.t_set),
                };
                let set = c.t_end.is_none() && c.t_left.is_none();
                let (cx, cy, r) = (w / 2.0, 340.0, 170.0);
                g.arc(cx, cy, r, 0.0, std::f32::consts::TAU, 12.0, 0xff2c2c2e);
                if !set {
                    let f = (left.as_secs_f32() / c.t_set.max(1) as f32).clamp(0.0, 1.0);
                    let a0 = -std::f32::consts::FRAC_PI_2;
                    g.arc(cx, cy, r, a0, a0 + std::f32::consts::TAU * f, 12.0, ORANGE);
                }
                let s = left.as_secs() + if left.subsec_millis() > 0 && c.t_end.is_some() { 1 } else { 0 };
                let txt = if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) };
                g.text(F::Med, 96.0, &txt, cx, cy + 32.0, 0xffffffff, Align::Center);
                if set {
                    g.glyph("up", cx, cy - 92.0, 30.0, GREY_TXT);
                    g.glyph("down", cx, cy + 96.0, 30.0, GREY_TXT);
                } else if let Some(e) = c.t_end {
                    // when it will ring, in local time
                    let end = std::time::SystemTime::now() + e.saturating_duration_since(Instant::now());
                    let secs = end.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
                    let here = crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0);
                    let lt = (secs + here).rem_euclid(86400);
                    let (t, ap) = hm((lt / 3600) as i32, (lt / 60 % 60) as i32);
                    g.text(F::Med, 24.0, &format!("Ends {t} {ap}").trim().to_string(), cx, cy + 80.0, GREY_TXT, Align::Center);
                }
                let by = cy;
                round_button(g, 120.0, by, 52.0, 0xff333333, "Cancel", if set { 0xff8e8e93 } else { 0xffffffff }, 20.0, false);
                let (rl, rf, ri) = if c.t_end.is_some() { ("Pause", 0xff3a2600, ORANGE) } else if c.t_left.is_some() { ("Resume", 0xff0b2a12, 0xff30d158) } else { ("Start", 0xff0b2a12, 0xff30d158) };
                round_button(g, w - 120.0, by, 52.0, rf, rl, ri, 20.0, false);
            }
        }
    }

    // ---------------------------------------------------------------- Calculator (iOS look)

    fn draw_calc(&mut self, g: &mut Gfx) {
        let c = &self.calc;
        let (w, h) = (W as f32, H as f32);
        g.rect(0.0, 0.0, w, h, 0xff000000);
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
                if focus { (0xffffffff, ORANGE) } else { (ORANGE, 0xffffffff) }
            } else if func {
                (if focus { 0xffd4d4d2 } else { 0xffa5a5a5 }, 0xff000000)
            } else {
                (if focus { 0xff737373 } else { 0xff333333 }, 0xffffffff)
            };
            g.circle(cx, cy, r, fill);
            if focus {
                g.ring(cx, cy, r + 5.0, 3.0, 0xccffffff);
            }
            let label = if *k == "C" && c.expr.is_empty() && c.result.is_none() { "AC" } else { k };
            let size = if label.len() > 2 { 26.0 } else { 38.0 };
            g.text(F::Med, size, label, cx, cy + size * 0.36, ink, Align::Center);
        }
        // the display on the left: the answer big, the sum above it, and the tape
        let dx1 = kx0 - 36.0;
        let dw = dx1 - 48.0;
        let big = c.result.clone().unwrap_or_else(|| if c.expr.is_empty() { "0".into() } else { c.expr.clone() });
        let mut size = 110.0;
        while size > 36.0 && g.fonts.width(F::Med, size, &big) > dw {
            size -= 4.0;
        }
        let shown = g.fit(F::Med, size, &big, dw);
        if c.result.is_some() {
            let e = g.fit(F::Med, 30.0, &format!("{} =", c.expr), dw);
            g.text(F::Med, 30.0, &e, dx1, 196.0, GREY_TXT, Align::Right);
        }
        g.text(F::Med, size, &shown, dx1, 300.0, 0xffffffff, Align::Right);
        if !c.hist.is_empty() {
            g.text(F::Semi, 16.0, "HISTORY", 48.0, 382.0, GREY_TXT, Align::Left);
            g.rect(48.0, 394.0, dw, 1.0, HAIR);
            for (i, (e, r)) in c.hist.iter().take(5).enumerate() {
                let y = 432.0 + i as f32 * 56.0;
                let ef = g.fit(F::Med, 20.0, e, dw * 0.55);
                g.text(F::Med, 20.0, &ef, 48.0, y, GREY_TXT, Align::Left);
                let rf = g.fit(F::Semi, 26.0, r, dw * 0.45);
                g.text(F::Semi, 26.0, &rf, dx1, y, 0xffffffff, Align::Right);
            }
        }
    }

    // ---------------------------------------------------------------- Weather (iOS look)

    fn draw_weather(&mut self, g: &mut Gfx) {
        let wt = &self.weather;
        let (w, h) = (W as f32, H as f32);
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
        g.vgradient(0.0, 0.0, w, h, top, bottom);
        let Some((t, feels, code, hum, wind)) = wt.now else {
            let msg = if wt.loading { "Updating…" } else if let Some(e) = &wt.error { e.as_str() } else { "Press A to look" };
            g.text(F::Semi, 30.0, msg, w / 2.0, h / 2.0, 0xffffffff, Align::Center);
            return;
        };
        // the big hero on the left
        let lx = 230.0;
        g.text(F::Semi, 40.0, &wt.place, lx, 160.0, 0xffffffff, Align::Center);
        g.text(F::Med, 130.0, &format!("{}°", t.round() as i32), lx + 18.0, 290.0, 0xffffffff, Align::Center);
        g.text(F::Semi, 26.0, describe(code), lx, 336.0, 0xe6ffffff, Align::Center);
        if let Some(d) = wt.days.first() {
            g.text(F::Semi, 24.0, &format!("H:{}°  L:{}°", d.2.round() as i32, d.3.round() as i32), lx, 372.0, 0xffffffff, Align::Center);
        }
        // detail tiles under it (2 × 2)
        let tiles = [
            ("FEELS LIKE", format!("{}°", feels.round() as i32)),
            ("HUMIDITY", format!("{hum}%")),
            ("WIND", format!("{} km/h", wind.round() as i32)),
            (if wt.day { "SUNSET" } else { "SUNRISE" }, if wt.day { wt.sun.1.clone() } else { wt.sun.0.clone() }),
        ];
        let (tx0, ty0, tw, th) = (40.0, 410.0, 184.0, 118.0);
        for (i, (k, v)) in tiles.iter().enumerate() {
            let (x, y) = (tx0 + (i % 2) as f32 * (tw + 14.0), ty0 + (i / 2) as f32 * (th + 14.0));
            g.pill(x, y, tw, th, 22.0, 0x2bffffff);
            g.text(F::Semi, 15.0, k, x + 18.0, y + 32.0, 0x99ffffff, Align::Left);
            let vf = g.fit(F::Semi, 32.0, v, tw - 36.0);
            g.text(F::Semi, 32.0, &vf, x + 18.0, y + 84.0, 0xffffffff, Align::Left);
        }
        // right column: hourly card, then the week
        let (cx0, cw) = (462.0, w - 462.0 - 40.0);
        g.pill(cx0, 76.0, cw, 170.0, 24.0, 0x2bffffff);
        let line = if wt.uv >= 6.0 { format!("UV index high today ({:.0}). Rain chance {}%.", wt.uv, wt.days.first().map(|d| d.4).unwrap_or(0)) } else { format!("{} now. Rain chance today {}%.", describe(code), wt.days.first().map(|d| d.4).unwrap_or(0)) };
        let lf = g.fit(F::Med, 17.0, &line, cw - 40.0);
        g.text(F::Med, 17.0, &lf, cx0 + 20.0, 106.0, 0xe6ffffff, Align::Left);
        g.rect(cx0 + 20.0, 120.0, cw - 40.0, 1.0, 0x33ffffff);
        let n = wt.hours.len().min(7);
        for (i, (lab, hc, ht, _)) in wt.hours.iter().take(n).enumerate() {
            let x = cx0 + 20.0 + (cw - 40.0) / n as f32 * (i as f32 + 0.5);
            g.text(F::Semi, 17.0, lab, x, 150.0, 0xffffffff, Align::Center);
            weather_icon(g, *hc, x, 182.0, 40.0);
            g.text(F::Semi, 21.0, &format!("{}°", ht.round() as i32), x, 230.0, 0xffffffff, Align::Center);
        }
        // the week with temperature bars spanning the week's lowest to highest
        let (wy, wh) = (260.0, h - 70.0 - 260.0);
        g.pill(cx0, wy, cw, wh, 24.0, 0x2bffffff);
        g.text(F::Semi, 15.0, "7-DAY FORECAST", cx0 + 20.0, wy + 30.0, 0x99ffffff, Align::Left);
        g.rect(cx0 + 20.0, wy + 42.0, cw - 40.0, 1.0, 0x33ffffff);
        let lo = wt.days.iter().map(|d| d.3).fold(f32::MAX, f32::min);
        let hi = wt.days.iter().map(|d| d.2).fold(f32::MIN, f32::max);
        let span = (hi - lo).max(1.0);
        let rows = wt.days.len().min(7);
        let rh = (wh - 50.0) / rows.max(1) as f32;
        let (bx, bw) = (cx0 + 270.0, cw - 270.0 - 90.0);
        for (i, (day, dc, dhi, dlo, rain)) in wt.days.iter().take(rows).enumerate() {
            let y = wy + 50.0 + i as f32 * rh + rh / 2.0;
            g.text(F::Semi, 22.0, if i == 0 { "Today" } else { day }, cx0 + 20.0, y + 8.0, 0xffffffff, Align::Left);
            weather_icon(g, *dc, cx0 + 128.0, y, 34.0);
            if *rain >= 20 {
                g.text(F::Semi, 17.0, &format!("{rain}%"), cx0 + 156.0, y + 7.0, 0xff9fe0ff, Align::Left);
            }
            g.text(F::Semi, 21.0, &format!("{}°", dlo.round() as i32), bx - 14.0, y + 8.0, 0x99ffffff, Align::Right);
            g.pill(bx, y - 3.0, bw, 6.0, 3.0, 0x33000000);
            let (a, b) = ((dlo - lo) / span, (dhi - lo) / span);
            g.hgradient(bx + bw * a, y - 3.0, (bw * (b - a)).max(6.0), 6.0, 0xff5ac8fa, 0xffff9f0a);
            if i == 0 {
                let tx = bx + bw * ((t - lo) / span).clamp(0.0, 1.0);
                g.circle(tx, y, 6.0, 0xffffffff);
            }
            g.text(F::Semi, 21.0, &format!("{}°", dhi.round() as i32), bx + bw + 14.0, y + 8.0, 0xffffffff, Align::Left);
        }
        if wt.loading {
            g.text(F::Med, 16.0, "Updating…", w / 2.0, h - 54.0, 0xccffffff, Align::Center);
        }
    }
}
