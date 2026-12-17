//! Stock apps that come with Saran: Clock (world clocks, stopwatch, timer), Calculator and
//! Weather. They open as pop-up sheets like the other small apps (apps.rs) and are listed
//! in the App Library under "Saran". Weather asks Open-Meteo (free, no account) on a worker
//! thread; nothing here blocks the screen.
use crate::{B_A, B_B, B_L1, B_MENU, B_R1, B_X, B_Y};
use saranpod_ui::gfx::{Align, F, Gfx};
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
}

#[derive(Clone, Default)]
pub struct Weather {
    pub place: String,
    pub now: Option<(f32, f32, i32, i32, f32)>, // temp, feels like, code, humidity, wind
    pub days: Vec<(String, i32, f32, f32, i32)>, // weekday, code, max, min, rain %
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
}

impl Stock {
    pub fn new() -> Stock {
        let (tx, rx) = channel();
        Stock { clock: Clock { t_set: 300, ..Default::default() }, calc: Calc::default(), weather: Weather::default(), tx, rx, tick: Instant::now() }
    }

    /// Called every pass: weather results, the timer going off, and a redraw while a clock runs.
    /// Returns (redraw, open this app).
    pub fn poll(&mut self, open: Option<&str>) -> (bool, Option<&'static str>) {
        let mut redraw = false;
        while let Ok(w) = self.rx.try_recv() {
            self.weather = w;
            redraw = true;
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
        let fixed = cfg.get("weather").cloned();
        let zone = crate::settings::zone_now();
        std::thread::spawn(move || {
            let mut w = keep;
            w.loading = false;
            match weather_get(fixed, &zone) {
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

    pub fn draw(&mut self, g: &mut Gfx, key: &str, x: f32, y: f32, w: f32, h: f32, accent: u32) {
        match key {
            "clockapp" => self.draw_clock(g, x, y, w, h, accent),
            "calc" => self.draw_calc(g, x, y, w, h, accent),
            "weather" => self.draw_weather(g, x, y, w, h),
            _ => {}
        }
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

    fn draw_clock(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, accent: u32) {
        let c = &self.clock;
        title(g, x, y, "recent", "Clock", TABS[c.tab], 0xffff9f0a);
        // tabs, top right
        let tw = 132.0;
        let tx = x + w - 28.0 - tw * TABS.len() as f32;
        g.pill(tx - 4.0, y + 30.0, tw * TABS.len() as f32 + 8.0, 46.0, 23.0, 0x1fffffff);
        for (i, t) in TABS.iter().enumerate() {
            let on = i == c.tab;
            if on {
                g.pill(tx + i as f32 * tw, y + 34.0, tw, 38.0, 19.0, 0xffffffff);
            }
            g.text(F::Semi, 19.0, t, tx + i as f32 * tw + tw / 2.0, y + 60.0, if on { 0xff000000 } else { 0xccffffff }, Align::Center);
        }
        let top = y + 118.0;
        if c.ringing.is_some() {
            let on = c.ringing.is_some_and(|t| t.elapsed().as_millis() % 1000 < 600);
            g.text(F::Bold, 64.0, "Time's up", x + w / 2.0, top + 170.0, if on { 0xffff9f0a } else { 0xffffffff }, Align::Center);
            g.text(F::Med, 22.0, "Press A", x + w / 2.0, top + 220.0, 0x99ffffff, Align::Center);
            return;
        }
        if let Some(p) = c.picking {
            // a city list: six to a column, as many columns as fit
            let zones = crate::settings::ZONES;
            g.text(F::Semi, 20.0, "Add a city", x + 32.0, top, 0x99ffffff, Align::Left);
            let (cols, rows) = (3usize, 6usize);
            let first = (p / (cols * rows)) * cols * rows;
            let cw = (w - 64.0) / cols as f32;
            for (k, z) in zones.iter().enumerate().skip(first).take(cols * rows) {
                let i = k - first;
                let (cx, cy) = (x + 32.0 + (i / rows) as f32 * cw, top + 24.0 + (i % rows) as f32 * 52.0);
                if k == p {
                    g.pill(cx - 6.0, cy, cw - 12.0, 46.0, 14.0, accent);
                }
                let l = g.fit(F::Semi, 21.0, z.1, cw - 32.0);
                g.text(F::Semi, 21.0, &l, cx + 10.0, cy + 30.0, 0xffffffff, Align::Left);
            }
            return;
        }
        match c.tab {
            0 => {
                let local = crate::settings::zone_now();
                let mut rows = vec![local.clone()];
                rows.extend(Self::cities());
                let here = crate::zone_offset(&local).unwrap_or(0);
                let rh = 66.0;
                let fit = ((h - 118.0 - 40.0) / rh) as usize;
                let first = c.sel.saturating_sub(fit.saturating_sub(1));
                for (i, z) in rows.iter().enumerate().skip(first).take(fit) {
                    let ry = top + (i - first) as f32 * rh;
                    let off = crate::zone_offset(z).unwrap_or(0);
                    let (hh, mm, _, _) = crate::time_at(Some(off));
                    let name = crate::settings::ZONES.iter().find(|q| q.0 == z).map(|q| q.1.to_string()).unwrap_or_else(|| z.rsplit('/').next().unwrap_or(z).replace('_', " "));
                    if i == c.sel {
                        g.pill(x + 20.0, ry - 4.0, w - 40.0, rh - 6.0, 18.0, 0x26ffffff);
                    }
                    let diff = off - here;
                    let sub = if i == 0 {
                        "Here".to_string()
                    } else {
                        // today, tomorrow or yesterday there, and how far ahead
                        let (lh, lm, _, _) = crate::time_at(Some(here));
                        let day = (hh * 60 + mm) - (lh * 60 + lm);
                        let when = if diff > 0 && day < 0 { "Tomorrow" } else if diff < 0 && day > 0 { "Yesterday" } else { "Today" };
                        let (a, m) = (diff.abs() / 3600, (diff.abs() % 3600) / 60);
                        let sign = if diff >= 0 { "+" } else { "−" };
                        if m > 0 { format!("{when}, {sign}{a}:{m:02} h") } else { format!("{when}, {sign}{a} h") }
                    };
                    g.text(F::Semi, 25.0, &name, x + 40.0, ry + 26.0, 0xffffffff, Align::Left);
                    g.text(F::Med, 18.0, &sub, x + 40.0, ry + 50.0, 0x99ffffff, Align::Left);
                    let t = if !saranpod_ui::ampm().is_empty() {
                        let h12 = if hh % 12 == 0 { 12 } else { hh % 12 };
                        format!("{h12}:{mm:02} {}", if hh < 12 { "AM" } else { "PM" })
                    } else {
                        format!("{hh:02}:{mm:02}")
                    };
                    g.text(F::Bold, 40.0, &t, x + w - 40.0, ry + 44.0, 0xffffffff, Align::Right);
                }
            }
            1 => {
                let t = c.sw_kept + c.sw_start.map(|s| s.elapsed()).unwrap_or_default();
                g.text(F::Bold, 92.0, &stopwatch(t), x + w / 2.0, top + 110.0, 0xffffffff, Align::Center);
                for (i, l) in c.laps.iter().take(4).enumerate() {
                    let ly = top + 170.0 + i as f32 * 40.0;
                    g.text(F::Med, 21.0, &format!("Lap {}", c.laps.len() - i), x + w / 2.0 - 160.0, ly, 0x99ffffff, Align::Left);
                    g.text(F::Semi, 21.0, &stopwatch(*l), x + w / 2.0 + 160.0, ly, 0xffffffff, Align::Right);
                }
            }
            _ => {
                let left = match (c.t_end, c.t_left) {
                    (Some(e), _) => e.saturating_duration_since(Instant::now()),
                    (None, Some(l)) => l,
                    _ => Duration::from_secs(c.t_set),
                };
                let total = c.t_set.max(1) as f32;
                let (cx, cy, r) = (x + w / 2.0, top + 120.0, 118.0);
                g.arc(cx, cy, r, 0.0, std::f32::consts::TAU, 10.0, 0x26ffffff);
                if c.t_end.is_some() || c.t_left.is_some() {
                    let f = (left.as_secs_f32() / total).clamp(0.0, 1.0);
                    let a0 = -std::f32::consts::FRAC_PI_2;
                    g.arc(cx, cy, r, a0, a0 + std::f32::consts::TAU * f, 10.0, 0xffff9f0a);
                }
                let s = left.as_secs() + if left.subsec_millis() > 0 && c.t_end.is_some() { 1 } else { 0 };
                let txt = if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) };
                g.text(F::Bold, 60.0, &txt, cx, cy + 20.0, 0xffffffff, Align::Center);
                let sub = if c.t_end.is_some() { "Running" } else if c.t_left.is_some() { "Paused" } else { "Up / down: a minute more or less" };
                g.text(F::Med, 19.0, sub, cx, cy + r + 44.0, 0x99ffffff, Align::Center);
            }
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

    fn draw_calc(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, accent: u32) {
        let c = &self.calc;
        // the display: the sum above, the answer (or the sum being typed) big
        let dx = x + w - 40.0;
        let big = c.result.clone().unwrap_or_else(|| if c.expr.is_empty() { "0".into() } else { c.expr.clone() });
        if c.result.is_some() {
            let e = g.fit(F::Med, 24.0, &c.expr, w - 80.0);
            g.text(F::Med, 24.0, &e, dx, y + 46.0, 0x99ffffff, Align::Right);
        }
        let mut size = 64.0;
        while size > 30.0 && g.fonts.width(F::Bold, size, &big) > w - 80.0 {
            size -= 4.0;
        }
        let shown = g.fit(F::Bold, size, &big, w - 80.0);
        g.text(F::Bold, size, &shown, dx, y + 112.0, 0xffffffff, Align::Right);
        // keys: 4 × 5
        let (gx, gy) = (x + 36.0, y + 138.0);
        let (kw, kh) = ((w - 72.0) / 4.0, (h - 138.0 - 24.0) / 5.0);
        for (i, k) in Self::KEYS.iter().enumerate() {
            let (kx, ky) = (gx + (i % 4) as f32 * kw, gy + (i / 4) as f32 * kh);
            let op = i % 4 == 3 || *k == "=";
            let fill = if i == c.key { 0xffffffff } else if op { accent } else if i < 3 || *k == "Del" { 0x40ffffff } else { 0x26ffffff };
            g.pill(kx + 5.0, ky + 4.0, kw - 10.0, kh - 8.0, (kh - 8.0) / 2.0, fill);
            let ink = if i == c.key { 0xff000000 } else { 0xffffffff };
            g.text(F::Semi, 30.0, k, kx + kw / 2.0, ky + kh / 2.0 + 11.0, ink, Align::Center);
        }
    }

    // ---------------------------------------------------------------- Weather

    fn draw_weather(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, _h: f32) {
        let wt = &self.weather;
        let sub = if wt.loading {
            "Updating…".to_string()
        } else if let Some(e) = &wt.error {
            e.clone()
        } else {
            wt.place.clone()
        };
        title(g, x, y, "sun", "Weather", &sub, 0xff0a84ff);
        let Some((t, feels, code, hum, wind)) = wt.now else {
            if !wt.loading && wt.error.is_none() {
                g.text(F::Med, 22.0, "Press A to look", x + w / 2.0, y + 260.0, 0x99ffffff, Align::Center);
            }
            return;
        };
        let top = y + 120.0;
        weather_icon(g, code, x + 110.0, top + 70.0, 120.0);
        g.text(F::Bold, 96.0, &format!("{}°", t.round() as i32), x + 200.0, top + 100.0, 0xffffffff, Align::Left);
        g.text(F::Semi, 26.0, describe(code), x + w - 40.0, top + 46.0, 0xffffffff, Align::Right);
        g.text(F::Med, 20.0, &format!("Feels like {}°", feels.round() as i32), x + w - 40.0, top + 80.0, 0x99ffffff, Align::Right);
        g.text(F::Med, 20.0, &format!("Humidity {hum}% · Wind {} km/h", wind.round() as i32), x + w - 40.0, top + 110.0, 0x99ffffff, Align::Right);
        // the week
        let n = wt.days.len().min(7);
        if n == 0 {
            return;
        }
        let cw = (w - 48.0) / n as f32;
        let ry = top + 160.0;
        g.pill(x + 20.0, ry, w - 40.0, 190.0, 26.0, 0x14ffffff);
        for (i, (day, dc, hi, lo, rain)) in wt.days.iter().take(n).enumerate() {
            let cx = x + 24.0 + cw * i as f32 + cw / 2.0;
            g.text(F::Semi, 20.0, if i == 0 { "Today" } else { day }, cx, ry + 34.0, 0xffffffff, Align::Center);
            weather_icon(g, *dc, cx, ry + 76.0, 46.0);
            g.text(F::Bold, 22.0, &format!("{}°", hi.round() as i32), cx, ry + 128.0, 0xffffffff, Align::Center);
            g.text(F::Med, 19.0, &format!("{}°", lo.round() as i32), cx, ry + 154.0, 0x99ffffff, Align::Center);
            if *rain >= 20 {
                g.text(F::Med, 16.0, &format!("{rain}%"), cx, ry + 178.0, 0xff64d2ff, Align::Center);
            }
        }
        let _ = wd::card_rect;
    }
}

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

/// A number for the display: no float noise, up to 10 significant digits.
fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "Error".into();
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

fn weather_get(fixed: Option<String>, zone: &str) -> Result<Weather, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).build();
    let (lat, lon, place) = match fixed.as_deref().map(|f| f.split(',').map(str::trim).collect::<Vec<_>>()) {
        Some(v) if v.len() >= 2 && v[0].parse::<f64>().is_ok() && v[1].parse::<f64>().is_ok() => (v[0].to_string(), v[1].to_string(), v.get(2).map(|s| s.to_string()).unwrap_or_default()),
        _ => {
            // the time zone's city ("Australia/Brisbane" → Brisbane)
            let city = zone.rsplit('/').next().unwrap_or("London").replace('_', " ");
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
        .query("current", "temperature_2m,apparent_temperature,weather_code,relative_humidity_2m,wind_speed_10m")
        .query("daily", "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max")
        .query("timezone", "auto")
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
    Ok(Weather { place, now, days, ..Default::default() })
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
