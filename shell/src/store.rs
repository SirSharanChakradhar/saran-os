//! Saran Store: apps made for Saran, from a catalog in the saran-os repository.
//!
//! An app is a folder `Apps/<id>/` in the stock firmware's app format: config.json (label,
//! icontop, launch, description, and a "saran" section with id, version, category), launch.sh,
//! icon.png and its program. The Store downloads the app's archive, checks its SHA-256 against
//! the catalog, checks every path in it stays inside `<id>/`, unpacks it next to the apps
//! and only then swaps it into place, so a failed or cut-off install never leaves half an app.
//! The App Library (main.rs) lists what is in STORE_APPS.
use saranpod_ui::design::size;
use saranpod_ui::design::color;
use crate::STORE_APPS;
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read as _;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

pub const CATALOG: &str = "https://raw.githubusercontent.com/SirSharanChakradhar/saran-os/master/store/catalog.json";
// on the same card as Apps/ (so apps can be renamed into place), outside it (the stock menu
// would look into anything inside)
const STAGE: &str = "/mnt/SDCARD/Saran/.staging";
const ICONS: &str = "/mnt/SDCARD/Saran/.staging/icons";
/// Where Saran apps were kept before they used the stock format (moved by `move_old_apps`).
const OLD_APPS: &str = "/mnt/SDCARD/Saran/Apps";

#[derive(Clone, Default)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub category: String,
    pub developer: String,
    pub summary: String,
    pub size: u64,
    pub url: String,
    pub sha256: String,
    pub icon: String,
    /// what it may do beyond the screen, the buttons and the network (sandbox/src/lib.rs)
    pub permissions: Vec<String>,
    /// from Saran's own Store (not a test catalog)
    pub official: bool,
}

enum Msg {
    Catalog(Result<Vec<Entry>, String>),
    Icon(String, Vec<u8>),
    Progress(String, f32),
    Done(String, Result<(), String>),
}

pub struct Store {
    apps: Vec<Entry>,
    loading: bool,
    error: Option<String>,
    sel: usize,
    icons: HashMap<String, Pixmap>,
    busy: Option<(String, f32)>, // installing: app id, 0..1
    confirm: Option<Instant>,    // X pressed once (remove)
    msg: Option<(String, Instant)>,
    pub changed: bool, // an app was installed or removed: Home reloads its icons
    pub launch: Option<String>, // OPEN pressed: Home starts this launch.sh
    accent: u32,
    page: bool,                // an app's own page is open
    today: bool,               // the Today tab (big feature cards); false = the Apps list
    tsel: usize,               // the card Today shows
    wall: Option<Pixmap>,      // the person's wallpaper, behind everything
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl Default for Store {
    fn default() -> Store {
        let (tx, rx) = channel();
        Store { apps: vec![], loading: false, error: None, sel: 0, icons: HashMap::new(), busy: None, confirm: None, msg: None, changed: false, launch: None, accent: color::RED, page: false, today: true, tsel: 0, wall: None, tx, rx }
    }
}

/// The installed version of an app, from its config.json.
fn installed(id: &str) -> Option<String> {
    crate::store_manifest(id).map(|m| m["version"].as_str().unwrap_or("?").to_string())
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(6)).timeout_read(Duration::from_secs(20)).user_agent("saran-store/1").build()
}

