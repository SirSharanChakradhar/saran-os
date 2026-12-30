// Saran's home screen (iPhone Duo / iOS 27 style).
// Games are launched through the emulator paks on the SD card; a theme on the card can
// provide console art and wallpapers. Music comes from SaranPod Music's
// background service, which keeps playing while you browse.
mod adb;
mod apps;
mod cuscon;
mod firstrun;
mod logs;
mod owner;
mod settings;
mod spotlight;
pub use saranpod_ui::panchang;
mod stock;
mod store;
mod homeapp;
mod immich;
mod alive;
mod anim;
mod behind;
mod gallery;
mod switcher;
mod tasks;
mod wallpick;
mod water;

use saranpod_ui::design::size;
use saranpod_ui::design::color;
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use saranpod_ui::ipc::{self, State};
use saranpod_ui::media;
use saranpod_ui::theme::{Pic, SD, Theme};
use saranpod_ui::widgets::{self as wd, Icon, ListState, ROWS};
use saranpod_ui::{log, mmss};
use sdl2::event::Event;
use sdl2::keyboard::Scancode;
use sdl2::pixels::PixelFormatEnum;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

const B_B: u8 = 0;
const B_A: u8 = 1;
const B_Y: u8 = 2;
const B_X: u8 = 3;
const B_L1: u8 = 4;
const B_R1: u8 = 5;
const B_SELECT: u8 = 6;
const B_START: u8 = 7;
const B_MENU: u8 = 8;
// the two buttons with lights (kernel codes 317 and 318)
const B_LED1: u8 = 9;
const B_LED2: u8 = 10;
/// Saran's version, shown in Settings (About, General).
pub const VERSION: &str = concat!(env!("SARAN_VERSION"), " · ", env!("SARAN_GIT"));
/// Both light buttons within this long count as pressed together.
const LED_CHORD_MS: u64 = 400;

/// What a light button can do (Settings > System > Buttons).
pub const LED_ACTIONS: [&str; 7] = ["Open apps", "Now Playing", "Control Centre", "Play / Pause", "Home", "Nothing", "Screenshot"];

use saranpod_ui::conf;
const PAKS: &str = "/usr/saranpod/bin/saranpod-paks";
// Saran Music lives in internal storage, so it opens even with no SD card in the Brick
const MUSIC_PAK: &str = "/usr/saranpod/SaranPod Music.pak";

// ---------------------------------------------------------------- settings

#[derive(Clone)]
struct Cfg {
    follow_theme: bool, // use the card theme's accent colour instead of Saran red
    wallpaper: bool,    // show the card theme's wallpaper on the home screen
    wp: String,         // a picture from the SD card's Wallpapers folder ("" = the theme's)
    clock12: bool,      // 12-hour clock
    clocks: bool,       // show the clock widgets on the Widgets page (off by default)
    standby: bool,      // StandBy: a bedside clock while charging and left alone (on by default)
    tiles: bool,        // Home menu as 2×2 tiles + Control Centre/Power, not the list
    pub title: String,  // the name on Home's title card
    datefmt: usize,     // which of DATE_FORMATS Home shows
    pins: Vec<String>,  // apps pinned to the dock (their launch.sh), at most MAX_PINS
    page: usize,                 // the page of Home shown (0 = the first; not saved)
    home_more: Vec<Vec<String>>, // the apps of Home's extra pages
    home_apps: Vec<String>, // Album Alive's apps in order, once edited (else pins and defaults)
    home_widgets: [String; 2], // the row's widgets other than Music, in order (from home_row)
    home_rows: Vec<Vec<alive::Spot>>, // the same for each extra page (home_more)
    home_row: Vec<alive::Spot>, // page 1's widgets and where they are (empty: never changed)
    recents: Vec<String>, // apps opened lately, newest first (the dock shows them after the pins)
    led: [usize; 2],      // what the two light buttons do: indexes into LED_ACTIONS
    home: Vec<String>,  // widgets shown on the Home screen (up to 2)
    pub deep_sleep: usize, // DEEP_SLEEP index
    autolock: usize,    // AUTOLOCK index: the screen turns off after this long without a press
    world: String,      // the World Clock widget's time zone ("Asia/Kolkata")
    standby_off: usize, // STANDBY_OFF index: StandBy's screen turns off after this long
    title_card: bool,   // List style: the title card at the top of the menu column
    small: [String; 2], // List style: the two small widgets under the menu ("none" = empty)
    music_card: usize,  // 0 big, 1 compact (pinned apps under it), 2 hidden (pinned apps fill)
    home_boxes: bool,   // a glass box behind each app's icon on Home
    lib_boxes: bool,    // and in the App Library's folders
    widget_colour: bool, // widgets in full colour (iOS) instead of glass
    layout: usize,      // HOME_LAYOUTS index: 0 Classic, 1 Album Alive
}

/// Display › Auto-Lock: (shown as, seconds; 0 = never).
/// How long StandBy stays lit while charging (then the screen sleeps; Power wakes it).
/// The small widgets Home can show under the menu: (key, shown as).
pub const SMALL_KINDS: [(&str, &str); 7] = [("calendar", "Calendar"), ("battery", "Battery"), ("clock", "Clock"), ("analog", "Analog clock"), ("world", "World clock"), ("glass", "Glass clock"), ("none", "None")];
pub const MUSIC_CARD: [&str; 3] = ["Big", "Compact", "Hidden"];
pub const HOME_LAYOUTS: [&str; 2] = ["Classic", "Album Alive"];

pub const STANDBY_OFF: [(&str, u64); 5] = [("Never", 0), ("After 10 minutes", 600), ("After 30 minutes", 1800), ("After 1 hour", 3600), ("After 3 hours", 10800)];
/// Clearing screen ghosting: a slow full-screen colour cycle for this long (any button stops it).
pub const REFRESH_SECS: u64 = 600;

/// Deep sleep: after the screen has been off this long with nothing playing, the whole Brick
/// sleeps (like the stock firmware); the power button wakes it.
pub const DEEP_SLEEP: [(&str, u64); 5] = [("After 1 minute", 60), ("After 3 minutes", 180), ("After 10 minutes", 600), ("After 30 minutes", 1800), ("Never", 0)];
pub const AUTOLOCK: [(&str, u64); 6] = [("30 seconds", 30), ("1 minute", 60), ("2 minutes", 120), ("5 minutes", 300), ("10 minutes", 600), ("Never", 0)];

impl Cfg {
    fn load() -> Cfg {
        // the person's choices, then Saran's defaults (the first line of a key wins)
        let t = conf::text(conf::THEME);
        // recently used apps are kept apart, in state/ (older Saran kept them in theme.cfg)
        let rec = std::fs::read_to_string(conf::state(conf::RECENTS)).unwrap_or_default();
        let rec = rec.lines().find_map(|l| l.strip_prefix("recents=")).map(|v| v.trim().to_string()).or_else(|| t.lines().find_map(|l| l.strip_prefix("recents=")).map(|v| v.trim().to_string()));
        let raw = |k: &str| t.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim().to_string());
        let get = |k: &str, d: bool| raw(k).map(|v| v == "1").unwrap_or(d);
        let home = match raw("home") {
            Some(v) => v.split(',').filter(|w| WIDGETS.iter().any(|(k, _)| k == w)).map(String::from).take(2).collect(),
            None => vec!["battery".into(), "calendar".into()],
        };
        Cfg { follow_theme: get("follow_theme", false), wallpaper: get("wallpaper", true), wp: raw("wp").unwrap_or_default(), clock12: get("clock12", false), clocks: get("clocks", false), standby: get("standby", true), tiles: get("tiles", false), title: raw("title").filter(|t| !t.is_empty()).unwrap_or_else(|| "SaranPod".into()), datefmt: raw("datefmt").and_then(|v| v.parse().ok()).filter(|&i: &usize| i < DATE_FORMATS.len()).unwrap_or(0), pins: raw("pins").map(|v| v.split(';').filter(|p| !p.is_empty()).map(norm_launch).take(MAX_PINS).collect()).unwrap_or_default(), home_apps: raw("home_apps").map(|v| v.split(';').filter(|p| !p.is_empty()).map(norm_launch).collect()).unwrap_or_default(), page: 0, home_more: raw("home_more").map(|v| v.split('|').map(|p| p.split(';').filter(|p| !p.is_empty()).map(norm_launch).collect::<Vec<_>>()).filter(|p| !p.is_empty()).map(|mut p| { alive::trim(&mut p); p }).collect()).unwrap_or_default(), home_widgets: { let v: Vec<String> = raw("home_widgets").unwrap_or_default().split(',').filter(|k| alive::WIDGET_CHOICES.contains(k)).map(String::from).collect(); [v.first().cloned().unwrap_or_else(|| "panchang".into()), v.get(1).cloned().unwrap_or_else(|| "calendar".into())] }, home_row: raw("home_row").map(|v| alive::read_spots(&v)).unwrap_or_default(), home_rows: raw("home_rows").map(|v| v.split('|').map(|v| alive::read_spots(v)).collect()).unwrap_or_default(), recents: rec.map(|v| v.split(';').filter(|p| !p.is_empty()).map(norm_launch).take(8).collect()).unwrap_or_default(), led: {
            let v: Vec<usize> = raw("led").unwrap_or_else(|| "0,1".into()).split(',').filter_map(|x| x.parse().ok()).filter(|&i: &usize| i < LED_ACTIONS.len()).collect();
            [v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(1)]
        }, home, autolock: raw("autolock").and_then(|v| v.parse().ok()).filter(|&i: &usize| i < AUTOLOCK.len()).unwrap_or(2), world: raw("world").filter(|z| !z.is_empty() && !z.contains("..")).unwrap_or_else(|| "Asia/Kolkata".into()), standby_off: raw("standby_off").and_then(|v| v.parse().ok()).filter(|&i: &usize| i < STANDBY_OFF.len()).unwrap_or(1), deep_sleep: raw("deep_sleep").and_then(|v| v.parse().ok()).filter(|&i: &usize| i < DEEP_SLEEP.len()).unwrap_or(1), title_card: get("title_card", true), small: {
            let v: Vec<String> = raw("small").map(|v| v.split(',').map(|k| k.trim().to_string()).filter(|k| SMALL_KINDS.iter().any(|s| s.0 == k)).collect()).unwrap_or_default();
            [v.first().cloned().unwrap_or_else(|| "calendar".into()), v.get(1).cloned().unwrap_or_else(|| "battery".into())]
        }, music_card: raw("music_card").and_then(|v| v.parse().ok()).filter(|&i: &usize| i < MUSIC_CARD.len()).unwrap_or(0), widget_colour: get("widget_colour", false), home_boxes: get("home_boxes", true), lib_boxes: get("lib_boxes", true), layout: raw("layout").and_then(|v| v.parse().ok()).filter(|&i: &usize| i < HOME_LAYOUTS.len()).unwrap_or(0) }
    }
    fn save(&self) {
        let _ = conf::write(
            conf::THEME,
            &format!("follow_theme={}\nwallpaper={}\nclock12={}\nclocks={}\nstandby={}\ntiles={}\ntitle={}\ndatefmt={}\npins={}\nled={},{}\nhome={}\nwp={}\nautolock={}\nworld={}\nstandby_off={}\ntitle_card={}\nsmall={},{}\nmusic_card={}\nwidget_colour={}\nhome_boxes={}\nlib_boxes={}\ndeep_sleep={}\nlayout={}\nhome_apps={}\nhome_widgets={}\nhome_row={}\nhome_more={}\nhome_rows={}\n", self.follow_theme as u8, self.wallpaper as u8, self.clock12 as u8, self.clocks as u8, self.standby as u8, self.tiles as u8, self.title.replace('\n', " "), self.datefmt, self.pins.join(";"), self.led[0], self.led[1], self.home.join(","), self.wp, self.autolock, self.world, self.standby_off, self.title_card as u8, self.small[0], self.small[1], self.music_card, self.widget_colour as u8, self.home_boxes as u8, self.lib_boxes as u8, self.deep_sleep, self.layout, self.home_apps.join(";"), self.home_widgets.join(","), alive::write_spots(&self.home_row), self.home_more.iter().map(|p| if p.is_empty() { alive::GAP.into() } else { p.join(";") }).collect::<Vec<_>>().join("|"), self.home_rows.iter().map(|r| alive::write_spots(r)).collect::<Vec<_>>().join("|")),
        );
        let _ = std::fs::create_dir_all(conf::STATE);
        let _ = std::fs::write(conf::state(conf::RECENTS), format!("recents={}\n", self.recents.join(";")));
    }
}

// ---------------------------------------------------------------- widgets

/// (key, name) of every widget; the Widgets page shows them all.
pub const WIDGETS: [(&str, &str); 23] = [
    ("status", "Status"),
    ("clock", "Clock"),
    ("world", "World Clock"),
    ("calendar", "Calendar"),
    ("analog", "Analog Clock"),
    ("glass", "Glass Time"),
    ("battery", "Battery"),
    ("wifi", "Wi-Fi"),
    ("storage", "Storage"),
    ("system", "System"),
    ("speed", "Speed Test"),
    ("lan", "LAN Devices"),
    ("memos", "Memos"),
    ("tv", "TV Remote"),
    ("claude", "Claude"),
    ("weather", "Weather"),
    ("clockapp", "Timer & Stopwatch"),
    ("calc", "Calculator"),
    ("panchang", "Panchang"),
    ("notes", "Notes"),
    ("torch", "Flashlight"),
    ("water", "Water"),
    ("rounds", "Rounds"),
];
const NW: usize = WIDGETS.len();
/// Widgets page grid: 4 square cells a row; small widgets take 1 cell, medium ones 2 (like iOS).
const WCOLS: usize = 3; // the Widgets page: small widgets three across, as on Home
const WLAYOUT: [(&str, usize); 23] = [
    ("rounds", 1),
    ("water", 2),
    ("weather", 2),
    ("panchang", 2),
    ("notes", 2),
    ("torch", 1),
    ("clockapp", 1),
    ("calc", 1),
    ("calendar", 2),
    ("status", 2),
    ("battery", 1),
    ("wifi", 1),
    ("storage", 2),
    ("system", 2),
    ("claude", 2),
    ("speed", 1),
    ("lan", 1),
    ("memos", 2),
    ("tv", 2),
    ("clock", 1),
    ("world", 1),
    ("analog", 1),
    ("glass", 1),
];
const CLOCKS: [&str; 4] = ["clock", "world", "analog", "glass"];

/// (widget index, row, column, span) of every widget shown on the Widgets page.
/// The Widgets page's order and sizes: the person's (edited there with X and a hold on A), else
/// WLAYOUT; widgets added to Saran later join at the end.
fn wlayout() -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = stock::app_cfg("wlayout")
        .unwrap_or_default()
        .split(',')
        .filter_map(|t| {
            let (k, sp) = t.split_once(':')?;
            let sp = match sp {
                "2" => 2,
                "0" if XS_OK.contains(&k) => 0,
                _ => 1,
            };
            WLAYOUT.iter().any(|w| w.0 == k).then(|| (k.to_string(), sp))
        })
        .collect();
    for (k, sp) in WLAYOUT {
        if !v.iter().any(|x| x.0 == k) {
            // Rounds goes first, where it is seen; the rest join at the end
            v.insert(if k == "rounds" { 0 } else { v.len() }, (k.to_string(), sp));
        }
    }
    v
}

fn wlayout_save(v: &[(String, usize)]) {
    let t: Vec<String> = v.iter().map(|(k, sp)| format!("{k}:{sp}")).collect();
    settings::cfg_set(settings::APPS_CFG, "wlayout", &t.join(","));
}

/// Widgets that also come extra small (half a small one's height; two share a cell).
const XS_OK: [&str; 2] = ["torch", "rounds"];

/// Where each widget sits on the Widgets page: (widget, row, column, span, half), half 0 for
/// a whole cell, 1 and 2 for an extra-small one's top and bottom.
fn wslots(clocks: bool) -> Vec<(usize, usize, usize, usize, u8)> {
    // in list order, but a row with room left takes the next widget that fits it (a wide
    // one and a small one share a row): no holes in the three columns
    let lay = wlayout();
    let mut left: Vec<(&str, usize)> = lay.iter().map(|(k, sp)| (k.as_str(), *sp)).filter(|(k, _)| clocks || !CLOCKS.contains(k)).collect();
    let (mut out, mut row, mut col) = (Vec::new(), 0, 0);
    let mut half_free: Option<(usize, usize)> = None; // an extra small's cell with its bottom empty
    while !left.is_empty() {
        // two extra-small widgets in a row share one cell
        if let (Some((hr, hc)), Some(&(key, 0))) = (half_free, left.first()) {
            left.remove(0);
            let idx = WIDGETS.iter().position(|w| w.0 == key).unwrap_or(0);
            out.push((idx, hr, hc, 1, 2));
            half_free = None;
            continue;
        }
        half_free = None;
        match left.iter().position(|(_, span)| col + span.max(&1) <= WCOLS) {
            Some(i) => {
                let (key, span) = left.remove(i);
                let idx = WIDGETS.iter().position(|w| w.0 == key).unwrap_or(0);
                if span == 0 {
                    out.push((idx, row, col, 1, 1));
                    half_free = Some((row, col));
                    col += 1;
                } else {
                    out.push((idx, row, col, span, 0));
                    col += span;
                }
            }
            None => {
                row += 1;
                col = 0;
            }
        }
        if col >= WCOLS {
            row += 1;
            col = 0;
        }
    }
    out
}

/// Settings shown on the Widgets page, under the widgets.

#[derive(Default, Clone)]
struct Stats {
    sd_free: f64, // GB
    sd_total: f64,
    int_free: f64, // internal memory: system space + the UDISK partition
    int_total: f64,
    ip: String,
    mem_pct: f32,
    temp: f32,
    uptime: u64,
    ssid: String,
    bt_on: bool,
}

impl Stats {
    fn read() -> Stats {
        let mut st = Stats::default();
        unsafe {
            // (free, total) in GB
            let fs = |p: &std::ffi::CStr| -> Option<(f64, f64)> {
                let mut v: libc::statvfs = std::mem::zeroed();
                (libc::statvfs(p.as_ptr(), &mut v) == 0).then(|| {
                    let gb = |n: u64| n as f64 * v.f_frsize as f64 / 1e9;
                    (gb(v.f_bavail as u64), gb(v.f_blocks as u64))
                })
            };
            if card_in() {
                if let Some((f, t)) = fs(c"/mnt/SDCARD") {
                    (st.sd_free, st.sd_total) = (f, t);
                }
            }
            for p in [c"/", c"/mnt/UDISK"] {
                if let Some((f, t)) = fs(p) {
                    st.int_free += f;
                    st.int_total += t;
                }
            }
        }
        let net = saranpod_ui::sys::net();
        (st.ip, st.ssid) = (net.ip, net.ssid);
        let mi = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let kb = |k: &str| mi.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        let (tot, avail) = (kb("MemTotal:"), kb("MemAvailable:"));
        st.mem_pct = if tot > 0.0 { 100.0 * (1.0 - avail / tot) } else { 0.0 };
        st.temp = std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp").ok().and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0) / 1000.0;
        st.bt_on = std::fs::read_to_string("/mnt/UDISK/userdata/shared/minuisettings.txt".to_string()).unwrap_or_default().lines().any(|l| l.trim() == "bluetooth=1");
        st.uptime = std::fs::read_to_string("/proc/uptime").ok().and_then(|v| v.split('.').next().and_then(|x| x.parse().ok())).unwrap_or(0);
        st
    }
}

// ---------------------------------------------------------------- content on the card

#[derive(Clone)]
struct Rom {
    name: String,
    path: String,   // absolute
    system: String, // folder name, e.g. "Game Boy (GB)"
}

fn tag(system: &str) -> Option<String> {
    let a = system.rfind('(')?;
    let b = system.rfind(')')?;
    (b > a).then(|| system[a + 1..b].to_string())
}

/// Saran's stock games (internal memory), in the same console folders as the card's Roms.
const STOCK_ROMS: &str = "/mnt/UDISK/Roms";
/// The emulators, in internal memory (also shown at the card's .system path).
const SYSTEM_DIR: &str = "/mnt/UDISK/System";

/// Is a real SD card in? (Without one, /mnt/SDCARD is Saran's stand-in for the internal files.)
pub fn card_in() -> bool {
    std::fs::read_to_string("/proc/mounts").is_ok_and(|m| m.lines().any(|l| l.starts_with("/dev/mmcblk") && l.contains(" /mnt/SDCARD ")))
}

/// Folders games are listed from: the card's (or its stand-in's) and the stock ones. Without a
/// card the stand-in's Roms *is* the stock folder, so it is listed once.
fn rom_dirs() -> Vec<String> {
    let mut v = vec![format!("{SD}/Roms")];
    if card_in() {
        v.push(STOCK_ROMS.to_string());
    }
    v
}

/// The emulator pak for a ROM folder: user Emus first, then the built-in ones.
fn emulator(system: &str) -> Option<String> {
    let t = tag(system)?;
    [format!("{SD}/Emus/tg5040/{t}.pak/launch.sh"), format!("{SD}/.system/tg5040/paks/Emus/{t}.pak/launch.sh"), format!("{SYSTEM_DIR}/tg5040/paks/Emus/{t}.pak/launch.sh")]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())
}

/// Consoles people add emulators for: (emulator's tag, the console's name).
const MORE_CONSOLES: [(&str, &str); 24] = [
    ("3DO", "3DO"), ("ARDENS", "Arduboy"), ("ARDUBOY", "Arduboy"), ("DICE", "DICE Arcade"), ("SUPA", "Super Game Boy"), ("SGB", "Super Game Boy"),
    ("VB", "Virtual Boy"), ("NGP", "Neo Geo Pocket"), ("NGPC", "Neo Geo Pocket Color"), ("PKM", "Pokemon Mini"), ("PCE", "TurboGrafx-16"), ("SMS", "Master System"),
    ("GG", "Game Gear"), ("32X", "Sega 32X"), ("SEGACD", "Sega CD"), ("P8", "Pico-8"), ("FBN", "Arcade"), ("A2600", "Atari 2600"),
    ("LYNX", "Atari Lynx"), ("WS", "WonderSwan"), ("N64", "Nintendo 64"), ("NDS", "Nintendo DS"), ("PSP", "PlayStation Portable"), ("DC", "Dreamcast"),
];

/// The games folder for an emulator, named the way every console's is: "Arduboy (ARDENS)".
fn console_folder(tag: &str) -> String {
    let name = MORE_CONSOLES.iter().find(|c| c.0 == tag).map_or(tag, |c| c.1);
    format!("{name} ({tag})")
}

/// The emulators the person added to the card (their tags), A-Z.
fn added_emulators() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(format!("{SD}/Emus/tg5040"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("launch.sh").exists())
        .filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".pak").filter(|n| !n.starts_with('.')).map(String::from))
        .collect();
    v.sort();
    v
}

/// The folders to add to `have` so that every one of these emulators has a console.
fn without_folder(emus: &[String], have: &[String]) -> Vec<String> {
    let tags: Vec<String> = have.iter().filter_map(|f| tag(f)).collect();
    emus.iter().filter(|t| !tags.contains(t)).map(|t| console_folder(t)).collect()
}

/// A game kept in its own folder (discs mostly): the file in it the emulator opens. A list of
/// discs first, then the disc's cue, then the only file there is; else the folder itself.
fn game_in(dir: &std::path::Path) -> std::path::PathBuf {
    let mut f: Vec<std::path::PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
    f.sort();
    let named = |x: &str| f.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(x)));
    named("m3u").or_else(|| named("cue")).or(if f.len() == 1 { f.first() } else { None }).cloned().unwrap_or_else(|| dir.to_path_buf())
}

fn display_name(file: &str) -> String {
    let stem = match file.rfind('.') {
        Some(i) if i > 0 => &file[..i],
        _ => file,
    };
    // drop "(USA)" style tags and leading "001 " sort numbers
    let mut s = stem.to_string();
    while let (Some(a), true) = (s.rfind(" ("), s.ends_with(')')) {
        s.truncate(a);
    }
    while let (Some(a), true) = (s.rfind(" ["), s.ends_with(']')) {
        s.truncate(a);
    }
    s.trim().to_string()
}

/// Consoles with games (stock and the card's together), with how many games each has.
fn systems() -> Vec<(String, usize)> {
    let mut names: Vec<String> = vec![];
    for d in rom_dirs() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if !n.starts_with('.') && e.path().is_dir() && !names.contains(&n) {
                names.push(n);
            }
        }
    }
    // an emulator just added has no games folder yet: its console shows anyway
    let more = without_folder(&added_emulators(), &names);
    names.extend(more);
    let mut v: Vec<(String, usize)> = names.into_iter().map(|n| { let c = roms(&n).len(); (n, c) }).collect();
    v.sort_by_key(|s| s.0.to_lowercase());
    v
}

/// One console's games, stock and the card's, A–Z (a game in both is listed once).
fn roms(system: &str) -> Vec<Rom> {
    let mut v: Vec<Rom> = vec![];
    for d in rom_dirs() {
        let dir = format!("{d}/{system}");
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            if f.starts_with('.') || f.ends_with(".txt") || f.ends_with(".png") || v.iter().any(|r| r.path.ends_with(&format!("/{f}"))) {
                continue;
            }
            let path = if e.path().is_dir() { game_in(&e.path()).to_string_lossy().into_owned() } else { format!("{dir}/{f}") };
            v.push(Rom { name: display_name(&f), path, system: system.to_string() });
        }
    }
    v.sort_by_key(|r| r.name.to_lowercase());
    v
}

fn rom_from_path(p: &str, alias: Option<&str>) -> Option<Rom> {
    let abs = if p.starts_with(SD) || p.starts_with(STOCK_ROMS) { p.to_string() } else { format!("{SD}{p}") };
    let rel = abs.strip_prefix(&format!("{SD}/Roms/")).or_else(|| abs.strip_prefix(&format!("{STOCK_ROMS}/")))?;
    let system = rel.split('/').next()?.to_string();
    let file = abs.rsplit('/').next()?.to_string();
    Some(Rom { name: alias.map(String::from).unwrap_or_else(|| display_name(&file)), path: abs, system })
}

/// The card's recently played list (paths relative to the SD card, optional "\talias").
fn recents() -> Vec<Rom> {
    std::fs::read_to_string("/mnt/UDISK/userdata/shared/.minui/recent.txt".to_string())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut it = l.splitn(2, '\t');
            let p = it.next()?;
            rom_from_path(p, it.next())
        })
        .filter(|r| std::path::Path::new(&r.path).exists())
        .collect()
}

fn add_recent(r: &Rom) {
    let path = "/mnt/UDISK/userdata/shared/.minui/recent.txt".to_string();
    let rel = r.path.strip_prefix(SD).unwrap_or(&r.path).to_string();
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines = vec![rel.clone()];
    lines.extend(old.lines().filter(|l| l.split('\t').next() != Some(rel.as_str())).map(String::from));
    lines.truncate(24);
    let _ = std::fs::write(path, lines.join("\n") + "\n");
}

fn collections() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(format!("{SD}/Collections"))
        .map(|rd| rd.filter_map(|e| e.ok()).filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".txt").map(String::from)).collect())
        .unwrap_or_default();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

fn collection(name: &str) -> Vec<Rom> {
    std::fs::read_to_string(format!("{SD}/Collections/{name}.txt")).unwrap_or_default().lines().filter_map(|l| rom_from_path(l.trim(), None)).collect()
}

/// System paks and paks Saran already does itself: not shown in Apps (the paks stay on the SD
/// card, untouched).
const HIDDEN: [&str; 17] = [
    "Settings", "Battery", "Clock", "Input", "LedControl", "Bootlogo", "Game Tracker", // settings → Saran Settings
    "Updater",                                                                          // would install another system over Saran
    "Remove Loading", "Startup Speeder Upper", "Aesthetics", "Shaper", "Simple Mode",   // start-up and theme tweaks
    "Fontleroy",                                                                         // its fonts are in Saran
    "SSH Server", "NativeSSH",                                                           // Saran has SSH (Settings → Remote Login)
    "Pocket Controller",
];

/// Paks whose name is the same as a Saran app: shown under their own name instead.
pub fn display_name_of(pak: &str) -> String {
    if let Some(dir) = pak.strip_prefix('%') {
        return FIRMWARE_SHOWN.iter().find(|f| f.0 == dir).map(|f| f.1.to_string()).unwrap_or_else(|| dir.to_string());
    }
    if let Some(id) = pak.strip_prefix('@') {
        return store_manifest(id).and_then(|m| m["name"].as_str().map(String::from)).unwrap_or_else(|| id.to_string());
    }
    match pak {
        "Files" => "NextCommander".into(),
        "SaranPod Music" => "Music".into(),
        _ => pak.into(),
    }
}

/// Saran's stock apps: internal memory, so they work with no SD card.
const APPS_DIR: &str = "/mnt/UDISK/Apps";
/// Apps the user adds (copied there, or from the Pak Store): on the SD card.
const CARD_APPS: &str = "/mnt/SDCARD/Tools/tg5040";

/// Saran apps, in the stock firmware's app format: a folder `Apps/<id>/` on the SD card with
/// config.json (label, icontop, launch, description, and Saran's own "saran" section: id,
/// version, category, developer, exec), launch.sh and icon.png. The stock menu lists them too.
pub const STORE_APPS: &str = "/mnt/SDCARD/Apps";
/// How long the Widgets page's button hints stay after the last press.
const HINTS_SECS: u64 = 4;
/// Runs a Store app in its own jail (sandbox/).
const SANDBOX: &str = "/usr/saranpod/bin/saran-sandbox";

/// The folder to jail a launch.sh in: Store apps (in Apps/) only, while the jail is
/// installed.
fn jail_for(launch_sh: &str) -> Option<String> {
    let dir = launch_sh.strip_prefix(STORE_APPS)?.trim_start_matches('/').split('/').next()?.to_string();
    (!dir.is_empty() && std::path::Path::new(SANDBOX).exists()).then(|| format!("{STORE_APPS}/{dir}"))
}

/// The firmware's own apps (built into the Brick): the ones worth having in the App Library,
/// as (folder, shown name, Cuscon icon). Left out on purpose: the SD card formatter (one press
/// from wiping the card) and the firmware's "Saran OS" entry (it restarts into Saran).
const FIRMWARE_APPS: &str = "/usr/trimui/apps";
const FIRMWARE_SHOWN: [(&str, &str, &str); 7] = [
    ("bookreader", "Reader", "book_reader"),
    ("musicplayer", "Brick Music", "music_player"),
    ("photoviewer", "Pictures", "gallery"),
    ("player", "Video Player", "mx_player"),
    ("moonlight", "Moonlight", "moonlight"),
    ("usb_storage", "USB Storage", ""),
    ("fn_editor", "Fn Keys", "key_mapper"),
];

/// A Saran app's details: its config.json's "saran" section, with "name" (label) and
/// "summary" (description) added. None for a folder that isn't a Saran app.
pub fn store_manifest(id: &str) -> Option<serde_json::Value> {
    if id.is_empty() || id.contains('/') || id.contains("..") || id.starts_with('.') {
        return None;
    }
    let cfg: serde_json::Value = std::fs::read_to_string(format!("{STORE_APPS}/{id}/config.json")).ok().and_then(|t| serde_json::from_str(&t).ok())?;
    let mut m = cfg["saran"].clone();
    if m["id"].as_str() != Some(id) {
        return None;
    }
    m["name"] = cfg["label"].clone();
    m["summary"] = cfg["description"].clone();
    Some(m)
}

/// An app's launch.sh wherever the app is now: internal memory (Saran's own) or the card
/// (apps you add). Saved pins and recents may name the other place: apps moved in 2026-12.
fn norm_launch(p: &str) -> String {
    let swap = |from: &str, to: &str| p.strip_prefix(from).map(|rest| format!("{to}{rest}")).filter(|q| std::path::Path::new(q).exists());
    if std::path::Path::new(p).exists() {
        return p.to_string();
    }
    swap(CARD_APPS, APPS_DIR).or_else(|| swap(APPS_DIR, CARD_APPS)).unwrap_or_else(|| p.to_string())
}

/// Tool paks (except SaranPod's own and HIDDEN): (shown name, launch.sh). Internal apps
/// first; an app only on the card is listed too (until it is moved in).
fn apps() -> Vec<(String, String)> {
    let mut seen = std::collections::HashSet::new();
    let mut v: Vec<(String, String)> = vec![];
    // once Saran is in internal memory its installer only confuses (it would reinstall it);
    // it stays listed while Saran runs from the card, where it's the way to install
    let installed = std::path::Path::new("/usr/saranpod/boot.sh").exists();
    for dir in [APPS_DIR, CARD_APPS] {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            let Some(name) = f.strip_suffix(".pak").map(String::from) else { continue };
            if name.starts_with("SaranPod") || HIDDEN.contains(&name.as_str()) || (installed && name == "Install Saran OS") || !e.path().join("launch.sh").exists() || !seen.insert(name.clone()) {
                continue;
            }
            v.push((display_name_of(&name), e.path().join("launch.sh").to_string_lossy().into_owned()));
        }
    }
    // Saran apps (Apps/<id>/ with a "saran" section in config.json)
    if let Ok(rd) = std::fs::read_dir(STORE_APPS) {
        for e in rd.flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            let id = f.as_str();
            if !e.path().join("launch.sh").exists() {
                continue;
            }
            if let Some(m) = store_manifest(id) {
                v.push((m["name"].as_str().unwrap_or(id).to_string(), e.path().join("launch.sh").to_string_lossy().into_owned()));
            }
        }
    }
    // the firmware's own apps
    for (dir, name, _) in FIRMWARE_SHOWN {
        let launch = format!("{FIRMWARE_APPS}/{dir}/launch.sh");
        if std::path::Path::new(&launch).exists() {
            v.push((name.to_string(), launch));
        }
    }
    v.sort_by_key(|a| a.0.to_lowercase());
    v
}

