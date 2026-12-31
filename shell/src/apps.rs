//! Pop-up apps: small apps that live as widgets (Widgets page / Home) and open as a glass
//! sheet over the current screen. Network work runs on worker threads; results come back
//! over a channel so the UI never blocks.
//!
//! Addresses and tokens live in private/accounts.cfg, the apps' options in settings/apps.cfg
//! (hw::conf; never in the source).
use saranpod_ui::design::{self, size};
use saranpod_ui::design::color;
use crate::adb;
use crate::{B_A, B_B, B_L1, B_MENU, B_R1, B_SELECT, B_START, B_X, B_Y};
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use saranpod_ui::widgets as wd;
use std::collections::HashMap;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// "Good / connected" green; white in Noir, which stays black and white.
fn green() -> u32 {
    if gfx::noir() { color::WHITE } else { color::GREEN }
}


/// Widget keys that open a pop-up app.
pub const APPS: [&str; 20] = ["water", "claude", "speed", "lan", "memos", "tv", "clockapp", "calc", "weather", "notes", "panchang", "torch", "calapp", "batteryapp", "files", "storeapp", "fitapp", "notifs", "homeapp", "gallery"];

pub fn is_app(key: &str) -> bool {
    APPS.contains(&key)
}

fn load_cfg() -> HashMap<String, String> {
    // accounts first, then the person's app options, then Saran's defaults (first one wins)
    let accounts = std::fs::read_to_string(saranpod_ui::conf::private(saranpod_ui::conf::ACCOUNTS)).unwrap_or_default();
    let mut m: HashMap<String, String> = HashMap::new();
    for (k, v) in format!("{accounts}\n{}", saranpod_ui::conf::text(saranpod_ui::conf::APPS))
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .filter(|(_, v)| !v.is_empty())
    {
        m.entry(k).or_insert(v);
    }
    m
}

// ---------------------------------------------------------------- state

#[derive(Clone, Default)]
pub struct Speed {
    pub running: bool,
    pub phase: String,
    pub live: f32,     // Mbps right now
    pub progress: f32, // 0..1 of the current phase
    pub ping: Option<f32>,
    pub down: Option<f32>,
    pub up: Option<f32>,
    pub lan: Option<f32>,
    pub error: Option<String>,
    pub when: Option<Instant>,
}

#[derive(Clone)]
pub struct Device {
    pub ip: Ipv4Addr,
    pub mac: String,
    pub name: String,
    pub me: bool,
    pub router: bool,
}

#[derive(Clone, Default)]
pub struct Lan {
    pub scanning: bool,
    pub progress: f32,
    pub devices: Vec<Device>,
    pub when: Option<Instant>,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct Memo {
    pub content: String,
    pub created: i64, // unix seconds
    pub pinned: bool,
}

#[derive(Clone, Default)]
pub struct Memos {
    pub loading: bool,
    pub list: Vec<Memo>,
    pub error: Option<String>,
    pub when: Option<Instant>,
    pub posted: Option<String>, // last post result to show
}

#[derive(Clone, Default)]
pub struct Tv {
    pub name: String,
    pub status: String,
    pub connected: bool,
    pub asking: bool, // the TV is showing "Allow USB debugging?"
}

pub enum Msg {
    Speed(Speed),
    Lan(Lan),
    Memos(Memos),
    Tv(Tv),
}

pub struct Apps {
    pub cfg: HashMap<String, String>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub open: Option<&'static str>,
    pub sel: usize,
    pub speed: Speed,
    pub lan: Lan,
    pub memos: Memos,
    /// "Song — Artist" while music plays (set by the theme), for posting to Memos
    pub now_playing: Option<String>,
    confirm: Option<Instant>,
    pub tv: Tv,
    tv_keys: Option<Sender<u32>>,
    flash: Option<(&'static str, Instant)>, // remote button just pressed
    /// Claude Code questions and usage (shared with SaranPod Music)
    pub watcher: Option<saranpod_ui::claude::Watcher>,
    /// Clock, Calculator, Weather
    pub stock: crate::stock::Stock,
    /// START in a stock app: open its settings (Settings › Apps)
    pub want_settings: bool,
    asked: [Option<u64>; 2], // when the Notes and Memos widgets last asked for what is new
    /// a stock app that is its own program: the shell hands over to it (Fitness)
    pub launch: Option<String>,
    /// Claude chat: the keyboard while writing, how far up you scrolled (px), usage page
    chat_kb: Option<saranpod_ui::keyboard::Keyboard>,
    chat_scroll: f32,
    chat_usage: bool,
    /// the quick replies sheet (X) and its choice
    chat_quick: Option<usize>,
}

impl Apps {
    /// A keyboard is up in the open app.
    /// (`del`: and there is something to delete, for a held B)
    pub fn typing(&self, del: bool) -> bool {
        match self.open {
            Some("claude") => self.chat_kb.is_some(),
            Some("notes") => self.stock.notes.kb.as_ref().is_some_and(|k| !(del && k.text.is_empty())),
            _ => false,
        }
    }
    pub fn new() -> Apps {
        let (tx, rx) = channel();
        let mut a = Apps { asked: [None; 2], cfg: load_cfg(), tx, rx, open: None, sel: 0, speed: Speed::default(), lan: Lan::default(), memos: Memos::default(), now_playing: None, confirm: None, tv: Tv::default(), tv_keys: None, flash: None, watcher: saranpod_ui::claude::Watcher::start(), stock: crate::stock::Stock::new(), want_settings: false, launch: None, chat_kb: None, chat_scroll: 0.0, chat_usage: false, chat_quick: None };
        a.fetch_memos(); // so the widget has something to show
        a
    }

    /// A Claude question is up and A/X would answer it (not while typing).
    pub fn asking(&self) -> bool {
        self.chat_kb.is_none() && !self.claude().pending.is_empty()
    }

    pub fn approvals_on(&self) -> bool {
        self.watcher.as_ref().map(|w| w.approvals_on()).unwrap_or(false)
    }

    /// What Claude is doing, for its widget: a word, the words under it, and the word's colour.
    pub fn claude_now(&self) -> (&'static str, String, u32) {
        use saranpod_ui::claude::Who;
        let none = Default::default();
        let c = self.watcher.as_ref().map_or(&none, |w| &w.status);
        // (a widget shows a few lines of it at most)
        let last = |who: Who| c.chat.iter().rev().find(|m| m.0 == who).map(|m| m.1.chars().take(240).collect::<String>().replace('\n', " ")).unwrap_or_default();
        if self.watcher.is_none() {
            ("Not set up", "Settings › Accounts".into(), color::WHITE)
        } else if !c.reachable {
            ("Away", "Your computer is off or not on this Wi-Fi".into(), color::WHITE)
        } else if let Some(a) = c.pending.first() {
            (if c.pending.len() > 1 { "Questions" } else { "Question" }, format!("{}: {}", a.tool, a.detail), color::ORANGE)
        } else if c.working {
            ("Working", last(Who::Step), color::CLAUDE)
        } else {
            ("Ready", chat_plain(&last(Who::Claude)), color::WHITE)
        }
    }

    fn claude(&self) -> saranpod_ui::claude::Status {
        self.watcher.as_ref().map(|w| w.status.clone()).unwrap_or_default()
    }

    fn answer(&mut self, allow: bool) {
        let Some(id) = self.claude().pending.get(self.sel).map(|p| p.id) else { return };
        if let Some(w) = self.watcher.as_mut() {
            w.answer(id, allow);
        }
        self.sel = self.sel.min(self.claude().pending.len().saturating_sub(1));
    }

    /// Notes and Memos on the page shown ask the server again every 5 minutes.
    pub fn freshen(&mut self, shown: &[String]) {
        let now = saranpod_hw::since_start();
        for (i, k) in ["notes", "memos"].into_iter().enumerate() {
            if shown.iter().any(|s| s == k) && self.asked[i].is_none_or(|t| now >= t + 300) {
                self.asked[i] = Some(now);
                if i == 0 { self.stock.fetch_notes() } else { self.fetch_memos() }
            }
        }
    }

    fn fetch_memos(&mut self) {
        let (Some(url), Some(tok)) = (self.cfg.get("memos_url").cloned(), self.cfg.get("memos_token").cloned()) else {
            self.memos.error = Some("Add Memos in Settings › Accounts".into());
            return;
        };
        if self.memos.loading {
            return;
        }
        self.memos.loading = true;
        let (tx, keep) = (self.tx.clone(), self.memos.clone());
        std::thread::spawn(move || {
            let mut m = keep;
            m.loading = false;
            match memos_list(&url, &tok) {
                Ok(l) => {
                    m.list = l;
                    m.error = None;
                    m.when = Some(Instant::now());
                }
                Err(e) => m.error = Some(e),
            }
            let _ = tx.send(Msg::Memos(m));
        });
    }

    fn post_memo(&mut self, text: String) {
        let (Some(url), Some(tok)) = (self.cfg.get("memos_url").cloned(), self.cfg.get("memos_token").cloned()) else { return };
        let (tx, keep) = (self.tx.clone(), self.memos.clone());
        self.memos.posted = Some("Posting…".into());
        std::thread::spawn(move || {
            let mut m = keep;
            let r = memos_post(&url, &tok, &text);
            m.posted = Some(match r {
                Ok(_) => "Posted to Memos".into(),
                Err(e) => format!("Couldn't post: {}", short_err(&e.to_string())),
            });
            if let Ok(l) = memos_list(&url, &tok) {
                m.list = l;
                m.when = Some(Instant::now());
            }
            let _ = tx.send(Msg::Memos(m));
        });
    }

