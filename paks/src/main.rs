//! saranpod-paks: NextUI/MinUI pak apps drawn in Saran's design language, without changing the paks.
//!
//! Many paks are shell scripts that draw nothing themselves: they call the small helper programs
//! `minui-list` (menus), `minui-presenter` (messages / pictures) and `minui-keyboard` (typing).
//! This one binary answers to all three names, with the same command-line options and exit codes,
//! so a pak's script works unchanged but every screen it shows is Saran glass.
//!
//!   saranpod-paks run '<pak>/launch.sh'   start a pak: our helpers are bind-mounted over the copies
//!                                         the pak bundles (removed again when it exits)
//!   minui-list / minui-presenter / minui-keyboard   (called by the pak, through those mounts)
mod keyboard;
mod list;
mod presenter;
mod show;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Shared helper programs that paks call to draw their screens; each is answered in Saran's style.
const HELPERS: [&str; 7] = ["minui-list", "minui-presenter", "minui-keyboard", "minui-power-control", "show2.elf", "say", "say.elf"];
/// Copies outside the pak that paks call by full path (NextUI's own folder).
const SYSTEM_HELPERS: [&str; 2] = ["/mnt/SDCARD/.system/tg5040/bin/show2.elf", "/mnt/SDCARD/.system/tg5040/bin/say.elf"];

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    let name = argv.first().map(|a| a.rsplit('/').next().unwrap_or(a).to_string()).unwrap_or_default();
    // platform builds are named like minui-list-tg5040 or minui-presenter-nextui
    let name = HELPERS.iter().find(|h| name.starts_with(&format!("{h}-"))).map(|h| h.to_string()).unwrap_or(name);
    let rest = argv[1..].to_vec();
    let code = match helper(&name, &rest) {
        Some(c) => c,
        None => match rest.first().map(String::as_str) {
            Some("run") if rest.len() > 1 => run(&rest[1], &rest[2..]),
            Some("adopt") => {
                adopt();
                0
            }
            Some("stop-background") => stop_background(rest.get(1).map(String::as_str)),
            Some("background") => {
                for (name, pids) in background() {
                    println!("{name}: {}", pids.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(" "));
                }
                0
            }
            Some(h) if HELPERS.contains(&h) || h == "show2" => helper(h, &rest[1..]).unwrap_or(1),
            _ => {
                eprintln!("usage: saranpod-paks run <pak>/launch.sh  |  saranpod-paks minui-list|minui-presenter|minui-keyboard ...");
                1
            }
        },
    };
    std::process::exit(code);
}

/// Run the helper called `name`, if it is one of ours.
fn helper(name: &str, args: &[String]) -> Option<i32> {
    Some(match name {
        "minui-list" => list::main(Args::parse(args)),
        "minui-presenter" => presenter::main(Args::parse(args)),
        "minui-keyboard" => keyboard::main(Args::parse(args)),
        "minui-power-control" => show::power_control(),
        "show2.elf" | "show2" => show::show2(Args::parse(args)),
        "say" | "say.elf" => show::say(args),
        _ => return None,
    })
}

// ---------------------------------------------------------------- launcher

/// Every bundled helper inside a pak (any platform folder), at most a few levels down.
fn find_helpers(dir: &std::path::Path, depth: u32, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() && depth > 0 {
            find_helpers(&p, depth - 1, out);
        } else if ft.is_file() {
            let n = e.file_name().to_string_lossy().to_string();
            // also platform builds such as minui-list-tg5040 / minui-presenter-nextui
            if HELPERS.iter().any(|h| n == *h || n.starts_with(&format!("{h}-"))) {
                out.push(p);
            }
        }
    }
}

fn cstr(s: &str) -> std::ffi::CString {
    std::ffi::CString::new(s).unwrap_or_default()
}