// ---------------------------------------------------------------- App Library (iOS style)

/// App Library categories: Tool paks are sorted into these by name; the rest go in "Other".
const CATS: [(&str, &[&str]); 7] = [
    ("Games", &["Brick Controller", "PortMaster", "RetroArch", "PPSSPP", "Gen1Recomp", "Netplay", "Moonlight"]),
    ("Music & Media", &[
        "ClassicPod", "Navidrome", "Plex Music", "UIPod", "Trimpod Classic", "Rockbox", "Mono", "SideB",
        "Audiobookshelf", "Storiies", "Ambience", "Musicdisk", "Media Player", "Kino", "Tuner", "WiliWili",
        "Gallery", "Screenshots", "Immich Sync", "Kodi", "Brick Music", "Pictures", "Video Player",
    ]),
    ("Reading", &["Reader", "SDLReader", "RetroRead", "WeRead", "NextFeed", "RepeatNow"]),
    ("Create", &["LGPT", "ChooChooTracker", "ThorTracker", "Twill Studio", "Grampus", "BRIXEQ", "EUCLIDTRACK", "Dronage Terminal", "Dronage Zero"]),
    ("Utilities", &[
        "NextCommander", "Speed", "Swap", "MeshClient", "Nimbus", "8bit-Numera", "Paws", "NothingClock", "Fireplace", "BMO",
        "RaceSlate", "YouTube Subs", "Auto Power Off", "DotClean", "LED'oh!", "USB Storage", "Fn Keys",
    ]),
    ("Connect", &["Syncthing", "FTP Server", "HTTP Server", "HTTP Filebrowser", "Cloud Backups", "Tailscale", "Pak Store"]),
    ("Developer", &["Developer", "Remote Terminal", "Terminal", "Report", "Screenshot Monitor"]),
];

type AppEntry = (String, String); // (name, launch.sh) — or (console name, "sys:<Roms folder>")

/// Short console names for the Games grid.
fn console_name(folder: &str) -> String {
    match tag(folder).as_deref() {
        Some("GB") => "Game Boy".into(),
        Some("GBC") => "Game Boy Color".into(),
        Some("GBA") => "Game Boy Advance".into(),
        Some("FC") => "NES".into(),
        Some("SFC") => "SNES".into(),
        Some("MD") => "Mega Drive".into(),
        Some("PS") => "PlayStation".into(),
        _ => folder.split(" (").next().unwrap_or(folder).to_string(),
    }
}

/// Apps the user hid from the App Library (their launch.sh, one per line).
fn hidden_apps() -> Vec<String> {
    std::fs::read_to_string(conf::settings(conf::HIDDEN_APPS)).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(norm_launch).collect()
}

pub fn set_hidden_apps(v: &[String]) {
    let _ = conf::write(conf::HIDDEN_APPS, &v.join("\n"));
}

/// Delete an app for good: its folder on the SD card, and its copy on internal storage
/// when the SD folder is a bind mount of it (apps moved to /mnt/UDISK/Apps).
pub fn delete_app(launch: &str) -> bool {
    let Some(dir) = std::path::Path::new(launch).parent() else { return false };
    let Some(pak) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else { return false };
    // a Store app: just its folder
    if dir.parent() == Some(std::path::Path::new(STORE_APPS)) && store_manifest(&pak).is_some() {
        let _ = std::fs::remove_dir_all(dir);
        return !dir.exists();
    }
    if !pak.ends_with(".pak") || !(dir.starts_with(APPS_DIR) || dir.starts_with(CARD_APPS)) {
        return false; // only app folders, never anything else
    }
    // the card's folder for it (a mount point of the internal one, or the app itself)
    let card = std::path::PathBuf::from(format!("{CARD_APPS}/{pak}"));
    // read /proc/mounts directly: TrimUI firmware 1.1.x has no `mountpoint` command
    let want = card.to_string_lossy().replace(' ', "\\040");
    let mounted = std::fs::read_to_string("/proc/mounts").is_ok_and(|m| m.lines().any(|l| l.split(' ').nth(1) == Some(want.as_str())));
    if mounted {
        let _ = std::process::Command::new("umount").arg(&card).status();
    }
    let internal = format!("{APPS_DIR}/{pak}");
    let _ = std::fs::remove_dir_all(&internal);
    let _ = std::fs::remove_dir_all(&card);
    !std::path::Path::new(&internal).exists() && !card.exists()
}

/// The App Library folder for a pak that isn't on the lists: guessed from the pak's own description.
fn pak_category(launch: &str) -> Option<usize> {
    let cat_index = |c: &str| CATS.iter().position(|(n, _)| *n == c);
    let dir = std::path::Path::new(launch).parent().map(|d| d.to_path_buf()).unwrap_or_default();
    let about = std::fs::read_to_string(dir.join("pak.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .map(|v| format!("{} {}", v["name"].as_str().unwrap_or(""), v["description"].as_str().unwrap_or("")))
        .unwrap_or_default()
        .to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| about.contains(w));
    let reading = has(&["reader", "book", "comic", "manga", "rss", "news", "article"]);
    let create = has(&["tracker", "synth", "sequencer", "drum", "music maker", "paint", "draw"]);
    match () {
        _ if about.is_empty() => None,
        _ if reading => cat_index("Reading"),
        _ if create => cat_index("Create"),
        _ if has(&["emulator", "game", "play "]) => cat_index("Games"),
        _ if has(&["music", "audio", "video", "radio", "podcast", "player", "photo", "tv"]) => cat_index("Music & Media"),
        _ if has(&["ssh", "ftp", "server", "sync", "backup", "vpn", "share", "remote"]) => cat_index("Connect"),
        _ if has(&["developer", "terminal", "debug", "log"]) => cat_index("Developer"),
        _ => cat_index("Utilities"),
    }
}

/// Saran's own screens that open from Control Centre, not as apps.
pub const CC_ONLY: [&str; 2] = ["torch", "notifs"];

fn library() -> Vec<(String, Vec<AppEntry>)> {
    let hidden = hidden_apps();
    let all: Vec<AppEntry> = apps().into_iter().filter(|a| !hidden.contains(&a.1)).collect();
    let mut out: Vec<(String, Vec<AppEntry>)> = CATS.iter().map(|(c, _)| (c.to_string(), vec![])).collect();
    // Games: the consoles first (from Roms/), then game-related apps
    out[0].1.extend(systems().into_iter().map(|(f, _)| (console_name(&f), format!("sys:{f}"))));
    let mut other = vec![];
    for a in all {
        // a Store app says its own category
        let store_cat = pak_name(&a.1).strip_prefix('@').and_then(store_manifest).and_then(|m| m["category"].as_str().map(String::from));
        let by_cat = store_cat.and_then(|c| CATS.iter().position(|(n, _)| *n == c));
        let by_cat = by_cat.or_else(|| CATS.iter().position(|(_, names)| names.contains(&a.0.as_str()))).or_else(|| pak_category(&a.1));
        match by_cat {
            Some(i) => out[i].1.push(a),
            None => other.push(a),
        }
    }
    out.push(("Other".into(), other));
    // Saran's own apps first
    // (Flashlight and Notifications live in Control Centre, not as apps)
    out.insert(0, ("Saran".into(), stock::STOCK.iter().filter(|s| !CC_ONLY.contains(&s.0)).map(|s| (s.1.to_string(), format!("app:{}", s.0))).collect()));
    out.retain(|c| !c.1.is_empty());
    out
}

struct Lib {
    cats: Vec<(String, Vec<AppEntry>)>,
    sel: usize,
    open: Option<(usize, usize)>, // (category, app)
    menu: Option<(usize, bool)>,  // the app menu (X): highlighted option, delete asked once
    add: bool,                    // opened from Home's edit mode: A adds the app to Home
}

/// The app menu's options for an app.
fn app_menu(pinned: bool) -> [&'static str; 3] {
    [if pinned { "Unpin from Home" } else { "Pin to Home" }, "Hide", "Delete"]
}

const LIB_COLS: usize = 3; // App Library folders across (small-widget size)
const GRID_COLS: usize = saranpod_ui::design::COLS;

// ---------------------------------------------------------------- screens

#[derive(Clone, PartialEq)]
#[allow(dead_code)] // Recent, Collections, Games: the game screens, kept for later
enum Act {
    Recent,
    Collections,
    Games,
    Apps,
    Music,
    Settings,
    Restart,
    PowerOff,
    Files,
    Control,
    Power,
}

#[derive(Clone)]
enum Item {
    Rom(Rom),
    System(String),
    Collection(String),
    #[allow(dead_code)] // the old list Settings (now settings.rs)
    Setting(&'static str),
    /// SaranPod Settings / Power rows (see sys_row)
    Sys(&'static str),
    /// Files: (path, name, folder?, size in bytes)
    File(String, String, bool, u64),
}

struct Screen {
    title: String,
    crumb: String,
    items: Vec<Item>,
    st: ListState,
    folder: Option<String>, // wallpaper folder (system screens)
    side_art: bool,         // games: big console art on the right
}

#[derive(PartialEq, Clone, Copy)]
enum Zone {
    Menu,
    Music,
    Dock,
    Pin,  // a widget pinned to Home (pin_sel)
    Grid, // a pinned app in Home's app grid (grid_sel)
}

// (title, fallback glyph, action, Cuscon icon in res/icons/ui)
const MENU: [(&str, &str, Act, &str); 6] = [
    ("Music", "note", Act::Music, "music"),
    ("Files", "book", Act::Files, "files"),
    ("Control Centre", "sliders", Act::Control, "control"),
    ("Apps", "apps", Act::Apps, "apps"),
    ("Settings", "gear", Act::Settings, "settings"),
    ("Power", "bolt", Act::Power, "power"),
];

/// Dock: SaranPod's own apps, like the iPhone. (label, action, icon kind, icon name)
const DOCK: [(&str, Act, &str, &str); 4] = [
    ("Music", Act::Music, "ui", "music"),
    ("Files", Act::Files, "app", "Files"),
    ("Settings", Act::Settings, "app", "Settings"),
    ("Apps", Act::Apps, "ui", "apps"),
];

/// Apps that can be pinned to the dock, after Saran's own.
const MAX_PINS: usize = 12;
/// Pinned apps the side rail shows (Home's app grid shows them all).
const RAIL_PINS: usize = 3;

/// Saran's own apps in the dock: none. Home's menu already has Music, Files, Apps and
/// Settings, so the dock holds only what the menu doesn't: pinned and recent apps.
fn dock_apps() -> Vec<usize> {
    vec![]
}

/// A dock entry's name: a Saran app ("app:<key>") by its stock name, a pak by its own.
fn dock_name(p: &str) -> String {
    if let Some(f) = p.strip_prefix("sys:") {
        return console_name(f);
    }
    if let Some(r) = stock::round_of(p) {
        return r.1.to_string();
    }
    match p.strip_prefix("app:") {
        Some("settings") => "Settings".to_string(),
        Some(k) => stock::STOCK.iter().find(|s| s.0 == k).map(|s| s.1.to_string()).unwrap_or_else(|| k.to_string()),
        None => display_name_of(&pak_name(p)),
    }
}

/// Most apps the dock shows: pins first, then the most recent others.
const DOCK_MAX: usize = 5;

impl Cfg {
    /// The dock's apps (launch.sh): pinned ones, then recently opened ones that still exist.
    fn dock_list(&self) -> Vec<String> {
        // Tiles style has no dock (the user's choice); List style keeps it
        if self.tiles {
            return vec![];
        }
        let mut v: Vec<String> = self.pins.iter().take(RAIL_PINS).cloned().collect();
        for r in &self.recents {
            if v.len() >= DOCK_MAX {
                break;
            }
            if !v.contains(r) && std::path::Path::new(r).exists() {
                v.push(r.clone());
            }
        }
        v
    }
}

/// Files: a folder's entries, folders first, hidden ones skipped.
fn list_dir(path: &str) -> Vec<Item> {
    let mut v: Vec<Item> = std::fs::read_dir(path)
        .map(|r| {
            r.flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let p = e.path().to_string_lossy().into_owned();
                    let m = std::fs::metadata(&p).ok();
                    let dir = m.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                    Item::File(p, name, dir, m.map(|m| m.len()).unwrap_or(0))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|i| match i {
        Item::File(_, n, d, _) => (!*d, n.to_lowercase()),
        _ => (true, String::new()),
    });
    v.truncate(3000);
    v
}

fn human_size(b: u64) -> String {
    let f = b as f64;
    if f >= 1e9 {
        format!("{:.1} GB", f / 1e9)
    } else if f >= 1e6 {
        format!("{:.1} MB", f / 1e6)
    } else if f >= 1e3 {
        format!("{:.0} KB", f / 1e3)
    } else {
        format!("{b} bytes")
    }
}

/// Run a saranpod-sysd command in the background (Wi-Fi / Bluetooth can take seconds).
fn sysd(args: &[&str]) {
    let _ = std::process::Command::new("/usr/saranpod/bin/saranpod-sysd")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        // collected on a thread when it ends, so no zombie is left behind
        .map(|mut c| std::thread::spawn(move || c.wait()));
}

/// Hand-picked Cuscon icon: bundled in the pak (res/icons/<kind>/<name>.png), else the
/// copy that comes with the downloaded pack (res/cuscon/picked/…).
fn cus(app: &mut App, kind: &str, name: &str) -> Option<Pic> {
    app.theme.file(&format!("res/icons/{kind}/{name}.png"), 144).or_else(|| app.theme.file(&format!("res/cuscon/picked/{kind}/{name}.png"), 144))
}

/// Names in the full Cuscon pack (res/cuscon/index.txt), read again when the pack arrives.
fn cuscon_idx() -> &'static std::sync::RwLock<Vec<String>> {
    static IDX: std::sync::OnceLock<std::sync::RwLock<Vec<String>>> = std::sync::OnceLock::new();
    IDX.get_or_init(|| std::sync::RwLock::new(read_cuscon_index()))
}

fn read_cuscon_index() -> Vec<String> {
    std::fs::read_to_string("res/cuscon/index.txt").unwrap_or_default().lines().map(String::from).collect()
}

fn cuscon_index() -> std::sync::RwLockReadGuard<'static, Vec<String>> {
    cuscon_idx().read().unwrap_or_else(|e| e.into_inner())
}

/// The hand-picked icon list (res/app-icons.txt, "App name = icon"), loaded once.
/// Keyed by the pak folder name, lower-cased, so a reinstalled app gets the same icon.
fn icon_list() -> &'static std::collections::HashMap<String, String> {
    static L: std::sync::OnceLock<std::collections::HashMap<String, String>> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        std::fs::read_to_string("res/app-icons.txt")
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
            .filter(|(k, v)| !k.is_empty() && !v.is_empty())
            .collect()
    })
}

/// The listed icon's file: a Cuscon name, or a .png path.
fn listed_icon(name: &str) -> Option<String> {
    let v = icon_list().get(&name.to_lowercase())?;
    Some(if v.ends_with(".png") { v.clone() } else { format!("res/cuscon/{v}.png") })
}

/// Find a Cuscon icon for an app name: "Moonlight" → moonlight, "Pak Store" → pak_store, …
/// `fuzzy` also tries word matches, which can be wrong, so they come last.
fn cuscon_match(name: &str, fuzzy: bool) -> Option<String> {
    let idx = cuscon_index();
    let norm: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let words: Vec<&str> = norm.split('_').filter(|w| !w.is_empty()).collect();
    let joined = words.join("_");
    let compact: String = words.concat();
    if let Some(n) = idx.iter().find(|n| **n == joined || n.replace('_', "") == compact) {
        return Some(n.clone());
    }
    if !fuzzy {
        return None;
    }
    // every word of the name appears in the icon name (shortest wins)
    let long: Vec<&&str> = words.iter().filter(|w| w.len() >= 3).collect();
    if !long.is_empty() {
        if let Some(n) = idx.iter().filter(|n| long.iter().all(|w| n.contains(**w))).min_by_key(|n| n.len()) {
            return Some(n.clone());
        }
        // an icon named exactly after the main word ("Remote Terminal" → terminal)
        if let Some(n) = long.iter().rev().find_map(|w| idx.iter().find(|n| n.as_str() == **w)) {
            return Some(n.clone());
        }
    }
    None
}

/// Music apps that can be the default (pak folder names); shown when installed.
pub const MUSIC_APPS: [&str; 13] = [
    "Saran Music", "ClassicPod", "UIPod", "SideB", "Mono", "Trimpod Classic", "Rockbox",
    "Music Player", "Navidrome", "Plex Music", "Storiies", "Musicdisk", "Audiobookshelf",
];

/// The chosen default music app's pak name, or None for Saran Music.
pub fn default_music_app() -> Option<String> {
    let a = conf::value(conf::MUSIC_APP)?;
    (!a.is_empty() && a != "Saran Music").then_some(a)
}

pub fn set_default_music_app(a: &str) {
    let _ = conf::write(conf::MUSIC_APP, a);
}

/// launch.sh of an installed pak, by folder name.
pub fn pak_launch(name: &str) -> Option<String> {
    [format!("{APPS_DIR}/{name}.pak/launch.sh"), format!("{CARD_APPS}/{name}.pak/launch.sh")].into_iter().find(|p| std::path::Path::new(p).exists())
}

/// The pak folder name ("Files") from its launch.sh path, for icons: the shown name can differ.
pub fn pak_name(launch: &str) -> String {
    let dir = std::path::Path::new(launch).parent().and_then(|d| d.file_name()).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    // a firmware app: "%<folder>"
    if std::path::Path::new(launch).parent().and_then(|d| d.parent()) == Some(std::path::Path::new(FIRMWARE_APPS)) {
        return format!("%{dir}");
    }
    // a Saran app: "@<id>"
    if std::path::Path::new(launch).parent().and_then(|d| d.parent()) == Some(std::path::Path::new(STORE_APPS)) && store_manifest(&dir).is_some() {
        return format!("@{dir}");
    }
    dir.strip_suffix(".pak").map(String::from).unwrap_or(dir)
}