    /// Take finished / progress results from the workers. True if anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(w) = self.watcher.as_mut() {
            changed |= w.poll();
        }
        changed |= self.stock.poll(self.open);
        while let Ok(m) = self.rx.try_recv() {
            changed = true;
            match m {
                Msg::Speed(s) => self.speed = s,
                Msg::Lan(l) => self.lan = l,
                Msg::Memos(m) => self.memos = m,
                Msg::Tv(t) => self.tv = t,
            }
        }
        changed
    }


    pub fn open(&mut self, key: &str) {
        let Some(&k) = APPS.iter().find(|a| **a == key) else { return };
        if k == "fitapp" {
            self.launch = Some(saran_sandbox::FITNESS.into());
            return;
        }
        self.cfg = load_cfg();
        self.open = Some(k);
        self.sel = 0;
        self.stock.open(k, &self.cfg);
        if let Some(t) = crate::switcher::take(k) {
            self.stock.restore(k, &t);
        }
        if k == "lan" && self.lan.devices.is_empty() && !self.lan.scanning {
            self.start_lan();
        }
        if k == "memos" {
            self.memos.posted = None;
            self.fetch_memos();
        }
        if k == "tv" {
            self.start_tv();
        }
    }

    fn start_tv(&mut self) {
        if self.tv_keys.is_some() {
            return;
        }
        let Some(addr) = self.cfg.get("tv").cloned() else {
            self.tv.status = "Add the TV in Settings › Accounts".into();
            return;
        };
        let addr = if addr.contains(':') { addr } else { format!("{addr}:5555") };
        let (ktx, krx) = channel();
        self.tv_keys = Some(ktx);
        let tx = self.tx.clone();
        std::thread::spawn(move || tv_worker(addr, tx, krx));
    }

    fn tv_key(&mut self, code: u32, label: &'static str) {
        self.flash = Some((label, Instant::now()));
        if let Some(k) = &self.tv_keys {
            if k.send(code).is_err() {
                self.tv_keys = None;
                self.start_tv();
            }
        }
    }

    fn start_speed(&mut self) {
        if self.speed.running {
            return;
        }
        self.speed = Speed { running: true, phase: "Starting".into(), ..Default::default() };
        let tx = self.tx.clone();
        let lan = self.cfg.get("speed_lan").cloned();
        std::thread::spawn(move || speed_test(tx, lan));
    }

    fn start_lan(&mut self) {
        if self.lan.scanning {
            return;
        }
        let old = std::mem::take(&mut self.lan.devices);
        self.lan = Lan { scanning: true, devices: old, ..Default::default() };
        let tx = self.tx.clone();
        std::thread::spawn(move || lan_scan(tx));
    }

    /// Menu: leave the app open behind Home, as a card in the switcher.
    /// False for the few that aren't kept (Menu closes those).
    pub fn leave(&mut self, px: &[u8]) -> bool {
        let Some(k) = self.open else { return false };
        if !crate::switcher::keep(k, px, &self.stock.state(k)) {
            return false;
        }
        self.stock.left(k);
        if !crate::stock::is_stock(k) {
            (self.chat_kb, self.chat_quick, self.chat_usage) = (None, None, false);
        }
        self.open = None;
        true
    }

    /// A button while a pop-up is open. Returns false if the pop-up was closed.
    pub fn button(&mut self, b: u8) {
        let Some(k) = self.open else { return };
        if crate::stock::is_stock(k) {
            if b == B_START && !(k == "gallery" && self.stock.gallery.viewing()) {
                self.open = None;
                self.want_settings = true;
                return;
            }
            if self.stock.button(k, b, &self.cfg) {
                self.open = None;
            }
            return;
        }
        if k == "water" {
            if matches!(b, B_B | B_MENU) {
                self.open = None;
            }
            return;
        }
        if k == "tv" {
            // the Brick becomes the TV remote; MENU closes it
            match b {
                B_MENU => self.open = None,
                B_A => self.tv_key(23, "ok"),
                B_B => self.tv_key(4, "back"),
                B_Y => self.tv_key(3, "home"),
                B_X => self.tv_key(85, "play"),
                B_L1 => self.tv_key(25, "vol-"),
                B_R1 => self.tv_key(24, "vol+"),
                B_START => self.tv_key(82, "menu"),
                B_SELECT => self.tv_key(164, "mute"),
                _ => {}
            }
            return;
        }
        if k == "claude" && self.chat_button(b) {
            return;
        }
        match b {
            B_B | B_MENU => self.open = None,
            B_A if k == "claude" => self.answer(true),
            B_X if k == "claude" => self.answer(false),
            B_Y if k == "claude" => {
                let on = !self.approvals_on();
                if let Some(w) = self.watcher.as_mut() {
                    w.set_approvals(on);
                }
            }
            B_X if k == "memos" => {
                // post what's playing (press twice to confirm)
                let Some(np) = self.now_playing.clone() else {
                    self.memos.posted = Some("Nothing is playing".into());
                    return;
                };
                if self.confirm.map(|t| t.elapsed() < Duration::from_secs(3)).unwrap_or(false) {
                    self.confirm = None;
                    self.post_memo(format!("#nowplaying {np}"));
                } else {
                    self.confirm = Some(Instant::now());
                    self.memos.posted = Some("Press X again to post what's playing".into());
                }
            }
            B_A | B_X | B_Y => match k {
                "speed" => self.start_speed(),
                "lan" => self.start_lan(),
                "memos" => self.fetch_memos(),
                _ => {}
            },
            _ => {}
        }
    }

    pub fn hat(&mut self, dx: i32, dy: i32) {
        if let Some(k) = self.open.filter(|k| crate::stock::is_stock(k)) {
            self.stock.hat(k, dx, dy);
            return;
        }
        if self.open == Some("water") {
            let n = crate::water::rows().len();
            self.sel = (self.sel as i32 + dy + dx * 5).clamp(0, n.saturating_sub(1) as i32) as usize;
            return;
        }
        if self.open == Some("tv") {
            match (dx, dy) {
                (0, -1) => self.tv_key(19, "up"),
                (0, 1) => self.tv_key(20, "down"),
                (-1, 0) => self.tv_key(21, "left"),
                (1, 0) => self.tv_key(22, "right"),
                _ => {}
            }
            return;
        }
        if self.open == Some("claude") {
            if let Some(kb) = self.chat_kb.as_mut() {
                kb.hat(dx, dy);
                return;
            }
            if let Some(q) = self.chat_quick.as_mut() {
                *q = (*q as i32 + dy).clamp(0, QUICK.len() as i32 - 1) as usize;
                return;
            }
            let n = self.claude().pending.len();
            if n > 0 && self.chat_usage {
                self.sel = (self.sel as i32 + dy).clamp(0, n as i32 - 1) as usize;
            } else {
                // up reads back through the conversation, down comes back to the newest
                self.chat_scroll = (self.chat_scroll - dy as f32 * 160.0).max(0.0);
            }
            return;
        }
        if self.open == Some("memos") {
            let n = self.memos.list.len();
            if n > 0 {
                self.sel = (self.sel as i32 + dy).clamp(0, n as i32 - 1) as usize;
            }
            return;
        }
        if self.open == Some("lan") {
            let n = self.lan.devices.len();
            let s = self.sel as i32 + dy * 2 + dx;
            if n > 0 {
                self.sel = s.clamp(0, n as i32 - 1) as usize;
            }
        }
    }

    // ------------------------------------------------------------ drawing

    /// The pop-up sheet over whatever is on screen.
    pub fn draw(&mut self, g: &mut Gfx, accent: u32, sys: &saranpod_ui::sys::Sys) {
        let Some(k) = self.open else { return };
        // Saran's own apps take the whole screen, like an iPhone's
        if crate::stock::is_stock(k) {
            self.stock.draw(g, k, sys);
            let (l, r) = self.stock.hints(k);
            if crate::stock::immersive(k) {
                wd::rail_immersive();
            }
            // wide screens (Calendar) take their buttons as a dock along the bottom
            if crate::stock::horizontal(k) {
                wd::rail_hints_h(g, &l, &r);
            } else {
                wd::rail_hints(g, &l, &r);
            }
            return;
        }
        if k == "claude" && !self.chat_usage {
            self.draw_chat(g, sys);
            return;
        }
        if k == "water" {
            crate::water::draw_page(g, self.sel);
            return;
        }
        g.frost_behind();
        g.rect(0.0, 0.0, W as f32, H as f32, 0x59000000);
        let (x, y, w, h) = (40.0f32, 64.0f32, wd::RAIL_EDGE - 40.0, H as f32 - 96.0);
        g.shadow(x, y, w, h, 44.0, 2.0);
        g.glass(x, y, w, h, 44.0);
        match k {
            "speed" => self.draw_speed(g, x, y, w, h, accent),
            "lan" => self.draw_lan(g, x, y, w, h),
            "memos" => self.draw_memos(g, x, y, w, h),
            "claude" if !self.chat_usage => unreachable!(),
            "claude" => {
                self.draw_claude(g, x, y, w, h);
                let sw = if self.approvals_on() { "Stop answering here" } else { "Answer here" };
                if self.claude().pending.is_empty() {
                    wd::rail_hints(g, &[("Y", sw)], &[("B", "Close")]);
                } else {
                    wd::rail_hints(g, &[("Y", sw)], &[("X", "Deny"), ("A", "Allow")]);
                }
                return;
            }
            "tv" => {
                self.draw_tv(g, x, y, w, h);
                wd::rail_hints(g, &[("MENU", "Close"), ("Y", "Home"), ("X", "Play")], &[("B", "Back"), ("A", "OK")]);
                return;
            }
            _ => {}
        }
        let act = match k {
            "speed" if self.speed.running => None,
            "speed" => Some(if self.speed.when.is_some() { "Test Again" } else { "Start" }),
            "lan" if self.lan.scanning => None,
            "lan" => Some("Scan Again"),
            "memos" => Some("Refresh"),
            _ => None,
        };
        let left: &[(&str, &str)] = if k == "memos" && self.now_playing.is_some() { &[("X", "Post Now Playing")] } else { &[] };
        match act {
            Some(a) => wd::rail_hints(g, left, &[("B", "Close"), ("A", a)]),
            None => wd::rail_hints(g, left, &[("B", "Close")]),
        }
    }