fn run(launch: &str, extra: &[String]) -> i32 {
    let launch_p = std::path::Path::new(launch);
    let pak = launch_p.parent().unwrap_or(std::path::Path::new("/"));
    let me = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| "/usr/saranpod/bin/saranpod-paks".into());

    // 1. our helpers over the pak's own copies (a bind mount changes nothing on the SD card)
    let mut found = vec![];
    find_helpers(pak, 4, &mut found);
    found.extend(SYSTEM_HELPERS.iter().map(std::path::PathBuf::from).filter(|p| p.is_file()));
    let mut mounted = vec![];
    for f in &found {
        let t = f.to_string_lossy().to_string();
        // a pak that was force-closed last time never got its covers taken off: take them
        // off now, or every launch would stack one more mount on the same file
        for _ in 0..16 {
            if unsafe { libc::umount2(cstr(&t).as_ptr(), libc::MNT_DETACH) } != 0 {
                break;
            }
        }
        let r = unsafe { libc::mount(cstr(&me).as_ptr(), cstr(&t).as_ptr(), std::ptr::null(), libc::MS_BIND, std::ptr::null()) };
        if r == 0 {
            mounted.push(t);
        } else {
            eprintln!("saranpod-paks: could not cover {t}");
        }
    }
    // 2. and for paks that expect the helpers on PATH
    let compat = "/tmp/saranpod-paks-bin";
    let _ = std::fs::create_dir_all(compat);
    for h in HELPERS {
        let l = format!("{compat}/{h}");
        let _ = std::fs::remove_file(&l);
        let _ = std::os::unix::fs::symlink(&me, &l);
    }
    let path = format!("{compat}:/mnt/SDCARD/.system/tg5040/bin:/usr/trimui/bin:{}", std::env::var("PATH").unwrap_or_default());

    // opening a pak again re-attaches to its background part, so it is no longer "left behind"
    let pak_name = pak.file_name().map(|n| n.to_string_lossy().trim_end_matches(".pak").to_string()).unwrap_or_default();
    let _ = std::fs::remove_file(format!("{BG}/{pak_name}"));

    let status = std::process::Command::new("/bin/sh").arg(launch).args(extra).current_dir(pak).envs(nextui_env()).env("PATH", path).status();

    for t in mounted.iter().rev() {
        unsafe { libc::umount2(cstr(t).as_ptr(), libc::MNT_DETACH) };
    }
    // 3. anything the pak left running (e.g. UIPod's background player) is remembered, so Music
    //    can stop it before it plays: never two sounds at once
    let left = pak_processes(&pak.to_string_lossy());
    if !left.is_empty() {
        let _ = std::fs::create_dir_all(BG);
        let pids: Vec<String> = left.iter().map(|p| p.to_string()).collect();
        let _ = std::fs::write(format!("{BG}/{pak_name}"), pids.join(" "));
    }
    // 4. put back what the pak may have changed: CPU speed, LEDs, volume, brightness, colour
    let _ = std::process::Command::new("/usr/saranpod/bin/saranpod-sysd").arg("restore").status();
    status.ok().and_then(|s| s.code()).unwrap_or(1)
}

const BG: &str = "/tmp/saranpod-bg";
const APPS_DIR: &str = "/mnt/UDISK/Apps";
const CARD_APPS: &str = "/mnt/SDCARD/Tools/tg5040";

fn mount_points() -> Vec<String> {
    std::fs::read_to_string("/proc/mounts").unwrap_or_default().lines().filter_map(|l| l.split_whitespace().nth(1).map(|m| m.replace("\\040", " "))).collect()
}

fn sh(cmd: &str, args: &[&str]) -> bool {
    std::process::Command::new(cmd).args(args).status().map(|s| s.success()).unwrap_or(false)
}

