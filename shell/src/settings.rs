//! Settings, in the style of macOS System Settings / iOS 27: a sidebar of categories on the
//! left, and on the right grouped glass panels of rows with switches, sliders and pop-up buttons.
use saranpod_ui::design::size;
use saranpod_ui::design::color;
use super::{DATE_FORMATS, default_music_app, pak_launch, set_default_music_app, sysd, App, Theme, B_A, B_B, B_MENU, B_L1, B_R1, B_SELECT, B_START, B_X, B_Y, MUSIC_APPS};
use saranpod_ui::design::on_accent;
use saranpod_ui::keyboard::{Kb, Keyboard};
use saranpod_ui::gfx::{self, Align, Gfx, F, H, W};
use saranpod_ui::nowplaying::{self, STYLES, WIDGET_STYLES};
use saranpod_ui::theme::{accent_choice, set_accent_choice, ACCENTS};
use saranpod_ui::widgets as wd;
use tiny_skia::Pixmap;

/// (name, glyph, icon colour) — iOS Settings colours.
const ALL_CATS: [(&str, &str, u32); 15] = [
    ("Wi-Fi", "wifi", color::BLUE),
    ("Bluetooth", "bluetooth", color::BLUE),
    ("Sound", "speaker", 0xffff375f),
    ("Display", "sun", 0xff5e5ce6),
    ("Appearance", "palette", color::SEPARATOR),
    ("Home Screen", "apps", color::ORANGE),
    ("Music", "playlist", 0xffff2d55),
    ("Battery", "bolt", color::GREEN),
    ("Apps", "apps", color::ORANGE),
    ("Accounts", "artist", 0xff5856d6),
    ("Sharing", "laptop", color::BLUE),
    ("General", "gear", color::GRAY),
    ("System", "sliders", 0xff636366),
    ("Developer", "sliders", 0xff30b0c7),
    ("About", "info", color::GRAY),
];

/// Developer mode: turned on by pressing Saran's version in About seven times, like Android
/// and iOS hide their developer options.
pub fn developer() -> bool {
    std::path::Path::new(&conf::settings("developer")).exists()
}

/// The sections shown: Developer only once Developer mode is on.
fn cats() -> Vec<(&'static str, &'static str, u32)> {
    let dev = developer();
    ALL_CATS.iter().filter(|c| dev || c.0 != "Developer").copied().collect()
}

// ---------------------------------------------------------------- text settings in config files

use saranpod_ui::{conf, filter, mode};

// which file a text setting lives in (file_path() turns these into paths; hw::conf lists them)
const ND_CFG: &str = "navidrome"; // private/navidrome.cfg
const ACCT: &str = "accounts"; // private/accounts.cfg
pub const APPS_CFG: &str = "apps"; // settings/apps.cfg

fn file_path(f: &str) -> String {
    match f {
        ND_CFG => conf::private(conf::NAVIDROME),
        ACCT => conf::private(conf::ACCOUNTS),
        _ => conf::settings(conf::APPS),
    }
}

/// Text settings kept in config files: (row key, file, config key, shown as, secret, max length).
const FIELDS: [(&str, &str, &str, &str, bool, usize); 17] = [
    ("nd-local", ND_CFG, "url_local", "Home address", false, 120),
    ("nd-wifi", ND_CFG, "home_wifi", "Home Wi-Fi", false, 32),
    ("nd-public", ND_CFG, "url_public", "Internet address", false, 120),
    ("nd-user", ND_CFG, "username", "Username", false, 64),
    ("nd-pass", ND_CFG, "password", "Password", true, 64),
    ("nd-key", ND_CFG, "api_key", "API key", true, 64),
    ("cl-url", ACCT, "bridge", "Bridge address", false, 120),
    ("cl-key", ACCT, "bridge_key", "Key", true, 128),
    ("memos-url", ACCT, "memos_url", "Address", false, 120),
    ("memos-token", ACCT, "memos_token", "Access token", true, 256),
    ("im-url", ACCT, "immich_url", "Home address", false, 120),
    ("im-public", ACCT, "immich_public", "Internet address", false, 120),
    ("im-key", ACCT, "immich_key", "API key", true, 128),
    ("tv", ACCT, "tv", "TV address", false, 64),
    ("ha-url", ACCT, "ha_url", "Address", false, 120),
    ("ha-token", ACCT, "ha_token", "Long-lived token", true, 400),
    ("wx-place", APPS_CFG, "weather_place", "Place", false, 60),
];

/// Weather units and Calculator decimals: (config value, shown as).
const WX_UNITS: [(&str, &str); 2] = [("c", "Celsius (°C)"), ("f", "Fahrenheit (°F)")];
const ALARM_VOL: [(&str, &str); 3] = [("low", "Low"), ("", "Medium"), ("high", "High")];
/// The readout's switches, in the order of hud::ITEMS.
const HUD_KEYS: [&str; 7] = ["hud-fps", "hud-frame", "hud-cpu", "hud-mem", "hud-temp", "hud-batt", "hud-wifi"];
/// Find my Brick: off, or looking for a call while awake. ("2", also waking from deep sleep to
/// look, works in Home but isn't offered until it has proved itself.)
const FIND: [(&str, &str); 2] = [("0", "Off"), ("1", "While awake")];
const CALC_DEC: [(&str, &str); 4] = [("", "As needed"), ("0", "None"), ("2", "2 places"), ("4", "4 places")];

/// Music streaming quality: (config value, shown as).
const QUALITY: [(&str, &str); 3] = [("original", "Original (lossless)"), ("mp3_320", "MP3 320 kbps"), ("mp3_192", "MP3 192 kbps")];

/// Saran's own Navidrome settings; the first time, UIPod's are copied (never written back).
fn nd_seed() {
    if std::path::Path::new(&file_path(ND_CFG)).exists() {
        return;
    }
    for p in ["/mnt/UDISK/Apps/UIPod.pak/uipod/navidrome.cfg", "/mnt/SDCARD/Tools/tg5040/UIPod.pak/uipod/navidrome.cfg"] {
        if let Ok(t) = std::fs::read_to_string(p) {
            let _ = std::fs::create_dir_all(conf::PRIVATE);
            let _ = std::fs::write(file_path(ND_CFG), t);
            return;
        }
    }
}

fn cfg_get(file: &str, key: &str) -> String {
    if file == ND_CFG {
        nd_seed();
    }
    // (the app options also have Saran's defaults, after the person's lines)
    let t = if file == APPS_CFG { conf::text(conf::APPS) } else { std::fs::read_to_string(file_path(file)).unwrap_or_default() };
    let v = t.lines().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
    // an older Navidrome config has one address ("url"): it is the home address
    if v.is_empty() && file == ND_CFG && key == "url_local" && cfg_get(file, "url_public").is_empty() {
        return t.lines().find_map(|l| l.strip_prefix("url=")).map(|v| v.trim().to_string()).unwrap_or_default();
    }
    v
}

/// Set one key, keeping every other line (and its order) as it was.
pub fn cfg_set(file: &str, key: &str, val: &str) {
    if file == ND_CFG {
        nd_seed();
    }
    let path = file_path(file);
    let t = std::fs::read_to_string(&path).unwrap_or_default();
    let mut done = false;
    let mut out: Vec<String> = t
        .lines()
        .map(|l| match l.split_once('=') {
            Some((k, _)) if k.trim() == key => {
                done = true;
                format!("{key}={val}")
            }
            _ => l.to_string(),
        })
        .collect();
    if !done {
        out.push(format!("{key}={val}"));
    }
    if let Some(d) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = format!("{path}.new");
    if std::fs::write(&tmp, out.join("\n") + "\n").is_ok() {
        // accounts and passwords: readable by their owner only
        if file != APPS_CFG {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        let _ = std::fs::rename(&tmp, &path);
    }
}

fn field(key: &str) -> Option<(&'static str, &'static str, &'static str, &'static str, bool, usize)> {
    FIELDS.iter().find(|f| f.0 == key).copied()
}

/// A text setting's row: its value, dots for a secret, or "Not set".
fn field_row(key: &'static str) -> SRow {
    let (_, file, k, label, secret, _) = field(key).unwrap();
    let v = cfg_get(file, k);
    let shown = if v.is_empty() {
        "Not set".to_string()
    } else if secret {
        "••••••••".to_string()
    } else {
        v
    };
    row(key, label, Ctl::Button(shown))
}

/// The password's row: it is used once and never kept, so what it shows is the result.
fn nd_signed_in() -> &'static str {
    let has = |k: &str| !cfg_get(ND_CFG, k).is_empty();
    if has("api_key") || has("token") || has("password") {
        "Signed in"
    } else {
        "Not set"
    }
}

/// The result of the last Test button (Music or Claude), shown on its row.
static TEST: std::sync::Mutex<Option<(&'static str, String)>> = std::sync::Mutex::new(None);

fn test_text(key: &str, idle: &str) -> String {
    TEST.lock().unwrap().as_ref().filter(|t| t.0 == key).map(|t| t.1.clone()).unwrap_or_else(|| idle.to_string())
}

/// Which Navidrome address Saran Music uses on this network (the same rule as the player).
fn nd_route(ssid: &str) -> String {
    let (local, public, home) = (cfg_get(ND_CFG, "url_local"), cfg_get(ND_CFG, "url_public"), cfg_get(ND_CFG, "home_wifi"));
    match (local.is_empty(), public.is_empty()) {
        (true, true) => "Not set up".into(),
        (false, true) => "Home address (the only one)".into(),
        (true, false) => "Internet address (the only one)".into(),
        _ if !home.is_empty() && ssid == home => format!("Home address · on {home}"),
        _ if home.is_empty() => "Home address if it answers".into(),
        _ => "Internet address".into(),
    }
}

/// The Navidrome address to use on this Wi-Fi.
fn nd_url(ssid: &str) -> String {
    let (local, public, home) = (cfg_get(ND_CFG, "url_local"), cfg_get(ND_CFG, "url_public"), cfg_get(ND_CFG, "home_wifi"));
    let url = if !local.is_empty() && (public.is_empty() || (!home.is_empty() && ssid == home) || home.is_empty()) { local } else { public };
    url.trim_end_matches('/').to_string()
}

/// Does the server take this sign-in? Ok, or what went wrong in plain words.
fn nd_ping(url: &str, auth: &str) -> Result<(), String> {
    if url.is_empty() {
        return Err("No address set".into());
    }
    match ureq::get(&format!("{url}/rest/ping?{auth}&v=1.16.1&c=SaranPod&f=json")).timeout(std::time::Duration::from_secs(6)).call().map(|r| r.into_json::<serde_json::Value>()) {
        Ok(Ok(v)) if v["subsonic-response"]["status"] == "ok" => Ok(()),
        Ok(Ok(v)) => Err(v["subsonic-response"]["error"]["message"].as_str().map(|m| format!("Server says: {m}")).unwrap_or_else(|| "Unexpected answer".into())),
        Ok(Err(_)) => Err("Not a Navidrome server".into()),
        Err(ureq::Error::Status(c, _)) => Err(format!("Server error {c}")),
        Err(_) => Err("Can't reach it".into()),
    }
}

/// Ask the Navidrome server (the address in use) for a ping, in the background.
fn nd_test(ssid: String) {
    *TEST.lock().unwrap() = Some(("nd-test", "Testing…".into()));
    std::thread::spawn(move || {
        let t0 = std::time::Instant::now();
        let auth = conf::navidrome_auth(&std::fs::read_to_string(file_path(ND_CFG)).unwrap_or_default());
        let msg = nd_ping(&nd_url(&ssid), &auth).map(|_| format!("Connected · {} ms", t0.elapsed().as_millis())).unwrap_or_else(|e| e);
        *TEST.lock().unwrap() = Some(("nd-test", msg));
    });
}

/// Sign in to Navidrome with a password that is used now and never written down: the Brick
/// gets an API key of its own (listed on the server under Players, where it can be revoked),
/// or on a server without keys a salted token. Nothing changes unless the new one works.
fn nd_sign_in(ssid: &str, password: &str) -> Result<(), String> {
    let (url, user) = (nd_url(ssid), cfg_get(ND_CFG, "username"));
    if user.is_empty() {
        return Err("Enter the username first".into());
    }
    let (token, salt) = conf::navidrome_token(password);
    nd_ping(&url, &conf::navidrome_auth(&format!("username={user}\ntoken={token}\nsalt={salt}")))?;
    let (key, token, salt) = match nd_make_key(&url, &user, password) {
        Some(k) => (k, String::new(), String::new()),
        None => (String::new(), token, salt),
    };
    cfg_set(ND_CFG, "token", &token);
    cfg_set(ND_CFG, "salt", &salt);
    cfg_set(ND_CFG, "api_key", &key);
    cfg_set(ND_CFG, "password", "");
    saranpod_ui::log(if key.is_empty() { "music server: signed in with a token (it has no API keys)" } else { "music server: signed in with an API key" });
    Ok(())
}

/// Have the server make an API key for this Brick (Navidrome 0.65 and later), and try it.
fn nd_make_key(url: &str, user: &str, password: &str) -> Option<String> {
    let wait = std::time::Duration::from_secs(6);
    let v: serde_json::Value = ureq::post(&format!("{url}/auth/login")).timeout(wait).send_json(serde_json::json!({ "username": user, "password": password })).ok()?.into_json().ok()?;
    let bearer = format!("Bearer {}", v["token"].as_str()?);
    let key = format!("nds_{}", conf::random_text(22));
    let made: serde_json::Value = ureq::post(&format!("{url}/api/player")).timeout(wait).set("X-ND-Authorization", &bearer).send_json(serde_json::json!({ "name": "Saran OS", "apiKey": key })).ok()?.into_json().ok()?;
    if nd_ping(url, &conf::navidrome_auth(&format!("api_key={key}"))).is_ok() {
        return Some(key);
    }
    if let Some(id) = made["id"].as_str() {
        let _ = ureq::delete(&format!("{url}/api/player/{id}")).timeout(wait).set("X-ND-Authorization", &bearer).call();
    }
    None
}

/// A password an older Saran (or UIPod) wrote down: changed for a key once the server can be
/// reached. Until then Music goes on working as before.
pub fn nd_upgrade() {
    std::thread::spawn(|| {
        for wait in [15, 60, 300] {
            let pass = cfg_get(ND_CFG, "password");
            if pass.is_empty() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(wait));
            match nd_sign_in(&saranpod_ui::sys::ssid(), &pass) {
                Ok(()) => return,
                Err(e) => saranpod_ui::log(&format!("music server: password not changed for a key yet: {e}")),
            }
        }
    });
}

/// Is Claude's bridge answering (the same address and key the widgets use)?
fn claude_test() {
    *TEST.lock().unwrap() = Some(("cl-test", "Testing…".into()));
    std::thread::spawn(move || {
        let (url, key) = (cfg_get(ACCT, "bridge"), cfg_get(ACCT, "bridge_key"));
        let msg = if url.is_empty() || key.is_empty() {
            "Address and key needed".to_string()
        } else {
            match ureq::get(&format!("{}/status", url.trim_end_matches('/'))).set("X-Key", &key).timeout(std::time::Duration::from_secs(5)).call() {
                Ok(_) => "Connected".into(),
                Err(ureq::Error::Status(401 | 403, _)) => "Wrong key".into(),
                Err(ureq::Error::Status(c, _)) => format!("Bridge error {c}"),
                Err(_) => "Can't reach the computer".into(),
            }
        };
        *TEST.lock().unwrap() = Some(("cl-test", msg));
    });
}