    fn title(g: &mut Gfx, x: f32, y: f32, glyph: &str, name: &str, sub: &str, c: u32) {
        g.circle(x + 40.0, y + 52.0, 24.0, c);
        g.glyph(glyph, x + 40.0, y + 52.0, 26.0, color::WHITE);
        g.text(F::Bold, size::BODY, name, x + 78.0, y + 52.0, color::WHITE, Align::Left);
        g.text(F::Med, size::CAPTION, sub, x + 78.0, y + 78.0, color::TEXT2, Align::Left);
    }

    fn draw_speed(&self, g: &mut Gfx, x: f32, y: f32, w: f32, _h: f32, _accent: u32) {
        let s = &self.speed;
        let sub = if s.running {
            s.phase.clone()
        } else if let Some(t) = s.when {
            format!("Tested {}", ago(t))
        } else {
            "Internet speed from this Brick".into()
        };
        Self::title(g, x + 16.0, y + 8.0, "bolt", "Speed Test", &sub, green());
        // gauge
        let (cx, cy, r) = (x + 260.0, y + 330.0, 160.0);
        let start = std::f32::consts::PI * 0.75;
        let sweep = std::f32::consts::PI * 1.5;
        g.arc(cx, cy, r, start, start + sweep, 16.0, color::FILL2);
        let shown = if s.running { s.live } else { s.down.or(s.up).unwrap_or(0.0) };
        // log-ish scale so 5 Mbps and 500 Mbps both read well
        let frac = ((shown.max(0.0) + 1.0).ln() / (1001.0f32).ln()).clamp(0.0, 1.0);
        if frac > 0.0 {
            let col = if s.phase == "Upload" { 0xffbf5af2 } else { green() };
            g.arc(cx, cy, r, start, start + sweep * frac, 16.0, col);
        }
        let num = if shown >= 100.0 { format!("{shown:.0}") } else { format!("{shown:.1}") };
        g.glass_text(F::Bold, 84.0, &num, cx, cy + 22.0, color::WHITE, Align::Center);
        g.text(F::Semi, size::CAPTION, "Mbps", cx, cy + 62.0, color::TEXT2, Align::Center);
        if s.running {
            g.pill(cx - 90.0, cy + 110.0, 180.0, 8.0, 4.0, color::FILL2);
            g.pill(cx - 90.0, cy + 110.0, (180.0 * s.progress.clamp(0.0, 1.0)).max(8.0), 8.0, 4.0, 0xe6ffffff);
        }
        // results
        let rx = x + 500.0;
        let rw = w - 500.0 - 40.0;
        let rows: [(&str, &str, Option<f32>, &str, u32); 4] = [
            ("Ping", "clock", s.ping, "ms", color::YELLOW),
            ("Download", "down", s.down, "Mbps", green()),
            ("Upload", "up", s.up, "Mbps", 0xffbf5af2),
            ("Home network", "wifi", s.lan, "Mbps", color::BLUE),
        ];
        for (i, (label, _gl, v, unit, c)) in rows.iter().enumerate() {
            if i == 3 && v.is_none() && !(s.running && s.phase == "Home network") {
                continue;
            }
            let ry = y + 150.0 + i as f32 * 100.0;
            g.pill(rx, ry, rw, 84.0, 24.0, 0x14ffffff);
            g.circle(rx + 34.0, ry + 42.0, 8.0, *c);
            g.text(F::Semi, size::CAPTION, label, rx + 56.0, ry + 50.0, 0xccffffff, Align::Left);
            let val = match v {
                Some(n) if *unit == "ms" => format!("{n:.0} {unit}"),
                Some(n) if *n >= 100.0 => format!("{n:.0} {unit}"),
                Some(n) => format!("{n:.1} {unit}"),
                None if s.running && s.phase.starts_with(*label) => "…".into(),
                None => "—".into(),
            };
            g.text(F::Bold, size::BODY, &val, rx + rw - 24.0, ry + 52.0, color::WHITE, Align::Right);
        }
        if let Some(e) = &s.error {
            let e = g.fit(F::Med, size::CAPTION, e, w - 80.0);
            g.text(F::Med, size::CAPTION, &e, x + w / 2.0, y + 600.0, color::RED, Align::Center);
        }
    }

    fn draw_lan(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
        let l = &self.lan;
        let sub = if l.scanning {
            format!("Scanning… {}%", (l.progress * 100.0) as u32)
        } else if let Some(t) = l.when {
            format!("{} devices · scanned {}", l.devices.len(), ago(t))
        } else {
            "Devices on your Wi-Fi".into()
        };
        Self::title(g, x + 16.0, y + 8.0, "wifi", "LAN Devices", &sub, color::BLUE);
        if let Some(e) = &l.error {
            g.text(F::Med, size::CAPTION, e, x + w / 2.0, y + h / 2.0, color::RED, Align::Center);
            return;
        }
        let (cols, rh, gap) = (2usize, 76.0f32, 14.0f32);
        let cw = (w - 64.0 - gap) / 2.0;
        let top = y + 120.0;
        let visible = ((h - 140.0) / (rh + gap)) as usize; // rows that fit
        let row_sel = self.sel / cols;
        let first = row_sel.saturating_sub(visible.saturating_sub(1));
        for (i, d) in l.devices.iter().enumerate() {
            let r = i / cols;
            if r < first || r >= first + visible {
                continue;
            }
            let (cx, cy) = (x + 32.0 + (i % cols) as f32 * (cw + gap), top + (r - first) as f32 * (rh + gap));
            if i == self.sel {
                g.focus(cx, cy, cw, rh, 22.0);
            }
            g.pill(cx, cy, cw, rh, 22.0, if i == self.sel { color::FILL } else { 0x14ffffff });
            let (icon, ic) = if d.me {
                ("gamepad", 0xffff375f)
            } else if d.router {
                ("wifi", color::BLUE)
            } else {
                (device_glyph(&d.name), color::GRAY)
            };
            g.circle(cx + 38.0, cy + rh / 2.0, 22.0, ic);
            g.glyph(icon, cx + 38.0, cy + rh / 2.0, 22.0, color::WHITE);
            let name = if d.me {
                "This Brick".to_string()
            } else if d.name.is_empty() {
                if d.router { "Router".into() } else { "Unknown device".into() }
            } else {
                d.name.clone()
            };
            let name = g.fit(F::Semi, size::CAPTION, &name, cw - 90.0);
            g.text(F::Semi, size::CAPTION, &name, cx + 74.0, cy + 34.0, color::WHITE, Align::Left);
            g.text(F::Med, size::CAPTION, &format!("{}   {}", d.ip, d.mac), cx + 74.0, cy + 60.0, 0x80ffffff, Align::Left);
        }
        if l.scanning && l.devices.is_empty() {
            g.pill(x + w / 2.0 - 150.0, y + h / 2.0, 300.0, 8.0, 4.0, color::FILL2);
            g.pill(x + w / 2.0 - 150.0, y + h / 2.0, (300.0 * l.progress).max(8.0), 8.0, 4.0, 0xe6ffffff);
        }
    }