/// Move apps from the card into internal memory (`saranpod-paks adopt`). Not run
/// automatically: apps the user adds stay on the card; this is a manual tool for making an
/// app part of the stock set. Each card folder becomes a view (bind mount) of the internal one.
fn adopt() {
    let mounts = mount_points();
    if !mounts.iter().any(|m| m == "/mnt/SDCARD") || !mounts.iter().any(|m| m == "/mnt/UDISK") {
        return; // no card (or no internal storage): nothing to move
    }
    let Ok(rd) = std::fs::read_dir(CARD_APPS) else { return };
    let _ = std::fs::create_dir_all(APPS_DIR);
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let card = format!("{CARD_APPS}/{name}");
        if !name.ends_with(".pak") || name.starts_with("SaranPod") || mounts.contains(&card) || !e.path().join("launch.sh").is_file() {
            continue;
        }
        let dest = format!("{APPS_DIR}/{name}");
        let tmp = format!("{dest}.moving");
        let _ = std::fs::remove_dir_all(&tmp);
        if !sh("cp", &["-a", &card, &tmp]) {
            eprintln!("saranpod-paks: could not move {name} to internal memory");
            let _ = std::fs::remove_dir_all(&tmp);
            continue;
        }
        // a newer copy on the card (reinstalled or updated there) replaces the internal one
        if std::path::Path::new(&dest).exists() {
            let old = format!("{APPS_DIR}/.replaced/{name}");
            let _ = std::fs::create_dir_all(format!("{APPS_DIR}/.replaced"));
            let _ = std::fs::remove_dir_all(&old);
            let _ = std::fs::rename(&dest, &old);
        }
        if std::fs::rename(&tmp, &dest).is_err() {
            continue;
        }
        let _ = std::fs::remove_dir_all(&card);
        let _ = std::fs::create_dir_all(&card);
        let ok = unsafe { libc::mount(cstr(&dest).as_ptr(), cstr(&card).as_ptr(), std::ptr::null(), libc::MS_BIND, std::ptr::null()) } == 0;
        eprintln!("saranpod-paks: moved {name} to internal memory{}", if ok { "" } else { " (not shown on the card)" });
    }
}
/// App settings (NextUI's .userdata), in internal memory. boot.sh also shows this folder
/// at /mnt/SDCARD/.userdata for apps that use that path directly.
const USERDATA: &str = "/mnt/UDISK/userdata";
/// Where paks write their logs (shown in Settings › System › Logs).
const TMP_LOGS: &str = "/tmp/logs";

/// The environment NextUI gives every pak (MinUI.pak/launch.sh), so paks written for NextUI find
/// their folders, libraries and the device name.
fn nextui_env() -> Vec<(String, String)> {
    let sd = "/mnt/SDCARD";
    let plat = "tg5040";
    let sys = format!("{sd}/.system/{plat}");
    // app settings live in internal memory, so apps keep them with no SD card in
    let user = format!("{USERDATA}/{plat}");
    let get = |k: &str| std::env::var(k).unwrap_or_default();
    let mut v: Vec<(String, String)> = vec![
        ("PLATFORM".into(), plat.into()),
        ("DEVICE".into(), "brick".into()),
        ("IS_NEXT".into(), "yes".into()),
        ("SDCARD_PATH".into(), sd.into()),
        ("BIOS_PATH".into(), format!("{sd}/Bios")),
        ("ROMS_PATH".into(), format!("{sd}/Roms")),
        ("SAVES_PATH".into(), format!("{sd}/Saves")),
        ("CHEATS_PATH".into(), format!("{sd}/Cheats")),
        ("SYSTEM_PATH".into(), sys.clone()),
        ("CORES_PATH".into(), format!("{sys}/cores")),
        ("USERDATA_PATH".into(), user.clone()),
        ("SHARED_USERDATA_PATH".into(), format!("{USERDATA}/shared")),
        // in memory: the SD card is mounted "sync", where each log line costs about a
        // quarter of a second, and paks that trace every step (set -x) crawled for minutes
        ("LOGS_PATH".into(), { let _ = std::fs::create_dir_all(TMP_LOGS); TMP_LOGS.into() }),
        ("HOOKS_PATH".into(), format!("{user}/.hooks")),
        ("HOME".into(), user.clone()),
        ("LD_LIBRARY_PATH".into(), format!("{sys}/lib:/usr/trimui/lib:{}", get("LD_LIBRARY_PATH")).trim_end_matches(':').to_string()),
    ];
    v.push(("TRIMUI_MODEL".into(), "Trimui Brick".into())); // what NextUI reads out of MainUI
    v
}