/// App icon: res/icons/app/<name>.png, then res/app-icons.txt, then an exact Cuscon name,
/// then the pak's own icon, then a Cuscon word match.
fn app_icon(app: &mut App, name: &str) -> Option<Pic> {
    if let Some(dir) = name.strip_prefix('%') {
        let cus = FIRMWARE_SHOWN.iter().find(|f| f.0 == dir).map(|f| f.2).unwrap_or("");
        let own = std::fs::read_to_string(format!("{FIRMWARE_APPS}/{dir}/config.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v["icontop"].as_str().map(String::from));
        return (if cus.is_empty() { None } else { app.theme.file(&format!("res/cuscon/{cus}.png"), 144) })
            .or_else(|| own.and_then(|f| app.theme.file(&format!("{FIRMWARE_APPS}/{dir}/{f}"), 144)))
            .or_else(|| app.theme.file("res/cuscon/app_launcher.png", 144));
    }
    if let Some(id) = name.strip_prefix('@') {
        return store::cuscon_file(id).and_then(|f| app.theme.file(&f, 144)).or_else(|| app.theme.file(&format!("{STORE_APPS}/{id}/icon.png"), 144)).or_else(|| app.theme.file("res/cuscon/app_launcher.png", 144));
    }
    let pack = |app: &mut App, fuzzy: bool| cuscon_match(name, fuzzy).and_then(|n| app.theme.file(&format!("res/cuscon/{n}.png"), 144));
    cus(app, "app", name)
        .or_else(|| listed_icon(name).and_then(|f| app.theme.file(&f, 144)))
        .or_else(|| pack(app, false))
        .or_else(|| app.theme.icon(APPS_DIR, name))
        .or_else(|| app.theme.icon(CARD_APPS, name))
        .or_else(|| own_icon(app, name))
        .or_else(|| pack(app, true))
        .or_else(|| app.theme.file("res/cuscon/app_launcher.png", 144))
}

/// The icon or logo a pak carries in its own folder (pak.json's picture named like a logo,
/// or the usual places), made square on a dark tile when it isn't.
fn own_icon(app: &mut App, name: &str) -> Option<Pic> {
    let dir = [APPS_DIR, CARD_APPS].iter().map(|d| format!("{d}/{name}.pak")).find(|d| std::path::Path::new(d).is_dir())?;
    let mut tries: Vec<String> = std::fs::read_to_string(format!("{dir}/pak.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .map(|v| {
            v["screenshots"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).filter(|x| {
                let l = x.to_lowercase();
                (l.contains("logo") || l.contains("icon")) && l.ends_with(".png")
            }).map(String::from).collect()
        })
        .unwrap_or_default();
    for f in ["icon.png", "res/icon.png", "assets/icon.png", "resources/icon.png", "logo.png", "res/logo.png", "assets/logo.png", "resources/logo.png"] {
        tries.push(f.into());
    }
    let img = tries.iter().find_map(|f| app.theme.file(&format!("{dir}/{f}"), 256))?;
    if img.width() == img.height() {
        return Some(img);
    }
    let side = img.width().max(img.height());
    let mut sq = Pixmap::new(side, side)?;
    sq.fill(tiny_skia::Color::from_rgba8(28, 28, 30, 255));
    let (x, y) = ((side - img.width()) / 2, (side - img.height()) / 2);
    sq.draw_pixmap(x as i32, y as i32, (*img).as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    Some(std::sync::Arc::new(sq))
}

struct App {
    sys: saranpod_ui::sys::Sys,
    theme: Theme,
    cfg: Cfg,
    stack: Vec<Screen>,
    lib: Option<Lib>,
    set: Option<settings::SetUi>, // Settings open
    switcher: Option<switcher::Switcher>, // the open apps
    font_reload: bool,              // the font was changed in Settings
    widgets: Option<usize>, // Widgets page open: selected widget (0..NW) or setting (NW..)
    wscroll: usize,         // first widget row shown on the Widgets page
    stats: Stats,
    zone: Zone,
    menu_sel: usize,
    grid_sel: usize,
    dock_sel: usize,
    pin_sel: usize,
    apps: apps::Apps,
    dock: Vec<usize>,
    music: State,
    music_app: String,  // the app the now playing comes from ("Saran Music", or another app)
    music_saran: bool,  // it is Saran Music (queue, lyrics, stars)
    art_path: String,
    art: Option<Pixmap>,
    art_bg: Option<Pixmap>, // blurred cover, fills the music widget
    cc: Option<usize>, // Control Centre open: selected tile (see cc_items)
    cc_confirm: Option<(usize, Instant)>, // restart / power off need a second press
    power_confirm: Option<(&'static str, Instant)>, // same, in the Power screen
    sleep_req: bool,
    standby: bool,        // the StandBy bedside screen is showing
    last_move: Option<((Zone, usize), (Zone, usize), i32, i32)>, // Home's last d-pad move: from, to, which way
    pad: Option<(saranpod_ui::lock::Pad, owner::Then)>, // the passcode is asked for, and what comes after
    standby_since: Instant, // when StandBy came on (its screen-off timer)
    pub refresh: Option<Instant>, // clearing screen ghosting: a colour cycle runs since then
    set_close: bool,      // Settings asked to close (it opened an app)
    led_pending: Option<(u8, Instant)>, // a light button on Now Playing, waiting to see if the other joins it
    last_input: Instant,  // last button press, for StandBy
    now: bool,          // the theme's own Now Playing screen
    np_style: usize,    // Now Playing style (shared with SaranPod Music)
    npui: saranpod_ui::nowplaying::NpUi,
    widget_style: usize, // Home music widget style
    toast: Option<(String, Instant)>,
    quit: bool,
    pre_music: Option<Pixmap>, // Home without its music card, from the last full draw
    home_partial: bool,        // this frame only the music card changed
    opening: Option<(&'static str, String, String)>, // (icon kind, icon name, label): the app being opened
    spot: Option<spotlight::Spot>, // Spotlight open (X on Home)
    home_edit: bool,          // Album Alive's edit mode (hold A): move, remove, add apps
    carry: Option<usize>,     // the app being moved (its place in alive::apps)
    carry_base: Vec<String>,  // the page as it was without it
    facts: String,            // what the widgets on the page shown say (see facts_now)
    wcarry: bool,             // edit mode: the focused widget is being moved (← →)
    a_down: Option<Instant>,  // A held on Home: a long hold starts edit mode
    wmove: bool,              // Widgets page: the selected widget is picked up (hold A)
    replay: Vec<Event>,       // a short A press, handed back to the loop on release
    want_switcher: bool, // the open apps, once the app on the screen is drawn (for its card)
    select_down: Option<Instant>, // Select pressed: let go it is a tap, held it is Control Centre
    cc_app: Option<String>, // Control Centre came over this app: closing it goes back there
    cc_return: Option<(usize, &'static str)>, // a screen opened from Control Centre (tile, screen): B goes back
}

impl App {
    /// Do what a Spotlight result asks, and close Spotlight.
    fn spot_go(&mut self, go: spotlight::Go) {
        use spotlight::Go;
        self.spot = None;
        match go {
            Go::App(cmd) => match (cmd.strip_prefix("sys:"), cmd.strip_prefix("app:")) {
                (Some(f), _) => {
                    let name = console_name(f);
                    self.open_console(f, &name, "‹ Home");
                }
                (_, Some(k)) => self.apps.open(k),
                _ => self.launch_pak(&cmd),
            },
            Go::Setting(name) => self.set = Some(settings::SetUi::at(name)),
            Go::Game(r) => self.launch_rom(&r),
            Go::Saran(k) => self.apps.open(k),
            Go::Songs(songs, i) => {
                std::thread::spawn(move || {
                    let _ = ipc::request(&serde_json::json!({"cmd": "play", "songs": songs, "index": i}));
                });
                self.np_style = saranpod_ui::nowplaying::load().0;
                self.now = true;
            }
            Go::List(kind, id) => {
                self.toast(if kind == "artist" { "Playing the artist's albums" } else { "Playing the album" });
                std::thread::spawn(move || {
                    let songs = ipc::request_wait(&serde_json::json!({"cmd": "songs", "kind": kind, "id": id}), 15000).unwrap_or_default();
                    if songs.as_array().is_some_and(|a| !a.is_empty()) {
                        let _ = ipc::request(&serde_json::json!({"cmd": "play", "songs": songs, "index": 0}));
                    }
                });
            }
            Go::HomeMode => {
                let on = !homemode_on();
                set_homemode(on);
                self.toast(if on { "Home mode on" } else { "Home mode off" });
            }
            Go::ControlCentre => self.cc = Some(0),
            Go::NowPlaying => {
                if self.music.song.is_some() {
                    self.np_style = saranpod_ui::nowplaying::load().0;
                    self.now = true;
                } else {
                    self.toast("Nothing is playing");
                }
            }
            Go::ShuffleAll => {
                std::thread::spawn(|| {
                    let _ = ipc::request(&serde_json::json!({"cmd": "shuffle"}));
                });
                self.toast("Shuffling all your songs");
            }
        }
    }

    /// A console's games. Its folder is made on the card when there is none yet, so there is
    /// one with the right name to copy games into.
    fn open_console(&mut self, folder: &str, title: &str, crumb: &str) {
        let dir = format!("{SD}/Roms/{folder}");
        let _ = std::fs::create_dir_all(&dir);
        let items = roms(folder).into_iter().map(Item::Rom).collect();
        self.push(title, crumb, items, Some(dir), false);
    }

    fn push(&mut self, title: &str, crumb: &str, items: Vec<Item>, folder: Option<String>, side_art: bool) {
        self.stack.push(Screen { title: title.into(), crumb: crumb.into(), items, st: ListState::new(), folder, side_art });
    }

    fn toast(&mut self, s: &str) {
        self.toast = Some((s.into(), Instant::now()));
    }

    /// Select item `i` of zone `z` on Home.
    fn focus_home(&mut self, z: Zone, i: usize) {
        self.zone = z;
        match z {
            Zone::Menu => self.menu_sel = i,
            Zone::Dock => self.dock_sel = i,
            Zone::Pin => self.pin_sel = i,
            Zone::Grid => self.grid_sel = i,
            Zone::Music => {}
        }
    }

    /// Something only the owner may do: the passcode first.
    fn ask_owner(&mut self, why: &str, then: owner::Then) {
        self.pad = Some((saranpod_ui::lock::Pad::new(saranpod_ui::lock::Ask::Owner(why.into())), then));
    }

    /// Runs an app or game in place of Home. `sound`: it plays sound of its own (a game, a
    /// music or video app), so Saran's music pauses for it; quiet apps leave the music on.
    fn launch(&mut self, cmd: String, sound: bool) {
        if sound && self.music.playing {
            ipc::send("pause");
        }
        let _ = std::fs::write("/tmp/next", cmd);
        self.quit = true;
    }

    fn launch_pak(&mut self, launch_sh: &str) {
        // a console put on Home opens its games
        if let Some(f) = launch_sh.strip_prefix("sys:") {
            return self.open_console(f, &console_name(f), "‹ Home");
        }
        pak_colours(); // (Automatic may have changed over since)
        let launch_sh = &norm_launch(launch_sh);
        if owner::is_new(launch_sh) {
            let why = format!("{} is new here", display_name_of(&pak_name(launch_sh)));
            return self.ask_owner(&why, owner::Then::Open(launch_sh.to_string()));
        }
        // Saran Music's icon (Home, App Library): open it as Saran's own Music app
        if launch_sh.starts_with(MUSIC_PAK) {
            return self.open_music(false);
        }
        self.cfg.recents.retain(|r| r != launch_sh);
        self.cfg.recents.insert(0, launch_sh.to_string());
        self.cfg.recents.truncate(8);
        self.cfg.save();
        // through saranpod-paks: the pak's menus and messages are drawn in Saran's style
        let sh = format!("'{}'", launch_sh.replace('\'', "'\\''"));
        // Saran's own apps and the firmware's run as they are; .pak apps go through saranpod-paks
        let store_app = launch_sh.starts_with(STORE_APPS) || launch_sh.starts_with(FIRMWARE_APPS);
        let run = if std::path::Path::new(PAKS).exists() && !store_app { format!("{PAKS} run ") } else { String::new() };
        // a Store app runs in its own jail: its own user and data, nothing else of yours
        let run = match jail_for(launch_sh) {
            Some(dir) => format!("{SANDBOX} '{}' sh ", dir.replace('\'', "'\\''")),
            None => run,
        };
        // a music or video app: first stop music apps left playing in the background
        // (other music apps), or two songs play at once
        let media = CATS[1].1.contains(&display_name_of(&pak_name(launch_sh)).as_str());
        let stop = if media && std::path::Path::new(PAKS).exists() { format!("{PAKS} stop-background; ") } else { String::new() };
        // the firmware's music player needs its music server, which the stock home screen
        // starts and Saran doesn't: start it first, and stop it after (the player's own
        // launch.sh already tells it to stop playing when it closes; this frees its memory)
        let (prep, after) = if launch_sh == &format!("{FIRMWARE_APPS}/musicplayer/launch.sh") {
            ("pidof musicserver >/dev/null || { LD_LIBRARY_PATH=/usr/trimui/lib /usr/trimui/bin/musicserver </dev/null >/dev/null 2>&1 & sleep 1; }; ", "; [ -f /tmp/stay_alive ] || killall musicserver 2>/dev/null")
        } else {
            ("", "")
        };
        let pn = pak_name(launch_sh);
        self.opening = Some(("app", pn.clone(), display_name_of(&pn)));
        let games = CATS[0].1.contains(&display_name_of(&pn).as_str());
        self.launch(format!("{stop}{prep}{run}{sh}{after}"), media || games);
    }

    fn launch_rom(&mut self, r: &Rom) {
        match emulator(&r.system) {
            Some(emu) => {
                add_recent(r);
                self.opening = Some(("sys", r.system.clone(), r.name.clone()));
                // through saranpod-paks: it gives the emulator the card's folders (cores, saves, BIOS)
                let run = if std::path::Path::new(PAKS).exists() { format!("{PAKS} run ") } else { String::new() };
                self.launch(format!("{run}'{emu}' '{}'", r.path.replace('\'', "'\\''")), true);
            }
            None => self.toast(&format!("No emulator for {}", r.system)),
        }
    }

    fn open_music(&mut self, now: bool) {
        // the default music app (Settings → Sound), if it isn't Saran Music
        if let Some(launch) = default_music_app().and_then(|a| pak_launch(&a)) {
            return self.launch_pak(&launch);
        }
        let exe = format!("{MUSIC_PAK}/launch.sh");
        if !std::path::Path::new(&exe).exists() {
            return self.toast("SaranPod Music isn't installed");
        }
        // the music app runs as its own pak; we come back here when it exits
        if now {
            let _ = std::fs::write("/tmp/saranpod_music_now", ""); // for a Music that is open already
        }
        let _ = std::fs::write("/tmp/next", format!("'{exe}'{}", if now { " --now" } else { "" }));
        self.opening = Some(("ui", "music".into(), "Music".into()));
        self.quit = true;
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Recent => {
                let items = recents().into_iter().map(Item::Rom).collect();
                self.push("Recently Played", "‹ Home", items, None, false);
            }
            Act::Collections => {
                let items = collections().into_iter().map(Item::Collection).collect();
                self.push("Collections", "‹ Home", items, None, false);
            }
            Act::Games => {
                let items = systems().into_iter().map(|(s, _)| Item::System(s)).collect();
                self.push("Games", "‹ Home", items, Some(format!("{SD}/Roms")), true);
            }
            Act::Apps => self.lib = Some(Lib { cats: library(), sel: 0, open: None, menu: None, add: false }),
            Act::Music => self.open_music(false),
            Act::Settings => self.set = Some(settings::SetUi::default()),
            Act::Files => {
                // Saran's Files app (the old list browser is kept for the system folder)
                self.apps.open("files");
            }
            Act::Control => self.cc = Some(0),
            Act::Power => {
                let items = vec![Item::Sys("screenoff"), Item::Sys("restart"), Item::Sys("poweroff")];
                self.push("Power", "‹ Home", items, None, false);
            }
            Act::Restart | Act::PowerOff => {
                ipc::send("quit");
                let _ = std::fs::write(if a == Act::Restart { "/tmp/reboot" } else { "/tmp/poweroff" }, "");
                self.quit = true;
            }
        }
    }

    /// A light button: LED_ACTIONS[act].
    fn led_button(&mut self, act: usize) {
        let close = |a: &mut App| {
            a.cc = None;
            a.widgets = None;
            a.apps.open = None;
            a.lib = None;
            a.stack.clear();
            a.now = false;
            a.set = None;
            a.switcher = None;
        };
        match act {
            // an app of Home's is open: its picture first, without Control Centre over it
            0 if self.apps.open.is_some() || self.set.is_some() => (self.cc, self.spot, self.want_switcher) = (None, None, true),
            0 => {
                let was = self.switcher.is_some();
                close(self);
                // the same button again puts it away
                self.switcher = (!was).then(|| switcher::Switcher::open(self));
            }
            1 => {
                close(self);
                if self.music.song.is_some() {
                    self.np_style = saranpod_ui::nowplaying::load().0;
                    self.now = true;
                } else {
                    self.open_music(false);
                }
            }
            2 if self.cc.is_some() => close_cc(self),
            2 => self.cc = Some(0),
            3 => {
                media::send("toggle");
            }
            4 => {
                close(self);
                self.zone = Zone::Menu;
            }
            6 => {
                // what is on the screen now (the toast comes after, so it isn't in the picture)
                let out = std::process::Command::new("/usr/saranpod/bin/saranpod-sysd").arg("shot").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
                self.toast(if out.is_empty() { "Screenshot failed" } else { "Screenshot saved" });
            }
            _ => {}
        }
    }

    fn activate_dock(&mut self) {
        // past the dock's apps: the side rail's Settings and Power buttons
        let n = self.dock.len() + self.cfg.dock_list().len();
        if has_rail(self) && self.dock_sel >= n {
            self.act(MENU[if self.dock_sel == n { 4 } else { 5 }].2.clone());
            return;
        }
        if let Some(launch) = self.dock_sel.checked_sub(self.dock.len()).and_then(|k| self.cfg.dock_list().get(k).cloned()) {
            // a Saran app ("app:<key>") opens in place; anything else is a pak
            match launch.strip_prefix("app:") {
                Some(k) => self.apps.open(k),
                None => self.launch_pak(&launch),
            }
            return;
        }
        let Some(&i) = self.dock.get(self.dock_sel) else { return };
        if i == 0 {
            self.open_music(false);
        } else {
            self.act(DOCK[i].1.clone());
        }
    }

    fn activate(&mut self) {
        let Some(s) = self.stack.last() else { return };
        let Some(it) = s.items.get(s.st.sel).cloned() else { return };
        match it {
            Item::Rom(r) => self.launch_rom(&r),
            Item::System(sys) => {
                let title = sys.split(" (").next().unwrap_or(&sys).to_string();
                self.open_console(&sys, &title, "‹ Games");
            }
            Item::Collection(c) => {
                let items = collection(&c).into_iter().map(Item::Rom).collect();
                self.push(&c, "‹ Collections", items, None, false);
            }
            Item::File(path, name, dir, size) => {
                if dir {
                    let crumb = format!("‹ {}", s.title);
                    self.push(&name, &crumb, list_dir(&path), None, false);
                } else {
                    self.toast(&format!("{name} · {}", human_size(size)));
                }
            }
            Item::Sys(k) => match k {
                "wifi" | "bluetooth" => {
                    let st = saranpod_hw::load();
                    let on = if k == "wifi" { !st.wifi } else { !st.bluetooth };
                    sysd(&[if k == "wifi" { "wifi" } else { "bt" }, if on { "on" } else { "off" }]);
                    saranpod_hw::update(|x| if k == "wifi" { x.wifi = on } else { x.bluetooth = on });
                    self.toast(&format!("{} turning {}", if k == "wifi" { "Wi-Fi" } else { "Bluetooth" }, if on { "on" } else { "off" }));
                }
                "screenoff" => self.sleep_req = true,
                "restart" | "poweroff" => {
                    let again = matches!(&self.power_confirm, Some((c, t)) if *c == k && t.elapsed() < Duration::from_secs(3));
                    if again {
                        self.act(if k == "restart" { Act::Restart } else { Act::PowerOff });
                    } else {
                        self.power_confirm = Some((k, Instant::now()));
                        self.toast(if k == "restart" { "Press A again to restart" } else { "Press A again to power off" });
                    }
                }
                _ => self.toast("Use ◀ ▶ to change"),
            },
            Item::Setting(k) => match k {
                "accent" => {
                    self.cfg.follow_theme = !self.cfg.follow_theme;
                    self.cfg.save();
                    self.theme = Theme::load(self.cfg.follow_theme);
                }
                "wallpaper" => {
                    self.cfg.wallpaper = !self.cfg.wallpaper;
                    self.cfg.save();
                }
                _ => {}
            },
        }
    }
}

// ---------------------------------------------------------------- drawing

/// Something that must keep running: a song (Saran Music or another player), the iPhone playing
/// here over AirPlay, a question from Claude, Home mode's announcer.
fn keep_awake(app: &App) -> Option<&'static str> {
    let airplay = std::fs::read_to_string("/tmp/saran-airplay.json").is_ok_and(|t| t.contains("\"playing\":true"));
    let homemode = std::fs::read_to_string(saranpod_ui::conf::settings("homemode.cfg")).is_ok_and(|t| t.lines().any(|l| l.trim() == "on=1"));
    if app.music.playing {
        Some("music playing")
    } else if airplay {
        Some("AirPlay playing")
    } else if homemode {
        Some("Home mode")
    } else if app.apps.watcher.as_ref().and_then(|w| w.alert()).is_some() {
        Some("Claude asking")
    } else if saranpod_ui::alarm::next().is_some_and(|t| t - saranpod_ui::alarm::now() < 120 || !saranpod_ui::alarm::can_wake()) {
        Some("an alarm")
    } else {
        None
    }
}

/// The whole Brick sleeps until the power button (as the stock firmware does it: the input
/// service is told first so it leaves the backlight alone). Returns once awake again.
fn deep_sleep() {
    use saranpod_ui::alarm;
    // up again a moment before the next alarm
    if let Some(t) = alarm::next() {
        if !alarm::wake_in(t - alarm::now() - WAKE_EARLY) {
            return log("the clock chip can't wake the Brick");
        }
    }
    let _ = std::fs::write("/tmp/system_suspend", "");
    unsafe { libc::sync() };
    let _ = std::fs::write("/sys/power/state", "mem");
    let _ = std::fs::remove_file("/tmp/system_suspend");
    alarm::wake_off();
}

/// Seconds before an alarm that a sleeping Brick wakes.
const WAKE_EARLY: i64 = 8;

fn wallpaper(app: &mut App, folder: Option<&str>) -> Option<Pic> {
    if !app.cfg.wallpaper {
        return None;
    }
    // a wallpaper chosen in Settings is used everywhere
    if !app.cfg.wp.is_empty() {
        let wp = app.cfg.wp.clone();
        if let Some(p) = app.theme.file(&wp, 1024) {
            return Some(p);
        }
    }
    match folder {
        Some(f) => app.theme.wallpaper(Some(f)).or_else(|| app.theme.wallpaper(None)),
        None => app.theme.wallpaper(None),
    }
}

/// How Home writes the date (Settings > Home Screen > Date format).
pub const DATE_FORMATS: [&str; 5] = ["Saturday, 12 December", "Sat 12 Dec", "12 December 2026", "12/12/2026", "2026-12-12"];

/// Today's date, written the way Settings says.
fn fmt_date(style: usize) -> String {
    let (wd, d, mo) = saranpod_ui::date();
    let (day, month) = (DAYS[wd as usize % 7], MONTHS[mo as usize % 12]);
    let y = saranpod_ui::year();
    match style {
        1 => format!("{} {d} {}", &day[..3], &month[..3]),
        2 => format!("{d} {month} {y}"),
        3 => format!("{d:02}/{:02}/{y}", mo + 1),
        4 => format!("{y}-{:02}-{d:02}", mo + 1),
        _ => format!("{day}, {d} {month}"),
    }
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// App icon (Cuscon / theme / letter tile) of size `s` with its top-left at (x, y).
/// The "Opening …" screen shown while an app or game starts.
fn draw_opening(g: &mut Gfx, app: &mut App, kind: &str, name: &str, label: &str) {
    g.fill(color::BLACK);
    let (cx, cy) = (W as f32 / 2.0, H as f32 / 2.0);
    let sz = 132.0;
    draw_app_icon(g, app, kind, name, cx - sz / 2.0, cy - 60.0 - sz / 2.0, sz);
    let t = g.fit(F::Semi, size::BODY, &format!("Opening {label}…"), W as f32 - 160.0);
    g.text(F::Semi, size::BODY, &t, cx, cy + 62.0, color::WHITE, Align::Center);
    g.text(F::Med, size::CAPTION, "One moment", cx, cy + 100.0, 0x80ffffff, Align::Center);
}

/// Time spent drawing app icons this frame (µs) and how many, for frame timing.
static ICON_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static ICON_N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The icon for anything Saran can launch: "sys:<console>", "app:<Saran app>" or a pak path.
/// Every grid, dock and list draws an app's icon through here.
pub(crate) fn draw_launch_icon(g: &mut Gfx, app: &mut App, cmd: &str, x: f32, y: f32, s: f32) {
    if let Some(r) = stock::round_of(cmd) {
        let card = (app.stats.sd_free, app.stats.sd_total);
        return app.apps.stock.one_round(g, r.0, card, x, y, s);
    }
    let _keep = saranpod_ui::mode::as_is();
    match (cmd.strip_prefix("sys:"), cmd.strip_prefix("app:")) {
        (Some(f), _) => draw_app_icon(g, app, "sys", f, x, y, s),
        (_, Some(k)) => draw_app_icon(g, app, "stock", k, x, y, s),
        _ => draw_app_icon(g, app, "app", &pak_name(cmd), x, y, s),
    }
}

/// An app's picture in its place at (x, y, w), drawn by saranpod_ui::design::slot.
pub(crate) fn draw_tile_art(g: &mut Gfx, app: &mut App, cmd: &str, x: f32, y: f32, w: f32, boxed: bool) {
    let (ax, ay, s) = if boxed { saranpod_ui::design::art(x, y, w) } else { saranpod_ui::design::art_bare(x, y, w) };
    draw_launch_icon(g, app, cmd, ax, ay, s);
}

fn draw_app_icon(g: &mut Gfx, app: &mut App, kind: &str, name: &str, x: f32, y: f32, s: f32) {
    let t0 = Instant::now();
    draw_app_icon_inner(g, app, kind, name, x, y, s);
    ICON_US.fetch_add(t0.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    ICON_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn draw_app_icon_inner(g: &mut Gfx, app: &mut App, kind: &str, name: &str, x: f32, y: f32, s: f32) {
    // live icons (design system): Clock shows the time, Settings is a gear
    if kind == "stock" && name == "clockapp" {
        let (h, m, _, _) = time_at(None);
        return saranpod_ui::design::clock_icon(g, x, y, s, h as u32, m as u32);
    }
    if kind == "stock" && name == "settings" {
        return saranpod_ui::design::settings_icon(g, x, y, s, 0.0);
    }
    if kind == "stock" && name == "calapp" {
        return calendar_icon(g, x, y, s);
    }
    if kind == "stock" {
        let icon = stock::STOCK.iter().find(|q| q.0 == name).map(|q| q.2).unwrap_or("app_launcher");
        if let Some(img) = app.theme.file(&format!("res/cuscon/{icon}.png"), 144) {
            g.image(&img, x, y, s, s, 0.0, 1.0);
            return;
        }
        // no icon pack: Saran draws its own
        if stock_drawn(g, name, x, y, s) {
            return;
        }
    }
    if kind == "ui" && name == "music" {
        g.music_app_icon(x + s * 0.04, y + s * 0.04, s * 0.92);
        return;
    }
    if kind == "sys" {
        // console art from the card's theme, fitted (it isn't square)
        if let Some(img) = app.theme.icon(&format!("{SD}/Roms"), name) {
            let k = (s / img.width() as f32).min(s / img.height() as f32);
            let (iw, ih) = (img.width() as f32 * k, img.height() as f32 * k);
            g.image(&img, x + (s - iw) / 2.0, y + (s - ih) / 2.0, iw, ih, 0.0, 1.0);
            return;
        }
    }
    let img = match kind {
        "ui" => cus(app, "ui", name),
        "sys" => cus(app, "sys", &tag(name).unwrap_or_default()),
        _ => app_icon(app, name),
    };
    match img {
        Some(img) => g.image(&img, x, y, s, s, 0.0, 1.0),
        None => {
            g.pill(x, y, s, s, s * 0.24, 0xff3a3a40);
            if kind == "sys" {
                return g.glyph("gamepad", x + s / 2.0, y + s / 2.0, s * 0.6, color::WHITE);
            }
            let l: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            g.text(F::Bold, s * 0.46, &l, x + s / 2.0, y + s * 0.66, color::WHITE, Align::Center);
        }
    }
}

/// Calendar shows today, like iOS: the weekday in red over the day's number.
fn calendar_icon(g: &mut Gfx, x: f32, y: f32, s: f32) {
    let (wd, d, _) = saranpod_ui::date();
    let day = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"][wd.clamp(0, 6) as usize];
    let r = s * 0.225;
    g.pill(x + s * 0.03, y + s * 0.03, s * 0.94, s * 0.94, r, color::WHITE);
    g.text(F::Bold, s * 0.17, day, x + s / 2.0, y + s * 0.30, 0xffff3b30, Align::Center);
    g.text(F::Semi, s * 0.50, &d.to_string(), x + s / 2.0, y + s * 0.78, color::BG, Align::Center);
}

/// The icon of an app that is part of Saran OS, for the Store (`img`: from the icon pack).
pub(crate) fn part_icon(g: &mut Gfx, key: &str, img: Option<&Pixmap>, x: f32, y: f32, s: f32) {
    let _keep = saranpod_ui::mode::as_is();
    match key {
        "music" => g.music_app_icon(x + s * 0.04, y + s * 0.04, s * 0.92),
        "clockapp" => {
            let (h, m, _, _) = time_at(None);
            saranpod_ui::design::clock_icon(g, x, y, s, h as u32, m as u32);
        }
        "settings" => saranpod_ui::design::settings_icon(g, x, y, s, 0.0),
        "calapp" => calendar_icon(g, x, y, s),
        _ => match img {
            Some(p) => g.image(p, x, y, s, s, 0.0, 1.0),
            None if stock_drawn(g, key, x, y, s) => {}
            // the small apps that are widgets first
            None => {
                let (c, glyph) = match key {
                    "claude" => (color::CLAUDE, "sparkle"),
                    "speed" => (color::GREEN, "bolt"),
                    "lan" => (color::BLUE, "wifi"),
                    "memos" => (color::ORANGE, "info"),
                    _ => (color::PURPLE, "tv"),
                };
                g.pill(x + s * 0.03, y + s * 0.03, s * 0.94, s * 0.94, s * 0.225, c);
                g.glyph(glyph, x + s / 2.0, y + s / 2.0, s * 0.5, color::WHITE);
            }
        },
    }
}

/// Saran's own icons for its apps, drawn (used when no icon pack is installed): a coloured
/// rounded square with a light sheen, and the app's symbol.
fn stock_drawn(g: &mut Gfx, key: &str, x: f32, y: f32, s: f32) -> bool {
    let (base, glyph): (u32, &str) = match key {
        "clockapp" => (color::BG, ""),
        "calc" => (color::RAISED, ""),
        "weather" => (0xff2f7cf6, "sun"),
        "notes" => (0xfff7f2e3, ""),
        "panchang" => (0xffe8710a, "moon"),
        "torch" => (0xff3a3a8c, "sparkle"),
        "batteryapp" => (0xff2fbf55, "bolt"),
        "files" => (0xff1a8cff, ""),
        "storeapp" => (0xff0a6cff, "apps"),
        "fitapp" => (color::GREEN, "bolt"),
        "notifs" => (0xffff3b30, "info"),
        "homeapp" => (0xff18bcf2, "house"),
        "gallery" => (0xffff6b5e, "photo"),
        _ => return false,
    };
    let r = s * 0.225;
    let (cx, cy) = (x + s / 2.0, y + s / 2.0);
    g.pill(x + s * 0.03, y + s * 0.03, s * 0.94, s * 0.94, r, base);
    g.pill(x + s * 0.03, y + s * 0.03, s * 0.94, s * 0.47, r, 0x1affffff); // sheen
    match key {
        "clockapp" => {
            g.circle(cx, cy, s * 0.36, color::WHITE);
            for k in 0..12 {
                let a = k as f32 * std::f32::consts::PI / 6.0;
                let (r0, r1) = (s * 0.29, s * 0.33);
                g.line(&[(cx + a.sin() * r0, cy - a.cos() * r0), (cx + a.sin() * r1, cy - a.cos() * r1)], s * 0.018, color::BG);
            }
            g.line(&[(cx, cy), (cx + s * 0.13, cy - s * 0.08)], s * 0.04, color::BG);
            g.line(&[(cx, cy), (cx - s * 0.03, cy - s * 0.25)], s * 0.03, color::BG);
            g.line(&[(cx, cy + s * 0.06), (cx + s * 0.1, cy - s * 0.22)], s * 0.012, color::ORANGE);
            g.circle(cx, cy, s * 0.03, color::ORANGE);
        }
        "calc" => {
            let d = s * 0.17;
            let pos = [(-1.0, -1.0, 0xff636366u32, "±"), (1.0, -1.0, color::ORANGE, "÷"), (-1.0, 1.0, 0xff636366, "×"), (1.0, 1.0, color::ORANGE, "=")];
            for (px, py, c, t) in pos {
                let (bx, by) = (cx + px * s * 0.17, cy + py * s * 0.17);
                g.circle(bx, by, d * 0.85, c);
                g.text(F::Semi, s * 0.17, t, bx, by + s * 0.06, color::WHITE, Align::Center);
            }
        }
        "notes" => {
            g.pill(x + s * 0.03, y + s * 0.03, s * 0.94, s * 0.26, r, 0xffffcc00);
            g.rect(x + s * 0.03, y + s * 0.18, s * 0.94, s * 0.11, 0xffffcc00);
            for k in 0..3 {
                let ly = y + s * (0.45 + k as f32 * 0.14);
                g.rect(x + s * 0.18, ly, s * 0.64, s * 0.025, 0xffc7c2b4);
            }
        }
        "files" => {
            g.pill(cx - s * 0.3, cy - s * 0.2, s * 0.26, s * 0.14, s * 0.04, 0xffbfe0ff);
            g.pill(cx - s * 0.3, cy - s * 0.12, s * 0.6, s * 0.4, s * 0.06, color::WHITE);
        }
        _ => g.glyph(glyph, cx, cy, s * 0.52, if key == "panchang" { 0xfffff4d6 } else { color::WHITE }),
    }
    true
}

/// The home screen: menu widget, music widget, battery + calendar widgets, and an
/// iPhone style dock of apps along the bottom.
/// "NOW PLAYING", or "<APP> · PLAYING" when another app is the one playing.
fn np_label(playing: bool, app: &str, saran: bool) -> String {
    let st = if playing { "PLAYING" } else { "PAUSED" };
    if saran || app.is_empty() {
        if playing { "NOW PLAYING".into() } else { "PAUSED".into() }
    } else {
        format!("{} · {st}", app.to_uppercase())
    }
}

/// Section timing for draw_home, while /tmp/saranpod-prof exists (see the frame log).
static PROF_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Developer › Performance overlay: frame time, processor, temperature and battery on screen.
pub static DEV_HUD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Developer › Deep sleep now.
pub static DEV_SLEEP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The overlay's text, read at most once a second.
fn hud_text(frame_ms: f32) -> String {
    static CACHE: std::sync::Mutex<Option<(Instant, String)>> = std::sync::Mutex::new(None);
    let mut c = CACHE.lock().unwrap();
    if c.as_ref().is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(1)) {
        let r = |p: &str| std::fs::read_to_string(p).unwrap_or_default().trim().to_string();
        let mhz = r("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq").parse::<u32>().unwrap_or(0) / 1000;
        let temp = r("/sys/class/thermal/thermal_zone0/temp").parse::<i32>().unwrap_or(0) / 1000;
        let v = r("/sys/class/power_supply/axp2202-battery/voltage_now").parse::<f32>().unwrap_or(0.0) / 1e6;
        let mem = r("/proc/meminfo").lines().find(|l| l.starts_with("MemAvailable")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) / 1024;
        *c = Some((Instant::now(), format!("{mhz} MHz · {temp}° · {v:.2} V · {mem} MB free")));
    }
    format!("{frame_ms:.0} ms · {}", c.as_ref().unwrap().1)
}
fn pmark(t: &mut (Instant, String), name: &str) {
    if PROF_ON.load(std::sync::atomic::Ordering::Relaxed) {
        t.1.push_str(&format!(" {name} {:.1}", t.0.elapsed().as_secs_f32() * 1000.0));
        t.0 = Instant::now();
    }
}

fn draw_home(g: &mut Gfx, app: &mut App) {
    if app.cfg.layout == 1 {
        alive::draw(g, app);
        return;
    }
    let mut pt = (Instant::now(), String::new());
    let accent = app.theme.accent;
    let wp = wallpaper(app, None);
    if let Some(bg) = app.art_bg.as_ref().filter(|_| wp.is_none() && !gfx::noir()) {
        // the blurred cover, made once per song (art_bg) and copied each frame
        g.px.data_mut().copy_from_slice(bg.data());
    } else {
        wd::home_backdrop(g, wp.as_deref(), accent);
    }
    // no song: the music card is a big clock, so the small one in the status bar goes
    wd::status_bar(g, &app.sys, 48.0, W as f32 - 48.0, app.music.song.is_some() || app.cfg.music_card == 2);
    let _ = accent;

    pmark(&mut pt, "backdrop");
    // ---- menu: a title card and the list, or tiles and an actions card
    let (mx, my, mw, mh) = (32.0f32, 76.0f32, menu_w(app.cfg.tiles), home_h(app));
    let rects = menu_rects(&app.cfg, mh);
    let date = fmt_date(app.cfg.datefmt);
    if !app.cfg.tiles {
        if app.cfg.title_card {
        g.glass(mx, my, mw, TITLE_H, 32.0);
        // shrink a long title (or large text) to fit before cutting it
        let mut ts = 38.0;
        while ts > 30.0 && g.fonts.width(F::Bold, ts, &app.cfg.title) > mw - 60.0 {
            ts -= 2.0;
        }
        let title = g.fit(F::Bold, ts, &app.cfg.title, mw - 60.0);
        g.glass_text(F::Bold, ts, &title, mx + mw / 2.0, my + 50.0, color::WHITE, Align::Center);
        // (a long date: the weekday short, so it keeps clear of the card's edge)
        let date = match date.split_once(',') {
            Some((day, rest)) if g.fonts.width(F::Med, size::CAPTION, &date) > mw - 48.0 && day.len() > 3 => format!("{},{rest}", &day[..3]),
            _ => date.clone(),
        };
        g.text(F::Med, size::CAPTION, &date, mx + mw / 2.0, my + 79.0, color::TEXT2, Align::Center);
        }
        let (lb, small) = list_box(&app.cfg, mh);
        let top = list_top(&app.cfg);
        // the list card hugs its rows (rows stop growing past 96 px)
        let lb = lb.min(4.0 * 96.0 + 22.0);
        g.glass(mx, my + top, mw, lb, 32.0);
        // two small widgets under the list, like an iPhone's small widgets (Settings › Home Screen)
        let wy = my + mh - small;
        for (k, kind) in small_shown(app).iter().enumerate() {
            if kind != "none" {
                draw_widget(g, app, kind, mx + k as f32 * (small + 14.0), wy, small, small);
            }
        }
        for (i, (t, glyph, _, icon)) in MENU.iter().enumerate().take(4) {
            let (rx, ry, rw, rh) = rects[i];
            let on = app.zone == Zone::Menu && app.menu_sel == i;
            if on {
                g.pill(rx, ry + 3.0, rw, rh - 6.0, (rh - 6.0) / 2.0, color::FILL);
                g.focus_at = Some((rx, ry, rw, rh)); // (an app opened from here grows from its row)
            }
            menu_icon(g, app, icon, glyph, rx + 14.0, ry + rh / 2.0 - 21.0, 42.0, accent);
            g.text(F::Semi, size::BODY, t, rx + 72.0, ry + rh / 2.0 + 9.0, color::WHITE, Align::Left);
            if on {
                g.chevron(rx + rw - 28.0, ry + rh / 2.0, color::WHITE);
            }
        }
    } else {
        let gh = tiles_h(mh);
        g.glass(mx, my, mw, gh, 40.0);
        g.glass(mx, my + gh + 16.0, mw, mh - gh - 16.0, 40.0);
        for (i, (t, glyph, _, icon)) in MENU.iter().enumerate() {
            let (rx, ry, rw, rh) = rects[i];
            let on = app.zone == Zone::Menu && app.menu_sel == i;
            let power = i == 5;
            let r = saranpod_ui::gfx::card_radius(rw, rh, if power || rh < 100.0 { rh / 2.0 } else { 36.0 });
            g.pill(rx, ry, rw, rh, r, if on { 0x40ffffff } else { 0x14ffffff });
            if on {
                g.focus_card(rx, ry, rw, rh, r);
            }
            if rh > 100.0 {
                // a tile: big icon, name under it
                // icon and name as one block, centred in the tile
                let iy = ry + (rh - 116.0) / 2.0;
                menu_icon(g, app, icon, glyph, rx + rw / 2.0 - 38.0, iy, 76.0, accent);
                g.text(F::Semi, size::CAPTION, t, rx + rw / 2.0, iy + 120.0, color::WHITE, Align::Center);
            } else if power {
                // Power: a round button
                g.glyph("power", rx + rw / 2.0, ry + rh / 2.0, 34.0, color::WHITE);
            } else {
                menu_icon(g, app, icon, glyph, rx + 14.0, ry + rh / 2.0 - 22.0, 44.0, accent);
                g.text(F::Semi, size::CAPTION, t, rx + 70.0, ry + rh / 2.0 + 9.0, color::WHITE, Align::Left);
            }
        }
    }

    pmark(&mut pt, "menu");
    // the music card: drawn last over a saved copy of the rest, so a tick of the
    // progress bar can redraw just the card (see home_partial)
    // the side rail first: the card's quick redraw copies whole rows back, the rail's too
    if has_rail(app) {
        draw_rail(g, app);
    }
    match app.pre_music.as_mut() {
        Some(p) => p.data_mut().copy_from_slice(g.px.data()),
        None => app.pre_music = Some(g.px.clone()),
    }
    home_music(g, app, mx, my, mw, mh);
    let pinned: Vec<String> = app.cfg.home.iter().take(2).cloned().collect();
    let (ux, uy) = (mx + mw + 20.0, my);
    let uw = home_right(app) - ux;
    let uh = music_h(app, mh);
    pmark(&mut pt, "music");
    // ---- pinned widgets (chosen on the Widgets page); none pinned = no boxes
    if !pinned.is_empty() {
        let sy = uy + uh + 20.0;
        let sh = my + mh - sy;
        let n = pinned.len() as f32;
        let sw = (uw - 20.0 * (n - 1.0)) / n;
        for (k, w) in pinned.iter().enumerate() {
            let wx = ux + k as f32 * (sw + 20.0);
            draw_widget(g, app, w, wx, sy, sw, sh);
            // (the glow goes on after the card: the glass behind it stays the same, so it is reused)
            if app.zone == Zone::Pin && app.pin_sel == k {
                g.focus_card(wx, sy, sw, sh, wradius(sw, sh));
            }
        }
    }
    draw_grid(g, app);
    page_dots(g, 1);

    pmark(&mut pt, "pinned");
    // ---- dock: Music as a round glass button, the other apps in a pill beside it (when
    // there is no side rail)
    let docked = if has_rail(app) { vec![] } else { app.cfg.dock_list() };
    let (round, pill, icons) = dock_layout(&app.dock, docked.len());
    if let Some((x, y, w, h)) = round {
        g.glass(x, y, w, h, w / 2.0);
    }
    let (px, py, pw, ph) = pill;
    if pw > 0.0 {
        g.glass(px, py, pw, ph, ph / 2.0);
    }
    let isz = 84.0f32;
    let pins = docked;
    for (k, &(x, y, _, _)) in icons.iter().enumerate() {
        if app.zone == Zone::Dock && app.dock_sel == k {
            g.pill(x - 8.0, y - 8.0, isz + 16.0, isz + 16.0, if round.is_some() && k == 0 { (isz + 16.0) / 2.0 } else { 28.0 }, 0x40ffffff);
        }
        match app.dock.get(k) {
            Some(&i) => {
                let (_, _, kind, icon) = DOCK[i];
                draw_app_icon(g, app, kind, icon, x, y, isz);
            }
            None => {
                if let Some(p) = pins.get(k - app.dock.len()) {
                    draw_launch_icon(g, app, p, x, y, isz)
                }
            }
        }
    }
    if app.zone == Zone::Dock {
        if let Some(&(x, y, _, _)) = icons.get(app.dock_sel) {
            let label = match app.dock.get(app.dock_sel) {
                Some(&i) => DOCK[i].0.to_string(),
                None => pins.get(app.dock_sel - app.dock.len()).map(|p| dock_name(p)).unwrap_or_default(),
            };
            let label = label.as_str();
            let cx = x + isz / 2.0;
            let w = g.fonts.width(F::Semi, size::CAPTION, label) + 30.0;
            g.solid(cx - w / 2.0, y - 18.0 - 48.0, w, 38.0, 19.0, 0xe6202024);
            g.text(F::Semi, size::CAPTION, label, cx, y - 18.0 - 22.0, color::WHITE, Align::Center);
        }
    }
    rail_tag(g, app);
    pmark(&mut pt, "dock");
    if PROF_ON.load(std::sync::atomic::Ordering::Relaxed) && pt.1.len() > 0 {
        log(&format!("home ms:{}", pt.1));
    }
}

/// The glow of the widget in focus: round each of the rounds, else round its card.
pub fn focus_widget(g: &mut Gfx, kind: &str, x: f32, y: f32, w: f32, h: f32) {
    use saranpod_ui::design::{self, ROUND};
    if kind != "rounds" {
        return design::focus(g, x, y, w, h, 0.0);
    }
    for (x, y) in design::rounds(x, y, w, h) {
        design::focus(g, x, y, ROUND, ROUND, ROUND / 2.0);
    }
}

/// A widget's card: glass, or in Colour mode (Settings › Home Screen) its own colours, like iOS.
fn widget_bg(g: &mut Gfx, app: &App, kind: &str, x: f32, y: f32, w: f32, h: f32, rr: f32) {
    if !app.cfg.widget_colour || gfx::noir() {
        let _ = rr;
        saranpod_ui::design::widget_card(g, x, y, w, h);
        return;
    }
    let (top, bottom) = match kind {
        "weather" => (0xff2c6fd6, 0xff69a7ef),
        "panchang" => (0xffc25a1c, 0xff5c1a30),
        "notes" => (0xffe9a700, 0xffa86f00),
        "clockapp" | "timer" => (0xffff8a00, 0xffc25400),
        "torch" => (color::PRESSED, color::BG),
        "calc" => (color::SEPARATOR, color::BG),
        "calapp" | "calendar" => (0xffd7263d, 0xff7a0d1c),
        "batteryapp" | "battery" => (0xff1e6b3a, 0xff0c2a17),
        "speed" => (0xff23a050, 0xff11602d),
        "lan" | "wifi" => (color::BLUE, 0xff0050b8),
        "memos" => (color::ORANGE, 0xffb86400),
        "claude" => (0xffd97757, 0xff8f3f24),
        "tv" => (0xff5e5ce6, 0xff2e2c9a),
        "fitapp" => (0xff30b0c7, 0xff14606e),
        _ => (color::PRESSED, color::BG),
    };
    g.pill_gradient(x, y, w, h, rr, top, bottom);
    g.ring_rrect(x, y, w, h, rr, 1.5, color::FILL);
}

/// Home's app grid (pinned apps, with their names), or how to pin when there are none.
fn draw_grid(g: &mut Gfx, app: &mut App) {
    if app.cfg.tiles || app.cfg.music_card == 0 || !app.cfg.home.is_empty() {
        return;
    }
    let rects = grid_rects(app);
    if rects.is_empty() {
        let (mx, my, mw, mh) = (32.0f32, 76.0f32, menu_w(false), home_h(app));
        let ux = mx + mw + 20.0;
        let uw = home_right(app) - ux;
        let uh = music_h(app, mh);
        let gy = if uh > 0.0 { my + uh + 20.0 } else { my };
        let gh = (my + mh - gy).min(200.0);
        g.glass(ux, gy, uw, gh, 32.0);
        g.text(F::Semi, size::CAPTION, "Pin your apps here", ux + uw / 2.0, gy + gh / 2.0 - 6.0, color::WHITE, Align::Center);
        g.text(F::Med, size::CAPTION, "App Library › X › Pin to Home", ux + uw / 2.0, gy + gh / 2.0 + 26.0, color::TEXT2, Align::Center);
        return;
    }
    let pins = app.cfg.pins.clone();
    for (k, &(x, y, w, _)) in rects.iter().enumerate() {
        let Some(p) = pins.get(k) else { break };
        if app.zone == Zone::Grid && app.grid_sel == k {
            g.focus_card(x - 10.0, y - 10.0, w + 20.0, w + 20.0, 26.0);
        }
        draw_launch_icon(g, app, p, x, y, w);
        let name = g.fit(F::Semi, size::CAPTION, &dock_name(p), w + 36.0);
        g.text(F::Semi, size::CAPTION, &name, x + w / 2.0, y + w + 26.0, 0xe6ffffff, Align::Center);
    }
}

/// Home's music card (Now Playing, or a big clock when nothing plays).
fn home_music(g: &mut Gfx, app: &mut App, mx: f32, my: f32, mw: f32, mh: f32) {
    let accent = app.theme.accent;
    // ---- music widget: fills the column when no widgets are pinned
    let pinned: Vec<String> = app.cfg.home.iter().take(2).cloned().collect();
    let (ux, uy) = (mx + mw + 20.0, my);
    let uw = home_right(app) - ux;
    let uh = music_h(app, mh);
    if uh <= 0.0 {
        return; // hidden in Settings › Home Screen
    }
    let xl = uh > 400.0;
    let card_focused = app.zone == Zone::Music;
    // widget style: 0 Cover (blurred artwork), 1 Glass, 2 Minimal (no artwork, big type)
    let wstyle = app.widget_style;
    let noir = gfx::noir();
    // the big card: the artwork fills the top of the card edge to edge
    let full_art = xl && wstyle != 2 && app.music.song.is_some() && app.art.is_some();
    let art_h = (uh - 290.0).max(200.0);
    if full_art {
        g.shadow(ux, uy, uw, uh, 40.0, 2.0);
        let r = saranpod_ui::gfx::card_radius(uw, uh, 40.0);
        g.art_card(app.art.as_ref().unwrap(), ux, uy, uw, uh, r, art_h, if noir { 0xff0b0b0c } else { 0xff141418 });
    } else {
    match app.art_bg.clone().filter(|_| app.music.song.is_some() && wstyle == 0 && !noir) {
        Some(bg) => {
            g.shadow(ux, uy, uw, uh, 40.0, 2.0);
            g.image(&bg, ux, uy, uw, uh, 40.0, 1.0);
            g.pill(ux, uy, uw, uh, 40.0, 0x33000000);
        }
        None => g.glass(ux, uy, uw, uh, 40.0),
    }
    }
    if card_focused {
        g.focus_card(ux, uy, uw, uh, 40.0);
    }
    let st = app.music.clone();
    match st.song.clone() {
        Some(sg) => {
            let (tx, tw, ty, align, cs, ax, ay);
            if xl {
                // a tall card (no dock) has room: a bigger cover, starting under the
                // "Now Playing" badge in the corner so the badge never covers it
                let tall = uh >= 600.0;
                cs = if tall { 280.0 } else { 250.0 };
                ax = ux + (uw - cs) / 2.0;
                ay = uy + if tall { 62.0 } else { 34.0 };
                tx = ux + uw / 2.0;
                tw = uw - 56.0;
                ty = if full_art { uy + art_h - 4.0 } else { ay + cs + 26.0 };
                align = Align::Center;
            } else {
                cs = 176.0;
                ax = ux + 26.0;
                ay = uy + 26.0;
                tx = ax + cs + 22.0;
                tw = ux + uw - 24.0 - tx;
                ty = ay;
                align = Align::Left;
            }
            if wstyle == 2 {
                // Minimal: big type, no artwork
                let (mx2, mw2) = (ux + 30.0, uw - 60.0);
                let (ts, as_) = if xl { (50.0, 30.0) } else { (40.0, 26.0) };
                let top = uy + if xl { 120.0 } else { 40.0 };
                g.text(F::Semi, size::CAPTION, &np_label(st.playing, &app.music_app, app.music_saran), mx2, top, accent, Align::Left);
                g.marquee(F::Bold, ts, &sg.title, mx2, top + ts + 14.0, mw2, color::WHITE, Align::Left);
                let a = g.fit(F::Semi, as_, &sg.artist, mw2);
                g.text(F::Semi, as_, &a, mx2, top + ts + as_ + 26.0, 0xb3ffffff, Align::Left);
            } else {
            if !full_art {
            g.shadow(ax, ay, cs, cs, 20.0, 1.5);
            match app.art.clone() {
                Some(img) => g.image(&img, ax, ay, cs, cs, 20.0, 1.0),
                None => {
                    g.pill(ax, ay, cs, cs, 20.0, color::FILL);
                    g.note(ax + cs / 2.0, ay + cs / 2.0, 70.0, 0x80ffffff);
                }
            }
            }
            if !xl {
                g.text(F::Semi, size::CAPTION, &np_label(st.playing, &app.music_app, app.music_saran), tx, ty + 22.0, accent, Align::Left);
            }
            g.marquee(F::Bold, size::BODY, &sg.title, tx, ty + if xl { 24.0 } else { 68.0 }, tw, color::WHITE, align);
            let a = g.fit(F::Semi, size::CAPTION, &sg.artist, tw);
            g.text(F::Semi, size::CAPTION, &a, tx, ty + if xl { 58.0 } else { 102.0 }, 0xb3ffffff, align);
            if !xl && !sg.album.is_empty() && sg.album != sg.title {
                let al = g.fit(F::Med, size::CAPTION, &sg.album, tw);
                g.text(F::Med, size::CAPTION, &al, tx, ty + 134.0, 0x80ffffff, Align::Left);
            }
            }
            let dur = st.duration.max(1.0);
            let (px, pw, py) = (ux + 26.0, uw - 52.0, uy + uh - if xl { 150.0 } else { 98.0 });
            // Noir: a hairline progress bar
            let bh = if noir { 4.0 } else { 7.0 };
            g.pill(px, py, pw, bh, bh / 2.0, if noir { color::FILL2 } else { color::FILL });
            g.pill(px, py, (pw * st.position.min(dur) / dur).max(bh), bh, bh / 2.0, if noir { color::WHITE } else { 0xe6ffffff });
            g.text(F::Med, size::CAPTION, &mmss(st.position), px, py + 30.0, color::TEXT2, Align::Left);
            g.text(F::Med, size::CAPTION, &saranpod_ui::left(st.duration, st.position), px + pw, py + 30.0, color::TEXT2, Align::Right);
            let cy = uy + uh - if xl { 82.0 } else { 40.0 };
            let c = ux + uw / 2.0;
            if noir {
                // Noir: plain white controls, no buttons around them
                g.skip(c - 96.0, cy, 30.0, color::WHITE, false);
                if st.playing {
                    g.pause(c, cy, 38.0, color::WHITE);
                } else {
                    g.play(c + 4.0, cy, 42.0, color::WHITE);
                }
                g.skip(c + 96.0, cy, 30.0, color::WHITE, true);
            } else {
            // big cream play button + frosted round skip buttons
            g.circle(c - 100.0, cy, 28.0, color::FILL);
            g.skip(c - 100.0, cy, 26.0, color::WHITE, false);
            g.circle(c, cy, 36.0, 0xfff4efe6);
            if st.playing {
                g.pause(c, cy, 30.0, 0xff1c1c20);
            } else {
                g.play(c + 3.0, cy, 32.0, 0xff1c1c20);
            }
            g.circle(c + 100.0, cy, 28.0, color::FILL);
            g.skip(c + 100.0, cy, 26.0, color::WHITE, true);
            }
        }
        None => {
            // nothing to show: the card becomes a big clock
            let (cx, mid) = (ux + uw / 2.0, uy + uh / 2.0);
            let t = saranpod_ui::clock();
            let ap = saranpod_ui::ampm();
            let size = (uh * 0.34).min(uw * 0.3).min(170.0);
            let tw = g.fonts.width(F::Bold, size, &t) + if ap.is_empty() { 0.0 } else { 54.0 };
            g.glass_text(F::Bold, size, &t, cx - tw / 2.0, mid + size * 0.3, color::WHITE, Align::Left);
            if !ap.is_empty() {
                g.text(F::Semi, size::BODY, ap, cx + tw / 2.0, mid + size * 0.3, 0xb3ffffff, Align::Right);
            }
            let (wd_, d, mo) = saranpod_ui::date();
            g.text(F::Semi, size::BODY, &fmt_date(app.cfg.datefmt), cx, mid + size * 0.3 + 56.0, 0xb3ffffff, Align::Center);
        }
    }

    // what A does on the card, shown while it is selected
    if card_focused && app.music.song.is_some() {
        let t = "Now Playing";
        let tw = g.fonts.width(F::Semi, size::CAPTION, t);
        let (bw, bh) = (tw + 66.0, 34.0);
        let (bx, by) = (ux + uw - bw - 16.0, uy + 16.0);
        g.pill(bx, by, bw, bh, bh / 2.0, 0xe6ffffff);
        g.circle(bx + 18.0, by + bh / 2.0, 11.0, color::BG);
        g.text(F::Bold, size::CAPTION, "A", bx + 18.0, by + bh / 2.0 + 5.0, color::WHITE, Align::Center);
        g.text(F::Semi, size::CAPTION, t, bx + 36.0, by + bh / 2.0 + 6.0, color::BG, Align::Left);
        g.text(F::Bold, size::CAPTION, "›", bx + bw - 14.0, by + bh / 2.0 + 6.0, color::BG, Align::Center);
    }

}

/// A timer tick on Home where only the music card changes (progress, time): put back the
/// saved picture under the card and redraw just the card, not the whole screen.
fn draw_home_partial(g: &mut Gfx, app: &mut App) -> bool {
    if app.cfg.layout == 1 {
        return false;
    }
    let Some(pre) = app.pre_music.as_ref() else { return false };
    let (mx, my, mw, mh) = (32.0f32, 76.0f32, menu_w(app.cfg.tiles), home_h(app));
    let pinned = app.cfg.home.iter().take(2).count();
    let ux = mx + mw + 20.0;
    let _ = pinned;
    let uh = music_h(app, mh);
    if uh <= 0.0 {
        return false;
    }
    // the card plus its shadow and glow; below it only as far as its shadow (the dock
    // or the pinned widgets come next and are not redrawn)
    let x0 = (ux - 24.0).max(0.0) as usize;
    let y0 = (my - 24.0).max(0.0) as usize;
    let y1 = ((my + uh + 14.0) as usize).min(H as usize);
    let (src, dst) = (pre.data(), g.px.data_mut());
    let row = W as usize * 4;
    for y in y0..y1 {
        let a = y * row + x0 * 4;
        let b = y * row + row;
        dst[a..b].copy_from_slice(&src[a..b]);
    }
    home_music(g, app, mx, my, mw, mh);
    rail_tag(g, app);
    true
}

/// A menu entry's icon: the Music app's own, else the Cuscon icon, else a glyph.
fn menu_icon(g: &mut Gfx, app: &mut App, icon: &str, glyph: &str, x: f32, y: f32, sz: f32, accent: u32) {
    if icon == "music" {
        draw_app_icon(g, app, "ui", "music", x, y, sz);
    } else {
        match cus(app, "ui", icon) {
            Some(img) => g.image(&img, x, y, sz, sz, 0.0, 1.0),
            None => g.glyph(glyph, x + sz / 2.0, y + sz / 2.0, sz * 0.6, accent),
        }
    }
}

/// Where each MENU entry sits on Home, for drawing and for moving between them.
/// List: rows in the card under the title card. Tiles: Music, Files, Apps, Settings as
/// a 2×2 grid; Control Centre (a pill) and Power (round) in the card below.
/// Height of Home's two columns: down to the dock, or to the bottom edge when there is none.
fn home_h(app: &App) -> f32 {
    if has_rail(app) || app.cfg.dock_list().is_empty() { H as f32 - 76.0 - 32.0 } else { 536.0 }
}

/// The side rail (List style): the dock standing up on the right edge, round Settings and
/// Power buttons at its foot. Tiles has its own Settings and Power, and no dock.
const RAIL_W: f32 = 112.0;
const RAIL_X: f32 = W as f32 - 18.0 - RAIL_W;

fn has_rail(app: &App) -> bool {
    !app.cfg.tiles
}

/// Where Home's right-hand column ends: before the rail, or at the edge.
fn home_right(app: &App) -> f32 {
    if has_rail(app) { RAIL_X - 20.0 } else { W as f32 - 32.0 }
}

/// The rail's glass capsule and its targets: the dock's apps, then Settings, then Power
/// (dock_sel counts through all of them).
fn rail_layout(app: &App) -> (Rect4, Vec<Rect4>) {
    let n = app.dock.len() + app.cfg.dock_list().len();
    // as in the app rails: big icons in one glass capsule, the round Settings and Power
    // buttons below it, the whole column centred in the height
    let (y0, hh) = (76.0f32, home_h(app));
    let (b, gap, fgap) = (80.0f32, 12.0f32, 30.0f32);
    let foot = 2.0 * b + gap;
    let room = hh - foot - fgap - 16.0;
    let step = if n == 0 { 84.0 } else { (room / n as f32).min(84.0) };
    let isz = (step - 20.0).min(64.0);
    let cap = if n == 0 { 0.0 } else { n as f32 * step + 16.0 };
    let total = cap + if n == 0 { 0.0 } else { fgap } + foot;
    let top = y0 + (hh - total) / 2.0;
    let cx = RAIL_X + RAIL_W / 2.0;
    let mut v: Vec<Rect4> = (0..n).map(|k| (cx - isz / 2.0, top + 8.0 + k as f32 * step + (step - isz) / 2.0, isz, isz)).collect();
    let fy = top + cap + if n == 0 { 0.0 } else { fgap };
    v.push((cx - b / 2.0, fy, b, b));
    v.push((cx - b / 2.0, fy + b + gap, b, b));
    ((RAIL_X, top, RAIL_W, cap), v)
}

fn draw_rail(g: &mut Gfx, app: &mut App) {
    let ((bx, by, bw, bh), items) = rail_layout(app);
    let n = items.len() - 2;
    if n > 0 {
        g.glass(bx, by, bw, bh, bw / 2.0);
    }
    let pins = app.cfg.dock_list();
    for (k, &(x, y, s, _)) in items.iter().enumerate() {
        let on = app.zone == Zone::Dock && app.dock_sel == k;
        let name = if k < n {
            if on {
                // lift: a soft light behind the icon
                g.circle(x + s / 2.0, y + s / 2.0 + 3.0, s / 2.0 + 12.0, 0x30000000);
                g.circle(x + s / 2.0, y + s / 2.0, s / 2.0 + 9.0, color::TEXT3);
            }
            match app.dock.get(k) {
                Some(&i) => {
                    let (t, _, kind, icon) = DOCK[i];
                    draw_app_icon(g, app, kind, icon, x, y, s);
                    t.to_string()
                }
                None => {
                    let p = &pins[k - app.dock.len()];
                    draw_launch_icon(g, app, p, x, y, s);
                    dock_name(p)
                }
            }
        } else {
            let i = if k == n { 4 } else { 5 };
            g.glass(x, y, s, s, s / 2.0);
            if on {
                g.focus_card(x, y, s, s, s / 2.0);
            }
            g.glyph(if i == 4 { "gear" } else { "power" }, x + s / 2.0, y + s / 2.0, 38.0, color::WHITE);
            MENU[i].0.to_string()
        };
        let _ = name;
    }
}

/// The highlighted rail item's name, in a small tag to its left: drawn last, over the cards.
fn rail_tag(g: &mut Gfx, app: &mut App) {
    if !has_rail(app) || app.zone != Zone::Dock {
        return;
    }
    let (_, items) = rail_layout(app);
    let n = items.len() - 2;
    let Some(&(_, y, s, _)) = items.get(app.dock_sel) else { return };
    let name = if app.dock_sel < n {
        match app.dock.get(app.dock_sel) {
            Some(&i) => DOCK[i].0.to_string(),
            None => app.cfg.dock_list().get(app.dock_sel - app.dock.len()).map(|p| dock_name(p)).unwrap_or_default(),
        }
    } else {
        MENU[if app.dock_sel == n { 4 } else { 5 }].0.to_string()
    };
    let w = g.fonts.width(F::Semi, size::BODY, &name) + 44.0;
    let tx = RAIL_X - 16.0 - w;
    let cy = y + s / 2.0;
    for k in 0..5 {
        g.pill(tx - k as f32, cy - 23.0 + k as f32, w + 2.0 * k as f32, 52.0, 26.0 + k as f32, 0x10000000);
    }
    g.solid(tx, cy - 26.0, w, 52.0, 26.0, 0xf2232326);
    g.text(F::Semi, size::BODY, &name, tx + w / 2.0, cy + 10.0, color::WHITE, Align::Center);
}

/// Tiles style: height of the tiles card for columns `mh` tall (the actions card is under it).
fn tiles_h(mh: f32) -> f32 {
    mh - 132.0
}

/// Width of Home's menu column: the list is slimmer than the tiles.
fn menu_w(tiles: bool) -> f32 {
    if tiles { 404.0 } else { 340.0 }
}

/// List style: height of the title card, and where the list starts below it.
const TITLE_H: f32 = 96.0;
const LIST_Y: f32 = TITLE_H + 14.0;

/// List style: Settings and Power live on the rail, so the list shows the first four; two
/// small square widgets sit under it. (list card height, small widget size)
fn list_box(cfg: &Cfg, mh: f32) -> (f32, f32) {
    let small = ((menu_w(false) - 14.0) / 2.0).floor();
    let room = mh - list_top(cfg);
    if cfg.small.iter().all(|k| k == "none") { (room, small) } else { (room - small - 14.0, small) }
}

/// Where the list card starts: under the title card, or at the top when it is hidden.
fn list_top(cfg: &Cfg) -> f32 {
    if cfg.title_card { LIST_Y } else { 0.0 }
}

/// The two small widgets as shown: with no song the music card is a big clock and date, so
/// a small Calendar or clock would say the same again; it gives way to one not on screen.
fn small_shown(app: &App) -> [String; 2] {
    let mut v = app.cfg.small.clone();
    if app.music.song.is_some() || app.cfg.music_card == 2 {
        return v;
    }
    let same = |k: &str| matches!(k, "calendar" | "clock" | "glass" | "analog");
    for i in 0..2 {
        if same(&v[i]) {
            let other = v[1 - i].clone();
            if let Some(alt) = ["battery", "world"].iter().find(|a| **a != other) {
                v[i] = alt.to_string();
            }
        }
    }
    v
}

/// The music card's height: the whole column, compact (320), or none (hidden).
fn music_h(app: &App, mh: f32) -> f32 {
    match app.cfg.music_card {
        2 => 0.0,
        1 => 320.0,
        _ if !app.cfg.home.is_empty() => 320.0,
        _ => mh,
    }
}

/// Home's app grid: the pinned apps in the room the music card leaves (compact or hidden,
/// with no widgets pinned under it). Each icon's square.
fn grid_rects(app: &App) -> Vec<Rect4> {
    if app.cfg.tiles || app.cfg.music_card == 0 || !app.cfg.home.is_empty() {
        return vec![];
    }
    let (mx, my, mw, mh) = (32.0f32, 76.0f32, menu_w(false), home_h(app));
    let ux = mx + mw + 20.0;
    let uw = home_right(app) - ux;
    let uh = music_h(app, mh);
    let gy = if uh > 0.0 { my + uh + 20.0 } else { my };
    let gh = my + mh - gy;
    let (isz, cw, ch) = (84.0f32, 124.0f32, 132.0f32);
    let cols = ((uw / cw) as usize).max(1);
    let rows = ((gh / ch) as usize).max(1);
    let n = app.cfg.pins.len().min(cols * rows);
    let used_w = cols.min(n.max(1)) as f32 * cw;
    let x0 = ux + (uw - cols as f32 * cw) / 2.0 + (cw - isz) / 2.0;
    let _ = used_w;
    (0..n).map(|k| (x0 + (k % cols) as f32 * cw, gy + 10.0 + (k / cols) as f32 * ch, isz, isz)).collect()
}

fn menu_rects(app_cfg: &Cfg, mh: f32) -> [Rect4; 6] {
    let tiles = app_cfg.tiles;
    let (mx, my, mw) = (32.0f32, 76.0f32, menu_w(tiles));
    if !tiles {
        let (lb, _) = list_box(app_cfg, mh);
        let rh = ((lb - 22.0) / 4.0).floor().min(96.0);
        let y0 = my + list_top(app_cfg) + 11.0;
        // Settings and Power (4, 5): not in the list, so nowhere to move to
        std::array::from_fn(|i| if i < 4 { (mx + 12.0, y0 + i as f32 * rh, mw - 24.0, rh) } else { (-1000.0, -1000.0, 0.0, 0.0) })
    } else {
        let (t, gap) = (176.0, 20.0);
        let gh = tiles_h(mh);
        let th = (gh - 32.0 - gap) / 2.0; // taller tiles when there is room
        let tile = |c: f32, r: f32| (mx + 16.0 + c * (t + gap), my + 16.0 + r * (th + gap), t, th);
        let ay = my + gh + 16.0 + 20.0;
        // Music, Files, Control Centre, Apps, Settings, Power
        [tile(0.0, 0.0), tile(1.0, 0.0), (mx + 20.0, ay, 264.0, 76.0), tile(0.0, 1.0), tile(1.0, 1.0), (mx + mw - 20.0 - 76.0, ay, 76.0, 76.0)]
    }
}

/// The dock: (round Music button, pill, each icon's square): Saran's apps in DOCK order
/// of `dock`, then `pins` pinned apps.
fn dock_layout(dock: &[usize], pins: usize) -> (Option<Rect4>, Rect4, Vec<Rect4>) {
    let (isz, gap, dy, dh) = (84.0f32, 26.0f32, 628.0f32, 120.0f32);
    let music_first = dock.first() == Some(&0);
    let rest = dock.len() - music_first as usize + pins;
    let pw = if rest == 0 { 0.0 } else { rest as f32 * isz + (rest as f32 - 1.0) * gap + 48.0 };
    let total = pw + if music_first { dh + if rest > 0 { 20.0 } else { 0.0 } } else { 0.0 };
    let x0 = W as f32 / 2.0 - total / 2.0;
    let iy = dy + (dh - isz) / 2.0;
    let mut icons = vec![];
    let round = music_first.then(|| {
        icons.push((x0 + (dh - isz) / 2.0, iy, isz, isz));
        (x0, dy, dh, dh)
    });
    let px = x0 + if music_first { dh + 20.0 } else { 0.0 };
    for k in 0..rest {
        icons.push((px + 24.0 + k as f32 * (isz + gap), iy, isz, isz));
    }
    (round, (px, dy, pw, dh), icons)
}

fn item_row(app: &mut App, it: &Item) -> wd::Row {
    match it {
        Item::Rom(r) => {
            let icon = match app.theme.icon(&format!("{SD}/Roms"), &r.system) {
                Some(img) => Icon::Image(img, 10.0),
                None => Icon::Placeholder("games", 10.0),
            };
            let sys = r.system.split(" (").next().unwrap_or(&r.system).to_string();
            wd::Row::new(icon, r.name.clone()).sub(sys)
        }
        Item::System(s) => {
            let icon = match app.theme.icon(&format!("{SD}/Roms"), s) {
                Some(img) => Icon::Image(img, 10.0),
                None => Icon::Glyph("games"),
            };
            let n = std::fs::read_dir(format!("{SD}/Roms/{s}")).map(|r| r.filter_map(|x| x.ok()).filter(|x| !x.file_name().to_string_lossy().starts_with('.')).count()).unwrap_or(0);
            let title = s.split(" (").next().unwrap_or(s).to_string();
            wd::Row::new(icon, title).sub(if n == 0 { "No games yet".into() } else { format!("{n} game{}", if n == 1 { "" } else { "s" }) }).chevron(true)
        }
        Item::Collection(c) => wd::Row::new(Icon::Glyph("playlist"), c.clone()).chevron(true),
        Item::Sys(k) => sys_row(app, k),
        Item::File(_, name, dir, size) => {
            if *dir {
                wd::Row::new(Icon::Glyph("book"), name.clone()).sub("Folder").chevron(true)
            } else {
                wd::Row::new(Icon::Glyph("memo"), name.clone()).sub(human_size(*size))
            }
        }
        Item::Setting(k) => match *k {
            "accent" => wd::Row::new(Icon::Glyph("palette"), "Accent colour").sub(if app.cfg.follow_theme { "From your theme" } else { "Saran red" }),
            "wallpaper" => wd::Row::new(Icon::Glyph("photo"), "Theme wallpaper").sub(if app.cfg.wallpaper { "On" } else { "Off — Saran glass" }),
            _ => {
                let (b, c) = app.sys.battery();
                let ip = if app.stats.ip.is_empty() { "no Wi-Fi".to_string() } else { app.stats.ip.clone() };
                wd::Row::new(Icon::Glyph("info"), "Saran").sub(format!("TrimUI Brick · battery {b}%{} · {ip}", if c { " charging" } else { "" }))
            }
        },
    }
}

/// A Settings / Power row: name and current value.
fn sys_row(app: &mut App, k: &str) -> wd::Row {
    let st = saranpod_hw::load();
    let lvl = |v: i32, max: i32| format!("{v} of {max}  ·  ◀ ▶ to change");
    let onoff = |on: bool| if on { "On  ·  A to turn off" } else { "Off  ·  A to turn on" };
    match k {
        "brightness" => wd::Row::new(Icon::Glyph("sun"), "Brightness").sub(lvl(st.brightness, saranpod_hw::BRIGHTNESS_MAX)),
        "volume" => wd::Row::new(Icon::Glyph("speaker"), "Volume").sub(lvl(st.volume(), saranpod_hw::VOLUME_MAX)),
        "warmth" => wd::Row::new(Icon::Glyph("palette"), "Screen warmth").sub(format!(
            "{}  ·  ◀ ▶ to change",
            match st.colortemp {
                20 => "Neutral".to_string(),
                t if t < 20 => format!("Cooler {}", 20 - t),
                t => format!("Warmer {}", t - 20),
            }
        )),
        "wifi" => wd::Row::new(Icon::Glyph("wifi"), "Wi-Fi").sub(if st.wifi && !app.stats.ip.is_empty() { format!("On  ·  {}", app.stats.ip) } else { onoff(st.wifi).to_string() }),
        "bluetooth" => wd::Row::new(Icon::Glyph("bluetooth"), "Bluetooth").sub(onoff(st.bluetooth)),
        "screenoff" => wd::Row::new(Icon::Glyph("moon"), "Screen off").sub("Music keeps playing · power button wakes"),
        "restart" => wd::Row::new(Icon::Glyph("restart"), "Restart"),
        _ => wd::Row::new(Icon::Glyph("bolt"), "Power off"),
    }
}

impl App {
    /// ◀ ▶ on an adjustable Settings row. Returns true if it was one.
    fn adjust(&mut self, dx: i32) -> bool {
        let Some(Item::Sys(k)) = self.stack.last().and_then(|s| s.items.get(s.st.sel)).cloned() else { return false };
        match k {
            "brightness" => self.sys.set_brightness(self.sys.brightness() + dx),
            "volume" => self.sys.set_volume(self.sys.volume() + dx),
            "warmth" => {
                saranpod_hw::update(|s| s.colortemp = (s.colortemp + dx).clamp(0, saranpod_hw::COLORTEMP_MAX));
            }
            _ => return false,
        }
        true
    }
}

fn draw_screen(g: &mut Gfx, app: &mut App) {
    let accent = app.theme.accent;
    let (title, crumb, folder, side_art, n) = {
        let s = app.stack.last().unwrap();
        (s.title.clone(), s.crumb.clone(), s.folder.clone(), s.side_art, s.items.len())
    };
    let wp = wallpaper(app, folder.as_deref());
    wd::backdrop(g, wp.as_deref(), accent, 0x59000000);
    wd::status(g, &app.sys, 48.0, W as f32 - 48.0);
    wd::header(g, &title, &crumb, true, accent, None, if n > 0 { Some(n) } else { None });
    let items = app.stack.last().unwrap().items.clone();
    let rows: Vec<wd::Row> = items.iter().map(|it| item_row(app, it)).collect();
    let mut card = wd::card_rect();
    card.2 = wd::RAIL_EDGE - card.0; // the list ends where the side rail begins
    if side_art {
        card.2 = 560.0;
        // big console art for the selected system
        let sel = app.stack.last().unwrap().st.sel;
        if let Some(Item::System(s)) = items.get(sel) {
            if let Some(img) = app.theme.icon(&format!("{SD}/Roms"), s) {
                let (ax, ay, aw, ah) = (card.0 + card.2 + 24.0, card.1, wd::RAIL_EDGE - (card.0 + card.2 + 24.0), card.3);
                let k = (aw / img.width() as f32).min(ah / img.height() as f32);
                let (iw, ih) = (img.width() as f32 * k, img.height() as f32 * k);
                g.image(&img, ax + (aw - iw) / 2.0, ay + (ah - ih) / 2.0, iw, ih, 0.0, 1.0);
            }
        }
    }
    let empty = match title.as_str() {
        "Recently Played" => "Nothing played yet",
        "Collections" => "No collections yet",
        _ => "Nothing here yet",
    };
    // an empty console says where its games go
    let roms_dir = folder.as_deref().and_then(|f| f.strip_prefix(&format!("{SD}/Roms/"))).map(|f| format!("Copy games to Roms/{f}"));
    let empty = roms_dir.as_deref().unwrap_or(empty);
    let st = &mut app.stack.last_mut().unwrap().st;
    wd::list(g, accent, &rows, st, card, empty);
    wd::rail_hints(g, &[("SELECT", "Control")], &[("B", "Back"), ("A", "Open")]);
}

/// App Library: category folders (2×2 icon previews), or the icon grid of one category.
fn draw_library(g: &mut Gfx, app: &mut App) {
    let accent = app.theme.accent;
    // the grid stops at the dock's edge (saranpod_ui::design), like Home
    let wp = wallpaper(app, None);
    let lib = app.lib.as_ref().unwrap();
    if lib.open.is_some() {
        // an open folder has a title straight on the picture: shaded for it
        wd::backdrop(g, wp.as_deref(), accent, 0x73000000);
    } else {
        wd::home_backdrop(g, wp.as_deref(), accent);
    }
    wd::status(g, &app.sys, 48.0, W as f32 - 48.0);
    let cats = lib.cats.clone();
    let (sel, open, adding) = (lib.sel, lib.open, lib.add);
    let total: usize = cats.iter().map(|c| c.1.len()).sum();
    match open {
        None => {
            let _ = total;
            // folders are small-widget size, three across (saranpod_ui::design); the row
            // under the chosen one peeks in from the bottom
            use saranpod_ui::design::{self, PAD, WIDGET};
            // two rows of folders fill the height; three across, spread over the full width
            let fs = ((H as f32 - 96.0 - 104.0) / 2.0).min(WIDGET);
            let fgap = (design::CONTENT_R - design::MARGIN - 3.0 * fs) / 2.0;
            let rowh = fs + 60.0;
            let first_row = sel / LIB_COLS;
            for (i, (name, list)) in cats.iter().enumerate() {
                let (r, c) = (i / LIB_COLS, i % LIB_COLS);
                if r < first_row || r > first_row + 1 {
                    continue;
                }
                let (x0, y0) = (design::MARGIN + c as f32 * (fs + fgap), 96.0 + (r - first_row) as f32 * rowh);
                let on = i == sel;
                let (x, y, w, _) = design::tile(g, x0, y0, fs, fs, design::NONE, on as u8 as f32);
                // iOS folder: 3 big icons, and the 4th corner holds a mini 2×2 of the rest
                let k = w / WIDGET;
                let (pad, gap) = (PAD * k, PAD * 0.7 * k);
                let isz = (w - 2.0 * pad - gap) / 2.0;
                let slot = |n: usize| (x + pad + (n % 2) as f32 * (isz + gap), y + pad + (n / 2) as f32 * (isz + gap));
                let big = if list.len() > 4 { 3 } else { list.len() };
                for n in 0..big {
                    let (ix, iy) = slot(n);
                    draw_launch_icon(g, app, &list[n].1, ix, iy, isz);
                }
                if list.len() > 4 {
                    let (ix, iy) = slot(3);
                    let m = (isz - 8.0) / 2.0;
                    for (j, e) in list.iter().skip(3).take(4).enumerate() {
                        draw_launch_icon(g, app, &e.1, ix + (j % 2) as f32 * (m + 8.0), iy + (j / 2) as f32 * (m + 8.0), m);
                    }
                }
                design::name(g, name, x0, y0, fs, fs + 20.0, on);
            }
        }
        Some((ci, ai)) => {
            let (name, list) = &cats[ci];
            wd::header(g, name, "‹ App Library", true, accent, None, Some(list.len()));
            // the folder's apps: the same glass tiles and six-across grid as Home
            use saranpod_ui::design::{self, ICON};
            const TOP: f32 = 196.0; // under the folder's heading
            let first_row = (ai / GRID_COLS).saturating_sub(2);
            for (i, (an, cmd)) in list.iter().enumerate() {
                let r = i / GRID_COLS;
                if r < first_row || r > first_row + 3 {
                    continue;
                }
                let (x0, y0) = design::cell(i - first_row * GRID_COLS, TOP);
                let on = i == ai;
                let boxed = app.cfg.lib_boxes;
                let (x, y, w) = design::slot(g, x0, y0, ICON, design::NONE, on as u8 as f32, boxed);
                draw_tile_art(g, app, cmd, x, y, w, boxed);
                design::name(g, an, x0, y0, ICON, design::NAME_ROOM, on);
            }
            // Y pins the highlighted app to the dock; X opens its menu (consoles have neither)
            match list.get(ai).filter(|(_, c)| !c.starts_with("sys:") && !c.starts_with("app:")) {
                Some((an, c)) => {
                    let pinned = app.cfg.pins.contains(c);
                    let y = if pinned { "Unpin" } else { "Pin to dock" };
                    match app.lib.as_ref().and_then(|l| l.menu) {
                        Some((opt, asked)) => {
                            // the app menu: a small card in the middle
                            g.rect(0.0, 0.0, W as f32, H as f32, 0x99000000);
                            let opts = app_menu(pinned);
                            let (mw, rh) = (440.0f32, 64.0f32);
                            let mh = 84.0 + rh * opts.len() as f32 + 16.0;
                            let (mx, my) = (W as f32 / 2.0 - mw / 2.0, H as f32 / 2.0 - mh / 2.0);
                            g.glass(mx, my, mw, mh, 32.0);
                            g.pill(mx, my, mw, mh, 32.0, 0xd9101012);
                            let t = g.fit(F::Bold, size::BODY, an, mw - 60.0);
                            g.text(F::Bold, size::BODY, &t, mx + 30.0, my + 54.0, color::WHITE, Align::Left);
                            for (i, o) in opts.iter().enumerate() {
                                let y = my + 84.0 + i as f32 * rh;
                                if i == opt {
                                    g.pill(mx + 12.0, y + 4.0, mw - 24.0, rh - 8.0, 16.0, color::FILL);
                                }
                                let (label, col) = match i {
                                    2 if asked => ("Press A again to delete", color::RED),
                                    2 => (*o, color::RED),
                                    _ => (*o, color::WHITE),
                                };
                                g.text(F::Semi, size::CAPTION, label, mx + 32.0, y + rh / 2.0 + 9.0, col, Align::Left);
                            }
                            wd::rail_hints_side(g, &[], &[("B", "Close"), ("A", "Choose")]);
                        }
                        None if adding => wd::rail_hints_side(g, &[], &[("B", "Back"), ("A", "Add to Home")]),
                        None => wd::rail_hints_side(g, &[], &[("B", "Back"), ("A", "Open"), ("X", "Options"), ("Y", y)]),
                    }
                }
                None => wd::rail_hints_side(g, &[], &[("B", "Back"), ("A", if adding { "Add to Home" } else { "Open" })]),
            }
        }
    }
    // the folders: the same dock as every screen
    if open.is_none() {
        wd::rail_hints_side(g, &[], &[("B", "Home"), ("A", "Open")]);
    }
}

/// Page dots used to sit in the middle of the status bar; the headphones pill has that place now.
fn page_dots(_g: &mut Gfx, _cur: usize) {}

fn gb(v: f64) -> String {
    if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }
}

/// (hour, minute, second) at UTC offset `off` seconds; None = local time.
fn time_at(off: Option<i64>) -> (i32, i32, i32, i64) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        let local_off = tm.tm_gmtoff;
        if let Some(o) = off {
            let t2 = t + o as libc::time_t;
            libc::gmtime_r(&t2, &mut tm);
        }
        (tm.tm_hour, tm.tm_min, tm.tm_sec, local_off)
    }
}

/// City code of the device's time zone (Australia/Brisbane → BRI).
/// A time zone's offset from UTC in seconds right now (daylight saving included), asked of
/// the system's zone database once a minute per zone.
fn zone_offset(zone: &str) -> Option<i64> {
    use std::sync::Mutex;
    let zone = zone.split('#').next().unwrap_or(zone); // "Asia/Kolkata#Tirupati": a city in a zone
    static CACHE: Mutex<Option<(String, u64, Option<i64>)>> = Mutex::new(None);
    let minute = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 60).unwrap_or(0);
    let mut c = CACHE.lock().unwrap();
    if let Some((z, m, off)) = c.as_ref() {
        if z == zone && *m == minute {
            return *off;
        }
    }
    let out = std::process::Command::new("date").arg("+%z").env("TZ", zone).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    // "+0530" -> 19800
    let off = (out.len() == 5).then(|| {
        let sign = if out.starts_with('-') { -1 } else { 1 };
        let (h, m): (i64, i64) = (out[1..3].parse().unwrap_or(0), out[3..5].parse().unwrap_or(0));
        sign * (h * 3600 + m * 60)
    });
    *c = Some((zone.to_string(), minute, off));
    off
}

fn local_city() -> String {
    std::fs::read_link("/tmp/localtime")
        .or_else(|_| std::fs::read_link("/etc/localtime"))
        .ok()
        .and_then(|p| p.file_name().map(|f| f.to_string_lossy().replace('_', " ")))
        .map(|c| c.chars().take(3).collect::<String>().to_uppercase())
        .unwrap_or_else(|| "HOME".into())
}

/// iOS 27 clock widget: white face, ring of second ticks, huge black digits.
fn clock_face(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, city: &str, off: Option<i64>, clock12: bool) {
    g.shadow(x, y, w, h, wradius(w, h), 1.5);
    g.pill(x, y, w, h, wradius(w, h), 0xfff7f7f5);
    let (hh, mm, ss, local_off) = time_at(off);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (a, b) = (w / 2.0 - 12.0, h / 2.0 - 12.0);
    for k in 0..60 {
        let th = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * k as f32 / 60.0;
        let (c, s) = (th.cos(), th.sin());
        // point on a squircle, so the ring follows the rounded corners
        let n = 4.0f32;
        let r = 1.0 / ((c.abs() / a).powf(n) + (s.abs() / b).powf(n)).powf(1.0 / n);
        let len = if k % 5 == 0 { 15.0 } else { 11.0 };
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(cx + c * r, cy + s * r);
        pb.line_to(cx + c * (r - len), cy + s * (r - len));
        let col = if k <= ss as usize { color::BG } else { 0x40000000 };
        if let Some(path) = pb.finish() {
            g.px.stroke_path(&path, &gfx::paint(col), &tiny_skia::Stroke { width: 2.6, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, tiny_skia::Transform::identity(), None);
        }
    }
    let h12 = if clock12 { (hh + 11) % 12 + 1 } else { hh };
    let t = format!("{h12}:{mm:02}");
    let size = (h * 0.38).min(w * 0.3);
    g.text(F::Semi, size::CAPTION, city, cx, y + h * 0.3, color::GRAY, Align::Center);
    g.text(F::Bold, size, &t, cx, cy + size * 0.36, color::BLACK, Align::Center);
    // under the time: AM or PM, and how far away it is
    let mut low = if !clock12 { String::new() } else if hh < 12 { "AM".into() } else { "PM".into() };
    if let Some(o) = off {
        let d = (o - local_off) / 60;
        let sign = if d < 0 { "-" } else { "+" };
        // (a small face has room for one of them)
        if low.is_empty() || w > 220.0 {
            low = format!("{low} {sign}{}:{:02}", d.abs() / 60, d.abs() % 60);
        }
    }
    if !low.is_empty() {
        g.text(F::Semi, size::CAPTION, low.trim(), cx, y + h * 0.8, color::GRAY, Align::Center);
    }
}

/// Corner radius for a widget of this size (squircle-ish, like iOS / macOS widgets).
/// A widget's corners: the design system's one rule, so its glow matches.
fn wradius(w: f32, h: f32) -> f32 {
    saranpod_ui::design::radius(w, h, 0.0)
}

/// Analog clock on a white squircle (like the macOS / iOS clock widget).
fn analog_face(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let rr = wradius(w, h);
    g.shadow(x, y, w, h, rr, 1.5);
    g.pill(x, y, w, h, rr, 0xfff7f7f5);
    let (hh, mm, ss, _) = time_at(None);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let r = h.min(w) / 2.0 - 18.0;
    for k in 1..=12 {
        let th = -FRAC_PI_2 + TAU * k as f32 / 12.0;
        let fs = r * 0.2;
        g.text(F::Semi, fs, &k.to_string(), cx + th.cos() * r * 0.82, cy + th.sin() * r * 0.82 + fs * 0.36, color::BG, Align::Center);
    }
    for k in 0..60 {
        if k % 5 == 0 {
            continue;
        }
        let th = -FRAC_PI_2 + TAU * k as f32 / 60.0;
        g.circle(cx + th.cos() * r * 0.98, cy + th.sin() * r * 0.98, 1.3, 0x66000000);
    }
    let hand = |g: &mut Gfx, frac: f32, len: f32, width: f32, col: u32, tail: f32| {
        let th = -FRAC_PI_2 + TAU * frac;
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(cx - th.cos() * tail, cy - th.sin() * tail);
        pb.line_to(cx + th.cos() * len, cy + th.sin() * len);
        if let Some(path) = pb.finish() {
            g.px.stroke_path(&path, &gfx::paint(col), &tiny_skia::Stroke { width, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, tiny_skia::Transform::identity(), None);
        }
    };
    let (h_, m_, s_) = (hh as f32, mm as f32, ss as f32);
    hand(g, ((h_ % 12.0) + m_ / 60.0) / 12.0, r * 0.5, 7.0, color::BG, 0.0);
    hand(g, (m_ + s_ / 60.0) / 60.0, r * 0.78, 5.0, color::BG, 0.0);
    hand(g, s_ / 60.0, r * 0.86, 2.2, 0xffff9500, r * 0.16);
    g.circle(cx, cy, 6.0, 0xffff9500);
    g.circle(cx, cy, 2.5, 0xfff7f7f5);
}

/// Month grid calendar (macOS widget style): red month, weekday initials, today in a white disc.
fn month_grid(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
    let (tm, now): (libc::tm, i64) = unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm, t as i64)
    };
    let _ = now;
    let today = tm.tm_mday;
    let first_wd = ((tm.tm_wday - (today - 1) % 7) + 7) % 7;
    let year = tm.tm_year + 1900;
    let mon = tm.tm_mon;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let ndays = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][mon as usize];
    let pad = 22.0;
    let (gx, gw) = (x + pad, w - 2.0 * pad);
    let cell = gw / 7.0;
    g.text(F::Bold, size::CAPTION, &MONTHS[mon as usize].to_uppercase(), gx + 2.0, y + 38.0, if gfx::noir() { color::WHITE } else { 0xffff3b30 }, Align::Left);
    let rows = ((first_wd + ndays + 6) / 7) as f32;
    let gy = y + 70.0;
    let rh = (y + h - 16.0 - (gy + 22.0)) / rows;
    // a month is a dense table: its letters and numbers are sized to the cells
    let fs = (rh * 0.55).min(18.0);
    for (k, d) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        g.text(F::Bold, fs, d, gx + cell * (k as f32 + 0.5), gy + 6.0, 0x80ffffff, Align::Center);
    }
    for day in 1..=ndays {
        let i = first_wd + day - 1;
        let (r, c) = ((i / 7) as f32, (i % 7) as f32);
        let (cx, cy) = (gx + cell * (c + 0.5), gy + 22.0 + rh * (r + 0.5));
        if day == today {
            g.circle(cx, cy, (rh * 0.5).min(cell * 0.5) - 1.0, color::WHITE);
            g.text(F::Bold, fs, &day.to_string(), cx, cy + fs * 0.36, color::BG, Align::Center);
        } else {
            let col = if c == 0.0 || c == 6.0 { 0x8cffffff } else { color::WHITE };
            g.text(F::Semi, fs, &day.to_string(), cx, cy + fs * 0.36, col, Align::Center);
        }
    }
}