    /// Buttons in the Claude chat. True if the chat used the button.
    fn chat_button(&mut self, b: u8) -> bool {
        use saranpod_ui::keyboard::{Kb, Keyboard};
        if let Some(kb) = self.chat_kb.as_mut() {
            let r = match b {
                B_A => kb.press(),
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
                    self.chat_kb = None;
                    return true;
                }
                _ => Kb::Typing,
            };
            if let Kb::Done(t) = r {
                self.chat_kb = None;
                if !t.trim().is_empty() {
                    if let Some(w) = self.watcher.as_mut() {
                        w.send(t.trim().to_string());
                    }
                    self.chat_scroll = 0.0;
                }
            }
            return true;
        }
        if self.chat_usage {
            if matches!(b, B_B | B_SELECT) {
                self.chat_usage = false;
                return true;
            }
            return false; // the usage page keeps its own buttons
        }
        if let Some(q) = self.chat_quick {
            match b {
                B_A => {
                    self.chat_quick = None;
                    if let Some(w) = self.watcher.as_mut() {
                        w.send(QUICK[q].to_string());
                    }
                    self.chat_scroll = 0.0;
                }
                B_B | B_X | B_MENU => self.chat_quick = None,
                _ => {}
            }
            return true;
        }
        let asking = !self.claude().pending.is_empty();
        match b {
            B_SELECT => self.chat_usage = true,
            B_A if asking => self.answer(true),
            B_X if asking => self.answer(false),
            B_A if self.watcher.is_some() && self.claude().reachable => {
                self.chat_kb = Some(Keyboard::new("Message Claude", "", 2000).no_emoji());
            }
            B_X if self.watcher.is_some() && self.claude().reachable => self.chat_quick = Some(0),
            _ => return false,
        }
        true
    }

    /// The Claude chat, full screen: the live Claude Code conversation on the laptop.
    fn draw_chat(&mut self, g: &mut Gfx, sys: &saranpod_ui::sys::Sys) {
        const ORANGE: u32 = color::CLAUDE;
        if let Some(w) = self.watcher.as_mut() {
            w.replied = false; // seen
            w.want_pictures();
        }
        let c = self.claude();
        let under = (self.chat_scroll > 0.0).then(|| g.px.clone());
        g.frost_behind();
        g.rect(0.0, 0.0, W as f32, H as f32, color::SCRIM);
        let (x0, x1) = (design::MARGIN, wd::RAIL_EDGE);
        // header: who you're talking to and what it's doing
        let top = 156.0;
        let bottom = H as f32 - 84.0; // above the SELECT label
        let mut floor = bottom;
        // a question waiting for you sits at the bottom, above the conversation
        if let Some(p) = c.pending.first() {
            let lines = wd::wrap(g, F::Med, size::CAPTION, &p.detail.replace('\n', " "), x1 - x0 - 48.0, 2);
            let ch = 92.0 + lines.len() as f32 * 34.0;
            let cy = bottom - ch;
            g.focus(x0, cy, x1 - x0, ch, 28.0);
            g.pill(x0, cy, x1 - x0, ch, 28.0, color::RAISED);
            let label = format!("Allow {}?", p.tool);
            g.text(F::Bold, size::BODY, &label, x0 + 24.0, cy + 44.0, ORANGE, Align::Left);
            if c.pending.len() > 1 {
                g.text(F::Med, size::CAPTION, &format!("1 of {}", c.pending.len()), x1 - 24.0, cy + 44.0, color::TEXT2, Align::Right);
            }
            for (i, l) in lines.iter().enumerate() {
                g.text(F::Med, size::CAPTION, l, x0 + 24.0, cy + 82.0 + i as f32 * 34.0, color::WHITE, Align::Left);
            }
            floor = cy - 18.0;
        }
        // the conversation, newest at the bottom
        let line_h = 40.0;
        let text_w = x1 - x0 - 44.0;
        let bubble_max = (x1 - x0) * 0.72;
        let mut y = floor + self.chat_scroll;
        if c.working && c.pending.is_empty() {
            g.glyph("sparkle", x0 + 14.0, y - 22.0, 24.0, ORANGE);
            g.text(F::Med, size::CAPTION, "Claude is working…", x0 + 44.0, y - 13.0, color::TEXT2, Align::Left);
            y -= 56.0;
        }
        let mut hidden_above = false;
        for (from_claude, text) in c.chat.iter().rev() {
            if y < top {
                hidden_above = true;
                break;
            }
            if *from_claude == saranpod_ui::claude::Who::Step {
                // a step: one quiet line, the way the terminal lists tool calls
                let t = g.fit(F::Med, size::CAPTION, text, text_w);
                let ly = y - 34.0;
                if ly >= top && y <= floor + 4.0 {
                    g.circle(x0 + 14.0, ly + 17.0, 4.0, color::TEXT3);
                    g.text(F::Med, size::CAPTION, &t, x0 + 44.0, ly + 26.0, color::TEXT2, Align::Left);
                }
                y -= 34.0 + 8.0;
                continue;
            }
            if *from_claude == saranpod_ui::claude::Who::Picture {
                // a picture Claude sent, its caption under it
                let (head, caption) = text.split_once('\n').unwrap_or((text, ""));
                let mut p = head.split(' ');
                let id = p.next().unwrap_or("");
                let mut side = || p.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0).max(1.0);
                let (w, h) = (side(), side());
                let k = (480.0 / w).min(360.0 / h);
                let (w, h) = ((w * k).round().max(1.0), (h * k).round().max(1.0));
                let lines = if caption.is_empty() { vec![] } else { wd::wrap(g, F::Med, size::CAPTION, caption, text_w, 3) };
                let py = (y - h - lines.len() as f32 * 34.0).round();
                let got = self.watcher.as_ref().and_then(|w| w.picture(id));
                if py < floor {
                    g.within(top - 8.0, floor + 4.0, |g| {
                        match &got {
                            Some(Some(img)) => g.image(img, x0 + 44.0, py, w, h, 20.0, 1.0),
                            _ => {
                                g.pill(x0 + 44.0, py, w, h, 20.0, color::FILL2);
                                let t = if got.is_some() { "Picture no longer there" } else { "Loading…" };
                                let t = g.fit(F::Med, size::CAPTION, t, w - 16.0);
                                g.text(F::Med, size::CAPTION, &t, x0 + 44.0 + w / 2.0, py + h / 2.0 + 9.0, color::TEXT2, Align::Center);
                            }
                        }
                        for (i, l) in lines.iter().enumerate() {
                            g.text(F::Med, size::CAPTION, l, x0 + 44.0, py + h + 32.0 + i as f32 * 34.0, color::TEXT2, Align::Left);
                        }
                    });
                }
                hidden_above |= py < top;
                y = py - 30.0;
                continue;
            }
            let clean = chat_plain(text);
            if *from_claude == saranpod_ui::claude::Who::Claude {
                let mut lines = Vec::new();
                for para in clean.split('\n') {
                    if para.trim().is_empty() {
                        lines.push(String::new());
                    } else {
                        lines.extend(wd::wrap(g, F::Med, size::BODY, para, text_w, 200));
                    }
                }
                let h = lines.len() as f32 * line_h;
                let mut ly = y - h;
                if ly + 8.0 >= top && ly < bottom {
                    g.glyph("sparkle", x0 + 14.0, ly + 14.0, 24.0, ORANGE);
                }
                for l in &lines {
                    if ly + 8.0 >= top && ly + line_h <= floor + 4.0 {
                        g.text(F::Med, size::BODY, l, x0 + 44.0, ly + 30.0, color::WHITE, Align::Left);
                    } else if ly + 8.0 < top {
                        hidden_above = true;
                    }
                    ly += line_h;
                }
                y -= h + 30.0;
            } else {
                let lines = wd::wrap(g, F::Med, size::BODY, &clean.replace('\n', " "), bubble_max - 44.0, 40);
                let w = lines.iter().map(|l| g.fonts.width(F::Med, size::BODY, l)).fold(0.0, f32::max) + 44.0;
                let h = lines.len() as f32 * line_h + 22.0;
                let bx = x1 - w;
                let by = y - h;
                if by >= top && by + h <= floor + 4.0 {
                    g.pill(bx, by, w, h, 24.0_f32.min(h / 2.0), ORANGE);
                    for (i, l) in lines.iter().enumerate() {
                        g.text(F::Med, size::BODY, l, bx + 22.0, by + 41.0 + i as f32 * line_h, color::WHITE, Align::Left);
                    }
                } else if by < top {
                    hidden_above = true;
                }
                y -= h + 30.0;
            }
        }
        // scrolled past the first line: stop at it
        if let Some(px) = under.filter(|_| !hidden_above && y > top + 1.0) {
            self.chat_scroll = (self.chat_scroll - (y - top)).max(0.0);
            g.px = px;
            return self.draw_chat(g, sys);
        }
        // empty and error states
        let note = if self.watcher.is_none() {
            Some("Add Claude in Settings › Accounts")
        } else if !c.reachable {
            Some("Can't reach the laptop")
        } else if c.chat.is_empty() {
            Some("Say hello: press A to write")
        } else {
            None
        };
        if let Some(n) = note {
            g.text(F::Semi, size::BODY, n, (x0 + x1) / 2.0, H as f32 / 2.0 + 20.0, color::TEXT2, Align::Center);
        }
        // the header on its own band, so the conversation slides under it
        g.rect(0.0, 0.0, W as f32, top - 8.0, color::SCRIM_BAR);
        wd::status(g, sys, 48.0, W as f32 - 48.0);
        g.circle(x0 + 26.0, 106.0, 26.0, ORANGE);
        g.glyph("sparkle", x0 + 26.0, 106.0, 28.0, color::WHITE);
        g.text(F::Bold, size::TITLE3, "Claude", x0 + 68.0, 98.0, color::WHITE, Align::Left);
        let (sub, sc) = if !c.reachable {
            ("Laptop away", color::TEXT2)
        } else if !c.pending.is_empty() {
            ("Needs your answer", ORANGE)
        } else if c.working {
            ("Working…", ORANGE)
        } else {
            ("On the laptop · ready", color::TEXT2)
        };
        g.text(F::Med, size::CAPTION, sub, x0 + 68.0, 130.0, sc, Align::Left);
        if hidden_above || self.chat_scroll > 0.0 {
            g.rect(x0, top - 8.0, x1 - x0, 1.0, color::FILL2);
        }
        // quick replies: a sheet over the bottom of the chat
        if let Some(q) = self.chat_quick {
            g.rect(0.0, 0.0, W as f32, H as f32, design::fade(color::BLACK, 0.5));
            let row = 64.0;
            let sh = QUICK.len() as f32 * row + 84.0;
            let (sx, sy, sw) = (x0, H as f32 - sh - 24.0, x1 - x0);
            g.shadow(sx, sy, sw, sh, 32.0, 2.0);
            g.glass(sx, sy, sw, sh, 32.0);
            g.text(F::Semi, size::CAPTION, "Quick reply", sx + 28.0, sy + 46.0, color::TEXT2, Align::Left);
            for (i, t) in QUICK.iter().enumerate() {
                let ry = sy + 66.0 + i as f32 * row;
                if i == q {
                    g.pill(sx + 12.0, ry, sw - 24.0, row - 6.0, 22.0, color::CLAUDE);
                }
                g.text(F::Semi, size::BODY, t, sx + 32.0, ry + 41.0, color::WHITE, Align::Left);
            }
            wd::rail_hints(g, &[], &[("B", "Close"), ("A", "Send")]);
            return;
        }
        // the dock: what each button does right now
        if let Some(kb) = &self.chat_kb {
            // the keyboard spells out its own buttons along its bottom: no dock while typing
            g.rect(0.0, 0.0, W as f32, H as f32, design::fade(color::BLACK, 0.5));
            kb.draw(g, ORANGE);
        } else if !c.pending.is_empty() {
            wd::rail_hints(g, &[("SELECT", "Usage")], &[("X", "Deny"), ("A", "Allow")]);
        } else {
            let sw = if self.approvals_on() { "Approving here" } else { "Approve here" };
            wd::rail_hints(g, &[("SELECT", "Usage"), ("Y", sw)], &[("B", "Close"), ("A", "Write"), ("X", "Quick")]);
        }
    }

    fn draw_claude(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
        const ORANGE: u32 = 0xffd97757;
        let c = self.claude();
        let sub = if self.watcher.is_none() {
            "Add Claude in Settings › Accounts".to_string()
        } else if !c.reachable {
            "Can't reach the laptop".into()
        } else if c.usage_at > 0 {
            format!("{} · usage from {}", c.host, rel_time(unix_now() - c.usage_at).to_lowercase())
        } else {
            format!("{} · usage shows after Claude replies", c.host)
        };
        Self::title(g, x + 16.0, y + 8.0, "sparkle", "Claude", &sub, ORANGE);
        // switch: answer Claude's questions from here
        let on = self.approvals_on();
        let (sx, sy) = (x + w - 300.0, y + 40.0);
        g.text(F::Semi, size::CAPTION, "Answer here", sx, sy + 26.0, 0xccffffff, Align::Left);
        g.pill(sx + 140.0, sy + 6.0, 56.0, 32.0, 16.0, if on { 0xff34c759 } else { 0x40ffffff });
        g.circle(if on { sx + 180.0 } else { sx + 156.0 }, sy + 22.0, 13.0, color::WHITE);
        g.text(F::Med, size::CAPTION, "Y", sx + 214.0, sy + 27.0, 0x80ffffff, Align::Left);
        // usage bars
        let (ux, uw) = (x + 32.0, w - 64.0);
        let mut uy = y + 120.0;
        for (label, v) in [("5-hour limit", c.five), ("Weekly limit", c.week)] {
            g.text(F::Semi, size::CAPTION, label, ux, uy + 20.0, color::WHITE, Align::Left);
            let right = match v {
                Some((p, at)) => format!("{p:.0}% · resets {}", clock_at(at)),
                None => "—".into(),
            };
            g.text(F::Med, size::CAPTION, &right, ux + uw, uy + 20.0, color::TEXT2, Align::Right);
            let frac = v.map(|(p, _)| p / 100.0).unwrap_or(0.0).clamp(0.0, 1.0);
            let col = if frac > 0.85 { color::RED } else if frac > 0.6 { color::ORANGE } else { ORANGE };
            g.pill(ux, uy + 34.0, uw, 10.0, 5.0, color::FILL2);
            if frac > 0.0 {
                g.pill(ux, uy + 34.0, (uw * frac).max(10.0), 10.0, 5.0, col);
            }
            uy += 70.0;
        }
        // questions waiting for an answer
        let top = y + 270.0;
        if c.pending.is_empty() {
            let msg = if on { "No questions from Claude right now" } else { "Turn on Answer here (Y) to approve from the Brick" };
            g.text(F::Semi, size::CAPTION, msg, x + w / 2.0, top + 120.0, color::TEXT2, Align::Center);
            return;
        }
        let mut cy = top;
        let first = self.sel.saturating_sub(1);
        for (i, p) in c.pending.iter().enumerate().skip(first) {
            if cy > y + h - 80.0 {
                break;
            }
            let sel = i == self.sel;
            let lines = wd::wrap(g, F::Med, size::BODY, &p.detail, uw - 48.0, if sel { 5 } else { 1 });
            let ch = (64.0 + lines.len() as f32 * 37.0 + 12.0).min(y + h - 16.0 - cy);
            if sel {
                g.focus(ux, cy, uw, ch, 22.0);
            }
            g.pill(ux, cy, uw, ch, 22.0, if sel { color::FILL } else { 0x14ffffff });
            let tw = g.fonts.width(F::Bold, size::CAPTION, &p.tool) + 24.0;
            g.pill(ux + 20.0, cy + 12.0, tw, 36.0, 18.0, ORANGE);
            g.text(F::Bold, size::CAPTION, &p.tool, ux + 20.0 + tw / 2.0, cy + 35.0, color::WHITE, Align::Center);
            g.text(F::Semi, size::CAPTION, &format!("in {}", p.project), ux + 32.0 + tw, cy + 35.0, 0xccffffff, Align::Left);
            g.text(F::Med, size::CAPTION, &rel_time(unix_now() - p.asked), ux + uw - 20.0, cy + 35.0, 0x80ffffff, Align::Right);
            for (k, l) in lines.iter().enumerate() {
                g.text(F::Med, size::BODY, l, ux + 22.0, cy + 84.0 + k as f32 * 37.0, color::WHITE, Align::Left);
            }
            cy += ch + 12.0;
        }
    }

    fn draw_tv(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, _h: f32) {
        let t = &self.tv;
        let name = if t.name.is_empty() { "TV Remote".to_string() } else { t.name.clone() };
        let sub = if t.status.is_empty() { "Connecting…".to_string() } else { t.status.clone() };
        Self::title(g, x + 16.0, y + 8.0, "tv", &name, &sub, if t.connected { green() } else { color::GRAY });
        let lit = |k: &str| self.flash.map(|(l, at)| l == k && at.elapsed() < Duration::from_millis(220)).unwrap_or(false);
        let key_bg = |on: bool| if on { 0xe6ffffff } else { color::FILL2 };
        let key_fg = |on: bool| if on { color::BG } else { color::WHITE };
        // D-pad ring with OK in the middle
        let (cx, cy, r) = (x + w * 0.27, y + 340.0, (w * 0.19).min(170.0)); // sized by the sheet
        g.circle(cx, cy, r, 0x1fffffff);
        for (k, dx, dy) in [("up", 0.0, -1.0), ("down", 0.0, 1.0), ("left", -1.0, 0.0), ("right", 1.0, 0.0)] {
            let (px, py) = (cx + dx * r * 0.68, cy + dy * r * 0.68);
            if lit(k) {
                g.circle(px, py, 40.0, 0x59ffffff);
            }
            g.arrow(px, py, 22.0, 0xe6ffffff, k);
        }
        g.circle(cx, cy, r * 0.42, key_bg(lit("ok")));
        g.text(F::Bold, size::BODY, "OK", cx, cy + 10.0, key_fg(lit("ok")), Align::Center);
        // buttons on the right
        let bx = x + w * 0.52;
        let step = ((x + w - 30.0 - bx) / 3.0).min(124.0);
        let rows: [[(&str, &str, &str); 3]; 2] = [
            [("back", "Back", "B"), ("home", "Home", "Y"), ("play", "Play", "X")],
            [("menu", "Menu", "START"), ("mute", "Mute", "SELECT"), ("", "", "")],
        ];
        for (ri, row) in rows.iter().enumerate() {
            for (ci, (k, label, btn)) in row.iter().enumerate() {
                if k.is_empty() {
                    continue;
                }
                let (px, py) = (bx + ci as f32 * step + step / 2.0, y + 200.0 + ri as f32 * 140.0);
                g.circle(px, py, 46.0, key_bg(lit(k)));
                let gl = match *k {
                    "home" => "apps",
                    "play" => "now",
                    "menu" => "sliders",
                    "mute" => "speaker",
                    _ => "",
                };
                if gl.is_empty() {
                    g.arrow(px, py, 24.0, key_fg(lit(k)), "left");
                } else {
                    g.glyph(gl, px, py, 30.0, key_fg(lit(k)));
                }
                g.text(F::Semi, size::CAPTION, label, px, py + 76.0, 0xccffffff, Align::Center);
                g.text(F::Med, size::CAPTION, btn, px, py + 98.0, 0x80ffffff, Align::Center);
            }
        }
        // volume rocker
        let (vx, vy, vw) = (bx + 10.0, y + 520.0, x + w - 40.0 - (bx + 10.0));
        g.pill(vx, vy, vw, 64.0, 32.0, color::FILL2);
        if lit("vol-") {
            g.pill(vx, vy, vw / 2.0, 64.0, 32.0, 0x59ffffff);
        }
        if lit("vol+") {
            g.pill(vx + vw / 2.0, vy, vw / 2.0, 64.0, 32.0, 0x59ffffff);
        }
        g.text(F::Bold, size::BODY, "−", vx + vw * 0.18, vy + 43.0, color::WHITE, Align::Center);
        g.text(F::Semi, size::CAPTION, "Volume  L1 / R1", vx + vw / 2.0, vy + 39.0, 0xccffffff, Align::Center);
        g.text(F::Bold, size::BODY, "+", vx + vw * 0.82, vy + 43.0, color::WHITE, Align::Center);
    }

    fn draw_memos(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
        let m = &self.memos;
        let sub = if m.loading && m.list.is_empty() {
            "Loading…".to_string()
        } else if let Some(p) = &m.posted {
            p.clone()
        } else {
            format!("{} recent notes", m.list.len())
        };
        Self::title(g, x + 16.0, y + 8.0, "memo", "Memos", &sub, color::ORANGE);
        if let Some(e) = m.error.as_ref().filter(|_| m.list.is_empty()) {
            let e = g.fit(F::Med, size::CAPTION, e, w - 80.0);
            g.text(F::Med, size::CAPTION, &e, x + w / 2.0, y + h / 2.0, color::RED, Align::Center);
            return;
        }
        // cards: the selected one is shown in full, the others as 2 lines
        let (cx, cw) = (x + 32.0, w - 64.0);
        let mut cy = y + 112.0;
        let bottom = y + h - 20.0;
        let now = unix_now();
        let first = self.sel.saturating_sub(1);
        for (i, memo) in m.list.iter().enumerate().skip(first) {
            if cy > bottom - 60.0 {
                break;
            }
            let on = i == self.sel;
            let max_lines = if on { 9 } else { 2 };
            let lines = wd::wrap(g, F::Med, size::BODY, &memo.content, cw - 48.0, max_lines);
            let ch = (40.0 + lines.len() as f32 * 37.0 + 14.0).min(bottom - cy);
            if on {
                g.focus(cx, cy, cw, ch, 22.0);
            }
            g.pill(cx, cy, cw, ch, 22.0, if on { color::FILL } else { 0x14ffffff });
            let when = rel_time(now - memo.created);
            g.text(F::Semi, size::CAPTION, &when, cx + 24.0, cy + 28.0, color::ORANGE, Align::Left);
            if memo.pinned {
                g.text(F::Semi, size::CAPTION, "Pinned", cx + cw - 24.0, cy + 28.0, color::TEXT2, Align::Right);
            }
            for (k, l) in lines.iter().enumerate() {
                let ly = cy + 70.0 + k as f32 * 37.0;
                if ly > cy + ch - 8.0 {
                    break;
                }
                g.text(F::Med, size::BODY, l, cx + 24.0, ly, color::WHITE, Align::Left);
            }
            cy += ch + 12.0;
        }
    }

    /// The widget tile for an app (Widgets page and Home).
    pub fn tile(&self, g: &mut Gfx, key: &str, x: f32, y: f32, _w: f32, h: f32) {
        if crate::stock::is_stock(key) {
            self.stock.tile(g, key, x, y, _w, h);
            return;
        }
        let pad = saranpod_ui::design::WPAD;
        match key {
            "water" => crate::water::draw(g, x, y, _w, h),
            "speed" => {
                let s = &self.speed;
                saranpod_ui::design::widget_head(g, x, y, _w, "bolt", "Speed", green());
                let v = if s.running { Some(s.live) } else { s.down };
                match v {
                    Some(n) => {
                        let num = if n >= 100.0 { format!("{n:.0}") } else { format!("{n:.1}") };
                        g.text(F::Bold, (h * 0.26).min(58.0), &num, x + pad, y + h * 0.62, color::WHITE, Align::Left);
                        g.text(F::Semi, size::CAPTION, "Mbps down", x + pad, y + h * 0.62 + 30.0, color::TEXT2, Align::Left);
                        let foot = match (s.up, s.ping) {
                            _ if s.running => s.phase.clone(),
                            (Some(u), Some(p)) => format!("↑ {u:.0} Mbps · {p:.0} ms"),
                            _ => String::new(),
                        };
                        g.text(F::Med, size::CAPTION, &foot, x + pad, y + h - 20.0, 0x80ffffff, Align::Left);
                    }
                    None => {
                        g.text(F::Semi, size::CAPTION, "Test your", x + pad, y + h * 0.58, 0xccffffff, Align::Left);
                        g.text(F::Semi, size::CAPTION, "internet", x + pad, y + h * 0.58 + 32.0, 0xccffffff, Align::Left);
                        g.text(F::Med, size::CAPTION, "A to open", x + pad, y + h - 20.0, 0x80ffffff, Align::Left);
                    }
                }
            }
            "memos" => {
                let m = &self.memos;
                saranpod_ui::design::widget_head(g, x, y, _w, "memo", "Memos", color::ORANGE);
                match m.list.first() {
                    Some(memo) => {
                        g.text(F::Semi, size::CAPTION, &rel_time(unix_now() - memo.created), x + _w - pad, y + pad + 22.0, color::TEXT2, Align::Right);
                        let lines = wd::wrap(g, F::Med, size::BODY, &memo.content, _w - 2.0 * pad, ((h - 110.0) / 37.0).max(1.0) as usize);
                        for (k, l) in lines.iter().enumerate() {
                            g.text(F::Med, size::BODY, l, x + pad, y + 96.0 + k as f32 * 37.0, 0xe6ffffff, Align::Left);
                        }
                    }
                    None => {
                        let t = if m.error.is_some() { "Not set up" } else { "Loading…" };
                        g.text(F::Semi, size::CAPTION, t, x + pad, y + h * 0.58, 0xccffffff, Align::Left);
                    }
                }
                g.text(F::Med, size::CAPTION, &format!("{} notes", m.list.len()), x + pad, y + h - 20.0, 0x80ffffff, Align::Left);
            }
            // what Claude is doing: a question for you first, else its work, else its last words;
            // how much of the 5 hours (and, wide, the week) is used along the bottom
            "claude" => {
                let c = &self.claude();
                saranpod_ui::design::widget_head(g, x, y, _w, "sparkle", "Claude", color::CLAUDE);
                let (bw, wide) = (_w - 2.0 * pad, _w > 400.0);
                let (title, say, tint) = self.claude_now();
                g.text(F::Bold, size::TITLE3, title, x + pad, y + 112.0, tint, Align::Left);
                let used: Vec<_> = [("5 hours", c.five), ("Week", c.week)].into_iter().take(if wide { 2 } else { 1 }).filter_map(|(n, v)| v.map(|v| (n, v.0))).collect();
                let room = h - 112.0 - 16.0 - if used.is_empty() { pad } else { 74.0 };
                for (k, l) in wd::wrap(g, F::Med, size::CAPTION, &say, bw, (room / 32.0).max(0.0) as usize).iter().enumerate() {
                    g.text(F::Med, size::CAPTION, l, x + pad, y + 148.0 + k as f32 * 32.0, color::TEXT_SOFT, Align::Left);
                }
                let uw = if wide { (bw - 28.0) / 2.0 } else { bw };
                for (k, (name, p)) in used.iter().enumerate() {
                    let (ux, uy) = (x + pad + k as f32 * (uw + 28.0), y + h - 42.0);
                    g.text(F::Med, size::CAPTION, name, ux, uy, color::TEXT2, Align::Left);
                    g.text(F::Bold, size::CAPTION, &format!("{p:.0}%"), ux + uw, uy, color::WHITE, Align::Right);
                    g.pill(ux, uy + 14.0, uw, 8.0, 4.0, color::FILL2);
                    let f = (p / 100.0).clamp(0.0, 1.0);
                    g.pill(ux, uy + 14.0, (uw * f).max(8.0), 8.0, 4.0, if *p >= 90.0 { color::RED } else { color::CLAUDE });
                }
            }
            "tv" => {
                let t = &self.tv;
                saranpod_ui::design::widget_head(g, x, y, _w, "remote", "TV Remote", if t.connected { green() } else { 0xff5e5ce6 });
                let name = if t.name.is_empty() { self.cfg.get("tv").map(|_| "Android TV".to_string()).unwrap_or("Not set up".into()) } else { t.name.clone() };
                // wide: the little d-pad on the right, the name beside it; narrow (a tall
                // half-width widget): the name across the top, the d-pad centred under it
                let narrow = _w < 300.0;
                let dr = if narrow { (_w * 0.3).min(h * 0.2).min(62.0) } else { (h * 0.3).min(62.0).min(_w * 0.2) };
                let room = if narrow { _w - 2.0 * pad } else { _w - 2.0 * pad - 2.0 * dr - 16.0 };
                let mut ns = 30.0;
                while ns > 20.0 && g.fonts.width(F::Bold, ns, &name) > room {
                    ns -= 2.0;
                }
                let name = g.fit(F::Bold, ns, &name, room);
                let ny = if narrow { y + pad + 74.0 } else { y + h * 0.56 };
                g.text(F::Bold, ns, &name, x + pad, ny, color::WHITE, Align::Left);
                let st = if t.connected { "Connected · A to open".to_string() } else if t.status.is_empty() { "A to open".into() } else { t.status.clone() };
                let st = g.fit(F::Med, size::CAPTION, &st, if narrow { _w - 2.0 * pad } else { _w - 2.0 * pad - 2.0 * dr - 16.0 });
                g.text(F::Med, size::CAPTION, &st, x + pad, y + h - 20.0, color::TEXT2, Align::Left);
                // little d-pad on the right
                let (dx, dy) = if narrow { (x + _w / 2.0, (ny + 16.0 + y + h - 44.0) / 2.0) } else { (x + _w - pad - dr - 6.0, y + h / 2.0 + 10.0) };
                g.circle(dx, dy, dr, 0x1fffffff);
                g.circle(dx, dy, dr * 0.39, color::FILL);
                let o = dr * 0.68;
                for d in ["up", "down", "left", "right"] {
                    let (ox, oy) = match d {
                        "up" => (0.0, -o),
                        "down" => (0.0, o),
                        "left" => (-o, 0.0),
                        _ => (o, 0.0),
                    };
                    g.arrow(dx + ox, dy + oy, 12.0, 0xb3ffffff, d);
                }
            }
            "lan" => {
                let l = &self.lan;
                saranpod_ui::design::widget_head(g, x, y, _w, "wifi", "Network", color::BLUE);
                if l.devices.is_empty() {
                    g.text(F::Semi, size::CAPTION, "See who's", x + pad, y + h * 0.58, 0xccffffff, Align::Left);
                    g.text(F::Semi, size::CAPTION, "on your Wi-Fi", x + pad, y + h * 0.58 + 28.0, 0xccffffff, Align::Left);
                } else {
                    g.text(F::Bold, (h * 0.3).min(66.0), &l.devices.len().to_string(), x + pad, y + h * 0.64, color::WHITE, Align::Left);
                    g.text(F::Semi, size::CAPTION, "devices", x + pad, y + h * 0.64 + 30.0, color::TEXT2, Align::Left);
                }
                let foot = if l.scanning { "Scanning…".to_string() } else { l.when.map(|t| format!("Scanned {}", ago(t))).unwrap_or("A to scan".into()) };
                g.text(F::Med, size::CAPTION, &foot, x + pad, y + h - 20.0, 0x80ffffff, Align::Left);
            }
            _ => {}
        }
    }
}