/// Time zones offered in General › Date & Time: (zone, shown as).
pub const ALL_ZONES: [(&str, &str); 47] = [
    ("Pacific/Honolulu", "Honolulu"), ("America/Los_Angeles", "Los Angeles"), ("America/Vancouver", "Vancouver"), ("America/Denver", "Denver"),
    ("America/Chicago", "Chicago"), ("America/Mexico_City", "Mexico City"), ("America/New_York", "New York"), ("America/Toronto", "Toronto"),
    ("America/Sao_Paulo", "São Paulo"), ("UTC", "UTC"), ("Europe/London", "London"), ("Europe/Lisbon", "Lisbon"), ("Europe/Paris", "Paris"),
    ("Europe/Berlin", "Berlin"), ("Africa/Johannesburg", "Johannesburg"), 
    ("Africa/Nairobi", "Nairobi"), ("Europe/Moscow", "Moscow"), ("Asia/Kolkata", "India"),
    ("Asia/Bangkok", "Bangkok"), ("Asia/Singapore", "Singapore"), ("Asia/Shanghai", "China"),
    ("Australia/Perth", "Perth"), ("Asia/Tokyo", "Tokyo"), ("Asia/Seoul", "Seoul"), ("Australia/Darwin", "Darwin"), ("Australia/Adelaide", "Adelaide"),
    ("Australia/Brisbane", "Brisbane"), ("Australia/Sydney", "Sydney · Melbourne"), ("Australia/Hobart", "Hobart"), ("Pacific/Auckland", "Auckland"),
    // cities in India: India's time ("zone#city" names the city; zone_offset uses the zone)
    ("Asia/Kolkata#New Delhi", "New Delhi"), ("Asia/Kolkata#Mumbai", "Mumbai"), ("Asia/Kolkata#Bengaluru", "Bengaluru"), ("Asia/Kolkata#Chennai", "Chennai"), ("Asia/Kolkata#Kolkata", "Kolkata"), ("Asia/Kolkata#Pune", "Pune"), ("Asia/Kolkata#Ahmedabad", "Ahmedabad"), ("Asia/Kolkata#Jaipur", "Jaipur"), ("Asia/Kolkata#Lucknow", "Lucknow"), ("Asia/Kolkata#Varanasi", "Varanasi"), ("Asia/Kolkata#Ayodhya", "Ayodhya"), ("Asia/Kolkata#Visakhapatnam", "Visakhapatnam"), ("Asia/Kolkata#Vijayawada", "Vijayawada"), ("Asia/Kolkata#Tirupati", "Tirupati"), ("Asia/Kolkata#Sriharikota", "Sriharikota"), ("Asia/Kolkata#Kochi", "Kochi"), ("Asia/Kolkata#Thiruvananthapuram", "Thiruvananthapuram"),
];

/// The cities Saran offers: India first, then the rest west to east, without any place the
/// person chose to hide (one time zone or city name a line in the SD card's
/// Saran/Data/hidden-places.txt; lines starting with # are notes).
pub fn zones() -> &'static [(&'static str, &'static str)] {
    static Z: std::sync::OnceLock<Vec<(&'static str, &'static str)>> = std::sync::OnceLock::new();
    Z.get_or_init(|| {
        let hidden: Vec<String> = std::fs::read_to_string("/mnt/SDCARD/Saran/Data/hidden-places.txt")
            .unwrap_or_default()
            .lines()
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        let shown = |z: &&(&str, &str)| !hidden.iter().any(|h| *h == z.0.to_lowercase() || *h == z.1.to_lowercase());
        let india = |z: &&(&str, &str)| z.0.split('#').next() == Some("Asia/Kolkata");
        ALL_ZONES.iter().filter(india).chain(ALL_ZONES.iter().filter(|z| !india(z))).filter(shown).copied().collect()
    })
}

/// A short city name for a clock face: "SYD", "IND", "UTC".
pub fn zone_short(zone: &str) -> String {
    let label = ALL_ZONES.iter().find(|z| z.0 == zone).map(|z| z.1.to_string()).unwrap_or_else(|| zone.rsplit('/').next().unwrap_or(zone).replace('_', " "));
    label.chars().filter(|c| c.is_alphabetic()).take(3).collect::<String>().to_uppercase()
}

/// The zone in use ("Australia/Brisbane").
pub fn zone_now() -> String {
    std::fs::read_link("/tmp/localtime").ok().and_then(|p| p.to_str().and_then(|s| s.split("zoneinfo/").nth(1)).map(String::from)).unwrap_or_else(|| "UTC".into())
}

/// The list for the pop-up: the zones above, plus the current one if it isn't among them.
fn zone_list() -> Vec<(String, &'static str)> {
    // the Brick's own time zone: real zones only (the Indian cities all share India's)
    let mut v: Vec<(String, &'static str)> = zones().iter().filter(|z| !z.0.contains('#')).map(|z| (z.0.to_string(), z.1)).collect();
    let cur = zone_now();
    if !v.iter().any(|z| z.0 == cur) {
        let label: &'static str = Box::leak(cur.replace('_', " ").into_boxed_str());
        v.insert(0, (cur, label));
    }
    v
}

unsafe extern "C" {
    pub fn tzset();
}

/// A line from a battery file in sysfs.
fn bat(f: &str) -> Option<i64> {
    std::fs::read_to_string(format!("/sys/class/power_supply/axp2202-battery/{f}")).ok()?.trim().parse().ok()
}

fn read_trim(p: &str) -> String {
    std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// Charge cycles counted by Saran (sysd), with since when: "0.4 · counted since 17 Dec".
fn cycles() -> String {
    let t = std::fs::read_to_string(conf::state(conf::BATTERY_CYCLES)).unwrap_or_default();
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).and_then(|v| v.trim().parse::<i64>().ok());
    let (Some(since), Some(pct)) = (get("since"), get("percent")) else { return "Counting starts soon".into() };
    let day = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let t = since as libc::time_t;
        libc::localtime_r(&t, &mut tm);
        format!("{} {}", tm.tm_mday, ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][tm.tm_mon as usize % 12])
    };
    format!("{:.1} · counted since {day}", pct as f32 / 100.0)
}

/// "2 h 15 min" from seconds.
fn hm(secs: i64) -> String {
    let m = secs / 60;
    if m >= 60 { format!("{} h {} min", m / 60, m % 60) } else { format!("{m} min") }
}

enum Ctl {
    Toggle(bool),
    Slider(i32, i32, i32),                     // value, min, max
    Popup(usize, Vec<&'static str>, Vec<u32>), // choice, options, colour dots (or none)
    Info(String),
    Button(String), // a row that does something on A; the text is shown on the right
}

struct SRow {
    key: &'static str,
    label: String,
    ctl: Ctl,
}

struct Group {
    title: &'static str,
    rows: Vec<SRow>,
}

impl SetUi {
    pub fn typing(&self) -> bool {
        self.kb.is_some()
    }
    /// Settings opened on one section (by its name in ALL_CATS), with the focus in it.
    /// Where you are, to carry on from later; none while something is being typed or chosen.
    pub fn place(&self) -> Option<String> {
        let plain = self.kb.is_none() && self.wjoin.is_none() && self.popup.is_none() && self.viewer.is_none() && self.wpick.is_none();
        plain.then(|| format!("{},{},{}", self.cat, self.row, self.right as u8))
    }

    pub fn back_to(t: &str) -> SetUi {
        let v: Vec<usize> = t.split(',').filter_map(|n| n.parse().ok()).collect();
        match v[..] {
            [cat, row, right] if cat < cats().len() => SetUi { cat, row, right: right == 1, ..Default::default() },
            _ => SetUi::default(),
        }
    }