fn parse(v: &Value, official: bool) -> Vec<Entry> {
    let s = |e: &Value, k: &str| e[k].as_str().unwrap_or("").to_string();
    v["apps"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|e| {
                    let id = e["id"].as_str().unwrap_or("");
                    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                })
                .map(|e| Entry {
                    id: s(e, "id"),
                    name: s(e, "name"),
                    version: s(e, "version"),
                    category: s(e, "category"),
                    developer: s(e, "developer"),
                    summary: s(e, "summary"),
                    size: e["size"].as_u64().unwrap_or(0),
                    url: s(e, "url"),
                    sha256: s(e, "sha256").to_lowercase(),
                    icon: s(e, "icon"),
                    permissions: e["permissions"].as_array().map(|a| a.iter().filter_map(|p| p.as_str().map(String::from)).collect()).unwrap_or_default(),
                    official,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Download, check and put an app in place. Progress goes to `tx`.
fn install(e: &Entry, tx: &Sender<Msg>) -> Result<(), String> {
    std::fs::create_dir_all(STAGE).map_err(|_| "The SD card can't be written".to_string())?;
    let arc = format!("{STAGE}/{}.tar.gz", e.id);
    let new = format!("{STAGE}/new-{}", e.id);
    let old = format!("{STAGE}/old-{}", e.id);
    let _ = std::fs::remove_dir_all(&new);
    let _ = std::fs::remove_dir_all(&old);
    // 1. download, hashing as it comes
    let r = agent().get(&e.url).call().map_err(|err| {
        eprintln!("store: {}: {err}", e.url); // the boot log keeps the real reason
        match err {
            ureq::Error::Status(c, _) => format!("Server error {c}"),
            _ => "Can't reach the Store".into(),
        }
    })?;
    let total = r.header("Content-Length").and_then(|v| v.parse::<u64>().ok()).unwrap_or(e.size).max(1);
    let mut body = r.into_reader();
    let mut f = std::fs::File::create(&arc).map_err(|_| "The SD card can't be written".to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = 0u64;
    let mut last = Instant::now();
    loop {
        let n = body.read(&mut buf).map_err(|_| "The download stopped".to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        std::io::Write::write_all(&mut f, &buf[..n]).map_err(|_| "The SD card is full".to_string())?;
        got += n as u64;
        if last.elapsed() > Duration::from_millis(150) {
            last = Instant::now();
            let _ = tx.send(Msg::Progress(e.id.clone(), (got as f32 / total as f32).min(1.0) * 0.9));
        }
    }
    drop(f);
    let sum: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if sum != e.sha256 {
        let _ = std::fs::remove_file(&arc);
        return Err("Checksum didn't match: not installed".into());
    }
    // 2. every path must stay inside <id>/
    let list = std::process::Command::new("tar").arg("tzf").arg(&arc).output().map_err(|_| "Can't open the app".to_string())?;
    let names = String::from_utf8_lossy(&list.stdout).to_string();
    let top = e.id.clone();
    let ok = list.status.success()
        && !names.trim().is_empty()
        && names.lines().all(|l| {
            let l = l.trim_start_matches("./");
            !l.starts_with('/') && !l.split('/').any(|p| p == "..") && (l == top || l.starts_with(&format!("{top}/")))
        });
    if !ok {
        let _ = std::fs::remove_file(&arc);
        return Err("The app's archive isn't safe: not installed".into());
    }
    let _ = tx.send(Msg::Progress(e.id.clone(), 0.95));
    // 3. unpack beside the apps, check, then swap in
    std::fs::create_dir_all(&new).map_err(|_| "The SD card can't be written".to_string())?;
    // (the card is FAT: tar can't set owners, so judge by the files, not its messages)
    let _ = std::process::Command::new("tar").arg("xzf").arg(&arc).arg("-C").arg(&new).output();
    let _ = std::fs::remove_file(&arc);
    let unpacked = format!("{new}/{top}");
    let man: Option<Value> = std::fs::read_to_string(format!("{unpacked}/config.json")).ok().and_then(|t| serde_json::from_str(&t).ok());
    if man.as_ref().and_then(|m| m["saran"]["id"].as_str()) != Some(e.id.as_str()) || !std::path::Path::new(&format!("{unpacked}/launch.sh")).exists() {
        let _ = std::fs::remove_dir_all(&new);
        return Err("The app is incomplete: not installed".into());
    }
    let dest = format!("{STORE_APPS}/{top}");
    // a folder of that name that isn't this app (the person's own) is never replaced
    if std::path::Path::new(&dest).exists() && crate::store_manifest(&e.id).is_none() {
        let _ = std::fs::remove_dir_all(&new);
        return Err(format!("Apps/{top} already holds another app"));
    }
    if std::path::Path::new(&dest).exists() {
        std::fs::rename(&dest, &old).map_err(|_| "Couldn't replace the old version".to_string())?;
    }
    if std::fs::rename(&unpacked, &dest).is_err() {
        let _ = std::fs::rename(&old, &dest); // put the old one back
        let _ = std::fs::remove_dir_all(&new);
        return Err("Couldn't install on the SD card".into());
    }
    let _ = std::fs::remove_dir_all(&old);
    let _ = std::fs::remove_dir_all(&new);
    // remember this exact copy, so its jail knows it (an app that isn't known still opens,
    // with no permissions)
    let by = if e.official && e.developer == "Saran" { "saran" } else { "store" };
    if let Err(err) = saran_sandbox::record(std::path::Path::new(&dest), by, &e.permissions) {
        eprintln!("store: {err}");
    }
    Ok(())
}

/// Saran apps from before the stock format (`Saran/Apps/<id>.app` with app.json) are moved
/// to `Apps/<id>/` with a config.json, once, at start.
pub fn move_old_apps() {
    let Ok(rd) = std::fs::read_dir(OLD_APPS) else { return };
    for e in rd.flatten() {
        let f = e.file_name().to_string_lossy().into_owned();
        let Some(id) = f.strip_suffix(".app") else { continue };
        let dir = e.path();
        let Some(m) = std::fs::read_to_string(dir.join("app.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { continue };
        let dest = format!("{STORE_APPS}/{id}");
        if m["id"].as_str() != Some(id) || std::path::Path::new(&dest).exists() {
            continue;
        }
        let cfg = serde_json::json!({
            "label": m["name"], "icon": "", "icontop": "icon.png", "launch": "launch.sh", "description": m["summary"],
            "saran": { "id": id, "version": m["version"], "category": m["category"], "developer": m["developer"], "exec": m["exec"] }
        });
        if std::fs::write(dir.join("config.json"), serde_json::to_string_pretty(&cfg).unwrap_or_default()).is_ok() && std::fs::create_dir_all(STORE_APPS).is_ok() && std::fs::rename(&dir, &dest).is_ok() {
            let _ = std::fs::remove_file(format!("{dest}/app.json"));
        }
    }
    let _ = std::fs::remove_dir_all(format!("{OLD_APPS}/.staging"));
    let _ = std::fs::remove_dir(OLD_APPS); // only if empty
}

fn human(n: u64) -> String {
    let f = n as f64;
    if f >= 1e6 { format!("{:.1} MB", f / 1e6) } else { format!("{:.0} KB", (f / 1e3).max(1.0)) }
}

const BG: u32 = 0xff0b0b0f;
const CARD: u32 = 0xff17171c;
const SEL: u32 = 0xff26262e;
const DIM: u32 = color::GRAY;
const RED: u32 = color::RED;

/// Store apps drawn with a Cuscon icon instead of their own, so they match the rest of Saran.
pub const CUSCON: [(&str, &str); 10] = [
    ("browser", "browser"),
    ("bt", "bluetooth_scanner"),
    ("github", "github"),
    ("hn", "harmonic"),
    ("lobsters", "read_you"),
    ("news", "news"),
    ("podcasts", "antennapod"),
    ("radio", "radio_garden"),
    ("videos", "youtube"),
    ("wifi", "wifiman"),
];

/// The Cuscon picture for a Store app, if it has one.
/// A Today card's colours (top, bottom): each Saran app its own, else from its icon.
fn card_colours(id: &str, icon: Option<&Pixmap>) -> (u32, u32) {
    match id {
        "browser" => (0xff3478f6, 0xff0d2a6b),
        "bt" => (0xff00a3b4, 0xff00424d),
        "github" => (0xff6e40c9, 0xff24124d),
        "hn" => (0xffff6a00, 0xff7a2600),
        "lobsters" => (0xffc2271f, 0xff4a0805),
        "news" => (0xffe5383b, 0xff5c0f12),
        "podcasts" => (0xff9b51e0, 0xff3b1466),
        "radio" => (0xff12a194, 0xff053d38),
        "videos" => (0xffff1744, 0xff66000f),
        "wifi" => (0xff1db954, 0xff0a4d22),
        _ => {
            let base = icon.map(gfx::avg_color).unwrap_or(0xff3a3a6e);
            (gfx::shade(base, 0.9) | color::BLACK, gfx::shade(base, 0.35) | color::BLACK)
        }
    }
}

pub fn cuscon_file(id: &str) -> Option<String> {
    let n = CUSCON.iter().find(|c| c.0 == id)?.1;
    let f = format!("res/cuscon/{n}.png");
    std::path::Path::new(&f).exists().then_some(f)
}

impl Store {
    pub fn open(&mut self) {
        self.accent = saranpod_ui::theme::Theme::load(false).accent;
        self.msg = None;
        self.confirm = None;
        self.page = false;
        self.today = true;
        self.tsel = 0;
        self.wall = saranpod_ui::widgets::app_wallpaper();
        for (id, _) in CUSCON {
            if let Some(p) = cuscon_file(id).and_then(|f| std::fs::read(f).ok()).and_then(|b| saranpod_ui::gfx::decode(&b, 160)) {
                self.icons.insert(id.to_string(), p);
            }
        }
        if self.apps.is_empty() && !self.loading {
            self.fetch();
        }
    }

    fn fetch(&mut self) {
        self.loading = true;
        self.error = None;
        let tx = self.tx.clone();
        let url = crate::stock::app_cfg("store_url").unwrap_or_else(|| CATALOG.into());
        let official = url == CATALOG;
        std::thread::spawn(move || {
            let a = agent();
            let r = a.get(&url).call().map_err(|e| match e {
                ureq::Error::Status(c, _) => format!("The Store answered {c}"),
                _ => "No connection".into(),
            });
            let r = r.and_then(|r| r.into_json::<Value>().map_err(|_| "The catalog is damaged".to_string())).map(|v| parse(&v, official));
            let icons: Vec<(String, String)> = r.as_ref().map(|v| v.iter().map(|e| (e.id.clone(), e.icon.clone())).collect()).unwrap_or_default();
            let _ = tx.send(Msg::Catalog(r));
            // icons: kept on the card, fetched again only if missing
            let _ = std::fs::create_dir_all(ICONS);
            for (id, url) in icons.into_iter().filter(|i| !i.1.is_empty()) {
                let p = format!("{ICONS}/{id}.png");
                let bytes = std::fs::read(&p).ok().or_else(|| {
                    let mut b = vec![];
                    a.get(&url).call().ok()?.into_reader().take(2_000_000).read_to_end(&mut b).ok()?;
                    let _ = std::fs::write(&p, &b);
                    Some(b)
                });
                if let Some(b) = bytes {
                    let _ = tx.send(Msg::Icon(id, b));
                }
            }
        });
    }

    /// New results. Returns true to redraw.
    pub fn poll(&mut self) -> bool {
        let mut redraw = false;
        while let Ok(m) = self.rx.try_recv() {
            redraw = true;
            match m {
                Msg::Catalog(Ok(v)) => {
                    // the names, kept for search (it finds Store apps without the network)
                    let tsv: String = v.iter().map(|e| format!("{}\t{}\t{}\n", e.id, e.name.replace('\t', " "), e.summary.replace(['\t', '\n'], " "))).collect();
                    let _ = std::fs::write(crate::spotlight::STORE_NAMES, tsv);
                    self.apps = v;
                    self.loading = false;
                    self.sel = self.sel.min(self.apps.len().saturating_sub(1));
                }
                Msg::Catalog(Err(e)) => {
                    self.error = Some(e);
                    self.loading = false;
                }
                Msg::Icon(id, _) if cuscon_file(&id).is_some() => {}
                Msg::Icon(id, b) => {
                    if let Some(p) = saranpod_ui::gfx::decode(&b, 160) {
                        self.icons.insert(id, p);
                    }
                }
                Msg::Progress(id, p) => self.busy = Some((id, p)),
                Msg::Done(id, r) => {
                    self.busy = None;
                    let name = self.apps.iter().find(|e| e.id == id).map(|e| e.name.clone()).unwrap_or(id);
                    self.msg = Some((
                        match r {
                            Ok(()) => {
                                self.changed = true;
                                saranpod_ui::notify::post("Store", "down", &format!("{name} installed"), "It's in your App Library");
                                format!("{name} is in your App Library")
                            }
                            Err(e) => e,
                        },
                        Instant::now(),
                    ));
                }
            }
        }
        // the message fades on its own
        redraw |= self.msg.as_ref().is_some_and(|m| m.1.elapsed() > Duration::from_secs(4) && m.1.elapsed() < Duration::from_millis(4300));
        redraw | self.busy.is_some()
    }

    /// The apps in the order shown: updates first, then installed, then the rest.
    fn order(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.apps.len()).collect();
        v.sort_by_key(|&i| self.section(&self.apps[i]));
        v
    }

    /// 0 = an update is ready, 1 = installed, 2 = not installed.
    fn section(&self, e: &Entry) -> u8 {
        match installed(&e.id) {
            Some(v) if v != e.version => 0,
            Some(_) => 1,
            None => 2,
        }
    }

    fn cur(&self) -> Option<Entry> {
        if self.today {
            return self.today_order().get(self.tsel).map(|&i| self.apps[i].clone());
        }
        self.order().get(self.sel).map(|&i| self.apps[i].clone())
    }

    /// Today's cards: updates first, then apps not on the Brick yet, then the rest.
    fn today_order(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.apps.len()).collect();
        v.sort_by_key(|&i| match self.section(&self.apps[i]) {
            0 => 0,
            2 => 1,
            _ => 2,
        });
        v
    }

    pub fn hat(&mut self, dx: i32, dy: i32) {
        if self.page {
            return;
        }
        if self.today {
            let n = self.apps.len();
            if n > 0 && dx != 0 {
                self.tsel = (self.tsel as i32 + dx).clamp(0, n as i32 - 1) as usize;
                self.confirm = None;
            }
            return;
        }
        let n = self.apps.len();
        if n > 0 {
            self.sel = (self.sel as i32 + dy).rem_euclid(n as i32) as usize;
            self.confirm = None;
        }
    }

    /// A button. Returns true to close.
    pub fn button(&mut self, b: u8) -> bool {
        use crate::{B_A, B_B, B_L1, B_MENU, B_R1, B_X, B_Y};
        match b {
            B_L1 | B_R1 if !self.page => {
                self.today = !self.today;
                self.confirm = None;
            }
            B_B if self.page => {
                self.page = false;
                self.confirm = None;
            }
            B_B | B_MENU => return true,
            B_X if !self.page => self.page = self.cur().is_some(),
            B_Y if self.busy.is_none() && !self.page => self.fetch(),
            B_A if self.busy.is_none() => {
                let Some(e) = self.cur() else { return false };
                if installed(&e.id).as_deref() == Some(e.version.as_str()) {
                    self.launch = Some(format!("{STORE_APPS}/{}/launch.sh", e.id));
                    return true;
                }
                self.busy = Some((e.id.clone(), 0.0));
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let r = install(&e, &tx);
                    let _ = tx.send(Msg::Done(e.id.clone(), r));
                });
            }
            B_X if self.busy.is_none() => {
                let Some(e) = self.cur() else { return false };
                if installed(&e.id).is_none() {
                    return false;
                }
                if self.confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
                    self.confirm = None;
                    let ok = crate::delete_app(&format!("{STORE_APPS}/{}/launch.sh", e.id));
                    self.changed |= ok;
                    self.msg = Some((if ok { format!("{} removed", e.name) } else { format!("Couldn't remove {}", e.name) }, Instant::now()));
                } else {
                    self.confirm = Some(Instant::now());
                }
            }
            _ => {}
        }
        false
    }

    /// The rail carries the buttons, so there is no hint strip.
    pub fn hints(&self) -> (Vec<(&'static str, &'static str)>, Vec<(&'static str, &'static str)>) {
        (vec![], vec![])
    }

    /// What A does to this app.
    fn action(e: &Entry) -> &'static str {
        match installed(&e.id) {
            Some(v) if v == e.version => "Open",
            Some(_) => "Update",
            None => "Get",
        }
    }

    pub fn draw(&mut self, g: &mut Gfx) {
        use saranpod_ui::widgets::{side_rail, RailItem, RAIL_EDGE};
        let (w, h) = (W as f32, H as f32);
        match &self.wall {
            Some(p) => {
                g.backdrop_layer(p, 0x8a000000); // darkened once, then copied
            }
            None => g.rect(0.0, 0.0, w, h, BG),
        }
        let x0 = 44.0;
        let right = RAIL_EDGE;
        let cur = self.cur();
        if self.page {
            if let Some(e) = cur {
                return self.draw_page(g, &e);
            }
        }
        g.text(F::Bold, 68.0, "Store", x0, 140.0, color::WHITE, Align::Left);
        let ups = self.apps.iter().filter(|e| self.section(e) == 0).count();
        let sub = match &self.msg {
            Some((m, t)) if t.elapsed() < Duration::from_secs(4) => m.clone(),
            _ if ups > 0 => format!("{ups} update{} ready · {} apps", if ups == 1 { "" } else { "s" }, self.apps.len()),
            _ => format!("{} apps, made for Saran", self.apps.len()),
        };
        let bad = sub.starts_with("Couldn't") || sub.starts_with("Can't") || sub.starts_with("The ") || sub.contains("not installed");
        let tw = g.fonts.width(F::Bold, 68.0, "Store");
        // the two tabs, right of the title (L1/R1 switch them)
        let tabs = ["Today", "Apps"];
        let tabw: Vec<f32> = tabs.iter().map(|t| g.fonts.width(F::Semi, size::CAPTION, t) + 40.0).collect();
        let mut tx = right - tabw.iter().sum::<f32>() - 8.0;
        let tabs_x = tx;
        g.pill(tx - 4.0, 100.0, tabw.iter().sum::<f32>() + 8.0, 52.0, 26.0, color::FILL2);
        for (k, t) in tabs.iter().enumerate() {
            let on = (k == 0) == self.today;
            if on {
                g.pill(tx, 104.0, tabw[k], 44.0, 22.0, color::WHITE);
            }
            g.text(F::Semi, size::CAPTION, t, tx + tabw[k] / 2.0, 134.0, if on { 0xff111114 } else { 0xccffffff }, Align::Center);
            tx += tabw[k];
        }
        let sub = g.fit(F::Med, size::CAPTION, &sub, tabs_x - x0 - tw - 50.0);
        g.text(F::Med, size::CAPTION, &sub, x0 + tw + 24.0, 136.0, if bad { RED } else { 0xa6ffffff }, Align::Left);

        let act = cur.as_ref().map(Self::action).unwrap_or("Get");
        let rail = [
            RailItem { glyph: "back", key: "B", name: "Close", tint: false },
            RailItem { glyph: if act == "Open" { "apps" } else { "down" }, key: "A", name: act, tint: true },
            RailItem { glyph: "info", key: "X", name: "About", tint: false },
            RailItem { glyph: "restart", key: "Y", name: "Refresh", tint: false },
        ];
        if self.apps.is_empty() {
            let m = if self.loading { "Loading the Store…" } else { self.error.as_deref().unwrap_or("No apps yet") };
            g.text(F::Semi, size::HEADLINE, m, (x0 + right) / 2.0, h / 2.0, 0xa6ffffff, Align::Center);
            if self.error.is_some() {
                saranpod_ui::widgets::no_wifi(g, "No connection");
            }
            side_rail(g, &rail[..1], None);
            return;
        }
        if self.today {
            self.draw_today(g, x0, right);
            side_rail(g, &rail, None);
            return;
        }
        // lay the list out: a heading before each section, then its rows
        let order = self.order();
        let rh = 108.0;
        let mut items: Vec<(f32, Option<usize>, &str)> = vec![]; // (y, row index in order, heading)
        let mut y = 0.0;
        let mut last = 9u8;
        for (k, &i) in order.iter().enumerate() {
            let sec = self.section(&self.apps[i]);
            if sec != last {
                if last != 9 {
                    y += 14.0;
                }
                items.push((y, None, ["UPDATES", "INSTALLED", "AVAILABLE"][sec as usize]));
                y += 44.0;
                last = sec;
            }
            items.push((y, Some(k), ""));
            y += rh + 4.0;
        }
        let top = 176.0;
        let sel_y = items.iter().find(|it| it.1 == Some(self.sel)).map(|it| it.0).unwrap_or(0.0);
        // keep the chosen row in view, with the next one peeking at the bottom
        let off = (sel_y + rh + 60.0 - (h - top)).max(0.0);
        for (iy, row, head) in items {
            let y = top + iy - off;
            if y > h || y + rh < top - 60.0 {
                continue;
            }
            let Some(k) = row else {
                if y > top - 50.0 {
                    g.text(F::Semi, size::CAPTION, head, x0, y + 30.0, 0x73ffffff, Align::Left);
                }
                continue;
            };
            let e = &self.apps[order[k]];
            let on = k == self.sel;
            if on {
                g.glass(x0 - 22.0, y - 2.0, right - x0 + 34.0, rh + 4.0, (rh + 4.0) / 2.0);
            }
            let isz = if on { 82.0 } else { 76.0 };
            self.icon(g, &e.id, x0 + (82.0 - isz) / 2.0, y + (rh - isz) / 2.0, isz);
            let tx = x0 + 104.0;
            let n = g.fit(F::Semi, size::TITLE3, &e.name, right - tx - 190.0);
            g.text(F::Semi, size::TITLE3, &n, tx, y + 48.0, color::WHITE, Align::Left);
            let about = if e.summary.is_empty() { e.category.clone() } else { e.summary.clone() };
            let about = g.fit(F::Med, size::BODY, &about, right - tx - 190.0);
            g.text(F::Med, size::BODY, &about, tx, y + 84.0, 0xa6ffffff, Align::Left);
            self.row_button(g, e, right - 12.0, y + rh / 2.0, on);
        }
        side_rail(g, &rail, None);
    }

    /// Today: one big card per app, like the App Store's Today; the next card peeks in.
    fn draw_today(&self, g: &mut Gfx, x0: f32, right: f32) {
        let order = self.today_order();
        let (cy, ch) = (176.0f32, 548.0f32);
        let cw = ((right - x0) * 0.86).floor();
        let gap = 24.0;
        // the chosen card at the left edge, earlier ones off to the left, the next peeking
        for (k, &i) in order.iter().enumerate() {
            let cx = x0 + (k as f32 - self.tsel as f32) * (cw + gap);
            if cx > right + 10.0 || cx + cw < 0.0 {
                continue;
            }
            let e = &self.apps[i];
            let on = k == self.tsel;
            let (top, bottom) = card_colours(&e.id, self.icons.get(&e.id));
            // the next card: only a strip of its colour peeks in, up to the rail
            if k == self.tsel + 1 {
                let pw = (right - cx).max(0.0);
                if pw > 4.0 {
                    g.pill_gradient(cx, cy + 24.0, pw + 36.0, ch - 48.0, 30.0, top, bottom);
                }
                continue;
            }
            if k != self.tsel {
                continue;
            }
            if on {
                g.shadow(cx, cy, cw, ch, 36.0, 2.0);
            }
            g.pill_gradient(cx, cy, cw, ch, 36.0, top, bottom);
            g.ring_rrect(cx, cy, cw, ch, 36.0, 1.5, if on { 0x59ffffff } else { color::FILL2 });
            if !on {
                g.pill(cx, cy, cw, ch, 36.0, 0x66000000);
            }
            let label = match self.section(e) {
                0 => "UPDATE READY",
                2 => "NEW FOR YOU",
                _ => "YOURS",
            };
            g.text(F::Bold, size::CAPTION, label, cx + 32.0, cy + 48.0, 0xccffffff, Align::Left);
            let tw = cw - 64.0 - 190.0;
            let mut ts = 60.0;
            while ts > 36.0 && g.fonts.width(F::Bold, ts, &e.name) > tw {
                ts -= 2.0;
            }
            let n = g.fit(F::Bold, ts, &e.name, tw);
            g.text(F::Bold, ts, &n, cx + 32.0, cy + 112.0, color::WHITE, Align::Left);
            let about = if e.summary.is_empty() { e.category.clone() } else { e.summary.clone() };
            for (j, line) in saranpod_ui::widgets::wrap(g, F::Semi, size::BODY, &about, tw, 3).iter().enumerate() {
                g.text(F::Semi, size::BODY, line, cx + 32.0, cy + 164.0 + j as f32 * 38.0, 0xe6ffffff, Align::Left);
            }
            // the big icon, top right, lifted
            let bs = 168.0;
            g.shadow(cx + cw - bs - 32.0, cy + 40.0, bs, bs, bs * 0.23, 1.0);
            self.icon(g, &e.id, cx + cw - bs - 32.0, cy + 40.0, bs);
            // the strip along the bottom: small icon, name, category, the button
            let sy = cy + ch - 116.0;
            g.pill(cx + 16.0, sy, cw - 32.0, 100.0, 30.0, 0x33000000);
            self.icon(g, &e.id, cx + 32.0, sy + 16.0, 68.0);
            let nn = g.fit(F::Semi, size::BODY, &e.name, cw - 330.0);
            g.text(F::Semi, size::BODY, &nn, cx + 116.0, sy + 44.0, color::WHITE, Align::Left);
            let cat = if e.developer.is_empty() { e.category.clone() } else { format!("{} · {}", e.category, e.developer) };
            let cat = g.fit(F::Med, size::CAPTION, &cat, cw - 330.0);
            g.text(F::Med, size::CAPTION, &cat, cx + 116.0, sy + 76.0, 0xb3ffffff, Align::Left);
            self.row_button(g, e, cx + cw - 36.0, sy + 50.0, on);
        }
        // where you are among the cards
        let n = order.len();
        if n > 1 {
            let dot = 10.0;
            let total = n as f32 * dot + (n as f32 - 1.0) * 8.0;
            let mut dx = (x0 + right) / 2.0 - total / 2.0;
            for k in 0..n {
                g.circle(dx + dot / 2.0, cy + ch + 24.0, dot / 2.0, if k == self.tsel { color::WHITE } else { 0x59ffffff });
                dx += dot + 8.0;
            }
        }
    }

    /// An app's own page: what it is, the facts, and its actions on the rail.
    fn draw_page(&mut self, g: &mut Gfx, e: &Entry) {
        use saranpod_ui::widgets::{side_rail, RailItem, RAIL_EDGE};
        let (x0, right) = (44.0, RAIL_EDGE);
        g.shadow(x0, 100.0, 168.0, 168.0, 38.0, 1.0);
        self.icon(g, &e.id, x0, 100.0, 168.0);
        let tx = x0 + 196.0;
        let n = g.fit(F::Bold, size::TITLE1, &e.name, right - tx);
        g.text(F::Bold, size::TITLE1, &n, tx, 160.0, color::WHITE, Align::Left);
        let dev = if e.developer.is_empty() { "Saran".to_string() } else { e.developer.clone() };
        let line = g.fit(F::Med, size::BODY, &format!("{} · {}", dev, e.category), right - tx);
        g.text(F::Med, size::BODY, &line, tx, 204.0, 0xa6ffffff, Align::Left);
        let inst = installed(&e.id);
        let state = match &inst {
            Some(v) if *v != e.version => format!("Version {v} · Update {} ready", e.version),
            Some(v) => format!("Version {v} · Installed"),
            None => format!("Version {} · Not installed", e.version),
        };
        let state = g.fit(F::Med, size::CAPTION, &state, right - tx);
        g.text(F::Med, size::CAPTION, &state, tx, 246.0, 0x73ffffff, Align::Left);
        // the facts in a row, split by thin lines
        let facts = [("CATEGORY", e.category.clone()), ("SIZE", human(e.size)), ("VERSION", e.version.clone())];
        let fw = (right - x0) / 3.0;
        for (i, (k, v)) in facts.iter().enumerate() {
            let fx = x0 + i as f32 * fw + if i > 0 { 20.0 } else { 0.0 };
            if i > 0 {
                g.rect(fx - 21.0, 306.0, 1.5, 70.0, color::TEXT4);
            }
            g.text(F::Semi, size::CAPTION, k, fx, 326.0, 0x73ffffff, Align::Left);
            let v = g.fit(F::Semi, size::HEADLINE, v, fw - 30.0);
            g.text(F::Semi, size::HEADLINE, &v, fx, 366.0, color::WHITE, Align::Left);
        }
        g.text(F::Bold, size::TITLE3, "About", x0, 446.0, color::WHITE, Align::Left);
        let lines = saranpod_ui::widgets::wrap(g, F::Med, size::BODY, &e.summary, right - x0, 6);
        for (k, l) in lines.iter().enumerate() {
            g.text(F::Med, size::BODY, l, x0, 496.0 + k as f32 * 44.0, 0xd9ffffff, Align::Left);
        }
        if let Some((m, t)) = &self.msg {
            if t.elapsed() < Duration::from_secs(4) {
                let m = g.fit(F::Semi, size::CAPTION, m, right - x0);
                g.text(F::Semi, size::CAPTION, &m, x0, 740.0, 0xa6ffffff, Align::Left);
            }
        }
        let act = Self::action(e);
        let busy = self.busy.as_ref().filter(|b| b.0 == e.id).map(|b| b.1);
        let act_name = match busy {
            Some(p) => format!("{}%", (p * 100.0) as u32),
            None => act.to_string(),
        };
        let confirm = self.confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(3));
        let mut rail = vec![
            RailItem { glyph: "back", key: "B", name: "Back", tint: false },
            RailItem { glyph: if act == "Open" { "apps" } else { "down" }, key: "A", name: &act_name, tint: true },
        ];
        if inst.is_some() {
            rail.push(RailItem { glyph: "xmark", key: "X", name: if confirm { "Press X again" } else { "Remove" }, tint: false });
        }
        side_rail(g, &rail, if confirm { Some(2) } else if busy.is_some() { Some(1) } else { None });
    }

    /// Get / Update / Open at the end of a row, or a ring filling while it installs.
    fn row_button(&self, g: &mut Gfx, e: &Entry, right: f32, cy: f32, on: bool) {
        if let Some((id, p)) = &self.busy {
            if *id == e.id {
                let rx = right - 32.0;
                g.ring(rx, cy, 22.0, 5.0, color::FILL);
                g.arc(rx, cy, 22.0, -1.5708, -1.5708 + 6.2832 * p.max(0.02), 5.0, color::BLUE);
                g.rect(rx - 6.0, cy - 6.0, 12.0, 12.0, color::WHITE);
                g.text(F::Semi, size::CAPTION, &format!("{}%", (p * 100.0) as u32), rx - 40.0, cy + 9.0, 0xa6ffffff, Align::Right);
                return;
            }
        }
        let act = Self::action(e);
        let bw = g.fonts.width(F::Bold, size::CAPTION, act) + 48.0;
        let col = if on && act != "Open" { color::BLUE } else { color::TEXT4 };
        g.pill(right - bw, cy - 26.0, bw, 52.0, 26.0, col);
        g.text(F::Bold, size::CAPTION, act, right - bw / 2.0, cy + 9.0, color::WHITE, Align::Center);
    }

    fn icon(&self, g: &mut Gfx, id: &str, x: f32, y: f32, s: f32) {
        let r = s * 0.23;
        match self.icons.get(id) {
            Some(p) => g.image(p, x, y, s, s, r, 1.0),
            None => {
                g.pill(x, y, s, s, r, 0xff2c2c34);
                g.glyph("apps", x + s / 2.0, y + s / 2.0, s * 0.45, DIM);
            }
        }
    }
}