/// Local clock time of a unix timestamp: "4:10 pm", or "Mon 9:00 am" if not today.
fn clock_at(t: i64) -> String {
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let tt = t as libc::time_t;
        libc::localtime_r(&tt, &mut tm);
        let mut now: libc::tm = std::mem::zeroed();
        let n = unix_now() as libc::time_t;
        libc::localtime_r(&n, &mut now);
        let h12 = (tm.tm_hour + 11) % 12 + 1;
        let ap = if tm.tm_hour < 12 { "am" } else { "pm" };
        let time = format!("{h12}:{:02} {ap}", tm.tm_min);
        if tm.tm_yday == now.tm_yday && tm.tm_year == now.tm_year {
            time
        } else {
            const D: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
            format!("{} {time}", D[tm.tm_wday as usize % 7])
        }
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// "2026-12-10T08:18:51Z" → unix seconds.
fn parse_time(t: &str) -> i64 {
    let n = |a: usize, b: usize| t.get(a..b).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let (y, m, d) = (n(0, 4), n(5, 7), n(8, 10));
    // days from civil (Howard Hinnant)
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 86400 + n(11, 13) * 3600 + n(14, 16) * 60 + n(17, 19)
}

fn rel_time(s: i64) -> String {
    match s {
        i64::MIN..=59 => "Just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86399 => format!("{} h ago", s / 3600),
        86400..=604799 => format!("{} days ago", s / 86400),
        _ => format!("{} weeks ago", s / 604800),
    }
}

/// Memos moved its REST API from /api/v1/memos to /api/memos (version 26.10, Oct 2026): try
/// the new place, and the old one for servers older than that (404 there).
fn memos_try<T>(url: &str, f: impl Fn(String) -> Result<T, ureq::Error>) -> Result<T, ureq::Error> {
    let base = url.trim_end_matches('/');
    match f(format!("{base}/api/memos")) {
        Err(ureq::Error::Status(404 | 405, _)) => f(format!("{base}/api/v1/memos")),
        r => r,
    }
}

/// Posts a private memo; works with old and new Memos servers.
pub fn memos_post(url: &str, tok: &str, text: &str) -> Result<(), ureq::Error> {
    let body = serde_json::json!({ "content": text, "visibility": "PRIVATE" });
    memos_try(url, |u| ureq::post(&u).set("Authorization", &format!("Bearer {tok}")).timeout(Duration::from_secs(10)).send_json(body.clone())).map(|_| ())
}

pub fn memos_list(url: &str, tok: &str) -> Result<Vec<Memo>, String> {
    let get = |u: String| ureq::get(&format!("{u}?pageSize=20")).set("Authorization", &format!("Bearer {tok}")).timeout(Duration::from_secs(10)).call();
    let r = memos_try(url, get).map_err(|e| short_err(&e.to_string()))?;
    // an older server may answer the new address with its web page: then ask the old one
    let v: serde_json::Value = match r.into_json::<serde_json::Value>() {
        Ok(v) if v["memos"].is_array() => v,
        _ => get(format!("{}/api/v1/memos", url.trim_end_matches('/'))).map_err(|e| short_err(&e.to_string()))?.into_json().map_err(|e| e.to_string())?,
    };
    let list = v["memos"].as_array().cloned().unwrap_or_default();
    Ok(list
        .iter()
        .map(|m| Memo {
            content: m["content"].as_str().unwrap_or("").to_string(),
            created: parse_time(m["createTime"].as_str().unwrap_or("")),
            pinned: m["pinned"].as_bool().unwrap_or(false),
        })
        .collect())
}

fn ago(t: Instant) -> String {
    let s = t.elapsed().as_secs();
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        _ => format!("{} h ago", s / 3600),
    }
}