    pub fn at(name: &str) -> SetUi {
        SetUi { cat: cats().iter().position(|c| c.0 == name).unwrap_or(0), right: true, ..Default::default() }
    }
}

#[derive(Default)]
pub struct SetUi {
    cat: usize,
    right: bool,         // focus in the right pane
    row: usize,          // focused control (index among controls, not info rows)
    popup: Option<usize>, // open pop-up menu: highlighted option
    preview: Option<(String, Pixmap)>, // style preview picture, and what it shows
    kb: Option<(&'static str, Keyboard)>, // the on-screen keyboard, and the setting it writes
    wjoin: Option<WJoin>,                  // a Wi-Fi network being joined, between keyboards
    viewer: Option<crate::logs::Viewer>,  // a log open full screen
    wpick: Option<crate::wallpick::Picker>, // the wallpaper picker, full screen
    confirm: Option<(String, std::time::Instant)>, // a task waiting for a second A
    more: usize, // rows scrolled past the last control (info below it: credits, storage…)
}

/// How far a page's content reaches (the same layout `draw` uses), and the room it has.
fn content_height(groups: &[Group]) -> (f32, f32) {
    let mut y = 52.0;
    for gr in groups {
        if !gr.title.is_empty() {
            y += 32.0;
        }
        y += gr.rows.len() as f32 * 64.0 + 22.0;
    }
    (y, H as f32 - 76.0 - 72.0)
}

/// A row key for a log: "log:<path>", made once per path.
fn log_key(path: &str) -> &'static str {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    static KEYS: LazyLock<Mutex<HashMap<String, &'static str>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut k = KEYS.lock().unwrap();
    k.entry(path.to_string()).or_insert_with(|| Box::leak(format!("log:{path}").into_boxed_str()))
}

/// Present while Remote Login is turned off (saranpod-sshd waits for it to go).
fn ssh_off() -> String {
    conf::settings(conf::SSH_OFF)
}

fn row(key: &'static str, label: impl Into<String>, ctl: Ctl) -> SRow {
    SRow { key, label: label.into(), ctl }
}

fn info(label: &str, v: impl Into<String>) -> SRow {
    row("", label, Ctl::Info(v.into()))
}

fn page(app: &App, cat: usize) -> Vec<Group> {
    let st = saranpod_hw::load();
    let (out_kind, out_name) = app.sys.audio_out();
    match cats().get(cat).map(|c| c.0).unwrap_or("About") {
        "System" => {
            use crate::tasks::Kind;
            let confirm = app.set.as_ref().and_then(|u| u.confirm.clone()).filter(|(_, t)| t.elapsed().as_secs() < 3).map(|(k, _)| k);
            let running = crate::tasks::list()
                .into_iter()
                .map(|t| {
                    let ctl = match t.kind {
                        Kind::App | Kind::Service if confirm.as_deref() == Some(t.key.as_str()) => {
                            Ctl::Button(if t.kind == Kind::App { "Press A again to stop".into() } else { "Press A again to restart".into() })
                        }
                        Kind::App | Kind::Service => Ctl::Button(t.info()),
                        _ => Ctl::Info(t.info()),
                    };
                    row(log_key(&t.key), t.name, ctl)
                })
                .collect();
            let logs = crate::logs::list().into_iter().map(|l| row(log_key(&l.path), l.name.clone(), Ctl::Button(l.info()))).collect();
            let pass = saranpod_ui::lock::is_set();
            let mut code = vec![row("pass", "Passcode", Ctl::Button(if pass { "Change" } else { "Set" }.into()))];
            if pass {
                code.push(row("pass-after", "Require passcode", Ctl::Popup(saranpod_ui::lock::after(), saranpod_ui::lock::AFTER.iter().map(|a| a.0).collect(), vec![])));
                code.push(row("pass-off", "Turn passcode off", Ctl::Button("Turn off".into())));
            }
            let lock_look = pass.then(|| Group {
                title: "Lock screen · any theme with any layout",
                rows: vec![
                    row("lock-theme", "Theme", Ctl::Popup(saranpod_ui::lock::theme(), saranpod_ui::lock::THEMES.to_vec(), vec![])),
                    row("lock-layout", "Layout", Ctl::Popup(saranpod_ui::lock::layout(), saranpod_ui::lock::LAYOUTS.to_vec(), vec![])),
                    row("lock-now", "See it now", Ctl::Button("Lock".into())),
                ],
            });
            let mut all = vec![
                Group { title: "Passcode · for the lock screen and new apps", rows: code },
                Group {
                    title: "Buttons",
                    rows: vec![
                        row("led1", "Left light button", Ctl::Popup(app.cfg.led[0], crate::LED_ACTIONS.to_vec(), vec![])),
                        row("led2", "Right light button", Ctl::Popup(app.cfg.led[1], crate::LED_ACTIONS.to_vec(), vec![])),
                    ],
                },
                Group { title: "Something not working?", rows: vec![row("report", "Report a problem", Ctl::Button("Make".into()))] },
                Group { title: "Running · A stops an app or restarts a service", rows: running },
                Group { title: "Logs · newest first", rows: logs },
            ];
            if let Some(l) = lock_look {
                all.insert(1, l);
            }
            all
        }
        "Wi-Fi" => {
            let mut groups = vec![
                Group { title: "", rows: vec![row("wifi", "Wi-Fi", Ctl::Toggle(st.wifi))] },
                Group {
                    title: "Network",
                    rows: vec![
                        info("Name", if app.stats.ssid.is_empty() { "Not connected".to_string() } else { app.stats.ssid.clone() }),
                        info("IP address", if app.stats.ip.is_empty() { "—".to_string() } else { app.stats.ip.clone() }),
                    ],
                },
            ];
            if st.wifi {
                wifi::watch();
                let w = wifi::STATE.lock().unwrap();
                let in_range = |ssid: &str| w.nets.iter().any(|n| n.ssid == ssid);
                let mine: Vec<SRow> = w
                    .saved
                    .iter()
                    .map(|n| {
                        let st = match &w.busy {
                            Some((b, what)) if *b == n.ssid => what.clone(),
                            _ if n.current || app.stats.ssid == n.ssid => "Connected".into(),
                            _ if in_range(&n.ssid) => "Join".into(),
                            _ => "Not in range".into(),
                        };
                        row(wifi::key(format!("wfs:{}", n.id)), n.ssid.clone(), Ctl::Button(st))
                    })
                    .collect();
                groups.push(Group { title: "My networks · X forgets", rows: if mine.is_empty() { vec![info(if w.loaded { "None yet" } else { "Loading…" }, "")] } else { mine } });
                let mut other = vec![row("wifi-search", "Search again", Ctl::Button(if w.scanning { "Searching…".into() } else { "Search".into() }))];
                other.extend(
                    w.nets
                        .iter()
                        .filter(|n| !w.saved.iter().any(|m| m.ssid == n.ssid))
                        .map(|n| row(wifi::key(format!("wf:{}", n.ssid)), n.ssid.clone(), Ctl::Button(n.status(&w.busy)))),
                );
                other.push(row("wifi-other", "Join other network…", Ctl::Button("Hidden".into())));
                groups.push(Group { title: "Networks nearby", rows: other });
            }
            groups
        }
        "Bluetooth" => {
            let _ = &out_kind;
            let mut groups = vec![Group { title: "", rows: vec![row("bluetooth", "Bluetooth", Ctl::Toggle(st.bluetooth))] }];
            if st.bluetooth {
                bt::watch();
                let b = bt::STATE.lock().unwrap();
                let mine: Vec<SRow> = b.devs.iter().filter(|d| d.paired).map(|d| row(bt::key(&d.mac), d.label(), Ctl::Button(d.status(&b.busy)))).collect();
                groups.push(Group { title: "My devices", rows: if mine.is_empty() { vec![info("None yet", "")] } else { mine } });
                // the icon each device shows everywhere (status bar, Now Playing, Home, Control Centre)
                let icons: Vec<SRow> = b
                    .devs
                    .iter()
                    .filter(|d| d.paired)
                    .map(|d| {
                        let cur = saranpod_ui::sys::bt_icon(&d.mac);
                        let i = saranpod_ui::sys::BT_ICONS.iter().position(|k| k.0 == cur).unwrap_or(0);
                        row(log_key(&format!("bticon:{}", d.mac)), d.label(), Ctl::Popup(i, saranpod_ui::sys::BT_ICONS.iter().map(|k| k.1).collect(), vec![]))
                    })
                    .collect();
                if !icons.is_empty() {
                    groups.push(Group { title: "Device icons", rows: icons });
                }
                let mut other: Vec<SRow> = vec![row("bt-scan", "Search for devices", Ctl::Button(if b.scanning { "Searching…".into() } else { "Search".into() }))];
                other.extend(b.devs.iter().filter(|d| !d.paired && d.named()).map(|d| row(bt::key(&d.mac), d.label(), Ctl::Button(d.status(&b.busy)))));
                groups.push(Group { title: "Other devices", rows: other });
                groups.push(Group { title: "", rows: vec![info("Tip", "A: connect · X: forget")] });
            }
            groups
        }
        "Sound" => vec![
            Group { title: "Output", rows: vec![info("Playing through", out_name.clone())] },
            Group { title: "Music", rows: vec![row("musicapp", "Music app", Ctl::Popup(music_app_index(), music_apps(), vec![]))] },
            Group { title: "Volume", rows: vec![row("volume", "Volume", Ctl::Slider(st.volume(), 0, saranpod_hw::VOLUME_MAX))] },
            Group { title: "Side switch", rows: vec![info("Mute switch", if st.mute { "Muted" } else { "Sound on" })] },
        ],
        "Display" => vec![
            Group { title: "Brightness", rows: vec![row("brightness", "Brightness", Ctl::Slider(st.brightness, 0, saranpod_hw::BRIGHTNESS_MAX))] },
            Group {
                title: "Screen · Power turns it back on",
                rows: vec![
                    row("autolock", "Auto-Lock", Ctl::Popup(app.cfg.autolock, crate::AUTOLOCK.iter().map(|a| a.0).collect(), vec![])),
                    row("deep_sleep", "Deep Sleep", Ctl::Popup(app.cfg.deep_sleep, crate::DEEP_SLEEP.iter().map(|a| a.0).collect(), vec![])),
                ],
            },
            Group { title: "Screen care · fades a still image left behind", rows: vec![row("refresh", "Clear ghosting", Ctl::Button("Start · 10 min".into()))] },
            Group { title: "Text", rows: vec![row("textsize", "Text size", Ctl::Popup(gfx::text_size(), gfx::TEXT_SIZES.iter().map(|t| t.0).collect(), vec![]))] },
            Group { title: "Movement · screens fade instead of sliding", rows: vec![row("reduce-motion", "Reduce Motion", Ctl::Toggle(crate::anim::reduced()))] },
            Group {
                title: "Colour",
                rows: vec![
                    row("warmth", "Warmth", Ctl::Slider(st.colortemp, 0, saranpod_hw::COLORTEMP_MAX)),
                    row("contrast", "Contrast", Ctl::Slider(st.contrast, -4, 5)),
                    row("saturation", "Saturation", Ctl::Slider(st.saturation, -5, 5)),
                    row("exposure", "Exposure", Ctl::Slider(st.exposure, -4, 5)),
                    row("vivid", "Vivid wallpaper", Ctl::Slider(gfx::vivid(), 0, gfx::VIVID_MAX)),
                ],
            },
            Group {
                title: "Colour Filters · not in games",
                rows: {
                    let f = filter::get();
                    let mut v = vec![row("filter", "Filter", Ctl::Popup(f.kind, filter::KINDS.iter().map(|k| k.1).collect(), vec![]))];
                    if f.kind > 0 {
                        v.push(row("filter-k", "Intensity", Ctl::Slider(f.strength, 0, filter::STRENGTH_MAX)));
                    }
                    if filter::KINDS[f.kind].0 == "tint" {
                        v.push(row("filter-hue", "Tint colour", Ctl::Slider(f.hue, 0, filter::HUE_MAX)));
                    }
                    v
                },
            },
            Group {
                title: "White balance · less blue is warmer",
                rows: vec![
                    row("cal", "Adjust colours", Ctl::Toggle(st.cal.0)),
                    row("cal-r", "Red", Ctl::Slider(st.cal.1, CAL_MIN, 100)),
                    row("cal-g", "Green", Ctl::Slider(st.cal.2, CAL_MIN, 100)),
                    row("cal-b", "Blue", Ctl::Slider(st.cal.3, CAL_MIN, 100)),
                    row("cal-reset", "Reset all colours", Ctl::Button("Reset".into())),
                ],
            },
        ],
        "Appearance" => {
            let fam = gfx::font_in_use();
            let fams = gfx::font_families();
            let fi = fams.iter().position(|f| f.0 == fam).unwrap_or(0);
            let key = accent_choice().unwrap_or_else(|| if app.cfg.follow_theme { "theme".into() } else { "red".into() });
            let ai = ACCENTS.iter().position(|a| a.0 == key).unwrap_or(0);
            let dots = ACCENTS.iter().map(|a| if a.2 == 0 { app.theme.theme_accent.unwrap_or(gfx::RED) } else { a.2 }).collect();
            let steps = gfx::shape_steps();
            let srow = |i: usize| {
                let (k, label, lo, hi, _) = gfx::SHAPE_KEYS[i];
                row(k, label, Ctl::Slider(steps[i], lo, hi))
            };
            let mut groups = vec![
                Group {
                    title: "Look",
                    rows: vec![row("mode", "Mode", Ctl::Popup(mode::choice(), mode::MODES.iter().map(|m| m.1).collect(), vec![])), row("look", "Style", Ctl::Popup(gfx::LOOKS.iter().position(|l| l.0 == gfx::look()).unwrap_or(0), gfx::LOOKS.iter().map(|l| l.1).collect(), vec![]))],
                },
                Group { title: "Shape · every style", rows: vec![srow(0), srow(1)] },
            ];
            if gfx::liquid() {
                let mut rows: Vec<SRow> = (2..gfx::SHAPE_KEYS.len()).map(srow).collect();
                rows.push(row("shapereset", "Reset to the desktop's glass", Ctl::Button(String::new())));
                groups.push(Group { title: "Liquid glass", rows });
            }
            groups.extend(vec![
                Group { title: "Text", rows: vec![row("font", "Font", Ctl::Popup(fi, fams.iter().map(|f| f.1).collect(), vec![]))] },
                Group {
                    title: "Colour",
                    rows: vec![
                        row("accent", "Accent colour", Ctl::Popup(ai, ACCENTS.iter().map(|a| a.1).collect(), dots)),
                        row("wallpaper", "Wallpaper", Ctl::Toggle(app.cfg.wallpaper)),
                        row("wallpick", "Choose wallpaper", Ctl::Button(crate::wallpick::name(&app.cfg.wp))),
                    ],
                },
            ]);
            groups
        }
        "Home Screen" => {
            let hidden = crate::hidden_apps();
            let mut groups = vec![
            Group {
                title: "Menu",
                rows: vec![
                    row("hometitle", "Title", Ctl::Button(app.cfg.title.clone())),
                    row("menustyle", "Menu style", Ctl::Popup(app.cfg.tiles as usize, vec!["List", "Tiles"], vec![])),
                ],
            },
            Group {
                title: "Layout",
                rows: vec![
                    row("homelayout", "Home", Ctl::Popup(app.cfg.layout, crate::HOME_LAYOUTS.to_vec(), vec![])),
                    row("titlecard", "Title card", Ctl::Toggle(app.cfg.title_card)),
                    row("small0", "Small widget, left", Ctl::Popup(crate::SMALL_KINDS.iter().position(|k| k.0 == app.cfg.small[0]).unwrap_or(0), crate::SMALL_KINDS.iter().map(|k| k.1).collect(), vec![])),
                    row("small1", "Small widget, right", Ctl::Popup(crate::SMALL_KINDS.iter().position(|k| k.0 == app.cfg.small[1]).unwrap_or(1), crate::SMALL_KINDS.iter().map(|k| k.1).collect(), vec![])),
                    row("musiccard", "Music card", Ctl::Popup(app.cfg.music_card, crate::MUSIC_CARD.to_vec(), vec![])),
                    row("homeboxes", "Box behind icons, Home", Ctl::Toggle(app.cfg.home_boxes)),
                    row("libboxes", "Box behind icons, App Library", Ctl::Toggle(app.cfg.lib_boxes)),
                    row("wcolour", "Widgets", Ctl::Popup(app.cfg.widget_colour as usize, vec!["Glass", "Colour"], vec![])),
                ],
            },
            Group {
                title: "Music",
                rows: vec![
                    row("widget", "Music widget", Ctl::Popup(app.widget_style, WIDGET_STYLES.to_vec(), vec![])),
                    row("player", "Now Playing", Ctl::Popup(app.np_style, STYLES.to_vec(), vec![])),
                ],
            },
            Group {
                title: "Clock",
                rows: vec![
                    row("clock12", "12-hour clock", Ctl::Toggle(app.cfg.clock12)),
                    row("datefmt", "Date format", Ctl::Popup(app.cfg.datefmt, DATE_FORMATS.to_vec(), vec![])),
                    row("clocks", "Clock widgets", Ctl::Toggle(app.cfg.clocks)),
                    row("standby", "StandBy while charging", Ctl::Toggle(app.cfg.standby)),
                    row("standby-face", "StandBy clock", Ctl::Popup(saranpod_ui::standby::face(), saranpod_ui::standby::FACES.to_vec(), vec![])),
                    row("standby_off", "StandBy screen off", Ctl::Popup(app.cfg.standby_off, crate::STANDBY_OFF.iter().map(|a| a.0).collect(), vec![])),
                    row("world", "World Clock city", Ctl::Popup(zones().iter().position(|z| z.0 == app.cfg.world).unwrap_or(0), zones().iter().map(|z| z.1).collect(), vec![])),
                ],
            },
            ];
            if !hidden.is_empty() {
                let rows = hidden.iter().map(|h| row(log_key(&format!("hid:{h}")), crate::display_name_of(&crate::pak_name(h)), Ctl::Button("Show".into()))).collect();
                groups.push(Group { title: "Hidden apps · A shows it again", rows });
            }
            groups
        }
        "Sharing" => {
            let on = !std::path::Path::new(&ssh_off()).exists();
            let listening = std::fs::read_to_string("/proc/net/tcp").map(|t| t.contains(":0016 00000000:0000 0A")).unwrap_or(false);
            let ip = if app.stats.ip.is_empty() { "<Brick's IP>".to_string() } else { app.stats.ip.clone() };
            vec![
                Group { title: "", rows: vec![row("ssh", "Remote Login (SSH)", Ctl::Toggle(on))] },
                Group {
                    title: "AirPlay · play from an iPhone, iPad or Mac",
                    rows: vec![
                        row("airplay-rx", "AirPlay Receiver", Ctl::Toggle(std::fs::read_to_string(conf::settings("airplay")).map(|s| s.trim() != "0").unwrap_or(true))),
                        info("Shows as", if app.cfg.title.is_empty() { "SaranPod".to_string() } else { app.cfg.title.clone() }),
                    ],
                },
                Group {
                    title: "Connect from a computer",
                    rows: vec![
                        info("Command", format!("ssh root@{ip}")),
                        info("Status", match (on, listening) {
                            (true, true) => "On · port 22",
                            (true, false) => "Starting…",
                            (false, _) => "Off",
                        }),
                        info("Sign-in", "SSH key only"),
                        info("Also", "SFTP and scp"),
                    ],
                },
            ]
        }
        "Battery" => {
            let (b, chg) = app.sys.battery();
            let mut now = vec![info("Battery level", format!("{b}%")), info("Power", if chg { "Charging" } else { "On battery" })];
            // the fuel gauge's own estimates (seconds; 0 or missing when it doesn't know)
            match (chg, bat(if chg { "time_to_full_now" } else { "time_to_empty_now" })) {
                (true, Some(t)) if t > 0 && b < 100 => now.push(info("Full in", format!("about {}", hm(t)))),
                (false, Some(t)) if t > 0 => now.push(info("Lasts", format!("about {}", hm(t)))),
                _ => {}
            }
            let health = read_trim("/sys/class/power_supply/axp2202-battery/health");
            vec![
                Group { title: "", rows: now },
                Group {
                    title: "Health",
                    rows: vec![
                        info("Condition", if health.is_empty() { "Unknown".to_string() } else { health }),
                        info("Maximum capacity", "Not reported by the battery"),
                        info("Charge cycles", cycles()),
                        info("Capacity", bat("energy_full_design").or(bat("charge_full")).map(|c| format!("{c} mAh")).unwrap_or_else(|| "—".into())),
                        info("Temperature", bat("temp").map(|t| format!("{:.1} °C", t as f32 / 10.0)).unwrap_or_else(|| "—".into())),
                        info("Voltage", bat("voltage_now").map(|v| format!("{:.2} V", v as f32 / 1e6)).unwrap_or_else(|| "—".into())),
                    ],
                },
                Group { title: "", rows: vec![info("Turns off at", "3% · work is saved")] },
            ]
        }
        "Music" => {
            let qi = QUALITY.iter().position(|q| q.0 == cfg_get(ND_CFG, "quality")).unwrap_or(0);
            let ssid = app.stats.ssid.clone();
            vec![
                Group { title: "", rows: vec![info("Using now", nd_route(&ssid)), row("nd-test", "Test connection", Ctl::Button(test_text("nd-test", "Test")))] },
                Group { title: "Navidrome server", rows: vec![field_row("nd-local"), field_row("nd-wifi"), field_row("nd-public")] },
                Group { title: "Account", rows: vec![field_row("nd-user"), row("nd-pass", "Password", Ctl::Button(nd_signed_in().into())), field_row("nd-key")] },
                Group {
                    title: "Playback",
                    rows: vec![
                        row("ndq", "Streaming quality", Ctl::Popup(qi, QUALITY.iter().map(|q| q.1).collect(), vec![])),
                        row("musicapp", "Music app", Ctl::Popup(music_app_index(), music_apps(), vec![])),
                        row("motion", "Moving Artwork", Ctl::Toggle(!std::path::Path::new(&conf::settings(saranpod_ui::motion::OFF)).exists())),
                    ],
                },
                Group { title: "", rows: vec![info("Your own loops", "SD: Saran/Data/motion/own")] },
                Group { title: "", rows: vec![info("SD card songs", "Play without internet")] },
            ]
        }
        "Apps" => {
            let cities = crate::stock::app_cfg("clocks").map(|c| c.split(',').filter(|s| !s.is_empty()).count()).unwrap_or(3);
            let units = WX_UNITS.iter().position(|u| Some(u.0.to_string()) == crate::stock::app_cfg("weather_units")).unwrap_or(0);
            let vol = ALARM_VOL.iter().position(|u| Some(u.0.to_string()) == crate::stock::app_cfg("alarm_volume")).unwrap_or(1);
            let dec = CALC_DEC.iter().position(|u| Some(u.0.to_string()) == crate::stock::app_cfg("calc_decimals")).unwrap_or(0);
            vec![
                Group {
                    title: "Clock",
                    rows: vec![
                        row("open-clockapp", "Open Clock", Ctl::Button(String::new())),
                        row("alarm-vol", "Alarm volume", Ctl::Popup(vol, ALARM_VOL.iter().map(|u| u.1).collect(), vec![])),
                        info("World cities", format!("{cities} · add in Clock › World")),
                        row("world", "World Clock widget city", Ctl::Popup(zones().iter().position(|z| z.0 == app.cfg.world).unwrap_or(0), zones().iter().map(|z| z.1).collect(), vec![])),
                        row("clock12", "12-hour clock", Ctl::Toggle(app.cfg.clock12)),
                    ],
                },
                Group {
                    title: "Weather",
                    rows: vec![
                        row("open-weather", "Open Weather", Ctl::Button(String::new())),
                        field_row("wx-place"),
                        row("wx-units", "Units", Ctl::Popup(units, WX_UNITS.iter().map(|u| u.1).collect(), vec![])),
                    ],
                },
                Group {
                    title: "Calculator",
                    rows: vec![row("open-calc", "Open Calculator", Ctl::Button(String::new())), row("calc-dec", "Decimals", Ctl::Popup(dec, CALC_DEC.iter().map(|u| u.1).collect(), vec![]))],
                },
                Group { title: "Notes", rows: vec![row("open-notes", "Open Notes", Ctl::Button(String::new())), info("Kept in", "Memos · Settings › Accounts")] },
                Group { title: "Panchang", rows: vec![row("open-panchang", "Open Panchang", Ctl::Button(String::new())), info("Sunrise for", "The Weather place"), row("pan-morning", "Tell me at sunrise", Ctl::Toggle(crate::stock::app_cfg("panchang_morning").as_deref() == Some("1")))] },
                Group {
                    title: "Find my Brick",
                    rows: vec![
                        row("find", "Ring when I call it", Ctl::Popup(FIND.iter().position(|f| Some(f.0.to_string()) == crate::stock::app_cfg("find")).unwrap_or(0), FIND.iter().map(|f| f.1).collect(), vec![])),
                        info("To call it", if conf::account("memos_url").is_some() { "Write #findmybrick in Memos" } else { "Needs Memos · Settings › Accounts" }),
                    ],
                },
                Group {
                    title: "Flashlight",
                    rows: vec![row("open-torch", "Open Flashlight", Ctl::Button(String::new())), row("torch-leds", "Lights on too", Ctl::Toggle(crate::stock::app_cfg("torch_leds").as_deref() != Some("0")))],
                },
                Group {
                    title: "More apps",
                    rows: vec![
                        row("open-calapp", "Open Calendar", Ctl::Button(String::new())),
                        row("open-batteryapp", "Open Battery", Ctl::Button(String::new())),
                        row("open-files", "Open Files", Ctl::Button("Also Home › Files".into())),
                    ],
                },
                Group { title: "", rows: vec![info("Widgets", "Add them on Home › Widgets")] },
            ]
        }
        "Accounts" => {
            let cl = app.apps.watcher.as_ref().map(|w| w.status.clone());
            let state = match &cl {
                None => "Not set up".to_string(),
                Some(s) if s.reachable => format!("Connected{}", if s.host.is_empty() { String::new() } else { format!(" · {}", s.host) }),
                Some(_) => "Computer not answering".to_string(),
            };
            vec![
                Group {
                    title: "Claude Code · questions and usage from your computer",
                    rows: vec![info("Status", state), field_row("cl-url"), field_row("cl-key"), row("cl-test", "Test connection", Ctl::Button(test_text("cl-test", "Test")))],
                },
                Group { title: "Memos · notes widget", rows: vec![field_row("memos-url"), field_row("memos-token")] },
                Group {
                    title: "Immich · your photos in Gallery",
                    rows: vec![field_row("im-url"), field_row("im-public"), field_row("im-key"), row("im-test", "Test connection", Ctl::Button(test_text("im-test", "Test")))],
                },
                Group { title: "TV remote · Android TV with ADB over Wi-Fi", rows: vec![field_row("tv")] },
                Group { title: "Home Assistant · Smart Home app", rows: vec![field_row("ha-url"), field_row("ha-token")] },
                Group { title: "", rows: vec![info("Keys", "Kept on this Brick only")] },
            ]
        }
        "Developer" => {
            let confirm = app.set.as_ref().and_then(|u| u.confirm.clone()).filter(|(_, t)| t.elapsed().as_secs() < 3).map(|(k, _)| k);
            let twice = |k: &str, label: &str| Ctl::Button(if confirm.as_deref() == Some(k) { "Press A again".into() } else { label.into() });
            let mhz = read_trim("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq").parse::<u32>().map(|k| format!("{} MHz", k / 1000)).unwrap_or_default();
            let temp = read_trim("/sys/class/thermal/thermal_zone0/temp").parse::<i32>().map(|t| format!("{} °C", t / 1000)).unwrap_or_default();
            let gov = read_trim("/sys/devices/system/cpu/cpufreq/policy0/scaling_governor");
            let cpu_now = match gov.as_str() {
                "performance" => 1,
                "conservative" => 2,
                _ => 0,
            };
            let journal = saranpod_hw::journal::today();
            let (days, bytes) = std::fs::read_dir(saranpod_hw::journal::DIR).map(|d| d.flatten().fold((0, 0), |(n, sz), e| (n + 1, sz + e.metadata().map(|m| m.len()).unwrap_or(0)))).unwrap_or((0, 0));
            let ip = if app.stats.ip.is_empty() { "not on Wi-Fi".to_string() } else { format!("ssh root@{}", app.stats.ip) };
            let hud = saranpod_ui::hud::get();
            let mut readout = vec![row("dev-hud", "Show on every screen", Ctl::Toggle(hud.on))];
            if hud.on {
                readout.push(row("dev-hud-place", "Corner", Ctl::Popup(hud.place, saranpod_ui::hud::PLACES.to_vec(), vec![])));
                readout.extend(saranpod_ui::hud::ITEMS.iter().zip(HUD_KEYS).zip(&hud.show).map(|((it, key), on)| row(key, it.1, Ctl::Toggle(*on))));
            }
            vec![
                Group { title: "Performance readout", rows: readout },
                Group {
                    title: "See what's happening",
                    rows: vec![
                        row("dev-prof", "Frame times in the Home log", Ctl::Toggle(std::path::Path::new("/tmp/saranpod-prof").exists())),
                        row(log_key(&journal), "Today's journal", Ctl::Button("Open".into())),
                        info("Journal kept", format!("{days} days · {} KB", bytes / 1024)),
                    ],
                },
                Group {
                    title: "Processor",
                    rows: vec![row("dev-cpu", "Speed", Ctl::Popup(cpu_now, vec!["Automatic", "Fastest", "Battery saver"], vec![])), info("Now", format!("{mhz} · {temp}"))],
                },
                Group {
                    title: "Power and restarts",
                    rows: vec![
                        row("dev-sleep", "Deep sleep now", Ctl::Button("Sleep".into())),
                        row("dev-home", "Restart Home screen", Ctl::Button("Restart".into())),
                        row("dev-services", "Restart background services", Ctl::Button("Restart".into())),
                        row("dev-reboot", "Restart the Brick", twice("dev-reboot", "Restart")),
                        row("dev-stock", "Restart into TrimUI's menu", twice("dev-stock", "Restart")),
                    ],
                },
                Group { title: "Connect from a computer", rows: vec![info("Command", ip), info("Journal folder", saranpod_hw::journal::DIR)] },
                Group { title: "Storage", rows: vec![row("dev-clear", "Clear downloaded covers and caches", twice("dev-clear", "Clear"))] },
                Group { title: "", rows: vec![row("dev-off", "Turn off Developer mode", Ctl::Button("Turn off".into()))] },
            ]
        }
        "General" => {
            let (tz, zones) = (zone_now(), zone_list());
            let now = saranpod_ui::clock_line();
            let gb = |f: f64, t: f64| format!("{f:.1} GB free of {t:.0} GB");
            vec![
                Group {
                    title: "Date & Time",
                    rows: vec![
                        info("Time", now),
                        row("tz", "Time zone", Ctl::Popup(zones.iter().position(|z| z.0 == tz).unwrap_or(0), zones.iter().map(|z| z.1).collect(), vec![])),
                        row("clock12", "12-hour clock", Ctl::Toggle(app.cfg.clock12)),
                        info("Set automatically", if app.stats.ip.is_empty() { "When on Wi-Fi" } else { "On · internet time" }),
                    ],
                },
                Group { title: "Storage", rows: vec![info("Internal", gb(app.stats.int_free, app.stats.int_total)), info("SD card", if app.stats.sd_total > 0.0 { gb(app.stats.sd_free, app.stats.sd_total) } else { "No card".into() })] },
                Group { title: "Software", rows: vec![row("os-update", "Software Update", Ctl::Button(format!("Saran {}", crate::VERSION))), info("Firmware", read_trim("/etc/version"))] },
            ]
        }
        _ => {
            let up = app.stats.uptime;
            let serial = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default().lines().find_map(|l| l.strip_prefix("hwserial").map(|v| v.trim_start_matches([' ', '\t', ':']).to_string())).unwrap_or_default();
            let bt_mac = read_trim("/sys/class/bluetooth/hci0/address");
            vec![
                Group { title: "", rows: vec![row("hometitle", "Name", Ctl::Button(app.cfg.title.clone())), info("Device", "TrimUI Brick"), row("dev-tap", "Software", Ctl::Button(format!("Saran {}", crate::VERSION)))] },
                Group {
                    title: "This Brick",
                    rows: vec![
                        info("Serial number", if serial.is_empty() { "—".into() } else { serial }),
                        info("Wi-Fi address", read_trim("/sys/class/net/wlan0/address").to_uppercase()),
                        info("Bluetooth address", if bt_mac.is_empty() { "Bluetooth is off".into() } else { bt_mac.to_uppercase() }),
                        info("Firmware", read_trim("/etc/version")),
                        info("Up for", if up >= 86400 { format!("{} d {}", up / 86400, hm((up % 86400) as i64)) } else { hm(up as i64) }),
                    ],
                },
                Group {
                    title: "Credits & licences",
                    rows: vec![
                        info("Cuscon icons", "MiepHD · CC BY-NC-ND 4.0"),
                        info("Icon pack", crate::cuscon::status()),
                        info("µCity (stock game)", "Antonio Niño Díaz · GPL 3"),
                        info("Noto fonts", "Google · SIL Open Font"),
                        info("Font choices (Inter, Figtree…)", "their authors · SIL Open Font"),
                        info("SDL2", "zlib"),
                        info("Symphonia (audio)", "MPL 2.0"),
                        info("tiny-skia (drawing)", "BSD 3"),
                        info("Emulators", "libretro cores · their own licences"),
                    ],
                },
            ]
        }
    }
}

/// The focusable rows (controls) of a page, in order: (group, row).
fn controls(groups: &[Group]) -> Vec<(usize, usize)> {
    let mut v = vec![];
    for (gi, g) in groups.iter().enumerate() {
        for (ri, r) in g.rows.iter().enumerate() {
            if !matches!(r.ctl, Ctl::Info(_)) {
                v.push((gi, ri));
            }
        }
    }
    v
}

fn focused<'a>(groups: &'a [Group], ui: &SetUi) -> Option<&'a SRow> {
    if !ui.right {
        return None;
    }
    controls(groups).get(ui.row).map(|&(g, r)| &groups[g].rows[r])
}