/// One widget, drawn to fit the rect (used on Home and on the Widgets page).
pub fn draw_widget(g: &mut Gfx, app: &mut App, kind: &str, x: f32, y: f32, w: f32, h: f32) {
    let rr = wradius(w, h);
    let noir = gfx::noir();
    // Noir keeps colour only for warnings: everything else is white
    let c = |col: u32| if noir { color::WHITE } else { col };
    if apps::is_app(kind) {
        widget_bg(g, app, kind, x, y, w, h, rr);
        app.apps.tile(g, kind, x, y, w, h);
        return;
    }
    if kind == "clock" && noir {
        noir_clock(g, x, y, w, h, rr);
        return;
    }
    if kind == "clock" || kind == "world" {
        let (city, off) = if kind == "clock" { (local_city(), None) } else { (settings::zone_short(&app.cfg.world), zone_offset(&app.cfg.world)) };
        clock_face(g, x, y, w, h, &city, off, app.cfg.clock12);
        return;
    }
    if kind == "rounds" {
        let st = (app.stats.sd_free, app.stats.sd_total);
        app.apps.stock.rounds(g, st, x, y, w, h);
        return;
    }
    if kind == "analog" {
        analog_face(g, x, y, w, h);
        return;
    }
    widget_bg(g, app, kind, x, y, w, h, rr);
    let cx = x + w / 2.0;
    let st = app.stats.clone();
    match kind {
        "battery" => {
            let (pct, chg) = app.sys.battery();
            // small: only the ring, in the middle (no room for a name under it)
            let small = h < 200.0;
            let (bcy, br) = if small { (y + h * 0.5, h.min(w) * 0.34) } else { (y + h * 0.44, (h * 0.3).min(w * 0.3)) };
            g.arc(cx, bcy, br, 0.0, std::f32::consts::TAU, 12.0, color::FILL);
            let col = if pct <= 20 && !chg { 0xffff3b30 } else { c(0xff34c759) };
            g.arc(cx, bcy, br, -std::f32::consts::FRAC_PI_2, -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * pct.min(100) as f32 / 100.0, 12.0, col);
            g.text(F::Bold, size::TITLE3, &format!("{pct}%"), cx, bcy + 12.0, color::WHITE, Align::Center);
            if !small {
                g.text(F::Med, size::CAPTION, if chg { "Charging" } else { "Battery" }, cx, y + h - 18.0, color::TEXT2, Align::Center);
            }
        }
        "calendar" if w > h * 1.6 && !app.cfg.widget_colour => {
            {
                // medium: big date on the left, the month on the right
                let (wd_, d, _) = saranpod_ui::date();
                let lw = w * 0.38;
                g.text(F::Bold, size::CAPTION, &DAYS[wd_ as usize % 7].to_uppercase(), x + 26.0, y + 44.0, c(0xffff3b30), Align::Left);
                g.text(F::Bold, h * 0.42, &d.to_string(), x + 22.0, y + h * 0.62, color::WHITE, Align::Left);
                month_grid(g, x + lw - 10.0, y, w - lw + 10.0, h);
            }
        }
        "glass" => {
            // big Liquid Glass time, like the laptop's glass-text clock
            let t = saranpod_ui::clock();
            let size = (h * 0.42).min(w * 0.32);
            g.glass_text(F::Bold, size, &t, cx, y + h * 0.5 + size * 0.36, color::WHITE, Align::Center);
            let ap = saranpod_ui::ampm();
            if !ap.is_empty() {
                let tw = g.fonts.width(F::Bold, size, &t);
                g.text(F::Semi, size::CAPTION, ap, cx + tw / 2.0, y + 40.0, 0xb3ffffff, Align::Right);
            }
            let (wd_, d, mo) = saranpod_ui::date();
            let date = if w < 300.0 {
                format!("{} {} {}", &DAYS[wd_ as usize % 7][..3], d, &MONTHS[mo as usize % 12][..3])
            } else {
                format!("{}, {} {}", DAYS[wd_ as usize % 7], d, MONTHS[mo as usize % 12])
            };
            g.text(F::Semi, size::CAPTION, &date, cx, y + h - 26.0, 0xb3ffffff, Align::Center);
        }
        "calendar" if app.cfg.widget_colour => {
            // iOS: a white card, the day in red, the date in black
            g.pill(x, y, w, h, rr, color::WHITE);
            let (wd_, d, mo) = saranpod_ui::date();
            g.text(F::Bold, size::CAPTION, &DAYS[wd_ as usize % 7].to_uppercase(), cx, y + 44.0, 0xffff3b30, Align::Center);
            g.text(F::Bold, h * 0.5, &d.to_string(), cx, y + h * 0.74, 0xff111111, Align::Center);
            g.text(F::Med, size::CAPTION, MONTHS[mo as usize % 12], cx, y + h - 18.0, color::GRAY, Align::Center);
        }
        "calendar" => alive::calendar_face(g, x, y, w, h),
        "clock" => {
            let t = saranpod_ui::clock();
            let ap = saranpod_ui::ampm();
            let size = (h * 0.36).min(w * 0.26);
            let tw = g.fonts.width(F::Bold, size, &t) + if ap.is_empty() { 0.0 } else { 44.0 };
            g.text(F::Bold, size, &t, cx - tw / 2.0, y + h * 0.56, color::WHITE, Align::Left);
            if !ap.is_empty() {
                g.text(F::Semi, size::CAPTION, ap, cx + tw / 2.0, y + h * 0.56, 0xb3ffffff, Align::Right);
            }
            let (wd_, d, mo) = saranpod_ui::date();
            g.text(F::Med, size::CAPTION, &format!("{} {} {}", &DAYS[wd_ as usize % 7][..3], d, &MONTHS[mo as usize % 12][..3]), cx, y + h - 22.0, color::TEXT2, Align::Center);
        }
        "status" => {
            // everything at a glance: a row each for battery, Wi-Fi, sound and storage
            let (pct, chg) = app.sys.battery();
            let (_, name) = app.sys.audio_out();
            let wifi = app.sys.wifi();
            let free = if st.sd_total > 0.0 { format!("{} GB free", gb(st.sd_free)) } else { "No SD card".into() };
            let rows: [(&str, String, String, u32); 4] = [
                ("bolt", "Battery".into(), if chg { format!("{pct}% · charging") } else { format!("{pct}%") }, if pct <= 20 && !chg { 0xffff3b30 } else { c(0xff34c759) }),
                ("wifi", "Wi-Fi".into(), if wifi { if st.ssid.is_empty() { "Connected".into() } else { st.ssid.clone() } } else if saranpod_hw::load().wifi { "Not connected".into() } else { "Off".into() }, if wifi { c(color::BLUE) } else { color::FILL }),
                (app.sys.audio_icon(), "Sound".into(), name.clone(), c(0xff5e5ce6)),
                ("server", "Storage".into(), free, c(color::ORANGE)),
            ];
            let n = if h < 260.0 { 2 } else { 4 };
            let rh = (h - 28.0) / n as f32;
            for (i, (icon, label, val, col)) in rows.iter().take(n).enumerate() {
                let ry = y + 14.0 + rh * i as f32;
                let r = (rh * 0.3).min(22.0);
                let icx = x + 24.0 + r;
                g.circle(icx, ry + rh / 2.0, r, *col);
                g.glyph(icon, icx, ry + rh / 2.0, r * 1.1, if noir && *col != color::FILL { color::BLACK } else { color::WHITE });
                let tx = icx + r + 16.0;
                g.text(F::Med, size::CAPTION, label, tx, ry + rh / 2.0 - 4.0, color::TEXT2, Align::Left);
                let v = g.fit(F::Semi, size::CAPTION, val, x + w - 20.0 - tx);
                g.text(F::Semi, size::CAPTION, &v, tx, ry + rh / 2.0 + 20.0, color::WHITE, Align::Left);
            }
        }
        "storage" => {
            g.text(F::Semi, size::CAPTION, "Storage", x + 24.0, y + 40.0, color::WHITE, Align::Left);
            let (bx, bw) = (x + 24.0, w - 48.0);
            // one row per storage: name, "free of total", used bar
            let row = |g: &mut Gfx, yy: f32, label: &str, free: f64, total: f64, c: u32| {
                let val = if total > 0.0 { format!("{} GB free of {}", gb(free), gb(total)) } else { "Not found".into() };
                // side by side when there is room; else the name over its value
                let lw = g.fonts.width(F::Med, size::CAPTION, label) + 14.0;
                if lw + g.fonts.width(F::Semi, size::CAPTION, &val) <= bw {
                    g.text(F::Med, size::CAPTION, label, bx, yy, 0xb3ffffff, Align::Left);
                    g.text(F::Semi, size::CAPTION, &val, bx + bw, yy, color::WHITE, Align::Right);
                } else {
                    g.text(F::Med, size::CAPTION, label, bx, yy - 24.0, 0xb3ffffff, Align::Left);
                    let short = if total > 0.0 { format!("{} GB free", gb(free)) } else { val.clone() };
                    let v = g.fit(F::Semi, size::CAPTION, &short, bw);
                    g.text(F::Semi, size::CAPTION, &v, bx, yy, color::WHITE, Align::Left);
                }
                let used = if total > 0.0 { (1.0 - free / total) as f32 } else { 0.0 };
                g.pill(bx, yy + 10.0, bw, 7.0, 3.5, color::FILL);
                g.pill(bx, yy + 10.0, (bw * used.clamp(0.0, 1.0)).max(7.0), 7.0, 3.5, if used > 0.9 { color::ORANGE } else { c });
            };
            row(g, y + h * 0.42, "Internal", st.int_free, st.int_total, c(color::BLUE));
            row(g, y + h * 0.68, "SD card", st.sd_free, st.sd_total, c(color::GREEN));
        }
        "wifi" => {
            let on = app.sys.wifi();
            let r = (h * 0.17).min(36.0);
            let cy = y + h * 0.36;
            g.circle(cx, cy, r, if on { c(saranpod_ui::theme::accent()) } else { color::FILL });
            g.glyph("wifi", cx, cy, r * 0.95, if on && noir { color::BLACK } else { color::WHITE });
            g.text(F::Semi, size::CAPTION, if on { "Connected" } else { "Not connected" }, cx, y + h * 0.72, color::WHITE, Align::Center);
            let ip = if on && !st.ip.is_empty() { st.ip.clone() } else { "Wi-Fi".into() };
            g.text(F::Med, size::CAPTION, &ip, cx, y + h - 18.0, color::TEXT2, Align::Center);
        }
        _ => {
            // system
            g.text(F::Semi, size::CAPTION, "System", x + 24.0, y + 40.0, color::WHITE, Align::Left);
            let (bx, bw) = (x + 24.0, w - 48.0);
            let row = |g: &mut Gfx, yy: f32, label: &str, val: String, frac: f32, c: u32| {
                g.text(F::Med, size::CAPTION, label, bx, yy, 0xb3ffffff, Align::Left);
                g.text(F::Semi, size::CAPTION, &val, bx + bw, yy, color::WHITE, Align::Right);
                g.pill(bx, yy + 10.0, bw, 7.0, 3.5, color::FILL);
                g.pill(bx, yy + 10.0, (bw * frac.clamp(0.0, 1.0)).max(7.0), 7.0, 3.5, c);
            };
            row(g, y + h * 0.42, "Memory", format!("{:.0}%", st.mem_pct), st.mem_pct / 100.0, c(color::GREEN));
            row(g, y + h * 0.68, "Temperature", format!("{:.0}°C", st.temp), st.temp / 90.0, if st.temp > 70.0 { color::ORANGE } else { c(0xff64d2ff) });
            let (hh, mm) = (st.uptime / 3600, st.uptime / 60 % 60);
            g.text(F::Med, size::CAPTION, &format!("Up {hh}h {mm}m"), bx, y + h - 16.0, 0x80ffffff, Align::Left);
        }
    }
}