/// Pick an icon from a device's name.
fn device_glyph(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if n.contains("tv") || n.contains("chromecast") || n.contains("fire") {
        "tv"
    } else if n.contains("iphone") || n.contains("phone") || n.contains("galaxy") || n.contains("pixel") || n.contains("redmi") || n.contains("vivo") || n.contains("samsung") || n.starts_with("v2") || n.starts_with("sm-") {
        "phone"
    } else if n.contains("xps") || n.contains("laptop") || n.contains("mac") || n.contains("pc") || n.contains("desktop") {
        "laptop"
    } else if n.contains("kobo") || n.contains("kindle") {
        "book"
    } else if n.contains("server") || n.contains("hole") || n.contains("nas") || n.contains("pi") {
        "server"
    } else {
        "dot"
    }
}

// ---------------------------------------------------------------- speed test

fn mbps(bytes: usize, t: Duration) -> f32 {
    bytes as f32 * 8.0 / t.as_secs_f32().max(0.001) / 1e6
}

/// Endless zeros that stop after `secs` (or `max` bytes), reporting progress.
struct Upload {
    sent: usize,
    max: usize,
    start: Instant,
    secs: f32,
    last: Instant,
    tx: Sender<Msg>,
    s: Speed,
}

impl Read for Upload {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let el = self.start.elapsed();
        if el.as_secs_f32() > self.secs || self.sent >= self.max {
            return Ok(0);
        }
        let n = buf.len().min(64 * 1024).min(self.max - self.sent);
        buf[..n].fill(0);
        self.sent += n;
        if self.last.elapsed() > Duration::from_millis(200) {
            self.last = Instant::now();
            self.s.live = mbps(self.sent, el);
            self.s.progress = el.as_secs_f32() / self.secs;
            let _ = self.tx.send(Msg::Speed(self.s.clone()));
        }
        Ok(n)
    }
}