// ---------------------------------------------------------------- changing things

pub fn toggle(app: &mut App, key: &str) {
    match key {
        "wifi" | "bluetooth" => {
            let st = saranpod_hw::load();
            let on = if key == "wifi" { !st.wifi } else { !st.bluetooth };
            sysd(&[if key == "wifi" { "wifi" } else { "bt" }, if on { "on" } else { "off" }]);
            saranpod_hw::update(|x| if key == "wifi" { x.wifi = on } else { x.bluetooth = on });
        }
        "airplay-rx" => {
            // saran-airplay reads this every pass: "0" hides the Brick from AirPlay lists
            let on = std::fs::read_to_string(conf::settings("airplay")).map(|s| s.trim() != "0").unwrap_or(true);
            let _ = conf::write("airplay", if on { "0" } else { "1" });
        }
        "dev-hud" => {
            let mut h = saranpod_ui::hud::get();
            h.on = !h.on;
            if !h.show.contains(&true) {
                h.show.fill(true); // (on, with nothing to show, would look broken)
            }
            saranpod_ui::hud::set(h);
        }
        k if HUD_KEYS.contains(&k) => {
            let mut h = saranpod_ui::hud::get();
            let i = HUD_KEYS.iter().position(|x| *x == k).unwrap();
            h.show[i] = !h.show[i];
            saranpod_ui::hud::set(h);
        }
        "dev-prof" => {
            let f = "/tmp/saranpod-prof";
            let _ = if std::path::Path::new(f).exists() { std::fs::remove_file(f) } else { std::fs::write(f, "") };
        }
        "reduce-motion" => {
            if crate::anim::reduced() {
                let _ = std::fs::remove_file(conf::settings(crate::anim::REDUCE));
            } else {
                let _ = conf::write(crate::anim::REDUCE, "");
            }
        }
        "motion" => {
            // moving album covers: on unless this file is there
            let f = conf::settings(saranpod_ui::motion::OFF);
            if std::path::Path::new(&f).exists() {
                let _ = std::fs::remove_file(&f);
            } else {
                let _ = conf::write(saranpod_ui::motion::OFF, "");
            }
        }
        "ssh" => {
            // off: saranpod-sshd is stopped and waits (boot.sh restarts it) until this file is gone
            if std::path::Path::new(&ssh_off()).exists() {
                let _ = std::fs::remove_file(ssh_off());
            } else {
                let _ = conf::write(conf::SSH_OFF, "");
                let _ = std::process::Command::new("killall").arg("saranpod-sshd").status();
            }
        }
        "wallpaper" => {
            app.cfg.wallpaper = !app.cfg.wallpaper;
            app.cfg.save();
            saranpod_ui::widgets::wallpaper_changed();
        }
        "pan-morning" => {
            let on = crate::stock::app_cfg("panchang_morning").as_deref() != Some("1");
            cfg_set(APPS_CFG, "panchang_morning", if on { "1" } else { "0" });
        }
        "torch-leds" => {
            let on = crate::stock::app_cfg("torch_leds").as_deref() == Some("0");
            cfg_set(APPS_CFG, "torch_leds", if on { "1" } else { "0" });
            app.apps.stock.torch.leds = on;
        }
        "homeboxes" => {
            app.cfg.home_boxes = !app.cfg.home_boxes;
            app.cfg.save();
        }
        "libboxes" => {
            app.cfg.lib_boxes = !app.cfg.lib_boxes;
            app.cfg.save();
        }
        "titlecard" => {
            app.cfg.title_card = !app.cfg.title_card;
            app.cfg.save();
        }
        "clock12" => {
            app.cfg.clock12 = !app.cfg.clock12;
            saranpod_ui::set_12h(app.cfg.clock12);
            app.cfg.save();
        }
        "standby" => {
            app.cfg.standby = !app.cfg.standby;
            app.cfg.save();
        }
        "clocks" => {
            app.cfg.clocks = !app.cfg.clocks;
            app.wscroll = 0;
            app.cfg.save();
        }
        _ => {}
    }
}

/// A network being joined: asked for its name (if hidden), username (if a login), then password.
struct WJoin {
    ssid: String,
    sec: &'static str, // open, psk, eap
    user: String,
    hidden: bool,
}

/// A on a Wi-Fi row: join, or ask for what joining needs.
fn wifi_press(app: &mut App, ui: &mut SetUi, key: &str) {
    if key == "wifi-search" {
        wifi::scan();
    } else if key == "wifi-other" {
        ui.wjoin = Some(WJoin { ssid: String::new(), sec: "psk", user: String::new(), hidden: true });
        ui.kb = Some(("wifi-name", Keyboard::new("Network name", "", 32).plain()));
    } else if let Some(id) = key.strip_prefix("wfs:") {
        let w = wifi::STATE.lock().unwrap();
        let Some(n) = w.saved.iter().find(|n| n.id == id) else { return };
        if n.current || app.stats.ssid == n.ssid || w.busy.is_some() {
            return;
        }
        let (id, ssid) = (n.id.clone(), n.ssid.clone());
        drop(w);
        wifi::use_saved(id, ssid);
    } else if let Some(ssid) = key.strip_prefix("wf:") {
        let w = wifi::STATE.lock().unwrap();
        let Some(n) = w.nets.iter().find(|n| n.ssid == ssid) else { return };
        let (sec, busy) = (n.sec.clone(), w.busy.is_some());
        drop(w);
        if busy {
            return;
        }
        let ssid = ssid.to_string();
        match sec.as_str() {
            "open" => wifi::join(ssid, "open", String::new(), String::new(), false),
            "psk" => {
                ui.kb = Some(("wifi-pass", Keyboard::new(&format!("Password for {ssid}"), "", 63).password()));
                ui.wjoin = Some(WJoin { ssid, sec: "psk", user: String::new(), hidden: false });
            }
            "eap" => {
                ui.kb = Some(("wifi-user", Keyboard::new(&format!("Username for {ssid} (e.g. s1234567@uni.edu.au)"), "", 64).plain()));
                ui.wjoin = Some(WJoin { ssid, sec: "eap", user: String::new(), hidden: false });
            }
            _ => app.toast("This network uses WPA3 or WEP, which the Brick's Wi-Fi can't join"),
        }
    }
}