/// Clearing screen ghosting: the whole screen eases through white, red, green, blue and
/// black (slowly: no flashing), exercising every pixel, at full brightness.
fn draw_refresh(g: &mut Gfx, since: Instant) {
    const COLS: [[f32; 3]; 5] = [[1.0, 1.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]];
    let t = since.elapsed().as_secs_f32() / 4.0; // 4 s per colour
    let (i, f) = (t as usize % 5, t.fract());
    let (a, b) = (COLS[i], COLS[(i + 1) % 5]);
    let c: Vec<u32> = (0..3).map(|k| ((a[k] + (b[k] - a[k]) * f) * 255.0) as u32).collect();
    g.rect(0.0, 0.0, W as f32, H as f32, color::BLACK | c[0] << 16 | c[1] << 8 | c[2]);
    let left = REFRESH_SECS.saturating_sub(since.elapsed().as_secs());
    let lum = c[0] * 3 + c[1] * 6 + c[2];
    let ink = if lum > 1100 { 0x99000000 } else { color::TEXT2 };
    g.text(F::Semi, size::CAPTION, &format!("Clearing ghosting · {} min left · any button stops", left / 60 + 1), W as f32 / 2.0, H as f32 - 30.0, ink, Align::Center);
}

/// Noir clock: a black card with minute ticks around its edge, like a watch bezel, and a
/// big light time in the middle.
/// StandBy (like a phone on its stand at night): a big analog clock and this month on black;
/// while music plays, the StandBy Now Playing instead. Drawn once a second.
fn draw_standby(g: &mut Gfx, app: &mut App) {
    if app.music.song.is_some() && app.music.playing {
        let st = app.music.clone();
        let (badge, detail) = st.song.as_ref().map(|s| saranpod_ui::nowplaying::quality(s, None)).unwrap_or_default();
        let np = saranpod_ui::nowplaying::Np { st: &st, art: app.art.as_ref(), bg: app.art_bg.as_ref(), accent: app.theme.accent, badge, detail };
        let _ = saranpod_ui::nowplaying::draw(g, &app.sys, 13, &np);
        return;
    }
    let wp = wallpaper(app, None);
    let card = (app.stats.sd_free, app.stats.sd_total);
    saranpod_ui::standby::draw(g, wp.as_deref(), app.theme.accent, &mut |g, k, x, y, d| app.apps.stock.one_round(g, k, card, x, y, d));
}