/// Download `url` for up to `secs`, reporting live speed. Returns Mbps.
fn download(tx: &Sender<Msg>, s: &mut Speed, url: &str, secs: f32) -> Result<f32, String> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(5)).timeout_read(Duration::from_secs(10)).build();
    let mut buf = vec![0u8; 64 * 1024];
    let (start, mut last, mut got) = (Instant::now(), Instant::now(), 0usize);
    // skip the first half-second (TCP slow start) when measuring
    let mut warm: Option<(Instant, usize)> = None;
    // keep fetching (the file may end before the time is up on a fast line)
    let mut rd: Box<dyn Read> = Box::new(std::io::empty());
    loop {
        let mut n = rd.read(&mut buf).map_err(|e| short_err(&e.to_string()))?;
        if n == 0 {
            if start.elapsed().as_secs_f32() > secs {
                break;
            }
            rd = agent.get(url).call().map_err(|e| short_err(&e.to_string()))?.into_reader();
            n = rd.read(&mut buf).map_err(|e| short_err(&e.to_string()))?;
            if n == 0 {
                break;
            }
        }
        got += n;
        let el = start.elapsed();
        if warm.is_none() && el > Duration::from_millis(500) {
            warm = Some((Instant::now(), got));
        }
        if last.elapsed() > Duration::from_millis(200) {
            last = Instant::now();
            s.live = match warm {
                Some((t, b)) if t.elapsed() > Duration::from_millis(200) => mbps(got - b, t.elapsed()),
                _ => mbps(got, el),
            };
            s.progress = el.as_secs_f32() / secs;
            let _ = tx.send(Msg::Speed(s.clone()));
        }
        if el.as_secs_f32() > secs {
            break;
        }
    }
    Ok(match warm {
        Some((t, b)) if t.elapsed() > Duration::from_millis(300) => mbps(got - b, t.elapsed()),
        _ => mbps(got, start.elapsed()),
    })
}

fn short_err(e: &str) -> String {
    e.split(':').last().unwrap_or(e).trim().chars().take(80).collect()
}