/// Processes running a program from inside `dir` (or with it on their command line).
fn pak_processes(dir: &str) -> Vec<i32> {
    let me = std::process::id() as i32;
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir("/proc") else { return out };
    for e in rd.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else { continue };
        if pid == me {
            continue;
        }
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).map(|b| String::from_utf8_lossy(&b).replace('\0', " ")).unwrap_or_default();
        if exe.starts_with(dir) || cmd.contains(dir) {
            out.push(pid);
        }
    }
    out
}

/// Background paks that are still alive: (pak name, pids).
fn background() -> Vec<(String, Vec<i32>)> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(BG) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let pids: Vec<i32> = std::fs::read_to_string(e.path()).unwrap_or_default().split_whitespace().filter_map(|p| p.parse().ok()).filter(|p| unsafe { libc::kill(*p, 0) } == 0).collect();
        if pids.is_empty() {
            let _ = std::fs::remove_file(e.path());
        } else {
            out.push((name, pids));
        }
    }
    out
}

/// Stop background paks (all, or one by name): asked nicely first, then for sure.
fn stop_background(only: Option<&str>) -> i32 {
    for (name, pids) in background() {
        if only.is_some_and(|o| o != name) {
            continue;
        }
        for p in &pids {
            unsafe { libc::kill(*p, libc::SIGTERM) };
        }
        for _ in 0..15 {
            if pids.iter().all(|p| unsafe { libc::kill(*p, 0) } != 0) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        for p in &pids {
            unsafe { libc::kill(*p, libc::SIGKILL) };
        }
        let _ = std::fs::remove_file(format!("{BG}/{name}"));
        eprintln!("stopped {name} in the background");
    }
    0
}

// ---------------------------------------------------------------- command line

pub struct Args {
    vals: HashMap<String, String>,
    flags: HashSet<String>,
}

const BOOL_FLAGS: &[&str] = &[
    "disable-auto-sleep",
    "hide-hardware-group",
    "show-hardware-group",
    "always-show-confirm",
    "alphabetic-scroll",
    "quit-after-last-item",
    "show-pill",
    "action-show",
    "confirm-show",
    "cancel-show",
    "inaction-show",
    "disable-auto-wrap",
    "show-time-left",
];

impl Args {
    fn parse(a: &[String]) -> Args {
        let mut vals = HashMap::new();
        let mut flags = HashSet::new();
        let mut i = 0;
        while i < a.len() {
            if let Some(k) = a[i].strip_prefix("--") {
                if let Some((k, v)) = k.split_once('=') {
                    vals.insert(k.to_string(), v.to_string());
                } else if BOOL_FLAGS.contains(&k) || i + 1 >= a.len() {
                    flags.insert(k.to_string());
                } else {
                    vals.insert(k.to_string(), a[i + 1].clone());
                    i += 1;
                }
            }
            i += 1;
        }
        Args { vals, flags }
    }
    pub fn get(&self, k: &str) -> Option<&str> {
        self.vals.get(k).map(String::as_str)
    }
    pub fn or<'a>(&'a self, k: &str, d: &'a str) -> &'a str {
        self.get(k).unwrap_or(d)
    }
    pub fn flag(&self, k: &str) -> bool {
        self.flags.contains(k) || self.get(k) == Some("true")
    }
    pub fn button(&self, k: &str, d: Option<K>) -> Option<K> {
        match self.get(k).map(|s| s.to_ascii_uppercase()) {
            Some(s) => K::from_name(&s),
            None => d,
        }
    }
}

/// "SAVE" → "Save": hint labels in Saran are title case.
pub fn title_case(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut c = lower.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

pub fn hex(s: &str) -> Option<u32> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    u32::from_str_radix(h, 16).ok().map(|v| 0xff000000 | v)
}

pub use saranpod_ui::app::{K, Ui, install_signals, signalled, take_usr1};

/// Write the result where the pak asked (or to stdout).
pub fn write_out(loc: Option<&str>, s: &str) {
    match loc {
        Some(p) if p != "-" => {
            let _ = std::fs::write(p, s);
        }
        _ => println!("{s}"),
    }
}
