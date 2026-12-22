//! Spotlight: one search for the whole Brick (X on Home). As you type it finds apps and
//! consoles, Settings pages, your music library (songs, albums, artists, from Saran Music's
//! service), today's panchang, sums worked out on the spot, and a few actions.
//! The keyboard sits along the bottom; L1/R1 choose a result, START opens it, SELECT hides
//! the keyboard to see more results.
use crate::{App, AppEntry, B_A, B_B, B_L1, B_MENU, B_R1, B_SELECT, B_START, B_X, B_Y};
use saranpod_ui::gfx::{Align, F, Gfx, H, W};
use saranpod_ui::ipc;
use saranpod_ui::keyboard::{Kb, Keyboard};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What a result does.
#[derive(Clone)]
pub enum Go {
    /// A library entry ("app:clockapp", "sys:GBA", a pak's launch.sh)
    App(String),
    Setting(&'static str),
    /// play these songs from this one
    Songs(Vec<Value>, usize),
    /// play an album's or an artist's songs ("album" / "artist", id)
    List(&'static str, String),
    Saran(&'static str), // a Saran app by key (Panchang, Calculator…)
    HomeMode,
    ControlCentre,
    NowPlaying,
    ShuffleAll,
}

#[derive(Clone)]
pub enum Icon {
    App(String), // the library entry, drawn as its own icon
    Glyph(&'static str, u32),
    Text(String, u32),
}

#[derive(Clone)]
pub struct Hit {
    pub section: &'static str,
    pub title: String,
    pub sub: String,
    pub icon: Icon,
    pub go: Go,
    score: i32,
}

/// Settings pages and the words that find them.
const SETTINGS: [(&str, &str, &str, u32); 14] = [
    ("Wi-Fi", "wifi wireless network internet hotspot", "wifi", 0xff0a84ff),
    ("Bluetooth", "bluetooth speaker headphones earbuds pair", "bluetooth", 0xff0a84ff),
    ("Sound", "sound volume audio output speaker headphones", "speaker", 0xffff375f),
    ("Display", "display brightness screen dim", "sun", 0xff5e5ce6),
    ("Appearance", "appearance look theme dark accent colour color font text size wallpaper liquid glass noir shape", "palette", 0xff48484a),
    ("Home Screen", "home screen dock widgets pins", "apps", 0xffff9f0a),
    ("Music", "music navidrome server quality lossless now playing style lyrics", "playlist", 0xffff2d55),
    ("Battery", "battery charge charging power saving", "bolt", 0xff30d158),
    ("Apps", "apps weather place memos notes tv claude calculator units", "apps", 0xffff9f0a),
    ("Accounts", "accounts login password", "artist", 0xff5856d6),
    ("Sharing", "sharing adb ssh files computer", "laptop", 0xff0a84ff),
    ("General", "general time date clock zone 12 hour 24 hour", "gear", 0xff8e8e93),
    ("System", "system restart update logs storage memory", "sliders", 0xff636366),
    ("About", "about version software licence credits", "info", 0xff8e8e93),
];

pub struct Spot {
    kb: Keyboard,
    keys: bool, // the keyboard is showing (SELECT hides it)
    pub sel: usize,
    hits: Vec<Hit>,
    query: String,
    apps: Vec<AppEntry>,
    music: Arc<Mutex<Option<(String, Value)>>>, // (query, answer)
    music_for: String,                          // the query the music results are for
    asked: String,                              // the query last sent to the service
    typed: Instant,
    bg: Option<tiny_skia::Pixmap>, // the screen behind, blurred (taken on the first frame)
}

impl Spot {
    pub fn new(apps: Vec<AppEntry>) -> Spot {
        let mut s = Spot {
            kb: Keyboard::new("Search", "", 60).plain(),
            keys: true,
            sel: 0,
            hits: vec![],
            query: String::new(),
            apps,
            music: Arc::new(Mutex::new(None)),
            music_for: String::new(),
            asked: String::new(),
            typed: Instant::now(),
            bg: None,
        };
        s.refresh();
        s
    }

    /// Type this (the test hook "spot:<words>", "_" for spaces).
    pub fn set_query(&mut self, q: &str) {
        self.kb = Keyboard::new("Search", q, 60).plain();
        self.refresh();
    }

    /// Still waiting on the music library (the screen keeps redrawing).
    pub fn busy(&self) -> bool {
        self.query.chars().count() >= 2 && self.music_for != self.query
    }

    /// Called every frame: asks the music service once typing pauses, and takes its answer.
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        let q = self.query.trim().to_string();
        if q.chars().count() >= 2 && q != self.asked && self.typed.elapsed() > Duration::from_millis(350) {
            self.asked = q.clone();
            let slot = self.music.clone();
            std::thread::spawn(move || {
                start_music();
                let v = ipc::request_wait(&json!({"cmd": "search", "q": q}), 12000).unwrap_or(Value::Null);
                *slot.lock().unwrap() = Some((q, v));
            });
        }
        let got = self.music.lock().unwrap().take();
        if let Some((q, v)) = got {
            if q == self.query.trim() {
                self.music_for = self.query.clone();
                self.build(Some(&v));
                changed = true;
            }
        }
        changed
    }

    fn refresh(&mut self) {
        self.query = self.kb.text.clone();
        self.typed = Instant::now();
        self.sel = 0;
        self.build(None);
    }

    fn build(&mut self, music: Option<&Value>) {
        let q = self.query.trim().to_lowercase();
        let mut hits: Vec<Hit> = vec![];
        if q.is_empty() {
            // suggestions: the most used things
            for (name, cmd) in self.apps.iter().filter(|a| a.1.starts_with("app:")).take(6) {
                hits.push(Hit { section: "Suggestions", title: name.clone(), sub: "Saran".into(), icon: Icon::App(cmd.clone()), go: Go::App(cmd.clone()), score: 0 });
            }
            hits.push(Hit { section: "Suggestions", title: "Shuffle all songs".into(), sub: "Music".into(), icon: Icon::Glyph("shuffle", 0xffff2d55), go: Go::ShuffleAll, score: 0 });
            self.hits = hits;
            return;
        }
        // sums: "12*7", "1500/3", "18% of 2400"
        if let Some(v) = calc(&q) {
            hits.push(Hit { section: "Calculator", title: format!("= {}", num(v)), sub: self.query.trim().to_string(), icon: Icon::Text("=".into(), 0xffff9f0a), go: Go::Saran("calc"), score: 100 });
        }
        // apps and consoles
        for (name, cmd) in &self.apps {
            let sc = score(&name.to_lowercase(), &q);
            if sc > 0 {
                let sub = if cmd.starts_with("app:") { "Saran" } else if cmd.starts_with("sys:") { "Games" } else { "App" };
                hits.push(Hit { section: "Apps", title: name.clone(), sub: sub.into(), icon: Icon::App(cmd.clone()), go: Go::App(cmd.clone()), score: 50 + sc });
            }
        }
        // today's panchang
        hits.extend(panchang(&q));
        // Settings
        for (name, words, glyph, colour) in SETTINGS {
            let sc = score(&name.to_lowercase(), &q).max(words.split(' ').map(|w| score(w, &q)).max().unwrap_or(0) - 1);
            if sc > 0 {
                hits.push(Hit { section: "Settings", title: name.into(), sub: "Settings".into(), icon: Icon::Glyph(glyph, colour), go: Go::Setting(name), score: 30 + sc });
            }
        }
        // actions
        let acts: [(&str, &str, &str, u32, Go); 4] = [
            ("Home mode", "home mode speak voice announcements", "house", 0xff30d158, Go::HomeMode),
            ("Control Centre", "control centre center toggles", "sliders", 0xff636366, Go::ControlCentre),
            ("Now Playing", "now playing music song", "now", 0xffff2d55, Go::NowPlaying),
            ("Shuffle all songs", "shuffle random all songs music", "shuffle", 0xffff2d55, Go::ShuffleAll),
        ];
        for (name, words, glyph, colour, go) in acts {
            let sc = score(&name.to_lowercase(), &q).max(words.split(' ').map(|w| score(w, &q)).max().unwrap_or(0) - 1);
            if sc > 0 {
                hits.push(Hit { section: "Actions", title: name.into(), sub: "Saran".into(), icon: Icon::Glyph(glyph, colour), go, score: 20 + sc });
            }
        }
        // the music library
        if let Some(v) = music {
            let songs: Vec<Value> = v["songs"].as_array().cloned().unwrap_or_default();
            for (i, s) in songs.iter().enumerate() {
                let sub = [s["artist"].as_str().unwrap_or(""), s["album"].as_str().unwrap_or("")].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
                let sc = score(&s["title"].as_str().unwrap_or("").to_lowercase(), &q);
                hits.push(Hit { section: "Songs", title: s["title"].as_str().unwrap_or("").into(), sub, icon: Icon::Glyph("note", 0xffff2d55), go: Go::Songs(songs.clone(), i), score: 10 + sc });
            }
            for a in v["albums"].as_array().into_iter().flatten() {
                let sc = score(&a["title"].as_str().unwrap_or("").to_lowercase(), &q);
                hits.push(Hit { section: "Albums", title: a["title"].as_str().unwrap_or("").into(), sub: a["sub"].as_str().unwrap_or("").into(), icon: Icon::Glyph("album", 0xffbf5af2), go: Go::List("album", a["id"].as_str().unwrap_or("").into()), score: 8 + sc });
            }
            for a in v["artists"].as_array().into_iter().flatten() {
                let sc = score(&a["title"].as_str().unwrap_or("").to_lowercase(), &q);
                hits.push(Hit { section: "Artists", title: a["title"].as_str().unwrap_or("").into(), sub: a["sub"].as_str().unwrap_or("").into(), icon: Icon::Glyph("artist", 0xff5e5ce6), go: Go::List("artist", a["id"].as_str().unwrap_or("").into()), score: 9 + sc });
            }
        }
        // the best match goes first as the Top Hit; the rest keep their sections in order
        let order = ["Calculator", "Apps", "Panchang", "Settings", "Actions", "Songs", "Albums", "Artists"];
        let best = hits.iter().enumerate().max_by_key(|(_, h)| h.score).map(|(i, _)| i);
        let mut top = best.map(|i| hits.remove(i));
        hits.sort_by_key(|h| (order.iter().position(|s| *s == h.section).unwrap_or(9), -h.score));
        if let Some(t) = top.as_mut() {
            t.section = "Top Hit";
        }
        self.hits = top.into_iter().chain(hits).collect();
        self.sel = self.sel.min(self.hits.len().saturating_sub(1));
    }

    /// A button. Some(go) when a result was chosen; None otherwise. `close` is set when
    /// Spotlight should close.
    pub fn button(&mut self, b: u8, close: &mut bool) -> Option<Go> {
        let n = self.hits.len();
        if !self.keys {
            match b {
                B_A | B_START => return self.hits.get(self.sel).map(|h| h.go.clone()),
                B_B | B_SELECT => self.keys = true,
                B_MENU => *close = true,
                B_L1 => self.sel = self.sel.saturating_sub(1),
                B_R1 if n > 0 => self.sel = (self.sel + 1).min(n - 1),
                _ => {}
            }
            return None;
        }
        let before = self.kb.text.clone();
        match b {
            B_A => {
                if let Kb::Done(_) = self.kb.press() {
                    return self.hits.get(self.sel).map(|h| h.go.clone());
                }
            }
            B_START => return self.hits.get(self.sel).map(|h| h.go.clone()),
            B_B => {
                if self.kb.text.is_empty() {
                    *close = true;
                } else {
                    self.kb.backspace();
                }
            }
            B_X => self.kb.space(),
            B_Y => self.kb.shift(),
            B_L1 => self.sel = self.sel.saturating_sub(1),
            B_R1 if n > 0 => self.sel = (self.sel + 1).min(n - 1),
            B_SELECT if n > 0 => self.keys = false,
            B_MENU => *close = true,
            _ => {}
        }
        if self.kb.text != before {
            self.refresh();
        }
        None
    }

    pub fn hat(&mut self, dx: i32, dy: i32) {
        if self.keys {
            self.kb.hat(dx, dy);
        } else if dy != 0 && !self.hits.is_empty() {
            self.sel = (self.sel as i32 + dy).clamp(0, self.hits.len() as i32 - 1) as usize;
        }
    }
}

/// Start Saran Music's background service if it isn't running (it answers the search).
fn start_music() {
    if ipc::running() {
        return;
    }
    use std::os::unix::process::CommandExt;
    const DIR: &str = "/usr/saranpod/SaranPod Music.pak";
    let mut c = std::process::Command::new(format!("{DIR}/saranpod-music"));
    c.arg("--service").current_dir(DIR);
    for v in ["SDL_HQ_SCALER", "SDL_ROTATION", "SDL_BLITTER_DISABLED"] {
        c.env_remove(v);
    }
    // its own session, so it outlives Home (an app opening closes Home)
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    if let Ok(mut child) = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        std::thread::spawn(move || child.wait());
    }
    for _ in 0..30 {
        if ipc::running() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ---------------------------------------------------------------- matching

/// How well `name` matches `q`: 0 none, 1 inside a word, 2 a word starts with it, 3 the
/// name starts with it, 4 exactly.
fn score(name: &str, q: &str) -> i32 {
    if q.is_empty() {
        return 0;
    }
    if name == q {
        4
    } else if name.starts_with(q) {
        3
    } else if name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(q)) {
        2
    } else if q.chars().count() >= 3 && name.contains(q) {
        1
    } else {
        0
    }
}

/// "12*7", "2(3+4)", "1,500 / 3", "18% of 2400", "2^10". None if it isn't a sum.
fn calc(q: &str) -> Option<f64> {
    let s = q.replace(" of ", "*").replace(',', "").replace('x', "*").replace('×', "*").replace('÷', "/");
    if !s.chars().any(|c| "+-*/^%(".contains(c)) || !s.chars().all(|c| c.is_ascii_digit() || " .+-*/^%()".contains(c)) {
        return None;
    }
    let t: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    let mut i = 0;
    let v = expr(&t, &mut i)?;
    (i == t.len() && v.is_finite()).then_some(v)
}

fn expr(t: &[char], i: &mut usize) -> Option<f64> {
    let mut v = term(t, i)?;
    while *i < t.len() && (t[*i] == '+' || t[*i] == '-') {
        let op = t[*i];
        *i += 1;
        let r = term(t, i)?;
        v = if op == '+' { v + r } else { v - r };
    }
    Some(v)
}

fn term(t: &[char], i: &mut usize) -> Option<f64> {
    let mut v = power(t, i)?;
    loop {
        if *i < t.len() && (t[*i] == '*' || t[*i] == '/') {
            let op = t[*i];
            *i += 1;
            let r = power(t, i)?;
            v = if op == '*' { v * r } else { v / r };
        } else if *i < t.len() && t[*i] == '(' {
            v *= power(t, i)?; // 2(3+4)
        } else {
            return Some(v);
        }
    }
}

fn power(t: &[char], i: &mut usize) -> Option<f64> {
    let b = unary(t, i)?;
    if *i < t.len() && t[*i] == '^' {
        *i += 1;
        return Some(b.powf(power(t, i)?));
    }
    Some(b)
}

fn unary(t: &[char], i: &mut usize) -> Option<f64> {
    if *i < t.len() && t[*i] == '-' {
        *i += 1;
        return Some(-unary(t, i)?);
    }
    let mut v = if *i < t.len() && t[*i] == '(' {
        *i += 1;
        let v = expr(t, i)?;
        if *i >= t.len() || t[*i] != ')' {
            return None;
        }
        *i += 1;
        v
    } else {
        let s = *i;
        while *i < t.len() && (t[*i].is_ascii_digit() || t[*i] == '.') {
            *i += 1;
        }
        t[s..*i].iter().collect::<String>().parse().ok()?
    };
    if *i < t.len() && t[*i] == '%' {
        *i += 1;
        v /= 100.0;
    }
    Some(v)
}

fn num(v: f64) -> String {
    if v.fract().abs() < 1e-9 && v.abs() < 1e15 {
        let s = format!("{}", v.round() as i64);
        // 1,234,567
        let (neg, d) = s.strip_prefix('-').map(|d| (true, d)).unwrap_or((false, s.as_str()));
        let mut out = String::new();
        for (k, c) in d.chars().enumerate() {
            if k > 0 && (d.len() - k) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        if neg { format!("-{out}") } else { out }
    } else {
        format!("{:.6}", v).trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Today's panchang, for words like "tithi", "rahu", "nakshatra", "sunrise".
fn panchang(q: &str) -> Vec<Hit> {
    const KEYS: [&str; 10] = ["tithi", "nakshatra", "yoga", "karana", "rahu", "panchang", "sunrise", "sunset", "paksha", "masa"];
    if q.chars().count() < 3 || !KEYS.iter().any(|k| k.starts_with(q) || q.starts_with(k)) {
        return vec![];
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let off = crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0);
    let place = std::fs::read_to_string(saranpod_ui::conf::cache(saranpod_ui::conf::PLACE)).ok().and_then(|t| {
        let c = t.lines().find_map(|l| l.strip_prefix("coords="))?.to_string();
        let (a, b) = c.split_once(',')?;
        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    });
    let d = crate::panchang::compute(now, off, place);
    let at = |t: i64| {
        let l = t + off;
        let (h, m) = ((l / 3600).rem_euclid(24), (l / 60).rem_euclid(60));
        if !saranpod_ui::ampm().is_empty() {
            format!("{}:{:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, m, if h < 12 { "AM" } else { "PM" })
        } else {
            format!("{h:02}:{m:02}")
        }
    };
    let mut rows: Vec<(String, String)> = vec![
        ("Tithi".into(), format!("{} · {}, until {}", d.tithi.0, d.paksha.replace(" Paksha", ""), at(d.tithi.1))),
        ("Nakshatra".into(), format!("{}, until {}", d.nakshatra.0, at(d.nakshatra.1))),
        ("Yoga".into(), format!("{}, until {}", d.yoga.0, at(d.yoga.1))),
        ("Karana".into(), format!("{}, until {}", d.karana.0, at(d.karana.1))),
    ];
    if let Some((r, s)) = d.sun {
        rows.push(("Sunrise".into(), format!("{} · sunset {}", at(r), at(s))));
    }
    if let Some(k) = d.kalam.iter().find(|k| k.0.to_lowercase().contains("rahu")) {
        rows.push(("Rahu Kalam".into(), format!("{} to {}", at(k.1), at(k.2))));
    }
    let want = |name: &str| {
        let n = name.to_lowercase();
        q.starts_with("panch") || n.starts_with(q) || q.starts_with(&n[..n.len().min(4)]) || (q.starts_with("sun") && n == "sunrise") || (q.starts_with("paksha") && n == "tithi") || (q.starts_with("masa") && n == "tithi")
    };
    rows.into_iter()
        .filter(|(n, _)| want(n))
        .map(|(n, v)| Hit { section: "Panchang", title: v, sub: n, icon: Icon::Glyph("moon", 0xffff9f0a), go: Go::Saran("panchang"), score: 60 })
        .collect()
}

// ---------------------------------------------------------------- drawing

pub fn draw(g: &mut Gfx, app: &mut App) {
    let accent = app.theme.accent;
    // the screen behind, frosted: a quarter-size copy, blurred, drawn back full size
    if let Some(sp) = app.spot.as_mut().filter(|s| s.bg.is_none()) {
        if let Some(mut small) = tiny_skia::Pixmap::new(W / 4, H / 4) {
            small.draw_pixmap(0, 0, g.px.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_scale(0.25, 0.25), None);
            saranpod_ui::gfx::blur(&mut small, 5);
            sp.bg = Some(small);
        }
    }
    let Some(sp) = app.spot.as_ref() else { return };
    let (hits, sel, keys, query, busy) = (sp.hits.clone(), sp.sel, sp.keys, sp.query.clone(), sp.busy());
    let caret = sp.kb.caret();
    match sp.bg.as_ref() {
        Some(bg) => {
            g.image(bg, 0.0, 0.0, W as f32, H as f32, 0.0, 1.0);
            g.rect(0.0, 0.0, W as f32, H as f32, 0xa60b0b0d);
        }
        None => g.rect(0.0, 0.0, W as f32, H as f32, 0xe60b0b0d),
    }
    // the search bar
    let (bx, by, bw, bh) = (40.0f32, 26.0f32, W as f32 - 80.0, 74.0f32);
    g.glass(bx, by, bw, bh, bh / 2.0);
    g.glyph("search", bx + 44.0, by + bh / 2.0, 30.0, 0xccffffff);
    if query.is_empty() {
        g.text(F::Med, 30.0, "Search apps, settings, music and more", bx + 84.0, by + 49.0, 0x80ffffff, Align::Left);
    } else {
        let t = g.fit(F::Semi, 32.0, &query, bw - 200.0);
        g.text(F::Semi, 32.0, &t, bx + 84.0, by + 50.0, 0xffffffff, Align::Left);
    }
    if keys {
        let before: String = query.chars().take(caret).collect();
        let cx = bx + 85.0 + g.fonts.width(F::Semi, 32.0, &before).min(bw - 200.0);
        if sp_blink() {
            g.rect(cx, by + 18.0, 3.0, 40.0, accent);
        }
    }
    if busy {
        g.text(F::Med, 20.0, "Searching music…", bx + bw - 30.0, by + 46.0, 0x80ffffff, Align::Right);
    }
    // the results
    let top = by + bh + 16.0;
    let bottom = if keys { H as f32 - 324.0 - 12.0 } else { H as f32 - 64.0 };
    let rh = 62.0f32;
    let rows = ((bottom - top) / rh).floor().max(1.0) as usize;
    let first = sel.saturating_sub(rows.saturating_sub(2)).min(hits.len().saturating_sub(rows));
    if hits.is_empty() {
        let msg = if busy { "Searching…" } else { "No results" };
        g.text(F::Semi, 28.0, msg, W as f32 / 2.0, top + (bottom - top) / 2.0, 0x99ffffff, Align::Center);
    }
    let mut last_section = "";
    for (k, h) in hits.iter().enumerate().skip(first).take(rows) {
        let y = top + (k - first) as f32 * rh;
        let on = k == sel;
        if on {
            g.pill(bx, y, bw, rh - 4.0, 18.0, (accent & 0x00ffffff) | 0xcc000000);
        }
        // the icon
        let (ix, iy, is) = (bx + 14.0, y + 7.0, 44.0f32);
        match &h.icon {
            Icon::App(cmd) => match (cmd.strip_prefix("sys:"), cmd.strip_prefix("app:")) {
                (Some(f), _) => crate::draw_app_icon(g, app, "sys", f, ix, iy, is),
                (_, Some(k)) => crate::draw_app_icon(g, app, "stock", k, ix, iy, is),
                _ => crate::draw_app_icon(g, app, "app", &crate::pak_name(cmd), ix, iy, is),
            },
            Icon::Glyph(name, c) => {
                g.pill(ix, iy, is, is, 11.0, *c);
                if *name == "note" {
                    g.note(ix + is / 2.0, iy + is / 2.0, 24.0, 0xffffffff);
                } else {
                    g.glyph(name, ix + is / 2.0, iy + is / 2.0, 26.0, 0xffffffff);
                }
            }
            Icon::Text(t, c) => {
                g.pill(ix, iy, is, is, 11.0, *c);
                g.text(F::Bold, 28.0, t, ix + is / 2.0, iy + is / 2.0 + 10.0, 0xffffffff, Align::Center);
            }
        }
        let tw = bw - 120.0 - 170.0;
        let t = g.fit(F::Semi, 25.0, &unent(&h.title), tw);
        g.text(F::Semi, 25.0, &t, ix + is + 18.0, y + 28.0, 0xffffffff, Align::Left);
        let s = g.fit(F::Med, 19.0, &unent(&h.sub), tw);
        g.text(F::Med, 19.0, &s, ix + is + 18.0, y + 50.0, if on { 0xd9ffffff } else { 0x8cffffff }, Align::Left);
        if h.section != last_section {
            g.text(F::Semi, 18.0, &h.section.to_uppercase(), bx + bw - 24.0, y + 36.0, if on { 0xd9ffffff } else { 0x73ffffff }, Align::Right);
            last_section = h.section;
        }
    }
    if keys {
        if let Some(sp) = app.spot.as_ref() {
            let kb = &sp.kb;
            kb.draw_compact(g, accent);
        }
        saranpod_ui::widgets::hints(g, &[], &[]);
        g.text(F::Med, 18.0, "L1 R1 choose   START open   SELECT more results   B delete   MENU close", W as f32 / 2.0, H as f32 - 334.0 - 4.0, 0x80ffffff, Align::Center);
    } else {
        saranpod_ui::widgets::hints(g, &[("SELECT", "Keyboard"), ("D-PAD", "Choose")], &[("MENU", "Close"), ("A", "Open")]);
    }
}

fn unent(s: &str) -> String {
    s.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">")
}

fn sp_blink() -> bool {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() / 530 % 2 == 0).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums() {
        assert_eq!(calc("12*7"), Some(84.0));
        assert_eq!(calc("2(3+4)"), Some(14.0));
        assert_eq!(calc("18% of 2400"), Some(432.0));
        assert_eq!(calc("1,500 / 3"), Some(500.0));
        assert_eq!(calc("2^10"), Some(1024.0));
        assert_eq!(calc("hello"), None);
        assert_eq!(calc("1990"), None);
        assert_eq!(num(1234567.0), "1,234,567");
        assert_eq!(num(0.5), "0.5");
    }
}