fn speed_test(tx: Sender<Msg>, lan_url: Option<String>) {
    let mut s = Speed { running: true, phase: "Ping".into(), ..Default::default() };
    let _ = tx.send(Msg::Speed(s.clone()));
    // ping: TCP connect time to the test server (no raw sockets needed)
    let addr: Option<SocketAddr> = ("speed.cloudflare.com", 443).to_socket_addrs().ok().and_then(|mut a| a.next());
    let Some(addr) = addr else {
        s.running = false;
        s.error = Some("No internet (can't find the test server)".into());
        let _ = tx.send(Msg::Speed(s));
        return;
    };
    let mut pings: Vec<f32> = (0..5)
        .filter_map(|_| {
            let t = Instant::now();
            TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok().map(|_| t.elapsed().as_secs_f32() * 1000.0)
        })
        .collect();
    pings.sort_by(|a, b| a.total_cmp(b));
    s.ping = pings.get(pings.len() / 2).copied();
    s.phase = "Download".into();
    let _ = tx.send(Msg::Speed(s.clone()));
    match download(&tx, &mut s, "https://speed.cloudflare.com/__down?bytes=50000000", 8.0) {
        Ok(m) => s.down = Some(m),
        Err(e) => s.error = Some(format!("Download: {e}")),
    }
    s.phase = "Upload".into();
    s.live = 0.0;
    s.progress = 0.0;
    let _ = tx.send(Msg::Speed(s.clone()));
    let up = Upload { sent: 0, max: 60_000_000, start: Instant::now(), secs: 6.0, last: Instant::now(), tx: tx.clone(), s: s.clone() };
    let start = Instant::now();
    let counter = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c2 = counter.clone();
    struct Counted<R: Read>(R, std::sync::Arc<std::sync::atomic::AtomicUsize>);
    impl<R: Read> Read for Counted<R> {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(b)?;
            self.1.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
            Ok(n)
        }
    }
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(5)).timeout(Duration::from_secs(20)).build();
    match agent.post("https://speed.cloudflare.com/__up").set("Content-Type", "application/octet-stream").send(Counted(up, c2)) {
        Ok(_) => s.up = Some(mbps(counter.load(std::sync::atomic::Ordering::Relaxed), start.elapsed())),
        Err(e) => s.error = Some(format!("Upload: {}", short_err(&e.to_string()))),
    }
    if let Some(u) = lan_url {
        s.phase = "Home network".into();
        s.live = 0.0;
        let _ = tx.send(Msg::Speed(s.clone()));
        match download(&tx, &mut s, &u, 5.0) {
            Ok(m) => s.lan = Some(m),
            Err(e) => s.error = Some(format!("Home network: {e}")),
        }
    }
    s.running = false;
    s.phase.clear();
    s.when = Some(Instant::now());
    let _ = tx.send(Msg::Speed(s));
}

// ---------------------------------------------------------------- LAN scan

/// This device's IPv4 address and netmask on wlan0.
fn my_net() -> Option<(Ipv4Addr, Ipv4Addr)> {
    unsafe {
        let mut ifs: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifs) != 0 {
            return None;
        }
        let mut cur = ifs;
        let mut out = None;
        while !cur.is_null() {
            let i = &*cur;
            if !i.ifa_addr.is_null() && (*i.ifa_addr).sa_family as i32 == libc::AF_INET && !i.ifa_netmask.is_null() {
                let name = std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy();
                if name != "lo" {
                    let a = &*(i.ifa_addr as *const libc::sockaddr_in);
                    let m = &*(i.ifa_netmask as *const libc::sockaddr_in);
                    out = Some((Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr)), Ipv4Addr::from(u32::from_be(m.sin_addr.s_addr))));
                    if name == "wlan0" {
                        break;
                    }
                }
            }
            cur = i.ifa_next;
        }
        libc::freeifaddrs(ifs);
        out
    }
}

/// Reverse DNS (the LAN's DNS server, e.g. Pi-hole, knows DHCP names).
fn host_name(ip: Ipv4Addr) -> String {
    unsafe {
        let mut sa: libc::sockaddr_in = std::mem::zeroed();
        sa.sin_family = libc::AF_INET as libc::sa_family_t;
        sa.sin_addr.s_addr = u32::from(ip).to_be();
        let mut host = [0 as libc::c_char; 256];
        let r = libc::getnameinfo(
            &sa as *const _ as *const libc::sockaddr,
            std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            host.as_mut_ptr(),
            host.len() as libc::socklen_t,
            std::ptr::null_mut(),
            0,
            libc::NI_NAMEREQD,
        );
        if r != 0 {
            return String::new();
        }
        let n = std::ffi::CStr::from_ptr(host.as_ptr()).to_string_lossy().to_string();
        let n = n.trim_end_matches('.').to_string();
        let short = n.split('.').next().unwrap_or(&n).to_string();
        if short == "pi" && n.contains("hole") { "Pi-hole".into() } else { short }
    }
}

fn default_gateway() -> Option<Ipv4Addr> {
    let t = std::fs::read_to_string("/proc/net/route").ok()?;
    t.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() > 2 && f[1] == "00000000").then(|| u32::from_str_radix(f[2], 16).ok()).flatten().map(|g| Ipv4Addr::from(u32::from_be(g)))
    })
}

fn lan_scan(tx: Sender<Msg>) {
    let mut l = Lan { scanning: true, ..Default::default() };
    let Some((me, mask)) = my_net() else {
        l.scanning = false;
        l.error = Some("Not connected to Wi-Fi".into());
        let _ = tx.send(Msg::Lan(l));
        return;
    };
    let (base, m) = (u32::from(me) & u32::from(mask), u32::from(mask));
    let hosts = (!m).min(1023); // at most a /22
    let sock = UdpSocket::bind("0.0.0.0:0").ok();
    // two passes of a tiny UDP packet to every address: the kernel ARPs for each one,
    // and every device that's awake answers ARP (even with a firewall)
    for pass in 0..2 {
        for h in 1..hosts {
            if let Some(s) = &sock {
                let _ = s.send_to(&[0], (Ipv4Addr::from(base | h), 9));
            }
            if h % 32 == 0 {
                l.progress = (pass as f32 * 0.4) + 0.4 * h as f32 / hosts as f32;
                let _ = tx.send(Msg::Lan(l.clone()));
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        std::thread::sleep(Duration::from_millis(1200));
    }
    l.progress = 0.85;
    let _ = tx.send(Msg::Lan(l.clone()));
    let arp = std::fs::read_to_string("/proc/net/arp").unwrap_or_default();
    let gw = default_gateway();
    let mut devs: Vec<Device> = arp
        .lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 6 || f[2] != "0x2" || f[3] == "00:00:00:00:00:00" {
                return None;
            }
            let ip: Ipv4Addr = f[0].parse().ok()?;
            (u32::from(ip) & m == base).then(|| Device { ip, mac: f[3].to_string(), name: String::new(), me: false, router: Some(ip) == gw })
        })
        .collect();
    let my_mac = std::fs::read_to_string("/sys/class/net/wlan0/address").unwrap_or_default().trim().to_string();
    devs.push(Device { ip: me, mac: my_mac, name: String::new(), me: true, router: false });
    // names, a few lookups at a time
    let ips: Vec<Ipv4Addr> = devs.iter().map(|d| d.ip).collect();
    let names: Vec<String> = std::thread::scope(|sc| {
        let hs: Vec<_> = ips.chunks(6).map(|ch| sc.spawn(move || ch.iter().map(|ip| host_name(*ip)).collect::<Vec<_>>())).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    for (d, n) in devs.iter_mut().zip(names) {
        d.name = n;
    }
    devs.sort_by_key(|d| (!d.me, !d.router, u32::from(d.ip)));
    l.devices = devs;
    l.scanning = false;
    l.progress = 1.0;
    l.when = Some(Instant::now());
    let _ = tx.send(Msg::Lan(l));
}

// ---------------------------------------------------------------- TV remote

fn tv_worker(addr: String, tx: Sender<Msg>, keys: Receiver<u32>) {
    let mut t = Tv::default();
    let host = addr.rsplit_once(':').map(|(h, _)| h.to_string()).unwrap_or(addr.clone());
    t.name = host.parse::<Ipv4Addr>().ok().map(host_name).filter(|n| !n.is_empty()).unwrap_or_default();
    t.status = "Setting up the remote…".into();
    let _ = tx.send(Msg::Tv(t.clone()));
    let key = match adb::load_or_make_key() {
        Ok(k) => k,
        Err(e) => {
            t.status = format!("Key error: {e}");
            let _ = tx.send(Msg::Tv(t));
            return;
        }
    };
    loop {
        t.status = "Connecting…".into();
        t.connected = false;
        let _ = tx.send(Msg::Tv(t.clone()));
        let tx2 = tx.clone();
        let t2 = t.clone();
        let res = adb::Shell::connect(&addr, &key, move || {
            let mut a = t2.clone();
            a.asking = true;
            a.status = "On the TV: allow USB debugging (tick Always allow)".into();
            let _ = tx2.send(Msg::Tv(a));
        });
        match res {
            Ok(mut sh) => {
                t.connected = true;
                t.asking = false;
                t.status = "Connected".into();
                let _ = tx.send(Msg::Tv(t.clone()));
                loop {
                    match keys.recv_timeout(Duration::from_secs(15)) {
                        Ok(code) => {
                            // send everything that's queued in one go
                            let mut line = format!("input keyevent {code}");
                            while let Ok(c) = keys.try_recv() {
                                line.push_str(&format!("; input keyevent {c}"));
                            }
                            line.push('\n');
                            if let Err(e) = sh.run(&line) {
                                t.status = format!("Lost the TV ({e})");
                                break;
                            }
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => sh.drain(),
                        Err(_) => return, // app closed
                    }
                }
            }
            Err(e) => {
                t.status = e;
                t.asking = false;
                let _ = tx.send(Msg::Tv(t.clone()));
                // try again in a bit (or right away when a key is pressed)
                match keys.recv_timeout(Duration::from_secs(8)) {
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                    _ => {}
                }
            }
        }
    }
}


/// Claude's markdown as plain text for the small screen.
fn chat_plain(t: &str) -> String {
    let mut out = Vec::new();
    for l in t.lines() {
        let l = l.trim_end();
        let lead = l.trim_start();
        let l = if let Some(r) = lead.strip_prefix("- ").or_else(|| lead.strip_prefix("* ")) {
            format!("• {r}")
        } else if lead.starts_with('#') {
            lead.trim_start_matches('#').trim().to_string()
        } else if lead.starts_with("```") {
            continue;
        } else {
            l.to_string()
        };
        out.push(l.replace("**", "").replace('`', ""));
    }
    out.join("\n")
}

/// Quick replies in the Claude chat (X): the answers you give most, without typing.
const QUICK: [&str; 6] = ["Yes, go ahead", "No, stop", "Looks good", "Explain it simply", "What's left to do?", "Show me a screenshot"];
