//! Saran Store: apps made for Saran, from a catalog in the saran-os repository.
//!
//! An app is a folder `Apps/<id>/` in the stock firmware's app format: config.json (label,
//! icontop, launch, description, and a "saran" section with id, version, category), launch.sh,
//! icon.png and its program. The Store downloads the app's archive, checks its SHA-256 against
//! the catalog, checks every path in it stays inside `<id>/`, unpacks it next to the apps
//! and only then swaps it into place, so a failed or cut-off install never leaves half an app.
//! The App Library (main.rs) lists what is in STORE_APPS.
use crate::STORE_APPS;
use saranpod_ui::gfx::{Align, F, Gfx, H, W};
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
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl Default for Store {
    fn default() -> Store {
        let (tx, rx) = channel();
        Store { apps: vec![], loading: false, error: None, sel: 0, icons: HashMap::new(), busy: None, confirm: None, msg: None, changed: false, launch: None, accent: 0xffff453a, tx, rx }
    }
}

/// The installed version of an app, from its config.json.
fn installed(id: &str) -> Option<String> {
    crate::store_manifest(id).map(|m| m["version"].as_str().unwrap_or("?").to_string())
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(6)).timeout_read(Duration::from_secs(20)).user_agent("saran-store/1").build()
}

fn parse(v: &Value) -> Vec<Entry> {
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
const DIM: u32 = 0xff8e8e93;
const RED: u32 = 0xffff453a;

impl Store {
    pub fn open(&mut self) {
        self.accent = saranpod_ui::theme::Theme::load(false).accent;
        self.msg = None;
        self.confirm = None;
        if self.apps.is_empty() && !self.loading {
            self.fetch();
        }
    }

    fn fetch(&mut self) {
        self.loading = true;
        self.error = None;
        let tx = self.tx.clone();
        let url = crate::stock::app_cfg("store_url").unwrap_or_else(|| CATALOG.into());
        std::thread::spawn(move || {
            let a = agent();
            let r = a.get(&url).call().map_err(|e| match e {
                ureq::Error::Status(c, _) => format!("The Store answered {c}"),
                _ => "No connection".into(),
            });
            let r = r.and_then(|r| r.into_json::<Value>().map_err(|_| "The catalog is damaged".to_string())).map(|v| parse(&v));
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
                    self.apps = v;
                    self.loading = false;
                    self.sel = self.sel.min(self.apps.len().saturating_sub(1));
                }
                Msg::Catalog(Err(e)) => {
                    self.error = Some(e);
                    self.loading = false;
                }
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

    pub fn hat(&mut self, dy: i32) {
        let n = self.apps.len();
        if n > 0 {
            self.sel = (self.sel as i32 + dy).rem_euclid(n as i32) as usize;
            self.confirm = None;
        }
    }

    /// A button. Returns true to close.
    pub fn button(&mut self, b: u8) -> bool {
        use crate::{B_A, B_B, B_MENU, B_X, B_Y};
        match b {
            B_B | B_MENU => return true,
            B_Y if self.busy.is_none() => self.fetch(),
            B_A if self.busy.is_none() => {
                let Some(e) = self.apps.get(self.sel).cloned() else { return false };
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
                let Some(e) = self.apps.get(self.sel).cloned() else { return false };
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

    pub fn hints(&self) -> (Vec<(&'static str, &'static str)>, Vec<(&'static str, &'static str)>) {
        let e = self.apps.get(self.sel);
        let inst = e.and_then(|e| installed(&e.id));
        let left = if inst.is_some() {
            vec![("X", if self.confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) { "Press X again" } else { "Remove" }), ("Y", "Refresh")]
        } else {
            vec![("Y", "Refresh")]
        };
        let act = match (e, inst) {
            (Some(e), Some(v)) if v == e.version => "Open",
            (Some(_), Some(_)) => "Update",
            _ => "Get",
        };
        (left, vec![("B", "Close"), ("A", act)])
    }

    pub fn draw(&mut self, g: &mut Gfx) {
        let accent = self.accent;
        let (w, h) = (W as f32, H as f32);
        g.rect(0.0, 0.0, w, h, BG);
        // a soft glow of the accent behind the title
        for i in 0..10 {
            g.circle(120.0, 40.0, 340.0 - i as f32 * 30.0, (accent & 0x00ffffff) | 0x07000000);
        }
        g.text(F::Bold, 46.0, "Store", 40.0, 128.0, 0xffffffff, Align::Left);
        let tw = g.fonts.width(F::Bold, 46.0, "Store");
        g.text(F::Semi, 20.0, "Made for Saran", 52.0 + tw, 126.0, DIM, Align::Left);
        let sub = match &self.msg {
            Some((m, t)) if t.elapsed() < Duration::from_secs(4) => m.clone(),
            _ => format!("{} apps", self.apps.len()),
        };
        let bad = sub.contains("not installed") || sub.starts_with("Couldn't") || sub.starts_with("Can't") || sub.starts_with("The ");
        let sub = g.fit(F::Med, 20.0, &sub, 560.0);
        g.text(F::Med, 20.0, &sub, w - 40.0, 126.0, if bad { RED } else { DIM }, Align::Right);

        if self.apps.is_empty() {
            let m = if self.loading { "Loading the Store…" } else { self.error.as_deref().unwrap_or("No apps yet") };
            g.text(F::Semi, 26.0, m, w / 2.0, h / 2.0, DIM, Align::Center);
            if self.error.is_some() {
                saranpod_ui::widgets::no_wifi(g, "No connection");
            }
            return;
        }
        // left: the apps
        let (lx, ly, lw, rh) = (40.0, 160.0, 520.0, 84.0);
        let fit = ((h - 80.0 - ly) / rh) as usize;
        let first = self.sel.saturating_sub(fit.saturating_sub(1));
        g.pill(lx, ly, lw, rh * fit.min(self.apps.len()) as f32, 24.0, CARD);
        for (row, i) in (first..self.apps.len()).take(fit).enumerate() {
            let e = &self.apps[i];
            let y = ly + row as f32 * rh;
            if i == self.sel {
                g.pill(lx + 6.0, y + 6.0, lw - 12.0, rh - 12.0, 18.0, SEL);
            }
            self.icon(g, &e.id, lx + 18.0, y + 14.0, 56.0);
            let n = g.fit(F::Semi, 25.0, &e.name, lw - 230.0);
            g.text(F::Semi, 25.0, &n, lx + 90.0, y + 40.0, 0xffffffff, Align::Left);
            g.text(F::Med, 18.0, &e.category, lx + 90.0, y + 66.0, DIM, Align::Left);
            self.button_pill(g, e, lx + lw - 118.0, y + 24.0, accent);
        }
        // right: the chosen app
        let Some(e) = self.apps.get(self.sel).cloned() else { return };
        let (rx, rw) = (lx + lw + 24.0, w - (lx + lw + 24.0) - 40.0);
        g.pill(rx, ly, rw, h - 80.0 - ly, 24.0, CARD);
        let cx = rx + rw / 2.0;
        g.shadow(cx - 60.0, ly + 28.0, 120.0, 120.0, 28.0, 0.6);
        self.icon(g, &e.id, cx - 60.0, ly + 28.0, 120.0);
        let n = g.fit(F::Bold, 30.0, &e.name, rw - 40.0);
        g.text(F::Bold, 30.0, &n, cx, ly + 190.0, 0xffffffff, Align::Center);
        let dev = if e.developer.is_empty() { "Saran".to_string() } else { e.developer.clone() };
        g.text(F::Med, 19.0, &dev, cx, ly + 218.0, DIM, Align::Center);
        let lines = saranpod_ui::widgets::wrap(g, F::Med, 20.0, &e.summary, rw - 48.0, 5);
        for (k, l) in lines.iter().enumerate() {
            g.text(F::Med, 20.0, l, rx + 24.0, ly + 262.0 + k as f32 * 28.0, 0xe6ffffff, Align::Left);
        }
        // facts
        let fy = h - 80.0 - 70.0;
        g.rect(rx + 24.0, fy - 18.0, rw - 48.0, 1.0, 0x22ffffff);
        let inst = installed(&e.id);
        let facts = [
            ("VERSION", match &inst {
                Some(v) if *v != e.version => format!("{v} to {}", e.version),
                _ => e.version.clone(),
            }),
            ("SIZE", human(e.size)),
            ("STATUS", if inst.is_some() { "Installed".into() } else { "Available".into() }),
        ];
        for (k, (label, val)) in facts.iter().enumerate() {
            let x = rx + 24.0 + k as f32 * (rw - 48.0) / 3.0;
            g.text(F::Semi, 14.0, label, x, fy + 8.0, DIM, Align::Left);
            let v = g.fit(F::Semi, 19.0, val, (rw - 48.0) / 3.0 - 8.0);
            g.text(F::Semi, 19.0, &v, x, fy + 36.0, 0xffffffff, Align::Left);
        }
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

    /// GET / OPEN / UPDATE, or a ring while installing.
    fn button_pill(&self, g: &mut Gfx, e: &Entry, x: f32, y: f32, accent: u32) {
        let (bw, bh) = (96.0, 36.0);
        if let Some((id, p)) = &self.busy {
            if *id == e.id {
                g.pill(x, y, bw, bh, bh / 2.0, 0xff3a3a42);
                g.pill(x, y, (bw * p).max(bh), bh, bh / 2.0, accent);
                g.text(F::Bold, 17.0, &format!("{}%", (p * 100.0) as u32), x + bw / 2.0, y + 24.0, 0xffffffff, Align::Center);
                return;
            }
        }
        let (label, fill, fg) = match installed(&e.id) {
            Some(v) if v == e.version => ("OPEN", 0xff2c2c34, 0xffffffff),
            Some(_) => ("UPDATE", accent, 0xffffffff),
            None => ("GET", 0xffffffff, 0xff0b0b0f),
        };
        g.pill(x, y, bw, bh, bh / 2.0, fill);
        g.text(F::Bold, 17.0, label, x + bw / 2.0, y + 24.0, fg, Align::Center);
    }
}