/// Text from a Wi-Fi keyboard: on to the next question, or join.
fn wifi_typed(app: &mut App, ui: &mut SetUi, key: &str, text: String) {
    let Some(mut j) = ui.wjoin.take() else { return };
    match key {
        "wifi-name" => {
            if text.is_empty() {
                return;
            }
            ui.kb = Some(("wifi-pass", Keyboard::new(&format!("Password for {text} (empty if none)"), "", 63).password()));
            j.ssid = text;
            ui.wjoin = Some(j);
        }
        "wifi-user" => {
            if text.is_empty() {
                app.toast("Type your username to log in");
                ui.kb = Some(("wifi-user", Keyboard::new(&format!("Username for {}", j.ssid), "", 64).plain()));
                ui.wjoin = Some(j);
                return;
            }
            ui.kb = Some(("wifi-pass", Keyboard::new(&format!("Password for {text}"), "", 63).password()));
            j.user = text;
            ui.wjoin = Some(j);
        }
        _ => {
            let sec = if j.hidden && text.is_empty() { "open" } else { j.sec };
            if sec == "psk" && !(8..=63).contains(&text.chars().count()) {
                app.toast("Wi-Fi passwords are 8 to 63 characters");
                ui.kb = Some(("wifi-pass", Keyboard::new(&format!("Password for {}", j.ssid), &text, 63).password()));
                ui.wjoin = Some(j);
                return;
            }
            app.toast(&format!("Joining {}…", j.ssid));
            wifi::join(j.ssid, sec, j.user, text, j.hidden);
        }
    }
}

/// Text typed on the keyboard, for the setting `key`.
fn typed(app: &mut App, key: &str, text: String) {
    if key == "nd-pass" {
        // used once, never saved
        if !text.is_empty() {
            *TEST.lock().unwrap() = Some(("nd-test", "Signing in…".into()));
            let ssid = app.stats.ssid.clone();
            std::thread::spawn(move || {
                let msg = nd_sign_in(&ssid, &text).map(|_| "Connected".to_string()).unwrap_or_else(|e| e);
                *TEST.lock().unwrap() = Some(("nd-test", msg));
            });
        }
        return;
    }
    if let Some((_, file, k, label, _, _)) = field(key) {
        if file == ND_CFG {
            // an older config's single address becomes the home address before anything changes
            let home = cfg_get(ND_CFG, "url_local");
            cfg_set(ND_CFG, "url_local", &home);
            *TEST.lock().unwrap() = None;
        }
        let v = if k.starts_with("url") || k == "bridge" || k == "memos_url" || k.starts_with("immich_") { text.trim().trim_end_matches('/').to_string() } else { text };
        cfg_set(file, k, &v);
        if key == "wx-place" {
            app.apps.stock.weather.when = None;
            app.apps.stock.weather.now = None;
        }
        if key.starts_with("im-") {
            app.apps.stock.gallery.cloud.forget();
            *TEST.lock().unwrap() = None;
        }
        if key.starts_with("cl-") {
            // the Claude widgets and alerts pick up the new address or key now
            app.apps.watcher = saranpod_ui::claude::Watcher::start();
            *TEST.lock().unwrap() = None;
        }
        app.toast(&format!("{label} saved"));
        return;
    }
    if key == "hometitle" {
        app.cfg.title = if text.is_empty() { "SaranPod".into() } else { text };
        app.cfg.save();
    }
}

/// A on a button row.
fn press(app: &mut App, key: &str) {
    use std::sync::atomic::Ordering::Relaxed;
    if key == "dev-tap" {
        // seven presses on the version, each within 2 s of the last
        static TAPS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
        let mut last = LAST.lock().unwrap();
        if last.is_none_or(|t| t.elapsed().as_secs() >= 2) {
            TAPS.store(0, Relaxed);
        }
        *last = Some(std::time::Instant::now());
        let n = TAPS.fetch_add(1, Relaxed) + 1;
        if developer() {
            app.toast("Developer mode is already on");
        } else if n >= 7 {
            let _ = std::fs::write(conf::settings("developer"), "1");
            app.toast("You are now a developer: Settings › Developer");
        } else if n >= 3 {
            app.toast(&format!("{} more to Developer mode", 7 - n));
        }
    } else if key == "os-update" {
        app.set = None;
        app.apps.open("storeapp");
        app.apps.stock.store.show_updates();
    } else if key == "pass" {
        crate::owner::choose(app);
    } else if key == "lock-now" {
        saranpod_ui::lock::lock_now();
    } else if key == "pass-off" {
        crate::owner::turn_off(app);
    } else if key == "dev-off" {
        let _ = std::fs::remove_file(conf::settings("developer"));
        saranpod_ui::hud::set(saranpod_ui::hud::Hud { on: false, ..saranpod_ui::hud::get() });
        app.toast("Developer mode is off");
        if let Some(u) = app.set.as_mut() {
            u.cat = 0;
            u.right = false;
        }
    } else if key == "dev-sleep" {
        crate::DEV_SLEEP.store(true, Relaxed);
        app.set_close = true;
    } else if key == "dev-home" {
        saranpod_hw::journal::line("SaranPod", "Home screen restart asked in Developer");
        std::process::exit(0);
    } else if key == "dev-services" {
        for p in ["saranpod-sysd", "saranpod-media", "saran-airplay", "saranpod-homemode"] {
            let _ = std::process::Command::new("killall").arg(p).status();
        }
        saranpod_hw::journal::line("SaranPod", "background services restarted in Developer");
        app.toast("Background services restarted");
    } else if key == "nd-test" {
        nd_test(app.stats.ssid.clone());
    } else if key == "cal" {
        saranpod_hw::update(|s| s.cal.0 = !s.cal.0);
    } else if key == "cal-reset" {
        let d = saranpod_hw::Settings::default();
        saranpod_hw::update(|s| (s.colortemp, s.contrast, s.saturation, s.exposure, s.cal) = (d.colortemp, d.contrast, d.saturation, d.exposure, d.cal));
        gfx::set_vivid(gfx::VIVID);
        filter::set(filter::Filter { kind: 0, ..filter::get() });
        app.toast("Colours are back to Saran's own");
    } else if key == "im-test" {
        *TEST.lock().unwrap() = Some(("im-test", "Testing…".into()));
        std::thread::spawn(|| {
            let msg = crate::immich::test();
            *TEST.lock().unwrap() = Some(("im-test", msg));
        });
    } else if key == "cl-test" {
        claude_test();
    } else if let Some(k) = key.strip_prefix("open-") {
        // leave Settings for the app
        app.set_close = true;
        app.apps.open(k);
    } else if key == "refresh" {
        app.refresh = Some(std::time::Instant::now());
        app.sys.backlight(true);
    } else if key == "bt-scan" {
        bt::scan();
        app.toast("Put your device in pairing mode");
    } else if let Some(mac) = bt::mac_of(key) {
        let b = bt::STATE.lock().unwrap();
        let cmd = match b.devs.iter().find(|d| d.mac == mac) {
            Some(d) if d.connected => "bt-disconnect",
            Some(d) if d.paired => "bt-connect",
            _ => "bt-pair",
        };
        drop(b);
        bt::act(cmd, &mac);
    }
}

/// The least a colour can be turned down to (%): the screen always stays readable.
const CAL_MIN: i32 = 40;

fn slide(app: &mut App, key: &str, d: i32) {
    match key {
        "brightness" => app.sys.set_brightness(app.sys.brightness() + d),
        "volume" => app.sys.set_volume(app.sys.volume() + d),
        "warmth" => {
            saranpod_hw::update(|s| s.colortemp = (s.colortemp + d * 2).clamp(0, saranpod_hw::COLORTEMP_MAX));
        }
        "contrast" => {
            saranpod_hw::update(|s| s.contrast = (s.contrast + d).clamp(-4, 5));
        }
        "saturation" => {
            saranpod_hw::update(|s| s.saturation = (s.saturation + d).clamp(-5, 5));
        }
        "exposure" => {
            saranpod_hw::update(|s| s.exposure = (s.exposure + d).clamp(-4, 5));
        }
        "filter-k" => filter::set(filter::Filter { strength: filter::get().strength + d, ..filter::get() }),
        "filter-hue" => filter::set(filter::Filter { hue: filter::get().hue + d, ..filter::get() }),
        "vivid" => gfx::set_vivid(gfx::vivid() + d),
        // moving a colour switches the adjustment on, so the slider always does something
        "cal-r" | "cal-g" | "cal-b" => {
            let on = |v: i32| (v + d * 2).clamp(CAL_MIN, 100);
            saranpod_hw::update(|s| {
                s.cal.0 = true;
                match key {
                    "cal-r" => s.cal.1 = on(s.cal.1),
                    "cal-g" => s.cal.2 = on(s.cal.2),
                    _ => s.cal.3 = on(s.cal.3),
                }
            });
        }
        k if gfx::SHAPE_KEYS.iter().any(|s| s.0 == k) => gfx::shape_step(k, d),
        _ => {}
    }
}

/// The music apps that are installed, Saran Music first.
fn music_apps() -> Vec<&'static str> {
    MUSIC_APPS.iter().copied().filter(|a| *a == "Saran Music" || pak_launch(a).is_some()).collect()
}

fn music_app_index() -> usize {
    let cur = default_music_app().unwrap_or_else(|| "Saran Music".into());
    music_apps().iter().position(|a| *a == cur).unwrap_or(0)
}