fn noir_clock(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, rr: f32) {
    let _ = rr;
    saranpod_ui::design::widget_card(g, x, y, w, h);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    // ticks on a rounded square (a superellipse), pointing at the centre
    let (a, b) = (w / 2.0 - 14.0, h / 2.0 - 14.0);
    let n = 4.0f32;
    for i in 0..60 {
        let t = i as f32 / 60.0 * std::f32::consts::TAU;
        let (cs, sn) = (t.cos(), t.sin());
        let r = ((cs / a).abs().powf(n) + (sn / b).abs().powf(n)).powf(-1.0 / n);
        let major = i % 5 == 0;
        let len = if major { 12.0 } else { 7.0 };
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(cx + cs * r, cy + sn * r);
        pb.line_to(cx + cs * (r - len), cy + sn * (r - len));
        if let Some(p) = pb.finish() {
            let st = tiny_skia::Stroke { width: if major { 2.5 } else { 1.5 }, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
            g.px.stroke_path(&p, &gfx::paint(if major { 0xe6ffffff } else { 0x73ffffff }), &st, tiny_skia::Transform::identity(), None);
        }
    }
    let t = saranpod_ui::clock();
    let size = ((h - 60.0) * 0.62).min((w - 60.0) * 0.36);
    g.text(F::Med, size, &t, cx, cy + size * 0.36, color::WHITE, Align::Center);
    g.text(F::Semi, size::CAPTION, saranpod_ui::ampm(), cx, cy + size * 0.36 + 32.0, color::GRAY, Align::Center);
}

/// Widgets page: every widget (A puts it on / takes it off the Home screen).
/// Its settings live in Settings → Home Screen.
fn draw_widgets_page(g: &mut Gfx, app: &mut App, sel: usize) {
    let accent = app.theme.accent;
    let wp = wallpaper(app, None);
    wd::home_backdrop(g, wp.as_deref(), accent);
    // while the button hints show, they take the middle of the status bar
    if app.last_input.elapsed() > Duration::from_secs(HINTS_SECS) {
        wd::status(g, &app.sys, 48.0, W as f32 - 48.0);
    } else {
        wd::status_side(g, &app.sys, 48.0, W as f32 - 48.0);
    }
    page_dots(g, 0);
    // square cells, 4 a row, two rows on screen; the page scrolls a row at a time
    let slots = wslots(app.cfg.clocks);
    let rows = slots.last().map(|s| s.1 + 1).unwrap_or(1);
    if let Some(cur) = slots.iter().find(|s| s.0 == sel) {
        let r = cur.1;
        if r < app.wscroll {
            app.wscroll = r;
        } else if r > app.wscroll + 1 {
            app.wscroll = r - 1;
        }
    }
    app.wscroll = app.wscroll.min(rows.saturating_sub(2));
    // the same widget size, gap and margin as Home (saranpod_ui::design)
    use saranpod_ui::design::{self, MARGIN as m, WGAP as gap, WIDGET as cell};
    let top = 84.0;
    let mut glow: Option<(f32, f32, f32, f32)> = None;
    for &(i, r, c, span, half) in &slots {
        if r < app.wscroll || r > app.wscroll + 1 {
            continue;
        }
        let key = WIDGETS[i].0;
        let x = m + c as f32 * (cell + gap);
        let (hy, ch) = xs_part(cell, gap, half);
        let y = top + (r - app.wscroll) as f32 * (cell + gap) + hy;
        let cw = cell * span as f32 + gap * (span as f32 - 1.0);
        draw_widget(g, app, key, x, y, cw, ch);
        if sel == i {
            glow = Some((x, y, cw, ch));
        }
        if (app.cfg.layout == 1 && alive::on_home(&app.cfg, key)) || (app.cfg.layout != 1 && app.cfg.home.iter().any(|h| h == key)) {
            // small green check badge on the corner, like iOS selection
            let (bx, by) = (x + cw - 10.0, y + 10.0);
            g.circle(bx, by, 17.0, 0xff1c1c20);
            g.circle(bx, by, 14.0, 0xff34c759);
            g.glyph("check", bx, by, 16.0, color::WHITE); // drawn, not typed: most fonts have no tick
        }
    }
    if let Some((x, y, cw, ch)) = glow {
        focus_widget(g, WIDGETS[sel].0, x, y, cw, ch);
    }
    // scroll position: small dots on the right edge (only when there is more to see)
    if rows > 2 {
        for r in 0..rows - 1 {
            let on = r == app.wscroll;
            g.pill(design::CONTENT_R + 6.0, top + cell - 20.0 + r as f32 * 26.0, 6.0, if on { 20.0 } else { 6.0 }, 3.0, if on { 0xe6ffffff } else { 0x59ffffff });
        }
    }
    // the dock, like every screen: the green check shows what is on Home
    let on_home = WIDGETS.get(sel).map(|w| if app.cfg.layout == 1 { alive::on_home(&app.cfg, w.0) } else { app.cfg.home.iter().any(|h| h == w.0) }).unwrap_or(false);
    // no dock: what the buttons do here, at the top between the time and the status icons
    let a = if app.cfg.layout == 1 { if on_home { "On Home" } else { "Add to Home" } } else if on_home { "Remove" } else { "Add to Home" };
    let opens = WIDGETS.get(sel).is_some_and(|w| apps::is_app(w.0));
    // the hints show when you arrive or move, then step aside for the time and the widgets
    if !app.wmove && app.last_input.elapsed() > Duration::from_secs(HINTS_SECS) {
        return;
    }
    if app.wmove {
        wd::hints_center(g, 42.0, &[("←→", "Move"), ("A", "Put down")]);
    } else if app.cfg.layout == 1 && opens {
        wd::hints_center(g, 42.0, &[("A", "Open · hold to move"), ("Y", a), ("X", "Size")]);
    } else {
        wd::hints_center(g, 42.0, &[("A", &format!("{a} · hold to move")), ("X", "Size")]);
    }
}

// ---------------------------------------------------------------- Control Centre (iOS 27)

const CC_U: f32 = 120.0;
const CC_GAP: f32 = 24.0;

/// Control Centre tiles: (id, x, y, w, h) on a 6-column grid of 120 px units.
fn cc_items() -> Vec<(&'static str, f32, f32, f32, f32)> {
    // centred in the room left of the side rail
    let x0 = (W as f32 - (6.0 * CC_U + 5.0 * CC_GAP)) / 2.0;
    let y0 = 96.0;
    let col = |c: f32| x0 + c * (CC_U + CC_GAP);
    let big = 2.0 * CC_U + CC_GAP;
    let y1 = y0 + big + CC_GAP;
    vec![
        ("conn", col(0.0), y0, big, big),
        ("media", col(2.0), y0, big, big),
        ("bright", col(4.0), y0, CC_U, big),
        ("vol", col(5.0), y0, CC_U, big),
        ("audio", col(0.0), y1, big, CC_U),
        ("restart", col(2.0), y1, CC_U, CC_U),
        ("power", col(3.0), y1, CC_U, CC_U),
        ("sleep", col(4.0), y1, CC_U, CC_U),
        ("settings", col(5.0), y1, CC_U, CC_U),
        ("home", col(0.0), y1 + CC_U + 50.0, big, 88.0),
        ("torch", col(2.0), y1 + CC_U + 50.0, big, 88.0),
        ("notifs", col(4.0), y1 + CC_U + 50.0, big, 88.0),
    ]
}


fn homemode_on() -> bool {
    conf::get(conf::HOME_MODE, "on").as_deref() == Some("1")
}

/// Home mode on or off (saranpod-homemode reads the file; the other settings stay).
fn set_homemode(on: bool) {
    let t = std::fs::read_to_string(conf::settings(conf::HOME_MODE)).unwrap_or_default();
    let mut lines: Vec<String> = t.lines().filter(|l| !l.starts_with("on=")).map(String::from).collect();
    lines.insert(0, format!("on={}", on as u8));
    let _ = conf::write(conf::HOME_MODE, &(lines.join("\n") + "\n"));
}

/// Move focus to the nearest tile in a direction.
fn cc_move(sel: usize, dx: i32, dy: i32) -> Option<usize> {
    let r: Vec<Rect4> = cc_items().iter().map(|&(_, x, y, w, h)| (x, y, w, h)).collect();
    geo_move(&r, sel, dx, dy)
}

type Rect4 = (f32, f32, f32, f32);

/// Free D-pad movement: from rect `sel`, jump to the nearest rect in the pressed direction.
/// Rects that overlap along the other axis win (straight line first), then the closest.
fn geo_move(rects: &[Rect4], sel: usize, dx: i32, dy: i32) -> Option<usize> {
    let &(x, y, w, h) = rects.get(sel)?;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    rects
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != sel)
        .filter_map(|(i, &(x2, y2, w2, h2))| {
            let (ex, ey) = (x2 + w2 / 2.0 - cx, y2 + h2 / 2.0 - cy);
            // gap between the edges along the direction of travel
            let (main, gap, overlap, side) = if dx != 0 {
                let gap = if dx > 0 { x2 - (x + w) } else { x - (x2 + w2) };
                (ex * dx as f32, gap, (y2 < y + h && y2 + h2 > y), ey.abs())
            } else {
                let gap = if dy > 0 { y2 - (y + h) } else { y - (y2 + h2) };
                (ey * dy as f32, gap, (x2 < x + w && x2 + w2 > x), ex.abs())
            };
            (main > 4.0 && gap > -10.0).then_some((i, gap.max(0.0) + side * if overlap { 0.5 } else { 2.5 } + if overlap { 0.0 } else { 400.0 }))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Everything you can select on Home, in screen space: menu rows, the music card, dock icons.
fn home_targets(app: &App) -> Vec<(Zone, usize, Rect4)> {
    if app.cfg.layout == 1 {
        return alive::targets(app);
    }
    let (mx, my, mw, mh) = (32.0f32, 76.0f32, menu_w(app.cfg.tiles), home_h(app));
    let mut t: Vec<(Zone, usize, Rect4)> = menu_rects(&app.cfg, mh).iter().enumerate().filter(|(_, r)| r.2 > 0.0).map(|(i, &r)| (Zone::Menu, i, r)).collect();
    let (ux, uy) = (mx + mw + 20.0, my);
    let uh = music_h(app, mh);
    let uw = home_right(app) - ux;
    if uh > 0.0 {
        t.push((Zone::Music, 0, (ux, uy, uw, uh)));
    }
    for (k, r) in grid_rects(app).into_iter().enumerate() {
        t.push((Zone::Grid, k, r));
    }
    let pinned: Vec<&String> = app.cfg.home.iter().take(2).collect();
    if !pinned.is_empty() {
        let sy = uy + uh + 20.0;
        let sh = my + mh - sy;
        let n = pinned.len() as f32;
        let sw = (uw - 20.0 * (n - 1.0)) / n;
        for k in 0..pinned.len() {
            t.push((Zone::Pin, k, (ux + k as f32 * (sw + 20.0), sy, sw, sh)));
        }
    }
    let dock = if has_rail(app) { rail_layout(app).1 } else { dock_layout(&app.dock, app.cfg.dock_list().len()).2 };
    for (k, r) in dock.into_iter().enumerate() {
        t.push((Zone::Dock, k, r));
    }
    t
}

/// Widgets page targets in page space (unscrolled): the widget tiles.
fn widget_targets(clocks: bool) -> Vec<(usize, Rect4)> {
    use saranpod_ui::design::{MARGIN as m, WGAP as gap, WIDGET as cell};
    wslots(clocks)
        .iter()
        .map(|&(i, r, c, span, half)| {
            let (hy, ch) = xs_part(cell, gap, half);
            (i, (m + c as f32 * (cell + gap), r as f32 * (cell + gap) + hy, cell * span as f32 + gap * (span as f32 - 1.0), ch))
        })
        .collect()
}

/// An extra-small widget's part of its cell: (top offset, height); a whole cell for half 0.
fn xs_part(cell: f32, gap: f32, half: u8) -> (f32, f32) {
    let h = (cell - gap) / 2.0;
    match half {
        1 => (0.0, h),
        2 => (h + gap, h),
        _ => (0.0, cell),
    }
}

fn draw_cc(g: &mut Gfx, app: &mut App, sel: usize) {
    // frosted: blur whatever is behind, like iOS
    let noir = gfx::noir();
    if noir {
        // Noir: the screen behind fades nearly to black
        g.rect(0.0, 0.0, W as f32, H as f32, 0xfa000000);
    } else {
        g.frost_behind();
        g.rect(0.0, 0.0, W as f32, H as f32, 0x33000000);
    }
    let lit_c = if noir { color::WHITE } else { saranpod_ui::theme::accent() }; // the accent
    // a round switch: Noir draws on as solid white (dark icon), off as dark with a rim
    let switch = |g: &mut Gfx, cx: f32, cy: f32, r: f32, on: bool, off_fill: u32| -> u32 {
        if noir {
            g.circle(cx, cy, r, if on { color::WHITE } else { 0x1fffffff });
            if !on {
                g.ring(cx, cy, r - 0.75, 1.5, color::FILL);
            }
            if on { color::BLACK } else { color::WHITE }
        } else {
            g.circle(cx, cy, r, if on { lit_c } else { off_fill });
            color::WHITE
        }
    };
    let items = cc_items();
    let x0 = items[0].1;
    let x1 = items[3].1 + items[3].3;

    // header: only the battery, top right (the Wi-Fi name is in its tile)
    let wifi = app.sys.wifi();
    let st = app.stats.clone();
    let ssid = if wifi && !st.ssid.is_empty() { st.ssid.clone() } else { "Not connected".into() };
    let (pct, chg) = app.sys.battery();
    g.battery(x1 - 56.0, 52.0, pct, chg, color::WHITE);
    let (rk, rn) = app.sys.audio_out();
    // the Brick's own speaker is just "Speaker" here (the name fits; it's clearly this Brick)
    let rn = if rk == "speaker" { "Speaker".to_string() } else { rn };

    for (i, &(id, x, y, w, h)) in items.iter().enumerate() {
        let on = i == sel;
        let round = matches!(id, "restart" | "power" | "sleep" | "settings");
        let r = if round { w / 2.0 } else if id == "audio" || id == "bright" || id == "vol" { w.min(h) / 2.0 } else { 44.0 };
        if on {
            g.focus_card(x, y, w, h, r);
        }
        match id {
            "bright" | "vol" => {
                // tall iOS slider, fills from the bottom
                let v = if id == "vol" { app.sys.volume() as f32 / 20.0 } else { app.sys.brightness() as f32 / 10.0 };
                g.pill(x, y, w, h, r, if noir { 0x1fffffff } else { 0x40ffffff });
                if let Some(p) = gfx::rrect(x, y, w, h, r) {
                    let mut mask = tiny_skia::Mask::new(W, H).unwrap();
                    mask.fill_path(&p, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
                    let fh = h * v.clamp(0.0, 1.0);
                    if let Some(rc) = tiny_skia::Rect::from_xywh(x, y + h - fh, w, fh.max(1.0)) {
                        let _keep = saranpod_ui::mode::as_is(); // filled white in both modes
                        g.px.fill_rect(rc, &gfx::paint(0xf2ffffff), tiny_skia::Transform::identity(), Some(&mask));
                    }
                }
                if saranpod_ui::mode::light() {
                    g.ring_rrect(x, y, w, h, r, 1.5, color::FILL); // white on a light page needs an edge
                }
                let ic = if noir { (if id == "vol" { "speaker" } else { "sun" }, color::BLACK) } else if id == "vol" { ("speaker", lit_c) } else { ("sun", 0xffffb800) };
                g.glyph(ic.0, x + w / 2.0, y + h - 52.0, 40.0, if v > 0.2 { ic.1 } else { color::WHITE });
                if on {
                    g.text(F::Bold, size::CAPTION, &format!("{}%", (v * 100.0).round()), x + w / 2.0, y + 40.0, if v > 0.85 { color::BG } else { color::WHITE }, Align::Center);
                }
            }
            "conn" => {
                g.glass(x, y, w, h, r);
                // two rows, like the pills below: a round switch, its name, and its state
                let radio = saranpod_hw::load().wifi;
                let net = if wifi { ssid.as_str() } else if radio { "On" } else { "Off" };
                let rows = [("wifi", "Wi-Fi", net, radio), ("bluetooth", "Bluetooth", if st.bt_on { "On" } else { "Off" }, st.bt_on)];
                for (k, (glyph, name, sub, lit)) in rows.into_iter().enumerate() {
                    let cy = y + h * (0.27 + 0.46 * k as f32);
                    let cx = x + 58.0;
                    let fg = switch(g, cx, cy, 36.0, lit, 0x40ffffff);
                    g.glyph(glyph, cx, cy - if glyph == "wifi" { 3.0 } else { 0.0 }, 34.0, fg);
                    let room = w - 112.0 - 14.0;
                    g.text(F::Semi, size::CAPTION, name, x + 112.0, cy - 4.0, color::WHITE, Align::Left);
                    let sub = g.fit(F::Med, size::CAPTION, sub, room);
                    g.text(F::Med, size::CAPTION, &sub, x + 112.0, cy + 26.0, color::TEXT2, Align::Left);
                }
            }
            "media" => {
                g.glass(x, y, w, h, r);
                let ms = app.music.clone();
                let (ax, ay, asz) = (x + 24.0, y + 24.0, 96.0);
                match app.art.clone().filter(|_| ms.song.is_some()) {
                    Some(img) => g.image(&img, ax, ay, asz, asz, 16.0, 1.0),
                    None => {
                        g.pill(ax, ay, asz, asz, 16.0, color::FILL);
                        g.glyph("now", ax + asz / 2.0, ay + asz / 2.0, 44.0, color::TEXT2);
                    }
                }
                g.circle(x + w - 52.0, y + 52.0, 28.0, color::FILL);
                g.glyph(app.sys.audio_icon(), x + w - 52.0, y + 52.0, 28.0, if rk == "speaker" { color::WHITE } else { lit_c });
                let (t, a) = match &ms.song {
                    Some(sg) => (sg.title.clone(), sg.artist.clone()),
                    None => ("Not Playing".into(), String::new()),
                };
                let t = g.fit(F::Semi, size::CAPTION, &t, w - 48.0);
                g.text(F::Semi, size::CAPTION, &t, x + 24.0, y + 158.0, color::WHITE, Align::Left);
                let a = g.fit(F::Med, size::CAPTION, &a, w - 48.0);
                g.text(F::Med, size::CAPTION, &a, x + 24.0, y + 184.0, 0xb3ffffff, Align::Left);
                let cy = y + h - 38.0;
                let c = x + w / 2.0;
                g.skip(c - 70.0, cy, 26.0, 0xb3ffffff, false);
                if ms.playing {
                    g.pause(c, cy, 30.0, color::WHITE);
                } else {
                    g.play(c + 3.0, cy, 32.0, color::WHITE);
                }
                g.skip(c + 70.0, cy, 26.0, 0xb3ffffff, true);
            }
            "home" | "torch" | "notifs" => {
                // a pill: round switch with its glyph, a name and a line under it
                let (on, glyph, name, sub) = match id {
                    // Home mode: the Brick speaks the time and reminders at home
                    "home" => {
                        let on = homemode_on();
                        (on, "house", "Home mode", (if !on { "Off" } else if rk == "bluetooth" { "On · speaking" } else { "On · needs a speaker" }).to_string())
                    }
                    "torch" => (false, "sparkle", "Flashlight", "Off".to_string()),
                    _ => {
                        let n = saranpod_ui::notify::history().len();
                        // not a switch: never shown as "on", only the count
                        (false, "info", "Notifications", if n == 0 { "None".to_string() } else { format!("{n} recent") })
                    }
                };
                g.glass(x, y, w, h, r);
                let cy = y + h / 2.0;
                let fg = switch(g, x + 44.0, cy, 30.0, on, 0x40ffffff);
                g.glyph(glyph, x + 44.0, cy, 30.0, fg);
                g.text(F::Semi, size::CAPTION, name, x + 88.0, cy - 4.0, color::WHITE, Align::Left);
                let sub = g.fit(F::Med, size::CAPTION, &sub, w - 88.0 - 24.0);
                g.text(F::Med, size::CAPTION, &sub, x + 88.0, cy + 26.0, color::TEXT2, Align::Left);
            }
            "audio" => {
                g.glass(x, y, w, h, r);
                // the same shape as the Wi-Fi rows: circle at 58, words at 112
                let cy = y + h / 2.0;
                g.circle(x + 58.0, cy, 36.0, 0xf2ffffff);
                g.glyph(app.sys.audio_icon(), x + 58.0, cy, 34.0, if rk == "speaker" || noir { color::BG } else { 0xffff375f });
                let n = g.fit(F::Semi, size::CAPTION, &rn, w - 112.0 - 20.0);
                g.text(F::Semi, size::CAPTION, &n, x + 112.0, cy - 4.0, color::WHITE, Align::Left);
                g.text(F::Med, size::CAPTION, "Output", x + 112.0, cy + 26.0, color::TEXT2, Align::Left);
            }
            _ => {
                let confirm = app.cc_confirm.map(|(i, t)| i == sel && t.elapsed().as_secs() < 3).unwrap_or(false) && on;
                if confirm {
                    g.circle(x + w / 2.0, y + h / 2.0, w / 2.0, color::RED);
                } else if !noir {
                    // the same glass as every other control here
                    g.glass(x, y, w, h, w / 2.0);
                } else {
                    switch(g, x + w / 2.0, y + h / 2.0, w / 2.0, false, 0);
                }
                let gl = match id {
                    "restart" => "restart",
                    "power" => "power",
                    "sleep" => "moon",
                    _ => "gear",
                };
                g.glyph(gl, x + w / 2.0, y + h / 2.0, 46.0, color::WHITE);
                let label = match id {
                    "restart" => "Restart",
                    "power" => "Power Off",
                    "sleep" => "Screen Off",
                    _ => "Settings",
                };
                g.text(F::Med, size::CAPTION, label, x + w / 2.0, y + h + 26.0, 0xccffffff, Align::Center);
            }
        }
    }
    let id = items[sel].0;
    // "D-pad: move" is obvious and sat on the last row; only the sliders explain themselves
    let left: &[(&str, &str)] = if matches!(id, "bright" | "vol") { &[("↕", "Adjust")] } else { &[] };
    let a = match id {
        "bright" | "vol" => None,
        "restart" | "power" => Some("Press twice"),
        "media" => Some("Play / Pause"),
        "home" => Some(if homemode_on() { "Turn off" } else { "Turn on" }),
        _ => Some("Open"),
    };
    match a {
        Some(a) => wd::rail_hints_side(g, left, &[("B", "Close"), ("A", a)]),
        None => wd::rail_hints_side(g, left, &[("B", "Close")]),
    }
}

// ---------------------------------------------------------------- main

/// Test hook: button presses written to /tmp/saranpod_cmd (one per line: a b x y l1 r1
/// start select menu up down left right) are fed in as if pressed. /tmp is RAM only.
const TEST_PAD: u32 = 0x7e57;
/// A test's long hold of A, and a short A press handed back after its release.
const TEST_LONG: u32 = 0x7e58;
const A_REPLAY: u32 = 0x7e59;
static TEST_OPEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// What the widgets `shown` say now, as they say it (rounded): Home is drawn again when it is
/// different, and stays as it is when nothing is.
fn facts_now(app: &App, shown: &[String]) -> String {
    use std::fmt::Write;
    let (st, stock, mut f) = (&app.stats, &app.apps.stock, String::new());
    for k in shown {
        let _ = match k.as_str() {
            "system" | "status" => write!(f, "{:.0} {:.0} {} {} {}", st.mem_pct, st.temp, st.ip, st.ssid, st.bt_on),
            "storage" | "sd" => write!(f, "{:.1} {:.1}", st.sd_free, st.int_free),
            "alarm" | "clockapp" => write!(f, "{:?}", saranpod_hw::alarm::next()),
            "rounds" => write!(f, "{:.1} {:?}", st.sd_free, saranpod_hw::alarm::next()),
            "notes" => write!(f, "{:?}", stock.notes.list.first().map(|m| (m.created, &m.content))),
            "memos" => write!(f, "{:?}", app.apps.memos.list.first().map(|m| (m.created, &m.content))),
            _ => Ok(()),
        };
        f.push('|');
    }
    let w = &stock.weather;
    f + &format!("{:?}{}{:?}{:?}", app.sys.battery(), w.uv, w.now, w.days.first())
}

/// Search, with the library and the notes Notes has loaded.
fn new_spot(app: &App) -> spotlight::Spot {
    let notes = app.apps.stock.notes.list.iter().map(|m| m.content.clone()).collect();
    spotlight::Spot::new(library().into_iter().flat_map(|c| c.1).collect()).with_notes(notes)
}

/// How long A is held on Home before edit mode starts.
const HOLD_MS: u64 = 500;

/// Paks made with the usual toolkit take their colours from one shared settings file. In light
/// mode it gets light ones; the colours it had are kept aside and come back in dark mode.
/// The paks themselves are never changed.
pub fn pak_colours() {
    const FILE: &str = "/mnt/UDISK/userdata/shared/minuisettings.txt";
    // main, accent, second accent, list text, selected text, hints, background
    let (ink, page) = (color::ON_SELECTED, saranpod_ui::mode::flip(color::BG));
    let day = [ink, ink, saranpod_ui::mode::flip(color::RAISED), ink, color::WHITE, color::PRESSED, page].map(|c| format!("0x{:06X}FF", c & color::RGB));
    let Ok(now) = std::fs::read_to_string(FILE) else { return };
    let n = |l: &str| l.strip_prefix("color").and_then(|r| r.split_once('=')).and_then(|(k, _)| k.parse::<usize>().ok()).filter(|k| (1..=7).contains(k));
    let kept = saranpod_ui::conf::state("pak-colours");
    let old = std::fs::read_to_string(&kept).ok();
    let light = saranpod_ui::mode::light();
    let new: String = match (light, &old) {
        (true, None) => {
            let mine: String = now.lines().filter(|l| n(l).is_some()).map(|l| format!("{l}\n")).collect();
            if mine.is_empty() || std::fs::write(&kept, mine).is_err() {
                return;
            }
            now.lines().map(|l| n(l).map(|k| format!("color{k}={}\n", day[k - 1])).unwrap_or_else(|| format!("{l}\n"))).collect()
        }
        (false, Some(old)) => now.lines().map(|l| n(l).and_then(|k| old.lines().find(|o| n(o) == Some(k))).map(|o| format!("{o}\n")).unwrap_or_else(|| format!("{l}\n"))).collect(),
        _ => return,
    };
    let tmp = format!("{FILE}.new");
    if std::fs::write(&tmp, new).is_ok() && std::fs::rename(&tmp, FILE).is_ok() && !light {
        let _ = std::fs::remove_file(kept);
    }
}

/// Album Alive with nothing over it (edit mode works only there).
fn on_home(app: &App) -> bool {
    app.cfg.layout == 1 && !app.now && app.set.is_none() && app.widgets.is_none() && app.lib.is_none() && app.stack.is_empty() && app.cc.is_none() && app.apps.open.is_none() && app.spot.is_none() && app.apps.watcher.as_ref().and_then(|w| w.alert()).is_none()
}

/// A keyboard is up: the d-pad, and B (`del`), repeat while held.
fn typing(app: &App, del: bool) -> bool {
    app.set.as_ref().is_some_and(|s| s.typing()) || app.spot.as_ref().is_some_and(|s| s.typing(del)) || app.apps.typing(del)
}

/// The Widgets page with nothing over it.
fn on_widgets(app: &App) -> bool {
    app.widgets.is_some_and(|s| s < NW) && !app.now && app.set.is_none() && app.cc.is_none() && app.apps.open.is_none() && app.spot.is_none() && app.apps.watcher.as_ref().and_then(|w| w.alert()).is_none()
}

/// Move the selected widget earlier (-1) or later (1) on the Widgets page.
fn move_on_widgets(app: &App, d: i32) {
    let Some(sel) = app.widgets.filter(|s| *s < NW) else { return };
    let mut lay = wlayout();
    let Some(i) = lay.iter().position(|e| e.0 == WIDGETS[sel].0) else { return };
    let j = i as i32 + d;
    if (0..lay.len() as i32).contains(&j) {
        lay.swap(i, j as usize);
        wlayout_save(&lay);
    }
}

/// L1 (-1) and R1 (1) on Home's pages: the song before or after while music plays; otherwise
/// the page before or after: Widgets, Home's pages, App Library.
fn shoulder(app: &mut App, d: i32) {
    if app.music.playing || app.cfg.layout != 1 {
        media::send(if d < 0 { "prev" } else { "next" });
    } else if app.widgets.is_some() {
        if d > 0 {
            app.widgets = None;
            app.cfg.page = 0;
        }
    } else if app.lib.is_some() {
        if d < 0 {
            app.lib = None;
            to_last_page(app);
        }
    } else if !alive::turn_page(app, d) {
        if d < 0 {
            app.widgets = Some(wslots(app.cfg.clocks)[0].0);
        } else {
            app.act(Act::Apps);
        }
    }
}

/// From the App Library back to Home: the page next to it, the last.
fn to_last_page(app: &mut App) {
    let last = if app.cfg.layout == 1 { app.cfg.home_more.len() } else { 0 };
    if app.cfg.layout == 1 && app.cfg.page == last {
        return; // still the page you left: what you were on stays selected
    }
    app.cfg.page = last;
    app.zone = if app.cfg.page > 0 { Zone::Grid } else { Zone::Music };
    app.grid_sel = 0;
}

/// Edit mode: the apps as Home shows them become the saved list, to move and change.
fn start_edit(app: &mut App) {
    {
        let page = std::mem::take(&mut app.cfg.page); // (page 1's, whichever page you are on)
        app.cfg.home_apps = alive::apps(&app.cfg);
        app.cfg.page = page;
    }
    app.home_edit = true;
    app.carry = None;
    app.wcarry = false;
}

/// A button in edit mode. Settings can move, but never leaves page 1.
fn edit_button(app: &mut App, b: u8) {
    let on = alive::page_apps(&mut app.cfg).get(app.grid_sel).filter(|_| app.zone == Zone::Grid).cloned();
    let movable = on.as_ref().is_some_and(|a| a != alive::GAP);
    match b {
        B_B | B_MENU => {
            if app.wcarry {
                app.wcarry = false;
            } else if app.carry.take().is_none() {
                app.home_edit = false;
            }
            app.cfg.save();
        }
        B_A if app.carry.is_some() => {
            app.carry = None;
            app.cfg.save();
        }
        B_A if movable => alive::pick_up(app),
        // widgets: A picks one up (the d-pad moves it, A or B puts it down), X small ↔ big,
        // Y the next widget for this place, START takes it away (Music stays)
        B_A if app.wcarry => app.wcarry = false,
        B_A if matches!(app.zone, Zone::Pin | Zone::Music) => app.wcarry = true,
        B_X if matches!(app.zone, Zone::Pin | Zone::Music) => {
            let t = match alive::resize_widget(app) {
                Some(true) => "Big",
                Some(false) => "Small",
                None => "No room to make it big here",
            };
            app.cfg.save();
            app.toast(t);
        }
        B_Y if app.zone == Zone::Pin => {
            if let Some(k) = alive::next_widget(app) {
                app.cfg.save();
                app.toast(&alive::widget_name(k));
            }
        }
        B_START if app.zone == Zone::Pin => {
            app.wcarry = false;
            if let Some(k) = alive::remove_widget(app) {
                app.cfg.save();
                app.toast(&format!("{} removed · still on the Widgets page", alive::widget_name(&k)));
            }
        }
        B_START if app.zone == Zone::Music => app.toast("Music stays on Home: move it anywhere"),
        B_Y if app.zone == Zone::Music => app.toast("Music stays Music: move it or make it big"),
        B_A => {}
        B_X if app.carry.is_none() && on.as_deref() == Some("app:settings") => app.toast("Settings always stays on Home"),
        B_X if movable && app.carry.is_none() => {
            let gone = alive::remove_app(app, app.grid_sel);
            app.cfg.save();
            let after = if stock::round_of(&gone).is_some() { "Y brings it back" } else { "still in App Library" };
            app.toast(&format!("{} removed · {after}", dock_name(&gone)));
        }
        B_Y if app.carry.is_none() => {
            // the rounds first, then every app
            let mut cats = library();
            cats.insert(0, ("Rounds".into(), stock::ROUNDS.iter().map(|r| (r.1.to_string(), format!("round:{}", r.0))).collect()));
            app.lib = Some(Lib { cats, sel: 0, open: None, menu: None, add: true });
        }
        B_SELECT => app.cc = Some(0),
        _ => {}
    }
}

/// While an app is carried: it goes where focus went. Returns true if it moved.
fn carry_follow(app: &mut App) -> bool {
    let Some(c) = app.carry else { return false };
    if app.zone != Zone::Grid {
        app.zone = Zone::Grid;
        app.grid_sel = c;
        return true;
    }
    if app.grid_sel == c {
        return false;
    }
    alive::carry_to(app, app.grid_sel);
    true
}

fn test_input() -> Vec<Event> {
    use sdl2::joystick::HatState;
    let Ok(t) = std::fs::read_to_string("/tmp/saranpod_cmd") else { return vec![] };
    let _ = std::fs::remove_file("/tmp/saranpod_cmd");
    // "open:<app>" opens one of Saran's apps directly (tests)
    if let Some(k) = t.split_whitespace().find_map(|w| w.strip_prefix("open:")) {
        *TEST_OPEN.lock().unwrap() = Some(k.to_string());
    }
    if let Some(q) = t.split_whitespace().find_map(|w| w.strip_prefix("spot:")) {
        *TEST_OPEN.lock().unwrap() = Some(format!("spot:{q}"));
    }
    // which = TEST_PAD marks these as test presses: they can never answer Claude's questions
    let btn = |b: u8| Event::JoyButtonDown { timestamp: 0, which: TEST_PAD, button_idx: b };
    let hat = |h: HatState| Event::JoyHatMotion { timestamp: 0, which: 0, hat_idx: 0, state: h };
    t.split_whitespace()
        .filter_map(|w| {
            Some(match w {
                "a" => btn(B_A),
                // a long hold of A (tests can't hold): Home's edit mode
                "holdselect" => Event::JoyButtonDown { timestamp: 0, which: TEST_LONG, button_idx: B_SELECT },
                "longa" => Event::JoyButtonDown { timestamp: 0, which: TEST_LONG, button_idx: B_A },
                "b" => btn(B_B),
                "x" => btn(B_X),
                "y" => btn(B_Y),
                "l1" => btn(B_L1),
                "r1" => btn(B_R1),
                "start" => btn(B_START),
                "select" => btn(B_SELECT),
                "menu" => btn(B_MENU),
                "led1" => btn(B_LED1),
                "led2" => btn(B_LED2),
                "up" => hat(HatState::Up),
                "down" => hat(HatState::Down),
                "left" => hat(HatState::Left),
                "right" => hat(HatState::Right),
                "power" => Event::KeyDown { timestamp: 0, window_id: 0, keycode: None, scancode: Some(sdl2::keyboard::Scancode::Power), keymod: sdl2::keyboard::Mod::NOMOD, repeat: false },
                _ => return None,
            })
        })
        // a test press is a tap: release the d-pad straight away, or the list keeps repeating
        .flat_map(|e| {
            let tap = matches!(e, Event::JoyHatMotion { .. });
            std::iter::once(e).chain(tap.then(|| hat(HatState::Centered)))
        })
        .collect()
}

/// Where you are, so coming back from an app puts the highlight on it again.
fn write_resume(app: &mut App) {
    let z = match app.zone {
        Zone::Menu => "menu",
        Zone::Music => "music",
        Zone::Dock => "dock",
        Zone::Pin => "pin",
        Zone::Grid => "grid",
    };
    let lib = match &app.lib {
        Some(l) => match l.open {
            Some((c, a)) => format!("lib={c},{a}\n"),
            None => format!("lib={},\n", l.sel),
        },
        None => String::new(),
    };
    // a game opened from its console's list: back to that list, on that game
    let game = app.stack.last().and_then(|s| match s.items.get(s.st.sel)? {
        Item::Rom(on) if s.items.iter().all(|i| matches!(i, Item::Rom(r) if r.system == on.system)) => Some(format!("game={},{}\n", s.st.sel, on.system)),
        _ => None,
    }).unwrap_or_default();
    // a video opened from Gallery: back to it
    let game = if app.apps.open == Some("gallery") { format!("app=gallery\ngallery={}\n", app.apps.stock.gallery.place()) } else { game };
    app.apps.stock.clock_keep();
    let _ = std::fs::write("/tmp/saranpod_resume", format!("{game}zone={z}\nhpage={}\nmenu={}\ndock={}\ngrid={}\npin={}\n{lib}", app.cfg.page, app.menu_sel, app.dock_sel, app.grid_sel, app.pin_sel));
}

/// The app of Home's on the screen stays open behind it, as a card among the open apps.
fn leave_app(app: &mut App, px: &[u8]) {
    if !app.apps.leave(px) {
        app.apps.open = None;
    }
    if let Some(at) = app.set.take().and_then(|s| s.place()) {
        switcher::keep(switcher::SETTINGS, px, &at);
    }
}

/// Control Centre is put away: back to the app it came over, if there was one.
fn close_cc(app: &mut App) {
    app.cc = None;
    if let Some(cmd) = app.cc_app.take() {
        app.launch(cmd, false);
    }
}

/// What a button pressed in an app (a light button, Select held, Menu twice) asks Home to open.
fn go_led(app: &mut App, v: &str) {
    match v.parse::<usize>().unwrap_or(9) {
        0 => app.switcher = Some(switcher::Switcher::open(app)),
        1 => app.zone = Zone::Music,
        2 => {
            app.cc = Some(0);
            app.cc_app = switcher::just_left();
        }
        4 => app.zone = Zone::Menu,
        _ => {}
    }
}

fn main() {
    saranpod_ui::init_log("SaranPod");
    saranpod_ui::sys::boost_reset_stale();
    log("Saran home screen starting");
    store::move_old_apps();
    let sys = saranpod_ui::sys::Sys::new();
    // an app may have left the screen dark (some apps turn the backlight off for their
    // screen-off mode and can quit that way): Home always starts lit
    sys.backlight(true);
    // an app may also have left the CPU pinned at full speed (many paks set "performance"
    // in their launch script): Home puts the normal, battery-friendly policy back
    sysd(&["cpu", "auto"]);
    let cfg = Cfg::load();
    let theme = Theme::load(cfg.follow_theme);
    saranpod_ui::set_12h(cfg.clock12);
    // the Cuscon icon pack isn't in the package: fetched once, in the background
    cuscon::start();
    // a fresh Brick is on China time: set the real time zone once
    firstrun::start();
    // accounts: everything in private/, and no Navidrome password kept
    saranpod_ui::conf::move_private();
    if saranpod_ui::lock::forgotten() {
        log("passcode forgotten: it and the accounts are gone");
    }
    settings::nd_upgrade();
    behind::start();

    // back from a game or another app that Home made room for: its last picture, still on the
    // screen, shrinks into its icon (nothing of the kind at start-up)
    let left = std::path::Path::new("/tmp/saranpod_resume").exists().then(saranpod_hw::fb::picture).flatten();

    let sdl = sdl2::init().expect("sdl");
    let video = sdl.video().expect("video");
    let joy = sdl.joystick().expect("joystick");
    let _sticks: Vec<_> = (0..joy.num_joysticks().unwrap_or(0)).filter_map(|i| joy.open(i).ok()).collect();
    let win = video.window("SaranPod", W, H).fullscreen_desktop().build().expect("window");
    if let Some(p) = &left {
        saranpod_hw::fb::put(p); // (the window cleared it: no black blink)
    }
    let mut canvas = win.into_canvas().accelerated().present_vsync().build().expect("canvas");
    if let Some(p) = &left {
        saranpod_hw::fb::put(p);
    }
    log(&format!("renderer: {}", canvas.info().name));
    let tc = canvas.texture_creator();
    let mut tex = tc.create_texture_streaming(PixelFormatEnum::ABGR8888, W, H).expect("texture");
    let mut mover = anim::Anim::new(&tc);
    if let (Some(p), Some(m)) = (left, mover.as_mut()) {
        // shown until Home's first picture is ready, not a black screen
        if tex.update(None, &p, (W * 4) as usize).is_ok() {
            canvas.copy(&tex, None, None).ok();
            canvas.present();
            // (the wallpaper home.sh put there isn't an app: Home just comes in on it)
            if std::fs::remove_file(saranpod_hw::fb::WALL).is_ok() { m.from_wall() } else { m.from_app(true) }
        }
    }
    let (home_up, mut update_told) = (Instant::now(), false);
    let mut stood: Option<(usize, Vec<(String, alive::Part)>)> = None; // edit mode: the page, and where things were
    let sdl_events = sdl.event().expect("events");
    let font_dir = std::env::var("SARANPOD_FONTS").unwrap_or_else(|_| "res/fonts".into());
    let mut g = Gfx::new(gfx::Fonts::load(&font_dir));

    // remember where we were (restored after an app / game / Music returns)
    let resume = std::fs::read_to_string("/tmp/saranpod_resume").unwrap_or_default();
    // a light button's "led" line is used once
    if resume.contains("led=") {
        let _ = std::fs::write("/tmp/saranpod_resume", resume.lines().filter(|l| !l.starts_with("led=")).map(|l| format!("{l}\n")).collect::<String>());
    }
    let mut app = App {
        sys,
        theme,
        cfg,
        stack: vec![],
        lib: None,
        set: None,
        switcher: None,
        font_reload: false,
        widgets: None,
        stats: Stats::read(),
        zone: Zone::Menu,
        menu_sel: 0,
        grid_sel: 0,
        dock_sel: 0,
        pin_sel: 0,
        apps: apps::Apps::new(),
        dock: dock_apps(),
        music: State::default(),
        music_app: String::new(),
        music_saran: true,
        art_path: String::new(),
        art: None,
        art_bg: None,
        cc: None,
        cc_confirm: None,
        power_confirm: None,
        sleep_req: false,
        standby: false,
        last_move: None,
        pad: None,
        standby_since: Instant::now(),
        refresh: None,
        set_close: false,
        led_pending: None,
        last_input: Instant::now(),
        wscroll: 0,
        now: false,
        np_style: saranpod_ui::nowplaying::load().0,
        npui: saranpod_ui::nowplaying::NpUi::new(),
        widget_style: saranpod_ui::nowplaying::load().1,
        toast: None,
        quit: false,
        pre_music: None,
        home_partial: false,
        opening: None,
        spot: None,
        home_edit: false,
        carry: None,
        carry_base: vec![],
        facts: String::new(),
        wcarry: false,
        a_down: None,
        wmove: false,
        replay: Vec::new(),
        want_switcher: false,
        select_down: None,
        cc_app: None,
        cc_return: None,
    };
    for l in resume.lines() {
        match l.split_once('=') {
            Some(("zone", "music")) => app.zone = Zone::Music,
            Some(("zone", "pin")) => app.zone = Zone::Pin,
            Some(("zone", "grid")) => app.zone = Zone::Grid,
            Some(("app", v)) => app.apps.open(v),
            Some(("gallery", v)) => app.apps.stock.gallery.back_to(v),
            Some(("zone", "dock")) if !app.cfg.dock_list().is_empty() => app.zone = Zone::Dock,
            Some(("menu", v)) => app.menu_sel = v.parse().unwrap_or(0).min(if app.cfg.tiles { MENU.len() - 1 } else { 3 }),
            Some(("dock", v)) => app.dock_sel = v.parse().unwrap_or(0).min(app.cfg.dock_list().len().saturating_sub(1)),
            Some(("hpage", v)) => app.cfg.page = v.parse().unwrap_or(0).min(app.cfg.home_more.len()),
            Some(("grid", v)) => app.grid_sel = v.parse::<usize>().unwrap_or(0).min(alive::apps(&app.cfg).len().max(app.cfg.pins.len()).saturating_sub(1)),
            Some(("pin", v)) => app.pin_sel = v.parse().unwrap_or(0),
            Some(("page", "widgets")) => app.widgets = Some(wslots(app.cfg.clocks)[0].0),
            Some(("wsel", v)) => app.widgets = v.parse().ok(),
            Some(("cc", "1")) => app.cc = Some(0),
            // open Settings on a section (testing and screen tours: "settings=Sound")
            Some(("settings", v)) => app.set = Some(settings::SetUi::at(v)),
            // a light button pressed in an app (sysd closed it): open what it asks for
            Some(("led", v)) => go_led(&mut app, v),
            Some(("game", v)) => {
                if let Some((sel, system)) = v.split_once(',') {
                    app.open_console(system, &console_name(system), "‹ Home");
                    if let Some(s) = app.stack.last_mut() {
                        s.st.sel = sel.parse().unwrap_or(0).min(s.items.len().saturating_sub(1));
                    }
                }
            }
            Some(("lib", v)) => {
                // came back from an app opened in the App Library: return there
                let mut it = v.split(',').map(|x| x.parse::<usize>().ok());
                let (cat, a) = (it.next().flatten(), it.next().flatten());
                app.act(Act::Apps);
                if let (Some(lib), Some(cat)) = (app.lib.as_mut(), cat) {
                    if cat < lib.cats.len() {
                        lib.sel = cat;
                        if let Some(a) = a.filter(|&a| a < lib.cats[cat].1.len()) {
                            lib.open = Some((cat, a));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let mut events = sdl.event_pump().unwrap();
    let mut screen_on = true;
    DEV_HUD.store(std::path::Path::new(&saranpod_ui::conf::settings("dev-hud")).exists(), std::sync::atomic::Ordering::Relaxed);
    let mut hud_ms = 0f32;
    let mut off_since: Option<Instant> = None; // the screen went off at
    let mut rings: Option<(saranpod_ui::alarm::What, Instant)> = None; // an alarm or the timer rings, since when
    let mut woke_at: Option<Instant> = None; // back from deep sleep (the waking press is not a toggle)
    let mut held: Option<(i32, Instant, Instant)> = None;
    // the d-pad or B held on a keyboard: (that press, since when, last repeat)
    let mut key_held: Option<(Event, Instant, Instant)> = None;
    let mut last_draw = Instant::now() - Duration::from_secs(10);
    let mut sheet_was = (false, None); // Control Centre and the app open, last time
    let mut under_at = Instant::now() - Duration::from_secs(10); // when the screen under a sheet was last drawn
    let mut island = saranpod_ui::island::Island::default();
    let mut dynamic = saranpod_ui::notify::Dyn::default();
    let mut island_was = false;
    let mut torch_was = false; // the Flashlight was open last frame
    // the battery watcher: (last checked, charging, the lowest warning given)
    let mut batt_watch: (Instant, Option<bool>, u32) = (Instant::now(), None, 100);
    let mut last_poll = Instant::now() - Duration::from_secs(10);
    let mut last_stats = Instant::now();
    let mut dirty = true;
    let mut prof = (false, 0u32, 0f32, 0f32); // (on, frames, draw ms, total ms)
    let mut prof_check = Instant::now();
    let mut fast = true; // something was animating last time round
    let mut prof_by: std::collections::HashMap<&'static str, (u32, f32, f32, f32)> = Default::default();
    let mut home_minute = 0u64; // the minute of the last full Home draw
    let (mut facts_at, mut facts_page) = (Instant::now() - Duration::from_secs(10), usize::MAX); // the widgets' facts last looked at
    let mut pass_start = std::time::Instant::now(); // when the last pass began handling
    'run: loop {
        let busy = pass_start.elapsed(); // that pass's handling and drawing, no waiting
        let mut moves: Vec<i32> = vec![];
        // 60 wake-ups a second only while something moves; otherwise a button press
        // wakes us at once and timed redraws (clock, progress) can wait up to 100 ms
        // a press wakes us at once (input_wait); the timeout only paces timed checks
        // (music every 400 ms, the clock each minute)
        let wait = if !screen_on { 400 } else if fast || held.is_some() || key_held.is_some() { 16 } else { 400 };
        // SDL 2.30 can't sleep while a game controller is open: its wait checks every
        // millisecond (~10% CPU doing nothing). So sleep on the input devices ourselves,
        // then let SDL read what came.
        saranpod_ui::sys::input_wait(wait);
        let evs: Vec<Event> = events.poll_iter().collect();
        let mut evs = saranpod_ui::fresh_input(evs, busy);
        pass_start = std::time::Instant::now();
        evs.extend(test_input());
        if let Some(cmd) = app.apps.launch.take().or_else(|| app.apps.stock.gallery.play.take()) {
            // music keeps playing: the coach talks over it
            let _ = std::fs::write("/tmp/next", cmd);
            app.quit = true;
        }
        if let Some(sp) = app.spot.as_mut() {
            if sp.tick() {
                dirty = true;
            }
        }
        if let Some(k) = TEST_OPEN.lock().unwrap().take() {
            if k == "spotlight" {
                app.spot = Some(new_spot(&app));
            } else if let Some(q) = k.strip_prefix("spot:") {
                if app.spot.is_none() {
                    app.spot = Some(new_spot(&app));
                }
                let sp = app.spot.as_mut().unwrap();
                sp.set_query(&q.replace('_', " "));
            } else if let Some(id) = k.strip_prefix("store:") {
                // a Store app, started the way the App Library starts it (jailed)
                app.launch_pak(&format!("{STORE_APPS}/{id}/launch.sh"));
            } else if k == "library" {
                app.lib = Some(Lib { cats: library(), sel: 0, open: None, menu: None, add: false });
            } else {
                app.apps.open(&k);
            }
            app.last_input = Instant::now();
            dirty = true;
        }
        // a short A press on Home comes back here once it is let go
        let mut evs = evs;
        evs.extend(std::mem::take(&mut app.replay));
        for e in &evs {
            match e {
                Event::JoyHatMotion { state, .. } => {
                    let now = Instant::now();
                    key_held = (*state != sdl2::joystick::HatState::Centered && typing(&app, false)).then(|| (Event::JoyHatMotion { timestamp: 0, which: A_REPLAY, hat_idx: 0, state: *state }, now, now));
                }
                Event::JoyButtonDown { button_idx, which, .. } => {
                    let now = Instant::now();
                    key_held = (*button_idx == B_B && *which != TEST_PAD && typing(&app, true)).then(|| (Event::JoyButtonDown { timestamp: 0, which: A_REPLAY, button_idx: B_B }, now, now));
                }
                Event::JoyButtonUp { button_idx: B_B, .. } => key_held = None,
                _ => {}
            }
        }
        if let Some((e, since, last)) = key_held.as_mut() {
            if !typing(&app, matches!(e, Event::JoyButtonDown { .. })) {
                key_held = None;
            } else if since.elapsed() > Duration::from_millis(350) && last.elapsed() > Duration::from_millis(70) {
                *last = Instant::now();
                evs.push(e.clone());
                dirty = true;
            }
        }
        // A held long enough on Home: edit mode, like a long press on iPhone
        if app.want_switcher && !dirty {
            app.want_switcher = false;
            leave_app(&mut app, g.px.data());
            app.led_button(0);
            dirty = true;
        }
        if app.select_down.is_some_and(|t| t.elapsed() >= saranpod_hw::bus::HOLD_SELECT) {
            app.select_down = None;
            if app.cc.is_none() {
                app.cc = Some(0);
                dirty = true;
            }
        }
        // (left another way than back: its app is just one of the open ones)
        if app.cc.is_none() && app.cc_return.is_none() {
            app.cc_app = None;
        }
        if app.a_down.is_some_and(|t| t.elapsed() >= Duration::from_millis(HOLD_MS)) {
            app.a_down = None;
            if app.widgets.is_some() {
                app.wmove = true;
            } else {
                start_edit(&mut app);
            }
            dirty = true;
        }
        if alive::settle(&mut app) || app.carry.is_some() && carry_follow(&mut app) {
            dirty = true;
        }
        // Menu goes to Music, and that is on another page: to the first one
        if app.cfg.page > 0 && app.zone != Zone::Grid && !alive::targets(&app).iter().any(|t| t.0 == app.zone) {
            app.cfg.page = 0;
            dirty = true;
        }
        // something is always selected on Home (Menu, or a widget taken away, left nothing)
        if app.cfg.layout == 1 {
            let t = alive::targets(&app);
            if !t.iter().any(|x| alive::focused(&app, x.0, x.1)) {
                if let Some(&(z, i, _)) = t.first() {
                    app.focus_home(z, i);
                    dirty = true;
                }
            }
        }
        // an alarm or the timer rings (sysd makes the sound): over everything, even asleep
        let what = saranpod_ui::alarm::ringing();
        if what != rings.as_ref().map(|r| r.0.clone()) {
            dirty = true;
            if what.is_some() && !screen_on {
                screen_on = true;
                app.sys.backlight(true);
            }
            if what.is_some() && std::mem::take(&mut app.standby) {
                app.sys.backlight(true);
            }
            rings = what.map(|w| (w, Instant::now()));
        }
        if rings.is_some() {
            (app.last_input, held, key_held, app.a_down, app.select_down) = (Instant::now(), None, None, None, None);
        }
        // the lock screen: the code is needed and nothing has asked for it yet
        if owner::ask_if_locked(&mut app) {
            (held, key_held) = (None, None);
            dirty = true;
        }
        dirty |= owner::tick(&mut app);
        for e in evs {
            if let Some((_, since)) = rings.as_ref().filter(|_| screen_on) {
                use saranpod_ui::alarm;
                let press = match e {
                    Event::JoyButtonDown { button_idx, .. } => Some(button_idx == B_A),
                    Event::KeyDown { scancode: Some(Scancode::Power), repeat: false, .. } => Some(false),
                    _ => None,
                };
                // (not a press that was meant for the game this came over)
                if let Some(stop) = press.filter(|_| since.elapsed() > Duration::from_millis(800)) {
                    if stop {
                        alarm::stop();
                    } else {
                        alarm::snooze();
                        if saranpod_ui::alarm::next().is_some() && matches!(rings, Some((alarm::What::Alarm(_), _))) {
                            app.toast(&format!("Snoozed for {} minutes", alarm::SNOOZE_MIN));
                        }
                    }
                    rings = None;
                    dirty = true;
                }
                if !matches!(e, Event::Quit { .. }) {
                    continue;
                }
            }
            if screen_on && !app.standby && app.pad.is_some() && owner::event(&mut app, &e) {
                app.last_input = Instant::now();
                dirty = true;
                continue;
            }
            if PROF_ON.load(std::sync::atomic::Ordering::Relaxed) {
                log(&format!("event: {:?}", e).chars().take(120).collect::<String>());
            }
            dirty = true;
            match e {
                Event::Quit { .. } => break 'run,
                Event::KeyDown { scancode: Some(Scancode::Power), repeat: false, .. } if woke_at.is_some_and(|t| t.elapsed() < Duration::from_millis(1500)) => {
                    app.last_input = Instant::now(); // the press that woke the Brick: already on
                }
                Event::KeyDown { scancode: Some(Scancode::Power), repeat: false, .. } => {
                    app.last_input = Instant::now();
                    screen_on = !screen_on;
                    app.sys.backlight(screen_on);
                }
                Event::JoyButtonUp { button_idx: B_SELECT, .. } if app.select_down.take().is_some() => {
                    app.replay.push(Event::JoyButtonDown { timestamp: 0, which: A_REPLAY, button_idx: B_SELECT });
                }
                // Select on any screen: held it is Control Centre; a tap does what the screen says
                Event::JoyButtonDown { button_idx: B_SELECT, which, .. } if screen_on && !app.standby && app.refresh.is_none() && app.cc.is_none() && app.apps.watcher.as_ref().and_then(|w| w.alert()).is_none() && !matches!(which, TEST_PAD | A_REPLAY) => {
                    app.last_input = Instant::now();
                    if which == TEST_LONG {
                        app.cc = Some(0);
                    } else {
                        app.select_down = Some(Instant::now());
                    }
                }
                Event::JoyButtonUp { button_idx: B_A, .. } if app.a_down.take().is_some() => {
                    // let go before the hold: an ordinary A press
                    app.replay.push(Event::JoyButtonDown { timestamp: 0, which: A_REPLAY, button_idx: B_A });
                }
                // the Widgets page: a hold on A picks the widget up, a tap opens it
                Event::JoyButtonDown { button_idx: B_A, which, .. } if screen_on && on_widgets(&app) && !app.wmove && which != TEST_PAD && which != A_REPLAY => {
                    app.last_input = Instant::now();
                    if which == TEST_LONG {
                        app.wmove = true;
                    } else {
                        app.a_down = Some(Instant::now());
                    }
                }
                Event::JoyButtonDown { button_idx, which, .. } if screen_on && on_home(&app) && (app.home_edit || which == TEST_LONG || (button_idx == B_A && which != TEST_PAD && which != A_REPLAY)) => {
                    app.last_input = Instant::now();
                    saranpod_ui::widgets::rail_show();
                    if which == TEST_LONG {
                        start_edit(&mut app);
                    } else if app.home_edit {
                        edit_button(&mut app, button_idx);
                    } else {
                        app.a_down = Some(Instant::now()); // wait: a tap opens, a hold edits
                    }
                }
                Event::JoyButtonDown { button_idx, which, .. } if screen_on => {
                    saranpod_ui::widgets::rail_show();
                    app.last_input = Instant::now();
                    // a question from Claude comes first, on any screen (real buttons only)
                    if !saranpod_ui::lock::locked() && app.apps.watcher.as_ref().and_then(|w| w.alert()).is_some() {
                        if std::mem::take(&mut app.standby) {
                            app.sys.backlight(true);
                        }
                        if which != TEST_PAD {
                            app.apps.watcher.as_mut().map(|w| w.button(button_idx));
                        }
                        continue;
                    }
                    // any button ends the ghosting cleaner (and does nothing else)
                    if app.refresh.take().is_some() {
                        app.sys.backlight(true);
                        continue;
                    }
                    // L1 and R1 on StandBy: the clock before or after this one, and it stays
                    if app.standby && matches!(button_idx, B_L1 | B_R1) {
                        let n = saranpod_ui::standby::FACES.len();
                        saranpod_ui::standby::set_face((saranpod_ui::standby::face() + if button_idx == B_R1 { 1 } else { n - 1 }) % n);
                        app.standby_since = Instant::now();
                        app.last_input = Instant::now().checked_sub(Duration::from_secs(61)).unwrap_or(app.last_input);
                        dirty = true;
                        continue;
                    }
                    // any other button leaves StandBy (and does nothing else)
                    if app.standby {
                        app.standby = false;
                        app.sys.backlight(true); // back to the saved brightness
                        continue;
                    }
                    // the light buttons work on every screen of Saran
                    if button_idx == B_LED1 || button_idx == B_LED2 {
                        // on Now Playing, both together switch to the next style: a press waits a
                        // moment for the other one before doing its own job
                        if app.now {
                            match app.led_pending {
                                Some((o, t)) if o != button_idx && t.elapsed() < Duration::from_millis(LED_CHORD_MS) => {
                                    app.led_pending = None;
                                    app.np_style = (app.np_style + 1) % saranpod_ui::nowplaying::STYLES.len();
                                    saranpod_ui::nowplaying::save(app.np_style, app.widget_style);
                                    let name = saranpod_ui::nowplaying::STYLES[app.np_style];
                                    app.toast(name);
                                }
                                _ => app.led_pending = Some((button_idx, Instant::now())),
                            }
                            continue;
                        }
                        let act = app.cfg.led[(button_idx - B_LED1) as usize];
                        app.led_button(act);
                        continue;
                    }
                    // Control Centre overlay
                    if let Some(sel) = app.cc {
                        let id = cc_items()[sel].0;
                        match button_idx {
                            B_B | B_SELECT => close_cc(&mut app),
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
                            B_A => match id {
                                "media" => {
                                    if app.music.song.is_some() {
                                        media::send("toggle");
                                    } else {
                                        app.cc = None;
                                        app.act(Act::Music);
                                    }
                                }
                                "conn" | "settings" => {
                                    app.cc = None;
                                    app.act(Act::Settings);
                                }
                                "sleep" => app.sleep_req = true,
                                "torch" | "notifs" => {
                                    app.cc = None;
                                    app.cc_return = Some((sel, id));
                                    app.apps.open(id);
                                }
                                "home" => {
                                    let on = !homemode_on();
                                    set_homemode(on);
                                    app.toast(if on { "Home mode on: the time and reminders, spoken at home" } else { "Home mode off" });
                                }
                                "restart" | "power" => {
                                    let armed = app.cc_confirm.map(|(i, t)| i == sel && t.elapsed().as_secs() < 3).unwrap_or(false);
                                    if armed {
                                        app.act(if id == "restart" { Act::Restart } else { Act::PowerOff });
                                    } else {
                                        app.cc_confirm = Some((sel, Instant::now()));
                                        app.toast(if id == "restart" { "Press A again to restart" } else { "Press A again to power off" });
                                    }
                                }
                                _ => {}
                            },
                            _ => {}
                        }
                        continue;
                    }
                    // an open pop-up app takes every button
                    if app.apps.open.is_some() {
                        // test presses can't allow/deny in the Claude app either
                        let answering = app.apps.open == Some("claude") && app.apps.asking() && (button_idx == B_A || button_idx == B_X);
                        let was = app.apps.open;
                        if button_idx == B_MENU && app.apps.leave(g.px.data()) {
                            app.cc_return = None; // left open behind Home
                        } else if !(which == TEST_PAD && answering) {
                            app.apps.button(button_idx);
                        }
                        // opened from Control Centre: B goes back there (MENU still goes Home)
                        if app.apps.open.is_none() {
                            if let Some((sel, id)) = app.cc_return.take() {
                                if button_idx == B_B && was == Some(id) {
                                    app.cc = Some(sel);
                                }
                            }
                        }
                        // Gallery: Y made a photo the wallpaper
                        if let Some(p) = app.apps.stock.gallery.want_wallpaper.take() {
                            app.cfg.wp = crate::wallpick::keep(&p);
                            app.cfg.wallpaper = true;
                            app.cfg.save();
                            app.theme.forget();
                            saranpod_ui::widgets::wallpaper_changed();
                            saranpod_hw::journal::line("SaranPod", "gallery: wallpaper set");
                        }
                        if app.apps.want_settings {
                            app.apps.want_settings = false;
                            app.set = Some(settings::SetUi::at("Apps"));
                        }
                        // the Store installed or removed an app, or opens one
                        if std::mem::take(&mut app.apps.stock.store.changed) {
                            app.theme.forget();
                        }
                        if let Some(l) = app.apps.stock.store.launch.take() {
                            app.apps.open = None;
                            match l.as_str() {
                                "app:settings" => app.set = Some(settings::SetUi::default()),
                                _ => app.spot_go(spotlight::Go::App(l)),
                            }
                        }
                        continue;
                    }
                    // Spotlight takes every button while it's open
                    if let Some(sp) = app.spot.as_mut() {
                        let mut close = false;
                        let go = sp.button(button_idx, &mut close);
                        if close {
                            app.spot = None;
                        }
                        if let Some(go) = go {
                            app.spot_go(go);
                        }
                        continue;
                    }
                    if app.switcher.is_some() {
                        match button_idx {
                            B_A => switcher::choose(&mut app),
                            B_X => switcher::close(&mut app),
                            B_B | B_MENU => app.switcher = None,
                            _ => {}
                        }
                        continue;
                    }
                    // Now Playing
                    if app.now {
                        use saranpod_ui::nowplaying::Out;
                        let st = app.music.clone();
                        match app.npui.button(button_idx, &app.sys, &st) {
                            Out::Back => {
                                app.npui.reset();
                                app.now = false;
                            }
                            Out::Route => app.cc = Some(0), // Control Centre: volume, output, Bluetooth
                            Out::NextStyle => {
                                app.np_style = (app.np_style + 1) % saranpod_ui::nowplaying::STYLES.len();
                                saranpod_ui::nowplaying::save(app.np_style, app.widget_style);
                                let n = saranpod_ui::nowplaying::STYLES[app.np_style];
                                app.toast(&format!("Style: {n}"));
                            }
                            Out::Album => {
                                // Saran Music opens on the album
                                if let Some(sg) = st.song.clone() {
                                    app.npui.reset();
                                    app.now = false;
                                    let _ = std::fs::write("/tmp/saranpod_goto_album", format!("{}\t{}", sg.id, sg.album));
                                    app.open_music(false);
                                }
                            }
                            Out::Used => {}
                        }
                        continue;
                    }
                    if button_idx == B_MENU && app.set.as_ref().is_some_and(|s| s.place().is_some()) {
                        leave_app(&mut app, g.px.data());
                        continue;
                    }
                    if app.set.is_some() {
                        settings::button(&mut app, button_idx);
                        if app.set_close {
                            app.set_close = false;
                            app.set = None; // a row that opens an app
                        }
                        continue;
                    }
                    // Widgets page
                    if let Some(sel) = app.widgets {
                        if app.wmove {
                            // a widget in hand: A, B or Menu puts it down
                            app.wmove = !matches!(button_idx, B_A | B_B | B_MENU);
                            continue;
                        }
                        match button_idx {
                            // Album Alive: Y (or A on a widget that is not an app) puts it in Home's row
                            B_A | B_Y if sel < NW && app.cfg.layout == 1 && (button_idx == B_Y || !apps::is_app(WIDGETS[sel].0)) => {
                                let key = WIDGETS[sel].0;
                                if let Some(p) = alive::put_on_home(&mut app.cfg, key) {
                                    app.cfg.save();
                                    app.toast(&format!("{} is on Home, page {}", WIDGETS[sel].1, p + 1));
                                } else {
                                    app.toast("Already on Home: change it there (hold A)");
                                }
                            }
                            B_A if sel < NW && apps::is_app(WIDGETS[sel].0) => app.apps.open(WIDGETS[sel].0),
                            B_A | B_Y if sel < NW => {
                                let key = WIDGETS[sel].0.to_string();
                                if let Some(p) = app.cfg.home.iter().position(|h| *h == key) {
                                    app.cfg.home.remove(p);
                                } else {
                                    app.cfg.home.push(key);
                                    if app.cfg.home.len() > 2 {
                                        app.cfg.home.remove(0);
                                    }
                                }
                                app.cfg.save();
                            }
                            // X: small ↔ big
                            B_X if sel < NW => {
                                let mut lay = wlayout();
                                if let Some(e) = lay.iter_mut().find(|e| e.0 == WIDGETS[sel].0) {
                                    // Small → Big → (Extra small, where it comes in one) → Small
                                    e.1 = match e.1 {
                                        1 => 2,
                                        2 if XS_OK.contains(&e.0.as_str()) => 0,
                                        _ => 1,
                                    };
                                    let t = ["Extra small", "Small", "Big"][e.1];
                                    wlayout_save(&lay);
                                    app.toast(t);
                                }
                            }
                            B_L1 | B_R1 => shoulder(&mut app, if button_idx == B_L1 { -1 } else { 1 }),
                            B_MENU => app.led_button(0),
                            B_B => app.widgets = None,
                            B_SELECT => app.cc = Some(0),
                            B_START => {
                                media::send("toggle");
                            }
                            _ => {}
                        }
                        continue;
                    }
                    // App Library (unless a game list opened from it is showing)
                    if let Some(lib) = app.lib.as_mut().filter(|_| app.stack.is_empty()) {
                        // the app menu, while it is open
                        if let (Some((opt, asked)), Some((c, a))) = (lib.menu, lib.open) {
                            let Some((name, cmd)) = lib.cats[c].1.get(a).cloned() else {
                                lib.menu = None;
                                continue;
                            };
                            match button_idx {
                                B_A => match opt {
                                    0 => {
                                        if let Some(k) = app.cfg.pins.iter().position(|p| *p == cmd) {
                                            app.cfg.pins.remove(k);
                                            app.toast(&format!("{name} unpinned"));
                                        } else if app.cfg.pins.len() >= MAX_PINS {
                                            app.toast(&format!("Home holds {MAX_PINS} pinned apps: unpin one first"));
                                        } else {
                                            app.cfg.pins.push(cmd.clone());
                                            app.toast(&format!("{name} pinned to the dock"));
                                        }
                                        app.cfg.save();
                                        app.dock_sel = 0;
                                        if let Some(l) = app.lib.as_mut() {
                                            l.menu = None;
                                        }
                                    }
                                    1 => {
                                        let mut h = hidden_apps();
                                        h.push(cmd.clone());
                                        set_hidden_apps(&h);
                                        app.cfg.pins.retain(|p| *p != cmd);
                                        app.cfg.save();
                                        if let Some(l) = app.lib.as_mut() {
                                            l.menu = None;
                                            l.cats = library();
                                            l.open = None;
                                        }
                                        app.toast(&format!("{name} hidden · Settings › Home Screen shows it again"));
                                    }
                                    _ if !asked => lib.menu = Some((2, true)),
                                    _ => {
                                        let ok = delete_app(&cmd);
                                        app.cfg.pins.retain(|p| *p != cmd);
                                        app.cfg.save();
                                        if let Some(l) = app.lib.as_mut() {
                                            l.menu = None;
                                            l.cats = library();
                                            l.open = None;
                                        }
                                        app.toast(&if ok { format!("{name} deleted") } else { format!("Couldn't delete {name}") });
                                    }
                                },
                                B_B | B_X => lib.menu = None,
                                _ => {}
                            }
                            continue;
                        }
                        if button_idx == B_X {
                            let ok = lib.open.and_then(|(c, a)| lib.cats[c].1.get(a)).is_some_and(|(_, c)| !c.starts_with("sys:") && !c.starts_with("app:"));
                            if ok {
                                lib.menu = Some((0, false));
                            }
                            continue;
                        }
                        match button_idx {
                            // (choosing an app to add to Home: stay here)
                            B_L1 | B_R1 if !lib.add => shoulder(&mut app, if button_idx == B_L1 { -1 } else { 1 }),
                            B_A => match lib.open {
                                None => {
                                    if !lib.cats.is_empty() {
                                        lib.open = Some((lib.sel, 0));
                                    }
                                }
                                Some((c, a)) if lib.add => {
                                    // choosing an app for Home (edit mode): add it, back to Home
                                    if let Some((name, cmd)) = lib.cats[c].1.get(a).cloned() {
                                        let launch = norm_launch(&cmd);
                                        if alive::on_any_page(&app.cfg, &launch) {
                                            app.toast(&format!("{name} is already on Home"));
                                        } else {
                                            alive::add_app(&mut app, launch);
                                            app.cfg.save();
                                            app.lib = None;
                                            app.toast(&format!("{name} added to Home"));
                                        }
                                    }
                                }
                                Some((c, a)) => {
                                    if let Some((name, cmd)) = lib.cats[c].1.get(a).cloned() {
                                        match cmd.strip_prefix("sys:") {
                                            Some(f) => {
                                                app.open_console(f, &name, "‹ Games");
                                            }
                                            None => match cmd.strip_prefix("app:") {
                                                Some(k) => app.apps.open(k),
                                                None => app.launch_pak(&cmd),
                                            },
                                        }
                                    }
                                }
                            },
                            B_B => {
                                if lib.open.is_some() {
                                    lib.open = None;
                                } else {
                                    app.lib = None;
                                }
                            }
                            B_Y => {
                                // pin or unpin the highlighted app in the dock
                                let cmd = lib.open.and_then(|(c, a)| lib.cats[c].1.get(a).cloned()).filter(|(_, c)| !c.starts_with("sys:"));
                                if let Some((name, cmd)) = cmd {
                                    if let Some(k) = app.cfg.pins.iter().position(|p| *p == cmd) {
                                        app.cfg.pins.remove(k);
                                        app.toast(&format!("{name} unpinned"));
                                    } else if app.cfg.pins.len() >= MAX_PINS {
                                        app.toast(&format!("Home holds {MAX_PINS} pinned apps: unpin one first"));
                                    } else {
                                        app.cfg.pins.push(cmd);
                                        app.toast(&format!("{name} pinned to the dock"));
                                    }
                                    app.cfg.save();
                                    app.dock_sel = 0;
                                }
                            }
                            B_MENU => app.led_button(0),
                            B_SELECT => app.cc = Some(0),
                            B_START => {
                                media::send("toggle");
                            }
                            _ => {}
                        }
                        continue;
                    }
                    let home = app.stack.is_empty();
                    match button_idx {
                        B_A => {
                            if home {
                                match app.zone {
                                    Zone::Menu => app.act(MENU[app.menu_sel].2.clone()),
                                    Zone::Music => {
                                        if let Some(launch) = (!app.music_saran && app.music.song.is_some()).then(|| pak_launch(&app.music_app)).flatten() {
                                            app.launch_pak(&launch);
                                        } else if app.music.song.is_some() && app.cfg.layout != 1 {
                                            app.np_style = saranpod_ui::nowplaying::load().0;
                                            app.now = true;
                                        } else {
                                            // Album Alive: A always opens the Music app (a light button opens Now Playing)
                                            app.act(Act::Music);
                                        }
                                    }
                                    Zone::Dock => app.activate_dock(),
                                    Zone::Grid if app.cfg.layout != 1 => {
                                        if let Some(launch) = app.cfg.pins.get(app.grid_sel).cloned() {
                                            match launch.strip_prefix("app:") {
                                                Some(k) => app.apps.open(k),
                                                None => app.launch_pak(&launch),
                                            }
                                        }
                                    }
                                    Zone::Pin if app.cfg.layout == 1 => {
                                        if let Some(a) = alive::pin_kind(&app.cfg, app.pin_sel).and_then(|k| alive::widget_app(&k)) {
                                            app.apps.open(a);
                                        }
                                    }
                                    Zone::Grid => {
                                        let launch = alive::apps(&app.cfg).get(app.grid_sel).cloned().unwrap_or_default();
                                        match launch.strip_prefix("app:").or(stock::round_of(&launch).map(|r| r.2)) {
                                            Some("settings") => app.set = Some(settings::SetUi::default()),
                                            Some(k) => app.apps.open(k),
                                            None => app.launch_pak(&launch),
                                        }
                                    }
                                    Zone::Pin => {
                                        if let Some(key) = app.cfg.home.get(app.pin_sel).cloned() {
                                            if apps::is_app(&key) {
                                                app.apps.open(&key);
                                            } else if CLOCKS.contains(&key.as_str()) {
                                                app.apps.open("clockapp"); // a clock opens Clock
                                            } else if key == "calendar" {
                                                app.apps.open("calapp");
                                            } else if key == "battery" {
                                                app.apps.open("batteryapp");
                                            } else if let Some(i) = WIDGETS.iter().position(|w| w.0 == key) {
                                                app.widgets = Some(i); // show it on the Widgets page
                                            }
                                        }
                                    }
                                }
                            } else {
                                app.activate();
                            }
                        }
                        B_B => {
                            app.stack.pop();
                        }
                        B_START => {
                            media::send("toggle");
                        }
                        B_SELECT => app.cc = Some(0),
                        B_L1 | B_R1 if home => shoulder(&mut app, if button_idx == B_L1 { -1 } else { 1 }),
                        B_L1 => {
                            media::send("prev");
                        }
                        B_R1 => {
                            media::send("next");
                        }
                        // X is always search (a light button is Now Playing)
                        B_X if home => {
                            app.spot = Some(new_spot(&app));
                        }
                        // Album Alive: Y opens the App Library (its dock says so)
                        B_Y if home && app.cfg.layout == 1 => {
                            app.lib = Some(Lib { cats: library(), sel: 0, open: None, menu: None, add: false });
                        }
                        B_Y => {
                            if home && app.zone == Zone::Music && app.music.song.is_some() {
                                app.np_style = saranpod_ui::nowplaying::load().0;
                                app.now = true;
                            }
                        }
                        // Menu in an app comes Home; anywhere else it shows the open apps
                        B_MENU => app.led_button(0),
                        _ => {}
                    }
                }
                Event::JoyHatMotion { state, .. } if screen_on => {
                    use sdl2::joystick::HatState::*;
                    app.last_input = Instant::now();
                    saranpod_ui::widgets::rail_moved_dir(match state { Up | LeftUp | RightUp => -1, Down | LeftDown | RightDown => 1, _ => 0 });
                    let dy = match state {
                        Up => -1,
                        Down => 1,
                        _ => 0,
                    };
                    let dx = match state {
                        Left => -1,
                        Right => 1,
                        _ => 0,
                    };
                    held = None;
                    if app.apps.watcher.as_ref().and_then(|w| w.alert()).is_some() {
                        continue;
                    }
                    if let Some(sel) = app.cc {
                        let id = cc_items()[sel].0;
                        if dy != 0 && id == "vol" {
                            app.sys.set_volume(app.sys.volume() - dy * 2);
                        } else if dy != 0 && id == "bright" {
                            app.sys.set_brightness(app.sys.brightness() - dy);
                        } else if let Some(n) = cc_move(sel, dx, dy) {
                            app.cc = Some(n);
                        } else if dy > 0 {
                            close_cc(&mut app); // pushed back up, like iOS
                        }
                        continue;
                    }
                    if app.apps.open.is_some() {
                        app.apps.hat(dx, dy);
                        continue;
                    }
                    if let Some(sp) = app.spot.as_mut() {
                        sp.hat(dx, dy);
                        continue;
                    }
                    if let Some(s) = app.switcher.as_mut() {
                        s.step(dx);
                        continue;
                    }
                    if app.now {
                        let st = app.music.clone();
                        app.npui.hat(dx, dy, &app.sys, &st);
                        continue;
                    }
                    if app.set.is_some() {
                        settings::hat(&mut app, dx, dy);
                        continue;
                    }
                    if app.widgets.is_some() && app.wmove {
                        move_on_widgets(&app, if dx + dy < 0 { -1 } else { 1 });
                        continue;
                    }
                    if let Some(sel) = app.widgets {
                        let t = widget_targets(app.cfg.clocks);
                        let rects: Vec<Rect4> = t.iter().map(|x| x.1).collect();
                        let cur = t.iter().position(|x| x.0 == sel).unwrap_or(0);
                        let ns = match geo_move(&rects, cur, dx, dy) {
                            Some(k) => t[k].0,
                            _ if dx > 0 => {
                                app.widgets = None; // nothing further right → Home
                                continue;
                            }
                            None => sel,
                        };
                        app.widgets = Some(ns);
                        continue;
                    }
                    if let Some(lib) = app.lib.as_mut().filter(|_| app.stack.is_empty()) {
                        if let Some((opt, _)) = lib.menu {
                            lib.menu = Some(((opt as i32 + dy).clamp(0, 2) as usize, false));
                            continue;
                        }
                        if lib.open.is_none() && dx < 0 && lib.sel % LIB_COLS == 0 {
                            app.lib = None; // ← Home, its last page
                            to_last_page(&mut app);
                            continue;
                        }
                        match lib.open {
                            None => {
                                let n = lib.cats.len() as i32;
                                let s = lib.sel as i32 + dx + dy * LIB_COLS as i32;
                                if s >= 0 && s < n {
                                    lib.sel = s as usize;
                                }
                            }
                            Some((c, a)) => {
                                let n = lib.cats[c].1.len() as i32;
                                let s = a as i32 + dx + dy * GRID_COLS as i32;
                                if s >= 0 && s < n {
                                    lib.open = Some((c, s as usize));
                                }
                            }
                        }
                        continue;
                    }
                    if app.wcarry && app.home_edit && (dx != 0 || dy != 0) {
                        if !alive::move_widget(&mut app, dx, dy) {
                            app.toast("No room for a widget on that page");
                        }
                        app.cfg.save();
                        continue;
                    }
                    if app.stack.is_empty() {
                        // free movement across Home; off an edge goes to the next page
                        let t = home_targets(&app);
                        let rects: Vec<Rect4> = t.iter().map(|x| x.2).collect();
                        let cur_sel = match app.zone {
                            Zone::Menu => app.menu_sel,
                            Zone::Music => 0,
                            Zone::Dock => app.dock_sel,
                            Zone::Pin => app.pin_sel,
                            Zone::Grid => app.grid_sel,
                        };
                        let cur = t.iter().position(|x| x.0 == app.zone && x.1 == cur_sel).unwrap_or(0);
                        let mut to = geo_move(&rects, cur, dx, dy);
                        // left and right stay in the row: past its end is the next page
                        if app.cfg.layout == 1 && dx != 0 && to.is_some_and(|k| rects[k].1 >= rects[cur].1 + rects[cur].3 || rects[k].1 + rects[k].3 <= rects[cur].1) {
                            to = None;
                        }
                        // straight back the way you came: to where you were, not its neighbour
                        let here = (app.zone, cur_sel);
                        // (letting go of the d-pad comes here too, as no direction)
                        if let Some((from, at, x, y)) = app.last_move.filter(|_| app.carry.is_none()) {
                            if to.is_some() && at == here && (x, y) == (-dx, -dy) {
                                to = t.iter().position(|k| (k.0, k.1) == from).or(to);
                            }
                        }
                        match to {
                            Some(k) => {
                                let (z, i, _) = t[k];
                                app.last_move = Some((here, (z, i), dx, dy));
                                app.focus_home(z, i);
                            }
                            _ if app.cfg.layout == 1 && dx != 0 && alive::turn_page(&mut app, dx) => {}
                            _ if dx < 0 => app.widgets = Some(wslots(app.cfg.clocks)[0].0), // ← Widgets page
                            _ if dx > 0 => app.act(Act::Apps),                                  // → App Library
                            _ if dy < 0 => app.cc = Some(0),                                    // pull down Control Centre
                            None => {}
                        }
                    } else {
                        held = if dy != 0 { Some((dy, Instant::now(), Instant::now())) } else { None };
                        if dy != 0 {
                            moves.push(dy);
                        }
                        if dx != 0 && !app.adjust(dx) {
                            moves.push(dx * ROWS as i32);
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some((dy, since, lastr)) = held {
            if since.elapsed() > Duration::from_millis(350) && lastr.elapsed() > Duration::from_millis(70) {
                moves.push(dy);
                held = Some((dy, since, Instant::now()));
                dirty = true;
            }
        }
        if let Some(s) = app.stack.last_mut() {
            let n = s.items.len();
            for d in moves {
                s.st.step(n, d);
            }
        }
        if app.quit {
            // an app is starting: show what is opening, so a slow start (an app waiting
            // for the internet, a big game loading) never looks like a frozen screen.
            // This frame stays up until the app draws its own.
            if let Some((kind, name, label)) = app.opening.take() {
                let cmd = std::fs::read_to_string("/tmp/next").unwrap_or_default();
                let before = mover.as_mut().and_then(|m| m.before(&mut g, anim::OPENING));
                // an app that is open already grows out of its icon as you left it
                match switcher::last_look(&cmd) {
                    Some(p) => g.image_live(&p, 0.0, 0.0, W as f32, H as f32, 0.0),
                    None => draw_opening(&mut g, &mut app, kind, &name, &label),
                }
                if let (Some(b), Some(m)) = (before, mover.as_mut()) {
                    m.play(&g, b, &mut canvas, &mut tex, &sdl_events);
                }
                saranpod_ui::filter::through(g.px.data(), |px| tex.update(None, px, (W * 4) as usize).ok());
                canvas.copy(&tex, None, None).ok();
                canvas.present();
            }
            // one of Saran's own: Home waits behind it
            if let Some(cmd) = behind::next() {
                write_resume(&mut app);
                saranpod_ui::sys::boost_end();
                behind::run(&cmd);
                if behind::replaced() {
                    break; // a new Home was installed meanwhile: that one takes over
                }
                pass_start = Instant::now();
                for _ in events.poll_iter() {} // presses made in the meantime were for the app
                (held, key_held) = (None, None);
                (app.quit, app.a_down, app.select_down, app.led_pending) = (false, None, None, None);
                (app.switcher, app.spot, app.cc, app.now) = (None, None, None, false);
                app.last_input = Instant::now();
                last_poll = Instant::now() - Duration::from_secs(10);
                last_stats = Instant::now();
                app.stats = Stats::read();
                (app.np_style, app.widget_style) = saranpod_ui::nowplaying::load();
                island.quiet();
                app.sys.backlight(true);
                // what the app left on the screen shrinks into its icon
                let seen = saranpod_hw::fb::picture().is_some_and(|p| tex.update(None, &p, (W * 4) as usize).is_ok());
                if let Some(m) = mover.as_mut() {
                    m.from_app(seen);
                }
                // a light button in the app asked for a screen of Home's
                let r = std::fs::read_to_string("/tmp/saranpod_resume").unwrap_or_default();
                if let Some(v) = r.lines().rev().find_map(|l| l.strip_prefix("led=")) {
                    go_led(&mut app, v);
                    write_resume(&mut app);
                }
                dirty = true;
                continue;
            }
            // Home ends to make room: its wallpaper is what comes back first
            let wp = wallpaper(&mut app, None);
            wd::home_backdrop(&mut g, wp.as_deref(), app.theme.accent);
            saranpod_ui::filter::through(g.px.data(), saranpod_hw::fb::keep_wall);
            break;
        }
        // Home has run for a while: an update that was on trial stays
        if !update_told && home_up.elapsed() > Duration::from_secs(20) {
            update_told = true;
            match saran_ota::outcome() {
                Some(saran_ota::Outcome::Updated(v)) => {
                    saranpod_hw::journal::line("update", &format!("Saran OS {v} works: kept"));
                    saranpod_ui::notify::post("Store", "down", &format!("Saran OS {v}"), "Your Brick is up to date");
                }
                Some(saran_ota::Outcome::WentBack(v, old)) => saranpod_ui::notify::post("Store", "info", &format!("The update to {v} was undone"), &format!("It didn't start properly. Saran OS {old} is back")),
                None => {}
            }
        }
        if app.font_reload {
            app.font_reload = false;
            g.fonts = gfx::Fonts::load(&font_dir);
        }
        if let Some(zone) = firstrun::take_zone() {
            // this process: read the new zone now (only this thread touches the environment)
            unsafe {
                std::env::set_var("TZ", format!(":{zone}"));
                settings::tzset();
            }
            app.toast(&format!("Time zone set to {}", zone.rsplit('/').next().unwrap_or(&zone).replace('_', " ")));
        }
        if cuscon::take_fresh() {
            // the icon pack just arrived: forget the plain icons drawn so far
            *cuscon_idx().write().unwrap_or_else(|e| e.into_inner()) = read_cuscon_index();
            app.theme.forget();
        }
        // the screen is off (or StandBy is on): after the chosen while, the passcode is needed
        if screen_on == app.standby {
            saranpod_ui::lock::away();
        } else {
            saranpod_ui::lock::back();
            dirty |= owner::ask_if_locked(&mut app); // (before anything of yours is drawn)
        }
        // Auto-Lock (Settings › Display): no press for a while turns the screen off, like a
        // phone; Power turns it back on. Not in StandBy (charging), not while Claude asks.
        let mut lock_after = AUTOLOCK[app.cfg.autolock.min(AUTOLOCK.len() - 1)].1;
        if saranpod_ui::lock::locked() {
            lock_after = if lock_after == 0 { 30 } else { lock_after.min(30) }; // nobody got past it
        }
        if screen_on && lock_after > 0 && !app.standby && app.refresh.is_none() && app.apps.open != Some("torch") && app.last_input.elapsed() > Duration::from_secs(lock_after) {
            let charging_standby = app.cfg.standby && app.sys.battery().1;
            let asking = app.pad.is_none() && app.apps.watcher.as_ref().and_then(|w| w.alert()).is_some();
            if !charging_standby && !asking {
                log(&format!("auto-lock after {lock_after} s"));
                app.sleep_req = true;
            }
        }
        // both light buttons on Now Playing: the second one never came, so the first does its job
        if app.led_pending.is_some_and(|(_, t)| t.elapsed() >= Duration::from_millis(LED_CHORD_MS)) {
            if let Some((b, _)) = app.led_pending.take() {
                let act = app.cfg.led[(b - B_LED1) as usize];
                app.led_button(act);
                dirty = true;
            }
        }
        if app.sleep_req {
            app.sleep_req = false;
            app.cc = None;
            screen_on = false;
            app.sys.backlight(false);
        }

        // music service (if it's running)
        if last_poll.elapsed() > Duration::from_millis(400) {
            last_poll = Instant::now();
            // the system's now playing: Saran Music or any other player (media service)
            let now = media::now_cached();
            app.music_app = now.app;
            app.music_saran = now.saran;
            let ns = now.state;
            if ns.song != app.music.song || ns.playing != app.music.playing {
                if PROF_ON.load(std::sync::atomic::Ordering::Relaxed) {
                    log("dirty: song/playing changed");
                }
                dirty = true;
            }
            if ns.art != app.art_path {
                app.art_path = ns.art.clone();
                app.art = std::fs::read(&ns.art).ok().and_then(|b| gfx::decode(&b, 600));
                app.art_bg = app.art.as_ref().map(gfx::backdrop);
                dirty = true;
            }
            app.music = ns;
        }
        app.apps.now_playing = app.music.song.as_ref().map(|s| format!("{} — {}", s.title, s.artist));
        if app.apps.poll() {
            if PROF_ON.load(std::sync::atomic::Ordering::Relaxed) {
                log("dirty: apps.poll");
            }
            dirty = true;
        }
        let replied = app.apps.watcher.as_mut().map(|w| w.replied && w.status.chat.last().map(|m| m.0 == saranpod_ui::claude::Who::Claude).unwrap_or(false)).unwrap_or(false);
        if replied && app.apps.open != Some("claude") {
            if let Some(w) = app.apps.watcher.as_mut() {
                w.replied = false;
            }
            app.toast("Claude replied · open Claude to read");
            dirty = true;
        }
        let wake = app.apps.watcher.as_mut().map(|w| std::mem::take(&mut w.wake)).unwrap_or(false);
        if wake {
            // Claude is asking something: wake the screen so it can be answered
            if !screen_on {
                screen_on = true;
                app.sys.backlight(true);
            }
        }
        if last_stats.elapsed() > Duration::from_secs(5) {
            last_stats = Instant::now();
            app.stats = Stats::read();
            dirty |= app.widgets.is_some();
            // StandBy: charging, on plain Home, no button for a minute
            let (_, charging) = app.sys.battery();
            let home = !app.now && app.set.is_none() && app.widgets.is_none() && app.lib.is_none() && app.stack.is_empty() && app.cc.is_none() && app.apps.open.is_none() && app.apps.watcher.as_ref().and_then(|w| w.alert()).is_none();
            let want = app.cfg.standby && charging && home && app.last_input.elapsed() > Duration::from_secs(60);
            if want != app.standby && (want || !charging) {
                app.standby = want;
                app.standby_since = Instant::now();
                dirty = true;
                // StandBy dims, like a bedside clock: a bright screen on a weak charger
                // can use nearly all the power coming in. Leaving it puts the level back.
                if want {
                    saranpod_hw::set_raw_brightness(saranpod_hw::brightness_raw(app.sys.brightness().min(2)));
                } else {
                    app.sys.backlight(true);
                }
            }
            // deep sleep: the screen has been off a while and nothing needs the Brick awake
            if screen_on {
                off_since = None;
            } else if off_since.is_none() {
                off_since = Some(Instant::now());
            }
            let forced = DEV_SLEEP.swap(false, std::sync::atomic::Ordering::Relaxed); // Developer › Deep sleep now
            if forced {
                screen_on = false;
                app.sys.backlight(false);
            }
            let deep = DEEP_SLEEP[app.cfg.deep_sleep].1;
            let due = forced || (deep > 0 && off_since.is_some_and(|t| t.elapsed() > Duration::from_secs(deep)));
            let why = if due && !forced { keep_awake(&app) } else { None };
            if let Some(w) = why.filter(|_| off_since.is_some_and(|t| t.elapsed().as_secs() % 60 < 5)) {
                log(&format!("deep sleep waits: {w}"));
            }
            if due && why.is_none() {
                log(&format!("deep sleep ({})", saranpod_hw::journal::battery()));
                saranpod_ui::lock::away();
                deep_sleep();
                owner::ask_if_locked(&mut app);
                log(&format!("woke from deep sleep ({})", saranpod_hw::journal::battery()));
                off_since = None;
                woke_at = Some(Instant::now());
                // the sleep itself is not a stall: presses made as it wakes count
                pass_start = Instant::now();
                screen_on = true;
                app.standby = false;
                app.last_input = Instant::now();
                app.sys.backlight(true);
                dirty = true;
                continue;
            }
            // StandBy's screen sleeps after the time set in Settings › Home Screen
            let off = STANDBY_OFF[app.cfg.standby_off].1;
            if app.standby && screen_on && off > 0 && app.standby_since.elapsed() > Duration::from_secs(off) && app.last_input.elapsed() > Duration::from_secs(off) {
                screen_on = false;
                app.sys.backlight(false);
            }
            if app.refresh.is_some_and(|t| t.elapsed() > Duration::from_secs(REFRESH_SECS)) {
                app.refresh = None;
                app.toast("Screen refresh done");
                dirty = true;
            }
        }

        if !screen_on {
            continue;
        }
        // the Flashlight lights the screen and puts it back: not a level change to show
        if app.apps.open == Some("torch") || torch_was {
            island.quiet();
        }
        torch_was = app.apps.open == Some("torch");
        let island_live = island.poll();
        // the system tells you: charger in or out, battery low (20 %, then 10 %)
        if batt_watch.0.elapsed() > Duration::from_secs(5) {
            batt_watch.0 = Instant::now();
            let (pct, chg) = app.sys.battery();
            if let Some(was) = batt_watch.1 {
                if chg && !was {
                    saranpod_ui::notify::post("Battery", "bolt", "Charging", &format!("{pct}% · plugged in"));
                    batt_watch.2 = 100;
                } else if !chg && was {
                    saranpod_ui::notify::post("Battery", "bolt", "Not charging", &format!("{pct}% · unplugged"));
                }
            }
            if !chg {
                for lim in [20u32, 10] {
                    if pct <= lim && batt_watch.2 > lim {
                        batt_watch.2 = lim;
                        saranpod_ui::notify::post("Battery", "bolt", "Battery low", &format!("{pct}% left · plug in soon"));
                        break;
                    }
                }
            }
            batt_watch.1 = Some(chg);
        }
        let dyn_live = dynamic.poll();
        // one full frame after a pop-up goes, so nothing of it stays behind
        if island_was && !(island_live || dyn_live) {
            dirty = true;
        }
        island_was = island_live || dyn_live;
        let island_live = island_live || dyn_live;
        let animating = app.lib.is_none() && app.stack.last().map(|s| s.st.animating(s.items.len())).unwrap_or(false);
        let toast_live = (app.now && app.npui.busy()) || app.toast.as_ref().map(|t| t.1.elapsed() < Duration::from_millis(1800)).unwrap_or(false);
        if !toast_live {
            app.toast = None;
        }
        let clock_visible = app.cc.is_none() && app.lib.is_none() && app.stack.is_empty() && (app.widgets.is_some() || (app.cfg.layout == 0 && app.cfg.home.iter().any(|w| matches!(w.as_str(), "clock" | "world" | "analog" | "glass"))));
        // Home shows the time and every fact as they are now: drawn again when one changed
        let minute = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 60).unwrap_or(0);
        let plain_home = !app.standby && app.refresh.is_none() && !app.now && app.set.is_none() && app.widgets.is_none() && app.lib.is_none() && app.stack.is_empty() && app.cc.is_none() && app.apps.open.is_none() && app.toast.is_none() && app.apps.watcher.as_ref().and_then(|w| w.alert()).is_none();
        if plain_home && app.cfg.layout == 1 {
            dirty |= minute != home_minute;
            if facts_at.elapsed() > Duration::from_secs(10) || facts_page != app.cfg.page {
                (facts_at, facts_page) = (Instant::now(), app.cfg.page);
                let shown = alive::facts_of(&app.cfg);
                if !app.stats.ip.is_empty() {
                    app.apps.freshen(&shown);
                }
                let now = facts_now(&app, &shown);
                if now != app.facts {
                    app.facts = now;
                    dirty = true;
                }
            }
        }
        // (Album Alive asks for its own frames: alive::busy)
        let period = if app.refresh.is_some() { 100 } else if app.music.playing || clock_visible || app.standby { 1000 } else { 10_000 };
        if Gfx::shot_pending() || settings::busy(&app) {
            dirty = true;
        }
        // a scrolling title: about 30 frames a second
        let marquee = Gfx::marquee_live() && last_draw.elapsed() > Duration::from_millis(33);
        let cover_moving = saranpod_ui::motion::due();
        let alive_busy = screen_on && !app.standby && app.stack.is_empty() && app.lib.is_none() && !app.now && app.set.is_none() && alive::busy(&app);
        fast = dirty || animating || alive_busy || toast_live || island_live || cover_moving || Gfx::marquee_live() || app.apps.open.is_some() || app.cc.is_some() || app.spot.is_some() || app.refresh.is_some();
        // a press or something moving: keep the processor quick (it lets go when still)
        if dirty || animating || island_live || app.apps.open.is_some() {
            saranpod_ui::sys::boost();
        } else {
            saranpod_ui::sys::boost_tick();
        }
        let hud = DEV_HUD.load(std::sync::atomic::Ordering::Relaxed) && last_draw.elapsed() > Duration::from_secs(1);
        let full = dirty || animating || alive_busy || toast_live || marquee || island_live || hud || saranpod_ui::widgets::rail_busy() || last_draw.elapsed() > Duration::from_millis(period);
        // a moving album cover, and nothing else to draw: only the cover changes
        if !full && cover_moving && screen_on && !app.standby && app.pad.is_none() {
            if let Some((x, y, w, h)) = saranpod_ui::motion::step(&mut g) {
                let (x0, y0) = (x.clamp(0, W as i32 - 1), y.clamp(0, H as i32 - 1));
                let (w, h) = (w.min(W - x0 as u32), h.min(H - y0 as u32));
                let off = (y0 as usize * W as usize + x0 as usize) * 4;
                tex.update(Some(sdl2::rect::Rect::new(x0, y0, w, h)), &g.px.data()[off..], (W * 4) as usize).ok();
                canvas.copy(&tex, None, None).ok();
                canvas.present();
            }
            continue;
        }
        if !full {
            continue;
        }
        // only time passed (no button, nothing moving, same minute): just the music card
        app.home_partial = !dirty && !animating && !marquee && !island_live && plain_home && minute == home_minute;
        if PROF_ON.load(std::sync::atomic::Ordering::Relaxed) && !app.home_partial && plain_home {
            log(&format!("full draw: dirty={dirty} anim={animating} marquee={marquee} island={island_live} minute={}", minute != home_minute));
        }
        if !app.home_partial {
            home_minute = minute;
        }
        Gfx::marquee_reset();
        dirty = false;
        last_draw = Instant::now();
        let t_draw = Instant::now();
        saranpod_ui::motion::begin_frame();
        let screen = if app.refresh.is_some() {
            "refresh"
        } else if app.standby {
            "standby"
        } else if app.switcher.is_some() {
            "open-apps"
        } else if app.now {
            "nowplaying"
        } else if app.set.is_some() {
            "settings"
        } else if app.widgets.is_some() {
            "widgets"
        } else if app.lib.is_some() && app.stack.is_empty() {
            "library"
        } else if app.stack.is_empty() {
            if app.home_partial { "home-partial" } else { "home" }
        } else {
            "screen"
        };
        let screen = if app.spot.is_some() {
            "search"
        } else if app.cc.is_some() {
            "control-centre"
        } else if app.apps.open.is_some() {
            "app-switch"
        } else {
            screen
        };
        // another place than last time: the way there is played once it's drawn
        let place = if rings.is_some() || app.pad.is_some() || matches!(screen, "standby" | "refresh") {
            anim::Place::Still
        } else {
            match (screen, app.apps.open) {
                ("control-centre", _) => anim::Place::Over(screen),
                (_, Some(k)) if stock::is_stock(k) && app.spot.is_none() && app.cc.is_none() => anim::Place::App(k),
                (_, Some(k)) => anim::Place::Over(k),
                ("home" | "home-partial", _) => anim::Place::Page(app.cfg.page as i32),
                ("widgets", _) => anim::WIDGETS,
                ("library", _) if app.lib.as_ref().is_some_and(|l| l.open.is_some()) => anim::FOLDER,
                ("library", _) => anim::LIBRARY,
                ("nowplaying" | "settings" | "screen", _) => anim::Place::App(screen),
                _ => anim::Place::Over(screen),
            }
        };
        let before = if app.home_partial { None } else { mover.as_mut().and_then(|m| m.before(&mut g, place)) };
        // what is under a sheet or an app need not be drawn every frame: full-screen apps
        // paint their own background, Search keeps its frosted copy, and Control Centre and
        // the small apps reuse theirs (the screen behind is redrawn once a second, for the clock)
        let full_app = app.apps.open.is_some_and(stock::is_stock);
        let spot_ready = app.spot.as_ref().is_some_and(|s| s.bg.is_some());
        let sheet = app.cc.is_some() || (app.apps.open.is_some() && !full_app);
        let on_top = (app.cc.is_some(), app.apps.open);
        g.frost_keep = sheet && sheet_was == on_top && g.has_frost() && under_at.elapsed() < Duration::from_secs(1);
        sheet_was = on_top;
        let skip_under = !app.standby && app.refresh.is_none() && (full_app || spot_ready || g.frost_keep);
        if !g.frost_keep && sheet {
            under_at = Instant::now();
        }
        if skip_under {
            // nothing: the screen on top covers it all
        } else if let Some(t) = app.refresh {
            draw_refresh(&mut g, t);
        } else if app.standby {
            draw_standby(&mut g, &mut app);
            // a few pixels' walk, a new spot each minute, so the clock never sits still
            let m = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) / 60) as i32;
            const WALK: [(i32, i32); 8] = [(0, 0), (4, 2), (6, -3), (2, -6), (-3, -4), (-6, 1), (-4, 5), (1, 4)];
            let (dx, dy) = WALK[(m % 8) as usize];
            g.shift(dx, dy);
        } else if app.switcher.is_some() {
            switcher::draw(&mut g, &mut app);
        } else if app.now {
            let st = app.music.clone();
            let (badge, detail) = st.song.as_ref().map(|s| saranpod_ui::nowplaying::quality(s, None)).unwrap_or_default();
            let badge = if st.buffering { "Buffering…".to_string() } else { badge };
            let np = saranpod_ui::nowplaying::Np { st: &st, art: app.art.as_ref(), bg: app.art_bg.as_ref(), accent: app.theme.accent, badge, detail };
            app.npui.draw(&mut g, &app.sys, app.np_style, &np);
            if st.song.is_none() {
                app.now = false;
            }
        } else if app.set.is_some() {
            settings::draw(&mut g, &mut app);
        } else if let Some(sel) = app.widgets {
            draw_widgets_page(&mut g, &mut app, sel);
        } else if app.lib.is_some() && app.stack.is_empty() {
            draw_library(&mut g, &mut app);
        } else if app.stack.is_empty() {
            if !(app.home_partial && draw_home_partial(&mut g, &mut app)) {
                draw_home(&mut g, &mut app);
            }
        } else {
            draw_screen(&mut g, &mut app);
        }
        if app.spot.is_some() {
            spotlight::draw(&mut g, &mut app);
        }
        if app.apps.open.is_some() && !(app.cc.is_some() && g.frost_keep) {
            let accent = app.theme.accent;
            app.apps.draw(&mut g, accent, &app.sys);
        }
        if let Some(sel) = app.cc {
            draw_cc(&mut g, &mut app, sel);
        }
        if let Some(w) = app.apps.watcher.as_ref() {
            w.draw_alert(&mut g);
        }
        if let Some((s, _)) = app.toast.clone() {
            wd::toast(&mut g, &s);
        }
        island.draw(&mut g);
        dynamic.draw(&mut g);
        // over everything: nothing of yours shows behind it
        if app.pad.is_some() && !app.standby {
            owner::draw(&mut g, &mut app);
        }
        if let Some((w, _)) = &rings {
            stock::draw_ringing(&mut g, w);
        }
        if DEV_HUD.load(std::sync::atomic::Ordering::Relaxed) {
            let t = hud_text(hud_ms);
            let w = g.fonts.width(F::Semi, size::CAPTION, &t) + 28.0;
            g.pill(16.0, H as f32 - 44.0, w, 32.0, 16.0, 0xcc000000);
            g.text(F::Semi, size::CAPTION, &t, 30.0, H as f32 - 22.0, color::GREEN, Align::Left);
        }
        saranpod_ui::motion::end_frame();
        g.maybe_shot();
        let t_paint = t_draw.elapsed();
        if let (Some(b), Some(m)) = (before, mover.as_mut()) {
            m.play(&g, b, &mut canvas, &mut tex, &sdl_events);
        }
        let now = (app.home_edit && screen.starts_with("home")).then(|| (app.cfg.page, alive::places(&app)));
        if let (Some(m), Some(a), Some(b)) = (mover.as_mut(), &stood, &now) {
            // (held down it runs across the page: no waiting for each step)
            if a.0 == b.0 && !held.is_some_and(|h| h.1.elapsed() > Duration::from_millis(300)) {
                m.glide(&g, &anim::moved(&a.1, &b.1), &mut canvas, &sdl_events);
            }
        }
        stood = now;
        saranpod_ui::filter::through(g.px.data(), |px| tex.update(None, px, (W * 4) as usize).ok());
        canvas.copy(&tex, None, None).ok();
        canvas.present();
        hud_ms = t_draw.elapsed().as_secs_f32() * 1000.0;
        // frame timing, for tuning: touch /tmp/saranpod-prof to log it every 30 frames
        if prof_check.elapsed() > Duration::from_secs(2) {
            prof_check = Instant::now();
            prof.0 = std::path::Path::new("/tmp/saranpod-prof").exists();
            PROF_ON.store(prof.0, std::sync::atomic::Ordering::Relaxed);
        }
        if prof.0 {
            // per screen: frames, total draw, total with upload, slowest
            let e = prof_by.entry(screen).or_insert((0u32, 0f32, 0f32, 0f32));
            let (p, f) = (t_paint.as_secs_f32() * 1000.0, t_draw.elapsed().as_secs_f32() * 1000.0);
            e.0 += 1;
            e.1 += p;
            e.2 += f;
            e.3 = e.3.max(f);
            {
                use std::sync::atomic::Ordering::Relaxed;
                let (hit, miss, us) = (gfx::LENS_HIT.swap(0, Relaxed), gfx::LENS_MISS.swap(0, Relaxed), gfx::LENS_US.swap(0, Relaxed));
                let (iu, inn) = (ICON_US.swap(0, Relaxed), ICON_N.swap(0, Relaxed));
                log(&format!("frame {screen}: {f:.1} ms (glass {hit} reused, {miss} new, {:.1} ms; {inn} icons {:.1} ms; upload {:.1} ms)", us as f32 / 1000.0, iu as f32 / 1000.0, f - p));
            }
            if e.0 == 30 {
                log(&format!("frames {screen}: draw {:.1} ms, with upload {:.1} ms, slowest {:.1} ms (30)", e.1 / 30.0, e.2 / 30.0, e.3));
                *e = (0, 0.0, 0.0, 0.0);
            }
        }
    }
    write_resume(&mut app);
    app.sys.backlight(true);
    saranpod_ui::sys::boost_end();
    log("SaranPod theme exit");
}


#[cfg(test)]
mod console_tests {
    use super::*;

    #[test]
    fn an_added_emulator_has_a_console() {
        let have = vec!["Game Boy (GB)".to_string(), "My 3DO things (3DO)".to_string()];
        let emus: Vec<String> = ["3DO", "ARDENS", "GB", "NEW"].map(String::from).to_vec();
        // one with a folder already, whatever its name, isn't listed twice
        assert_eq!(without_folder(&emus, &have), ["Arduboy (ARDENS)", "NEW (NEW)"]);
        // and the folder's name leads back to the emulator
        for (t, _) in MORE_CONSOLES {
            assert_eq!(tag(&console_folder(t)).as_deref(), Some(t));
        }
    }

    #[test]
    fn a_game_in_a_folder_opens_its_disc() {
        let d = std::env::temp_dir().join(format!("saran-disc-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(game_in(&d), d);
        std::fs::write(d.join("a.bin"), "").unwrap();
        assert_eq!(game_in(&d), d.join("a.bin"));
        std::fs::write(d.join("b.cue"), "").unwrap();
        assert_eq!(game_in(&d), d.join("b.cue"));
        std::fs::write(d.join("c.m3u"), "").unwrap();
        assert_eq!(game_in(&d), d.join("c.m3u"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