fn choose(app: &mut App, key: &str, i: usize) {
    if let Some(mac) = key.strip_prefix("log:bticon:") {
        if let Some(ic) = saranpod_ui::sys::BT_ICONS.get(i) {
            saranpod_ui::sys::set_bt_icon(mac, ic.0);
            app.toast(&format!("Icon: {}", ic.1));
        }
        return;
    }
    match key {
        "led1" | "led2" => {
            app.cfg.led[if key == "led1" { 0 } else { 1 }] = i.min(crate::LED_ACTIONS.len() - 1);
            app.cfg.save();
        }
        "datefmt" => {
            app.cfg.datefmt = i;
            app.cfg.save();
        }
        "small0" | "small1" => {
            if let Some(k) = crate::SMALL_KINDS.get(i) {
                app.cfg.small[(key == "small1") as usize] = k.0.to_string();
                app.cfg.save();
            }
        }
        "homelayout" => {
            app.cfg.layout = i.min(crate::HOME_LAYOUTS.len() - 1);
            app.cfg.save();
            app.zone = crate::Zone::Music;
        }
        "musiccard" => {
            app.cfg.music_card = i;
            app.cfg.save();
        }
        "wcolour" => {
            app.cfg.widget_colour = i == 1;
            app.cfg.save();
        }
        "tz" => {
            if let Some((zone, label)) = zone_list().get(i).cloned() {
                let ok = std::process::Command::new("/usr/saranpod/bin/saranpod-sysd").args(["tz", &zone]).status().is_ok_and(|s| s.success());
                if ok {
                    // this process: read the new zone now (others pick it up when they start)
                    // (one thread changes it, while nothing else reads the environment)
                    unsafe {
                        std::env::set_var("TZ", format!(":{zone}"));
                        tzset();
                    }
                    app.toast(&format!("Time zone: {label}"));
                } else {
                    app.toast("Couldn't change the time zone");
                }
            }
        }
        "world" => {
            if let Some(z) = zones().get(i) {
                app.cfg.world = z.0.to_string();
                app.cfg.save();
                app.toast(&format!("World Clock: {}", z.1));
            }
        }
        "wx-units" => {
            if let Some(u) = WX_UNITS.get(i) {
                cfg_set(APPS_CFG, "weather_units", u.0);
                app.apps.stock.weather.when = None;
                app.apps.stock.weather.now = None;
            }
        }
        "alarm-vol" => {
            if let Some(u) = ALARM_VOL.get(i) {
                cfg_set(APPS_CFG, "alarm_volume", u.0);
            }
        }
        "find" => {
            if let Some(f) = FIND.get(i) {
                cfg_set(APPS_CFG, "find", f.0);
                app.toast(["Find my Brick is off", "Looks for a call every minute, while awake"][i]);
            }
        }
        "calc-dec" => {
            if let Some(u) = CALC_DEC.get(i) {
                cfg_set(APPS_CFG, "calc_decimals", u.0);
            }
        }
        "dev-hud-place" => saranpod_ui::hud::set(saranpod_ui::hud::Hud { place: i, ..saranpod_ui::hud::get() }),
        "dev-cpu" => {
            sysd(&["cpu", ["auto", "performance", "powersave"][i.min(2)]]);
        }
        "standby_off" => {
            app.cfg.standby_off = i.min(crate::STANDBY_OFF.len() - 1);
            app.cfg.save();
        }
        "deep_sleep" => {
            app.cfg.deep_sleep = i.min(crate::DEEP_SLEEP.len() - 1);
            app.cfg.save();
        }
        "filter" => filter::set(filter::Filter { kind: i, ..filter::get() }),
        "standby-face" => saranpod_ui::standby::set_face(i),
        "lock-theme" => saranpod_ui::lock::set_theme(i),
        "lock-layout" => saranpod_ui::lock::set_layout(i),
        "pass-after" => saranpod_ui::lock::set_after(i),
        "autolock" => {
            app.cfg.autolock = i.min(crate::AUTOLOCK.len() - 1);
            app.cfg.save();
        }
        "ndq" => {
            if let Some(q) = QUALITY.get(i) {
                cfg_set(ND_CFG, "quality", q.0);
                app.toast(&format!("Streaming: {}", q.1));
            }
        }
        "menustyle" => {
            app.cfg.tiles = i == 1;
            app.menu_sel = 0;
            app.cfg.save();
        }
        "musicapp" => {
            if let Some(a) = music_apps().get(i) {
                set_default_music_app(a);
                app.toast(&format!("Music opens {a}"));
            }
        }
        "textsize" => {
            gfx::set_text_size(i);
            app.toast(&format!("Text size: {}", gfx::TEXT_SIZES.get(i).map(|t| t.0).unwrap_or("Default")));
        }
        "mode" => {
            mode::set_choice(i);
            crate::pak_colours();
        }
        "look" => {
            if let Some(l) = gfx::LOOKS.get(i) {
                gfx::set_look(l.0);
                app.theme = Theme::load(app.cfg.follow_theme);
            }
        }
        "font" => {
            if let Some(f) = gfx::font_families().get(i) {
                gfx::set_font_choice(f.0);
                app.font_reload = true;
            }
        }
        "accent" => {
            if let Some(a) = ACCENTS.get(i) {
                set_accent_choice(a.0);
                app.cfg.follow_theme = a.0 == "theme";
                app.cfg.save();
                app.theme = Theme::load(app.cfg.follow_theme);
            }
        }
        "widget" if i < WIDGET_STYLES.len() => {
            app.widget_style = i;
            nowplaying::save(app.np_style, app.widget_style);
        }
        "player" if i < STYLES.len() => {
            app.np_style = i;
            nowplaying::save(app.np_style, app.widget_style);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- input

pub fn button(app: &mut App, b: u8) {
    let Some(mut ui) = app.set.take() else { return };
    if let Some(p) = ui.wpick.as_ref() {
        match b {
            B_A => {
                // kept in internal memory, so it shows even with no SD card
                app.cfg.wp = crate::wallpick::keep(&p.chosen());
                app.cfg.wallpaper = true;
                app.cfg.save();
                // the kept copy has the same name every time: forget the old picture now,
                // everywhere, so the new one shows at once
                app.theme.forget();
                saranpod_ui::widgets::wallpaper_changed();
                app.toast(&format!("Wallpaper: {}", crate::wallpick::name(&app.cfg.wp)));
                ui.wpick = None;
            }
            B_B | B_MENU => ui.wpick = None,
            _ => {}
        }
        app.set = Some(ui);
        return;
    }
    if let Some(v) = ui.viewer.as_mut() {
        match b {
            B_B | B_MENU => ui.viewer = None,
            B_X => {
                if v.clear() {
                    app.toast("Log cleared");
                }
            }
            B_Y => v.reload(),
            _ => {}
        }
        app.set = Some(ui);
        return;
    }
    if let Some((key, kb)) = ui.kb.as_mut() {
        let key: &'static str = key;
        let mut cancel = false;
        let r = match b {
            B_A => kb.press(),
            B_B => { kb.backspace(); Kb::Typing }
            B_X => { kb.space(); Kb::Typing }
            B_Y => { kb.shift(); Kb::Typing }
            B_L1 => { kb.left(); Kb::Typing }
            B_R1 => { kb.right(); Kb::Typing }
            B_START => kb.done(),
            B_SELECT => { kb.reveal(); Kb::Typing }
            B_MENU => { cancel = true; Kb::Typing }
            _ => Kb::Typing,
        };
        if let Kb::Done(text) = r {
            ui.kb = None;
            if key.starts_with("wifi-") {
                wifi_typed(app, &mut ui, key, text);
            } else {
                typed(app, key, text);
            }
        }
        if cancel {
            ui.kb = None;
            ui.wjoin = None;
        }
        app.set = Some(ui);
        return;
    }
    let groups = page(app, ui.cat);
    let n_ctl = controls(&groups).len();
    // the focused control: (key, is a switch, pop-up's current choice)
    let cur = focused(&groups, &ui).map(|r| (r.key, matches!(r.ctl, Ctl::Toggle(_)), if let Ctl::Popup(i, ..) = r.ctl { Some(i) } else { None }));
    let mut close = false;
    match (b, ui.popup) {
        (B_A, Some(sel)) => {
            if let Some((k, ..)) = cur {
                choose(app, k, sel);
            }
            ui.popup = None;
        }
        (B_B, Some(_)) => ui.popup = None,
        (B_A, None) if !ui.right => {
            if n_ctl > 0 {
                ui.right = true;
                ui.row = 0;
            }
        }
        (B_A, None) => match cur {
            Some((k, true, _)) => toggle(app, k),
            Some((_, _, Some(i))) => ui.popup = Some(i),
            Some((k, false, None)) if k.starts_with("log:app:") || k.starts_with("log:svc:") => {
                let key = &k[4..];
                let again = ui.confirm.as_ref().is_some_and(|(c, t)| c == key && t.elapsed().as_secs() < 3);
                if again {
                    ui.confirm = None;
                    if let Some(m) = crate::tasks::act(key) {
                        app.toast(&m);
                    }
                } else {
                    ui.confirm = Some((key.to_string(), std::time::Instant::now()));
                }
            }
            Some((k, false, None)) if matches!(k, "dev-reboot" | "dev-stock" | "dev-clear") => {
                // the big ones need a second press
                let again = ui.confirm.as_ref().is_some_and(|(c, t)| c == k && t.elapsed().as_secs() < 3);
                if !again {
                    ui.confirm = Some((k.to_string(), std::time::Instant::now()));
                } else {
                    ui.confirm = None;
                    match k {
                        "dev-reboot" => {
                            saranpod_hw::journal::line("SaranPod", "restart asked in Developer");
                            let _ = std::process::Command::new("/usr/saranpod/bin/saranpod-sysd").arg("reboot").spawn();
                        }
                        "dev-stock" => {
                            // Saran's off switch, then a restart: the Brick comes up in TrimUI's menu,
                            // whose "Saran OS" app removes the switch and restarts into Saran again
                            saranpod_hw::journal::line("SaranPod", "TrimUI's own menu asked in Developer: off switch set, restarting");
                            if std::fs::write("/mnt/SDCARD/saranpod-off", "").is_ok() {
                                unsafe { libc::sync() };
                                let _ = std::process::Command::new("/usr/saranpod/bin/saranpod-sysd").arg("reboot").spawn();
                            } else {
                                app.toast("Needs the SD card");
                            }
                        }
                        _ => {
                            // covers and loops fetched from the internet come back when needed;
                            // your own loops (own/) stay
                            let dir = std::env::var("SARAN_MOTION_DIR").unwrap_or_else(|_| "/mnt/SDCARD/Saran/Data/motion".into());
                            let mut n = 0;
                            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                                if e.path().is_file() && std::fs::remove_file(e.path()).is_ok() {
                                    n += 1;
                                }
                            }
                            app.theme.forget();
                            app.toast(&format!("Cleared {n} downloaded files"));
                        }
                    }
                }
            }
            Some((k, false, None)) if k == "shapereset" => {
                gfx::shape_reset();
                app.toast("Shape and glass are back to the desktop's settings");
            }
            Some((k, false, None)) if k.starts_with("log:hid:") => {
                let launch = &k["log:hid:".len()..];
                let mut h = crate::hidden_apps();
                h.retain(|x| x != launch);
                crate::set_hidden_apps(&h);
                app.toast(&format!("{} is back in the App Library", crate::display_name_of(&crate::pak_name(launch))));
                if ui.row > 0 {
                    ui.row -= 1;
                }
            }
            // the whole text opens at once: it is read before it is sent
            Some(("report", false, None)) => match saranpod_hw::report::make(crate::VERSION, &app.stats.ssid) {
                Ok(p) => {
                    app.toast(&format!("Saved {} {}", if p.starts_with("/mnt/SDCARD") { "on the SD card:" } else { "in internal memory:" }, saranpod_hw::report::NAME));
                    ui.viewer = Some(crate::logs::Viewer::report(&p));
                }
                Err(e) => app.toast(&format!("Couldn't save the report: {e}")),
            },
            Some((k, false, None)) if k.starts_with("log:") => {
                let path = &k[4..];
                if let Some(l) = crate::logs::list().into_iter().find(|l| l.path == path) {
                    ui.viewer = Some(crate::logs::Viewer::open(&l));
                }
            }
            Some(("hometitle", false, None)) => ui.kb = Some(("hometitle", Keyboard::new("Name", &app.cfg.title, 24))),
            Some((k, false, None)) if field(k).is_some() => {
                let (key, file, ck, label, secret, max) = field(k).unwrap();
                let mut cur = cfg_get(file, ck);
                if key == "nd-wifi" && cur.is_empty() {
                    cur = app.stats.ssid.clone(); // most likely you're at home setting this up
                }
                let hint = match key {
                    "nd-local" => "Home address (e.g. http://192.168.1.10:4533)",
                    "nd-public" => "Internet address (e.g. https://music.example.com)",
                    "nd-wifi" => "Home Wi-Fi name (the home address is used on it)",
                    "nd-pass" => "Password (used once, never saved)",
                    "cl-url" => "Bridge address (e.g. http://my-pc.lan:8787)",
                    _ => label,
                };
                let kb = Keyboard::new(hint, &cur, max);
                let kb = if matches!(key, "nd-local" | "nd-public" | "cl-url") { kb.address() } else { kb.plain() };
                ui.kb = Some((key, if secret { kb.password() } else { kb }));
            }
            Some(("wallpick", false, None)) => ui.wpick = Some(crate::wallpick::Picker::open(&app.cfg.wp)),
            Some((k, false, None)) if k.starts_with("wf") || k.starts_with("wifi-") => wifi_press(app, &mut ui, k),
            Some((k, false, None)) => press(app, k),
            _ => {}
        },
        (B_X, None) if ui.right => {
            if let Some((k, ..)) = cur {
                if let Some(mac) = bt::mac_of(k) {
                    bt::act("bt-forget", &mac);
                    app.toast("Forgetting device");
                } else if let Some(id) = k.strip_prefix("wfs:") {
                    let name = wifi::STATE.lock().unwrap().saved.iter().find(|n| n.id == id).map(|n| n.ssid.clone()).unwrap_or_default();
                    // A twice within 3 s, like stopping an app
                    let again = ui.confirm.as_ref().is_some_and(|(c, t)| c == k && t.elapsed().as_secs() < 3);
                    if again {
                        ui.confirm = None;
                        wifi::forget(id.to_string());
                        app.toast(&format!("Forgot {name}"));
                    } else {
                        ui.confirm = Some((k.to_string(), std::time::Instant::now()));
                        app.toast(&format!("Press X again to forget {name}"));
                    }
                }
            }
        }
        (B_B, None) if ui.right => ui.right = false,
        (B_B, None) | (B_MENU, _) => close = true,
        (B_SELECT, _) => app.cc = Some(0),
        _ => {}
    }
    if !close {
        app.set = Some(ui);
    }
}

pub fn hat(app: &mut App, dx: i32, dy: i32) {
    let Some(mut ui) = app.set.take() else { return };
    if let Some(p) = ui.wpick.as_mut() {
        p.hat(dx, dy);
        app.set = Some(ui);
        return;
    }
    if let Some(v) = ui.viewer.as_mut() {
        v.hat(dx, dy);
        app.set = Some(ui);
        return;
    }
    if let Some((_, kb)) = ui.kb.as_mut() {
        kb.hat(dx, dy);
        app.set = Some(ui);
        return;
    }
    let groups = page(app, ui.cat);
    let ctl = controls(&groups);
    if let Some(sel) = ui.popup {
        let n = match focused(&groups, &ui).map(|r| &r.ctl) {
            Some(Ctl::Popup(_, o, _)) => o.len(),
            _ => 1,
        };
        ui.popup = Some((sel as i32 + dy).clamp(0, n as i32 - 1) as usize);
    } else if !ui.right {
        if dy != 0 {
            ui.cat = (ui.cat as i32 + dy).clamp(0, cats().len() as i32 - 1) as usize;
        }
        if dy != 0 {
            ui.more = 0;
        }
        // into the page (a page with nothing to change can still be scrolled)
        let (ch, vh) = content_height(&groups);
        if dx > 0 && (!ctl.is_empty() || ch > vh) {
            ui.right = true;
            ui.row = 0;
            ui.more = 0;
        }
        if dx < 0 {
            return; // ← off the sidebar: back to Home
        }
    } else {
        // past the last control, down keeps scrolling the page (up comes back first)
        let last = ui.row + 1 >= ctl.len();
        let (ch, vh) = content_height(&groups);
        // how far the page sits scrolled for the focused row (as `draw` places it), and the rest
        let fy = ctl.get(ui.row).map(|&(gi, ri)| {
            let mut y = 52.0;
            for gr in &groups[..gi] {
                y += if gr.title.is_empty() { 0.0 } else { 32.0 } + gr.rows.len() as f32 * 64.0 + 22.0;
            }
            y + if groups[gi].title.is_empty() { 0.0 } else { 32.0 } + ri as f32 * 64.0
        });
        let base = fy.map(|y| (y - vh * 0.45).max(0.0)).unwrap_or(0.0);
        let max_more = ((ch - vh - base).max(0.0) / 64.0).ceil() as usize;
        if dy > 0 && last {
            ui.more = (ui.more + 1).min(max_more);
        } else if dy < 0 && ui.more > 0 {
            ui.more -= 1;
        } else if dy != 0 && !ctl.is_empty() {
            ui.row = (ui.row as i32 + dy).clamp(0, ctl.len() as i32 - 1) as usize;
        }
        if dx != 0 {
            match focused(&groups, &ui) {
                Some(SRow { key, ctl: Ctl::Slider(..), .. }) => {
                    let k = *key;
                    slide(app, k, dx);
                }
                _ if dx < 0 => ui.right = false,
                _ => {}
            }
        }
    }
    app.set = Some(ui);
}

// ---------------------------------------------------------------- drawing

const GREEN: u32 = 0xff34c759;

fn squircle(g: &mut Gfx, cx: f32, cy: f32, s: f32, colour: u32, glyph: &str) {
    // Noir: no colour, a dark tile with a white symbol
    let colour = if gfx::noir() { color::RAISED } else { colour };
    g.pill(cx - s / 2.0, cy - s / 2.0, s, s, s * 0.27, colour);
    g.glyph(glyph, cx, cy, s * 0.56, color::WHITE);
}

/// iOS switch: green when on, the white knob slides to the end.
pub fn switch(g: &mut Gfx, rx: f32, cy: f32, on: bool) {
    let (w, h) = (64.0, 34.0);
    let x = rx - w;
    let noir = gfx::noir();
    // Noir: white track and a black knob when on; a dim track and a white knob when off
    g.pill(x, cy - h / 2.0, w, h, h / 2.0, if on { if noir { color::WHITE } else { saranpod_ui::theme::accent() } } else if noir { color::FILL } else { 0x47787880 });
    let kx = if on { x + w - h / 2.0 } else { x + h / 2.0 };
    let _keep = (!noir).then(mode::as_is); // the knob is white in both modes
    g.circle(kx, cy + 1.5, h / 2.0 - 2.0, 0x26000000);
    g.circle(kx, cy, h / 2.0 - 3.0, if on && noir { color::BLACK } else { color::WHITE });
}

fn slider(g: &mut Gfx, x0: f32, x1: f32, cy: f32, v: i32, lo: i32, hi: i32, accent: u32, on: bool) {
    let t = (v - lo) as f32 / (hi - lo).max(1) as f32;
    let noir = gfx::noir();
    let accent = if mode::light() { accent } else { gfx::lighten(accent, 110) }; // a deep accent still shows
    let th = if noir { 6.0 } else { 8.0 };
    g.pill(x0, cy - th / 2.0, x1 - x0, th, th / 2.0, color::FILL);
    let kx = x0 + (x1 - x0) * t;
    if kx - x0 > 1.0 {
        g.pill(x0, cy - th / 2.0, kx - x0, th, th / 2.0, if noir { color::WHITE } else { accent });
    }
    if noir {
        // a wide white pill for the thumb, like the desktop's sliders
        g.pill(kx - 22.0, cy - 13.0 + 1.5, 44.0, 26.0, 13.0, 0x33000000);
        g.pill(kx - 22.0, cy - 13.0, 44.0, 26.0, 13.0, color::WHITE);
        return;
    }
    let _keep = mode::as_is(); // the knob is white in both modes
    g.circle(kx, cy + 1.5, 15.0, 0x33000000);
    g.circle(kx, cy, 14.0, color::WHITE);
    if on {
        g.circle(kx, cy, 5.0, accent);
    }
}

/// macOS pop-up button: the value with small up/down chevrons. Returns its left edge.
fn popup_button(g: &mut Gfx, rx: f32, cy: f32, text: &str, dot: Option<u32>, on: bool, accent: u32) -> f32 {
    let tw = g.fonts.width(F::Med, size::CAPTION, text);
    let dw = if dot.is_some() { 28.0 } else { 0.0 };
    let w = tw + 64.0 + dw;
    let x = rx - w;
    g.pill(x, cy - 19.0, w, 38.0, 11.0, if on { 0x40ffffff } else { 0x24ffffff });
    if let Some(c) = dot {
        g.circle(x + 26.0, cy, 9.0, c);
    }
    g.text(F::Med, size::CAPTION, text, x + 16.0 + dw, cy + 8.0, color::WHITE, Align::Left);
    let cx = rx - 22.0;
    g.pill(cx - 13.0, cy - 13.0, 26.0, 26.0, 7.0, accent);
    g.glyph("up", cx, cy - 4.5, 11.0, on_accent(accent));
    g.glyph("down", cx, cy + 4.5, 11.0, on_accent(accent));
    x
}

/// The section list on the left.
/// What a page is about, at a glance: rounds beside its title. They follow the sliders.
fn facts(app: &App, name: &str) -> Vec<Fact> {
    let st = saranpod_hw::load();
    let ink = |c: u32| if gfx::noir() { color::WHITE } else { c };
    let accent = ink(app.theme.accent);
    let onoff = |glyph, on: bool| Fact::Mark(glyph, if on { accent } else { color::TEXT2 }, if on { "On" } else { "Off" }.into());
    match name {
        "Wi-Fi" => vec![onoff("wifi", st.wifi)],
        "Bluetooth" => vec![onoff("bluetooth", st.bluetooth)],
        "Sound" => vec![Fact::Gauge(st.volume() as f32 / saranpod_hw::VOLUME_MAX as f32, accent, "VOL", if st.mute { "Mute".into() } else { st.volume().to_string() })],
        "Display" => vec![Fact::Gauge(st.brightness as f32 / saranpod_hw::BRIGHTNESS_MAX as f32, accent, "LIGHT", st.brightness.to_string())],
        "Battery" => {
            let (b, chg) = app.sys.battery();
            let mut v = vec![Fact::Gauge(b as f32 / 100.0, ink(if chg || b > 20 { color::GREEN } else { color::RED }), "", b.to_string())];
            if let Some(t) = bat("temp") {
                v.insert(0, Fact::Over("TEMP", color::TEXT2, format!("{}°", t / 10)));
            }
            v
        }
        "About" if app.stats.sd_total > 0.0 => {
            let used = (1.0 - app.stats.sd_free / app.stats.sd_total) as f32;
            vec![Fact::Gauge(used, accent, "CARD", format!("{:.0}%", used * 100.0))]
        }
        _ => vec![],
    }
}

enum Fact {
    Gauge(f32, u32, &'static str, String),
    Over(&'static str, u32, String),
    Mark(&'static str, u32, String),
}

/// A round on a Settings page, and how much higher the title's band is with them.
const FACT: f32 = 118.0;
const FACT_BAND: f32 = FACT + 22.0;

fn draw_facts(g: &mut Gfx, facts: &[Fact], right: f32, y: f32) {
    use saranpod_ui::design::{round, Round, WGAP};
    for (i, f) in facts.iter().rev().enumerate() {
        let x = right - FACT - i as f32 * (FACT + WGAP);
        round(g, x, y, FACT, &match f {
            Fact::Gauge(p, c, over, t) => Round::Gauge(*p, *c, over, t),
            Fact::Over(over, c, t) => Round::Over(over, *c, t),
            Fact::Mark(gl, c, t) => Round::Mark(gl, *c, t),
        });
    }
}

fn sidebar(g: &mut Gfx, sx: f32, sy: f32, sw: f32, sh: f32, cat: usize, right: bool, accent: u32) {
    g.glass(sx, sy, sw, sh, 30.0);
    g.text(F::Bold, size::TITLE3, "Settings", sx + 24.0, sy + 50.0, color::WHITE, Align::Left);
    let rh = 54.0;
    // more sections than fit: the list scrolls to keep the chosen one in view
    let fit = ((sh - 82.0) / rh) as usize;
    let first = cat.saturating_sub(fit / 2).min(cats().len().saturating_sub(fit));
    for (i, (name, glyph, colour)) in cats().into_iter().enumerate().skip(first).take(fit) {
        let y = sy + 74.0 + (i - first) as f32 * rh;
        if i == cat {
            // the chosen section: a glass lens while the list has focus, a faint pill after
            if right {
                g.pill(sx + 10.0, y + 3.0, sw - 20.0, rh - 6.0, (rh - 6.0) / 2.0, 0x1fffffff);
            } else {
                g.glass(sx + 8.0, y + 1.0, sw - 16.0, rh - 2.0, (rh - 2.0) / 2.0);
            }
        }
        let _ = accent;
        squircle(g, sx + 42.0, y + rh / 2.0, 36.0, colour, glyph);
        let fg = color::WHITE;
        g.text(F::Semi, size::CAPTION, name, sx + 76.0, y + rh / 2.0 + 9.0, fg, Align::Left);
    }
    // more sections above or below
    if first > 0 {
        g.polygon(&[(sx + sw - 38.0, sy + 44.0), (sx + sw - 22.0, sy + 44.0), (sx + sw - 30.0, sy + 34.0)], 0x80ffffff);
    }
    if first + fit < cats().len() {
        g.polygon(&[(sx + sw - 38.0, sy + sh - 20.0), (sx + sw - 22.0, sy + sh - 20.0), (sx + sw - 30.0, sy + sh - 10.0)], 0x80ffffff);
    }
}

/// A live preview of the shape and glass settings: glass cards over a bright scene.
fn glass_preview(g: &mut Gfx, sx: f32, sy: f32, sw: f32, sh: f32) {
    thread_local! {
        static SCENE: std::cell::OnceCell<tiny_skia::Pixmap> = const { std::cell::OnceCell::new() };
    }
    SCENE.with(|c| {
        let scene = c.get_or_init(|| gfx::preview_scene(sw as u32, sh as u32));
        g.image(scene, sx, sy, sw, sh, gfx::card_radius(sw, sh, 30.0), 1.0);
    });
    g.text(F::Bold, size::CAPTION, "Preview", sx + 22.0, sy + 40.0, color::WHITE, Align::Left);
    // a square widget, a wide one, a round button and a capsule, like Home
    let (x, w) = (sx + 20.0, sw - 40.0);
    let sq = 120.0;
    g.glass(x, sy + 64.0, sq, sq, 30.0);
    g.text(F::Bold, size::TITLE2, &saranpod_ui::clock(), x + sq / 2.0, sy + 64.0 + sq / 2.0 + 14.0, color::WHITE, Align::Center);
    g.glass(x + sq + 16.0, sy + 64.0, w - sq - 16.0, sq, 30.0);
    g.glyph("headphones", x + sq + 16.0 + (w - sq - 16.0) / 2.0, sy + 64.0 + sq / 2.0, 44.0, color::WHITE);
    g.glass(x, sy + 204.0, w, 170.0, 30.0);
    g.text(F::Semi, size::CAPTION, "Liquid glass", x + 24.0, sy + 252.0, color::WHITE, Align::Left);
    g.text(F::Med, size::CAPTION, "bends what is behind", x + 24.0, sy + 282.0, 0xccffffff, Align::Left);
    g.text(F::Med, size::CAPTION, "it at the rim", x + 24.0, sy + 306.0, 0xccffffff, Align::Left);
    let by = sy + 394.0;
    g.glass(x, by, 96.0, 96.0, 48.0);
    g.glyph("now", x + 48.0, by + 48.0, 40.0, color::WHITE);
    g.glass(x + 112.0, by + 8.0, w - 112.0, 80.0, 40.0);
    let cw = w - 112.0;
    for i in 0..3 {
        g.circle(x + 112.0 + cw * (i as f32 + 1.0) / 4.0, by + 48.0, 12.0, 0xccffffff);
    }
}

/// Settings wants more frames (thumbnails loading).
pub fn busy(app: &App) -> bool {
    app.set.as_ref().and_then(|u| u.wpick.as_ref()).is_some_and(|p| p.loading())
}

pub fn draw(g: &mut Gfx, app: &mut App) {
    if let Some(n) = wifi::STATE.lock().unwrap().note.take() {
        app.toast(&n);
    }
    if let Some(mut ui) = app.set.take() {
        if let Some(p) = ui.wpick.as_mut() {
            let theme_wp = app.theme.wallpaper(None);
            p.draw(g, &app.sys, theme_wp.as_deref(), &app.cfg.wp);
            app.set = Some(ui);
            return;
        }
        if let Some(v) = ui.viewer.as_mut() {
            v.draw(g, &app.sys);
            app.set = Some(ui);
            return;
        }
        app.set = Some(ui);
    }
    let Some(ui) = app.set.as_ref() else { return };
    let (cat, right, row, popup) = (ui.cat, ui.right, ui.row, ui.popup);
    let accent = app.theme.accent;
    // the same wallpaper as Home, dimmed for reading (design guide §2)
    let wp = crate::wallpaper(app, None);
    wd::backdrop(g, wp.as_deref(), accent, 0x99000000);
    wd::status(g, &app.sys, 48.0, W as f32 - 48.0);

    // ---- sidebar (or, while a shape or glass slider is focused, a live preview)
    let (sx, sy, sw) = (28.0, 76.0, 296.0);
    let sh = H as f32 - sy - 24.0;
    let groups = page(app, cat);
    let ctl = controls(&groups);
    let focus = if right { ctl.get(row).copied() } else { None };
    let fkey = focus.and_then(|(gi, ri)| groups.get(gi)?.rows.get(ri)).map(|r| r.key).unwrap_or("");
    if gfx::SHAPE_KEYS.iter().any(|k| k.0 == fkey) || fkey == "shapereset" {
        glass_preview(g, sx, sy, sw, sh);
    } else {
        sidebar(g, sx, sy, sw, sh, cat, right, accent);
    }

    // ---- page
    let (px, pw) = (sx + sw + 24.0, wd::RAIL_EDGE - (sx + sw + 24.0));
    let (ptop, pbot) = (sy, sy + sh);
    let rh = 64.0;
    // lay out, then scroll so the focused row stays in view
    let name = cats().get(cat).map(|c| c.0).unwrap_or("");
    let rounds = facts(app, name);
    let band = if rounds.is_empty() { 52.0 } else { FACT_BAND };
    let mut y = band;
    let mut pos = vec![]; // (group y, group h, title y)
    for gr in &groups {
        let ty = y;
        if !gr.title.is_empty() {
            y += 32.0;
        }
        let h = gr.rows.len() as f32 * rh;
        pos.push((y, h, ty));
        y += h + 22.0;
    }
    let content_h = y;
    let view_h = pbot - ptop;
    let more = app.set.as_ref().map(|u| u.more).unwrap_or(0) as f32 * rh;
    let scroll = match focus {
        Some((gi, ri)) => {
            let fy = pos[gi].0 + ri as f32 * rh;
            ((fy - view_h * 0.45).max(0.0) + more).clamp(0.0, (content_h - view_h).max(0.0))
        }
        None => more.clamp(0.0, (content_h - view_h).max(0.0)),
    };
    let oy = ptop - scroll;
    // scrolled up: what has left the top is not drawn (it would cover the status bar)
    if oy >= ptop - 2.0 {
        let (sz, base) = if rounds.is_empty() { (size::TITLE2, 34.0) } else { (size::TITLE1, FACT / 2.0 + 16.0) };
        g.text(F::Bold, sz, name, px + 6.0, oy + base, color::WHITE, Align::Left);
        draw_facts(g, &rounds, px + pw, oy);
    }
    let mut popup_at = None;
    for (gi, gr) in groups.iter().enumerate() {
        let (gy, gh, ty) = pos[gi];
        let (gy, ty) = (oy + gy, oy + ty);
        if gy > pbot || gy + gh < ptop {
            continue;
        }
        // a group partly scrolled off the top: its rows that left are not drawn (they would
        // cover the status bar); the card starts at the first row still in view
        let first = (0..gr.rows.len()).find(|&ri| gy + ri as f32 * rh >= ptop - 2.0);
        let Some(first) = first else { continue };
        // and the same at the bottom: rows that reach the footer (B Back · A Open) wait
        // until they scroll into view
        let Some(last) = (first..gr.rows.len()).rev().find(|&ri| gy + (ri + 1) as f32 * rh <= pbot + 2.0) else { continue };
        if !gr.title.is_empty() && ty >= ptop - 2.0 {
            g.text(F::Semi, size::CAPTION, gr.title, px + 18.0, ty + 22.0, color::TEXT2, Align::Left);
        }
        let vy = gy + first as f32 * rh;
        g.glass(px, vy, pw, gy + (last + 1) as f32 * rh - vy, 22.0);
        for (ri, r) in gr.rows.iter().enumerate() {
            if ri < first || ri > last {
                continue;
            }
            let ry = gy + ri as f32 * rh;
            let cy = ry + rh / 2.0;
            let on = focus == Some((gi, ri));
            if ri > first {
                g.rect(px + 20.0, ry, pw - 40.0, 1.0, 0x1fffffff);
            }
            if on {
                g.pill(px + 6.0, ry + 5.0, pw - 12.0, rh - 10.0, 16.0, 0x29ffffff);
            }
            // Bluetooth devices show their chosen icon before the name
            let icon = r.key.strip_prefix("log:bticon:").or_else(|| r.key.strip_prefix("bt:")).map(saranpod_ui::sys::bt_icon);
            let lx0 = match icon {
                Some(ic) => {
                    g.glyph(ic, px + 40.0, cy, 28.0, color::WHITE);
                    px + 66.0
                }
                None => px + 22.0,
            };
            g.text(F::Med, size::CAPTION, &r.label, lx0, cy + 9.0, color::WHITE, Align::Left);
            let rx = px + pw - 22.0;
            match &r.ctl {
                Ctl::Toggle(v) => switch(g, rx, cy, *v),
                Ctl::Slider(v, lo, hi) => {
                    // shape and glass sliders show their real value (120 px, 35%); others the step
                    let shape = gfx::SHAPE_KEYS.iter().any(|k| k.0 == r.key);
                    let label = if shape { gfx::shape_label(r.key, *v) } else { format!("{v}") };
                    g.text(F::Semi, size::CAPTION, &label, rx, cy + 8.0, color::TEXT2, Align::Right);
                    let (sx0, sx1) = if shape { (rx - 270.0, rx - 96.0) } else { (rx - 330.0, rx - 72.0) };
                    slider(g, sx0, sx1, cy, *v, *lo, *hi, accent, on);
                }
                Ctl::Popup(i, opts, dots) => {
                    let lx = popup_button(g, rx, cy, opts.get(*i).copied().unwrap_or(""), dots.get(*i).copied(), on, accent);
                    if r.key.starts_with("log:bticon:") {
                        // the icon on the button too
                        if let Some(ic) = saranpod_ui::sys::BT_ICONS.get(*i) {
                            g.glyph(ic.0, lx - 24.0, cy, 26.0, color::WHITE);
                        }
                    }
                    if on && popup.is_some() {
                        popup_at = Some((lx, rx, cy, *i, opts.clone(), dots.clone(), r.key));
                    }
                }
                Ctl::Info(v) => {
                    let t = g.fit(F::Med, size::CAPTION, v, pw * 0.55);
                    g.text(F::Med, size::CAPTION, &t, rx, cy + 8.0, color::TEXT2, Align::Right);
                }
                Ctl::Button(v) => {
                    // a good result is green; a failed test is shown in the accent colour even unfocused
                    let failed = (r.key == "nd-test" || r.key == "cl-test" || r.key == "im-test") && !v.starts_with("Connected") && v != "Test" && v != "Testing…" && v != "Signing in…";
                    let col = if v.starts_with("Connected") { GREEN } else if on || failed { accent } else { color::TEXT2 };
                    let v = g.fit(F::Semi, size::CAPTION, v, pw * 0.5);
                    g.text(F::Semi, size::CAPTION, &v, rx - 26.0, cy + 8.0, col, Align::Right);
                    g.chevron(rx - 6.0, cy, 0x66ffffff);
                }
            }
        }
    }

    // ---- pop-up menu (macOS style), under the button; long lists show a window that follows the highlight
    if let (Some((lx, rx, cy, cur, opts, dots, key)), Some(sel)) = (popup_at, popup) {
        let ih = 50.0;
        let n = opts.len();
        let vis = n.min(9);
        let first = sel.saturating_sub(vis / 2).min(n - vis);
        let icons = key.starts_with("log:bticon:");
        let dw = if icons { 46.0 } else if dots.is_empty() { 0.0 } else { 30.0 };
        let w = opts.iter().map(|o| g.fonts.width(F::Med, size::CAPTION, o)).fold(0.0f32, f32::max) + 90.0 + dw;
        let w = w.max(rx - lx);
        let h = vis as f32 * ih + 12.0;
        let x = (rx - w).max(px);
        let y = (cy + 24.0).min(H as f32 - 70.0 - h).max(sy);
        g.rect(0.0, 0.0, W as f32, H as f32, 0x66000000); // dim the page behind the menu
        // the styles: a live picture of the highlighted one, beside the menu
        if key == "player" || key == "widget" {
            let pic = preview(g, app, key, sel);
            let (pw2, ph2) = (x - px - 20.0, (x - px - 20.0) * 0.75);
            let (vx, vy) = (px, (y + h / 2.0 - ph2 / 2.0).clamp(sy, H as f32 - 70.0 - ph2));
            g.pill(vx - 2.0, vy - 2.0, pw2 + 4.0, ph2 + 4.0, 20.0, 0x59ffffff);
            g.image(&pic, vx, vy, pw2, ph2, 18.0, 1.0);
            let name = if key == "player" { STYLES[sel] } else { WIDGET_STYLES[sel] };
            g.solid(vx + 12.0, vy + 12.0, g.fonts.width(F::Semi, size::CAPTION, name) + 28.0, 34.0, 17.0, 0xcc1c1c1e);
            g.text(F::Semi, size::CAPTION, name, vx + 26.0, vy + 36.0, color::WHITE, Align::Left);
        }
        g.pill(x - 1.0, y + 3.0, w + 2.0, h + 2.0, 17.0, 0x59000000);
        g.solid(x, y, w, h, 16.0, 0xff2a2a2e);
        for i in first..first + vis {
            let iy = y + 6.0 + (i - first) as f32 * ih;
            if i == sel {
                g.pill(x + 6.0, iy, w - 12.0, ih, 11.0, accent);
            }
            let fg = if i == sel { on_accent(accent) } else { color::WHITE };
            if i == cur {
                g.glyph("check", x + 30.0, iy + ih / 2.0, 20.0, fg);
            }
            if let Some(&c) = dots.get(i) {
                g.circle(x + 64.0, iy + ih / 2.0, 10.0, c);
            }
            if icons {
                if let Some(ic) = saranpod_ui::sys::BT_ICONS.get(i) {
                    g.glyph(ic.0, x + 66.0, iy + ih / 2.0, 26.0, fg);
                }
            }
            g.text(F::Med, size::CAPTION, opts[i], x + 52.0 + dw, iy + ih / 2.0 + 8.0, fg, Align::Left);
        }
        // more above / below
        if first > 0 {
            g.glyph("up", x + w / 2.0, y + 4.0, 12.0, color::TEXT2);
        }
        if first + vis < n {
            g.glyph("down", x + w / 2.0, y + h - 4.0, 12.0, color::TEXT2);
        }
    }

    let a = match (popup.is_some(), right) {
        (true, _) => "Choose",
        (false, false) => "Open",
        (false, true) => "Change",
    };
    // the side rail: Back and the main action (design guide §3)
    let glyph = if right || popup.is_some() { "check" } else { "apps" };
    wd::side_rail(g, &[wd::RailItem { glyph: "back", key: "B", name: "Back", tint: false }, wd::RailItem { glyph, key: "A", name: a, tint: true }], None);
    if let Some((_, kb)) = app.set.as_ref().and_then(|u| u.kb.as_ref()) {
        kb.draw(g, accent);
    }
}

/// A picture of a music style (Now Playing or the Home widget), drawn off-screen at full size.
/// Kept until the highlighted style or the song changes.
fn preview(g: &mut Gfx, app: &mut App, key: &str, style: usize) -> Pixmap {
    let tag = format!("{key}/{style}/{}", app.music.song.as_ref().map(|s| s.title.as_str()).unwrap_or(""));
    if let Some((t, p)) = app.set.as_ref().and_then(|u| u.preview.as_ref()) {
        if *t == tag {
            return p.clone();
        }
    }
    let saved = std::mem::replace(&mut g.px, Pixmap::new(W, H).unwrap());
    // nothing has played yet: show the style with a sample song, so there is something to see
    let sample = app.music.song.is_none();
    let real = if sample {
        let (st, art, bg) = sample_song();
        Some((std::mem::replace(&mut app.music, st), std::mem::replace(&mut app.art, art), std::mem::replace(&mut app.art_bg, bg)))
    } else {
        None
    };
    if key == "player" {
        let st = app.music.clone();
        let badge = if sample { "Sample".to_string() } else { String::new() };
        let detail = String::new();
        let np = nowplaying::Np { st: &st, art: app.art.as_ref(), bg: app.art_bg.as_ref(), accent: app.theme.accent, badge, detail };
        nowplaying::draw(g, &app.sys, style, &np);
    } else {
        let (old_style, old_set, old_zone) = (app.widget_style, app.set.take(), app.zone);
        app.widget_style = style;
        app.zone = super::Zone::Music;
        super::draw_home(g, app);
        app.widget_style = old_style;
        app.zone = old_zone;
        app.set = old_set;
    }
    if let Some((m, a, b)) = real {
        app.music = m;
        app.art = a;
        app.art_bg = b;
    }
    let pic = std::mem::replace(&mut g.px, saved);
    Gfx::marquee_reset(); // a scrolling title in the picture doesn't need redraws here
    if let Some(u) = app.set.as_mut() {
        u.preview = Some((tag, pic.clone()));
    }
    pic
}

/// A made-up song for style previews when nothing has played yet. Its artwork is one of the
/// stock wallpapers (always in internal memory), cut square.
fn sample_song() -> (saranpod_ui::ipc::State, Option<Pixmap>, Option<Pixmap>) {
    use saranpod_ui::ipc::{Song, State};
    thread_local! {
        static ART: std::cell::OnceCell<Option<(Pixmap, Pixmap)>> = const { std::cell::OnceCell::new() };
    }
    let art = ART.with(|c| {
        c.get_or_init(|| {
            let wp = std::fs::read(format!("{}/Dusk.png", crate::wallpick::STOCK)).ok()?;
            let full = gfx::decode(&wp, 1024)?;
            // the middle square of the picture
            let s = full.height().min(full.width());
            let mut sq = Pixmap::new(s, s)?;
            let off = (full.width() - s) as i32 / 2;
            sq.draw_pixmap(-off, 0, full.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
            let _keep = mode::as_is(); // Now Playing is dark in both modes
            let bg = gfx::backdrop(&sq);
            Some((sq, bg))
        })
        .clone()
    });
    let st = State {
        song: Some(Song { id: "sample".into(), title: "Evening Light".into(), artist: "Saran".into(), album: "Sample".into(), suffix: "flac".into(), duration: 214, ..Default::default() }),
        playing: true,
        position: 71.0,
        duration: 214.0,
        loaded: 1.0,
        ..Default::default()
    };
    match art {
        Some((a, b)) => (st, Some(a), Some(b)),
        None => (st, None, None),
    }
}

/// Bluetooth devices: listed, searched for and paired through saranpod-sysd, on threads,
/// so the Settings screen never waits on Bluetooth.
mod bt {
    use std::collections::HashMap;
    use std::process::Command;
    use std::sync::{LazyLock, Mutex};
    use std::time::{Duration, Instant};

    pub struct Dev {
        pub mac: String,
        pub name: String,
        pub paired: bool,
        pub connected: bool,
        pub icon: String,
    }

    impl Dev {
        /// A real name, not just the address with dashes.
        pub fn named(&self) -> bool {
            !self.name.is_empty() && self.name.replace('-', ":") != self.mac
        }
        pub fn label(&self) -> String {
            if self.named() { self.name.clone() } else { self.mac.clone() }
        }
        pub fn status(&self, busy: &Option<(String, String)>) -> String {
            match busy {
                Some((m, what)) if *m == self.mac => what.clone(),
                _ if self.connected => "Connected".into(),
                _ if self.paired => "Not connected".into(),
                _ => "Pair".into(),
            }
        }
    }

    #[derive(Default)]
    pub struct Bt {
        pub devs: Vec<Dev>,
        pub busy: Option<(String, String)>, // (MAC, "Pairing…")
        pub scanning: bool,
        seen: Option<Instant>, // last time the page was drawn
        polling: bool,
    }

    pub static STATE: LazyLock<Mutex<Bt>> = LazyLock::new(|| Mutex::new(Bt::default()));
    /// Row keys are &'static str: one leaked string per device address, made once.
    static KEYS: LazyLock<Mutex<HashMap<String, &'static str>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

    pub fn key(mac: &str) -> &'static str {
        let mut k = KEYS.lock().unwrap();
        k.entry(mac.to_string()).or_insert_with(|| Box::leak(format!("bt:{mac}").into_boxed_str()))
    }

    pub fn mac_of(key: &str) -> Option<String> {
        key.strip_prefix("bt:").map(String::from)
    }

    fn sysd_out(args: &[&str]) -> String {
        Command::new("/usr/saranpod/bin/saranpod-sysd").args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    }

    fn refresh() {
        let devs: Vec<Dev> = sysd_out(&["bt-devices"])
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('|').collect();
                (f.len() >= 5).then(|| Dev { mac: f[0].into(), name: f[1].into(), paired: f[2] == "true", connected: f[3] == "true", icon: f[4].into() })
            })
            .collect();
        let mut s = STATE.lock().unwrap();
        s.devs = devs;
        // connected and paired first, then by name
        s.devs.sort_by_key(|d| (!d.connected, !d.paired, d.name.to_lowercase()));
    }

    /// Keep the list fresh while the Bluetooth page is on screen.
    pub fn watch() {
        let mut s = STATE.lock().unwrap();
        s.seen = Some(Instant::now());
        if s.polling {
            return;
        }
        s.polling = true;
        drop(s);
        std::thread::spawn(|| loop {
            refresh();
            std::thread::sleep(Duration::from_secs(2));
            let mut s = STATE.lock().unwrap();
            if s.seen.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                s.polling = false;
                return;
            }
        });
    }

    pub fn scan() {
        let mut s = STATE.lock().unwrap();
        if s.scanning {
            return;
        }
        s.scanning = true;
        drop(s);
        std::thread::spawn(|| {
            sysd_out(&["bt-scan", "20"]);
            STATE.lock().unwrap().scanning = false;
            refresh();
        });
    }

    pub fn act(cmd: &'static str, mac: &str) {
        let what = match cmd {
            "bt-pair" => "Pairing…",
            "bt-connect" => "Connecting…",
            "bt-disconnect" => "Disconnecting…",
            _ => "Forgetting…",
        };
        STATE.lock().unwrap().busy = Some((mac.to_string(), what.into()));
        let mac = mac.to_string();
        std::thread::spawn(move || {
            sysd_out(&[cmd, &mac]);
            STATE.lock().unwrap().busy = None;
            refresh();
        });
    }
}

/// Wi-Fi networks for the Settings page: the system service does the work, this keeps a
/// fresh copy for drawing and runs the slow calls on threads.
mod wifi {
    use std::collections::HashMap;
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::sync::{LazyLock, Mutex};
    use std::time::{Duration, Instant};

    pub struct Net {
        pub ssid: String,
        pub signal: i32,
        pub sec: String, // open, psk, eap, sae, wep
    }

    impl Net {
        pub fn status(&self, busy: &Option<(String, String)>) -> String {
            if let Some((s, what)) = busy {
                if *s == self.ssid {
                    return what.clone();
                }
            }
            let kind = match self.sec.as_str() {
                "open" => "Open",
                "psk" => "Password",
                "eap" => "Login",
                _ => return "Not supported".into(),
            };
            let bars = match self.signal {
                s if s >= -60 => "Strong",
                s if s >= -72 => "Good",
                _ => "Weak",
            };
            format!("{kind} · {bars}")
        }
    }

    pub struct Saved {
        pub id: String,
        pub ssid: String,
        pub current: bool,
    }

    #[derive(Default)]
    pub struct Wf {
        pub nets: Vec<Net>,
        pub saved: Vec<Saved>,
        pub scanning: bool,
        pub busy: Option<(String, String)>, // (network, "Joining…")
        pub note: Option<String>,           // a result to show as a toast
        pub loaded: bool,                   // the saved list has been read once
        seen: Option<Instant>,
        polling: bool,
    }

    pub static STATE: LazyLock<Mutex<Wf>> = LazyLock::new(|| Mutex::new(Wf::default()));
    static KEYS: LazyLock<Mutex<HashMap<String, &'static str>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

    /// A row key: "wf:<ssid>" for a network in range, "wfs:<id>" for a saved one.
    pub fn key(k: String) -> &'static str {
        let mut m = KEYS.lock().unwrap();
        m.entry(k.clone()).or_insert_with(|| Box::leak(k.into_boxed_str()))
    }

    fn sysd(args: &[&str], input: Option<String>) -> String {
        let mut c = Command::new("/usr/saranpod/bin/saranpod-sysd");
        c.args(args).stdout(Stdio::piped()).stderr(Stdio::null()).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
        let Ok(mut ch) = c.spawn() else { return String::new() };
        if let (Some(i), Some(mut si)) = (input, ch.stdin.take()) {
            let _ = si.write_all(i.as_bytes());
        }
        ch.wait_with_output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    }

    fn refresh_saved() {
        let saved = sysd(&["wifi-saved"], None)
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('|').collect();
                (f.len() >= 3).then(|| Saved { id: f[0].into(), ssid: f[1].into(), current: f[2] == "true" })
            })
            .collect();
        let mut s = STATE.lock().unwrap();
        s.saved = saved;
        s.loaded = true;
    }

    /// Keep the lists fresh while the Wi-Fi page is on screen; search once when it opens.
    pub fn watch() {
        let mut s = STATE.lock().unwrap();
        s.seen = Some(Instant::now());
        if s.polling {
            return;
        }
        s.polling = true;
        drop(s);
        scan();
        std::thread::spawn(|| loop {
            refresh_saved();
            std::thread::sleep(Duration::from_secs(3));
            let mut s = STATE.lock().unwrap();
            if s.seen.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                s.polling = false;
                return;
            }
        });
    }

    pub fn scan() {
        let mut s = STATE.lock().unwrap();
        if s.scanning {
            return;
        }
        s.scanning = true;
        drop(s);
        std::thread::spawn(|| {
            let nets = sysd(&["wifi-scan"], None)
                .lines()
                .filter_map(|l| {
                    let f: Vec<&str> = l.rsplitn(3, '|').collect(); // the name may hold a '|'
                    (f.len() == 3).then(|| Net { ssid: f[2].into(), signal: f[1].parse().unwrap_or(-100), sec: f[0].into() })
                })
                .collect();
            let mut s = STATE.lock().unwrap();
            s.nets = nets;
            s.scanning = false;
        });
    }

    fn finish(ssid: &str, out: String) {
        let out = out.trim();
        let note = match out.strip_prefix("ok") {
            Some(_) => format!("Connected to {ssid}"),
            None => format!("Couldn't join {ssid}: {}", out.strip_prefix("fail ").filter(|w| !w.is_empty()).unwrap_or("no answer")),
        };
        refresh_saved();
        let mut s = STATE.lock().unwrap();
        s.busy = None;
        s.note = Some(note);
    }

    /// Join a network; `sec` is open, psk or eap. The password goes in on stdin.
    pub fn join(ssid: String, sec: &str, user: String, pass: String, hidden: bool) {
        STATE.lock().unwrap().busy = Some((ssid.clone(), "Joining…".into()));
        let input = format!("{ssid}\n{sec}\n{user}\n{pass}\n{}\n", if hidden { 1 } else { 0 });
        std::thread::spawn(move || {
            let out = sysd(&["wifi-join"], Some(input));
            finish(&ssid, out);
        });
    }

    pub fn use_saved(id: String, ssid: String) {
        STATE.lock().unwrap().busy = Some((ssid.clone(), "Connecting…".into()));
        std::thread::spawn(move || {
            let out = sysd(&["wifi-use", &id], None);
            finish(&ssid, out);
        });
    }

    pub fn forget(id: String) {
        std::thread::spawn(move || {
            sysd(&["wifi-forget", &id], None);
            refresh_saved();
        });
    }
}
