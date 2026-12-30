//! Where Saran keeps everything, by kind. docs/settings.md lists every file and key.
//!
//!   /usr/saranpod/defaults/   Saran's defaults: shipped, replaced by every install, never
//!                             written on the Brick. Same file names as settings/.
//!   /usr/saranpod/data/
//!     settings/               the person's choices (Settings, Control Centre). Each setting is
//!                             read from here first, then from defaults/; deleting a file
//!                             resets those settings.
//!     private/                accounts, passwords and keys (owner-only, never shared or logged)
//!     state/                  what Saran records itself (battery history, recently used, …)
//!     cache/                  worked out again when deleted
//!
//! Saran up to 1.0.1 kept all of these together in data/: boot.sh moves them once.

pub const DEFAULTS: &str = "/usr/saranpod/defaults";
pub const DATA: &str = "/usr/saranpod/data";
pub const SETTINGS: &str = "/usr/saranpod/data/settings";
pub const PRIVATE: &str = "/usr/saranpod/data/private";
pub const STATE: &str = "/usr/saranpod/data/state";
pub const CACHE: &str = "/usr/saranpod/data/cache";

// ---- every file, by kind (docs/settings.md has each key and its default) ----

// settings/: the person's choices; Saran's defaults for them are in defaults/ by the same name
/// Home: look of Home, clock, dock, widgets, light buttons, Auto-Lock, StandBy (key=value)
pub const THEME: &str = "theme.cfg";
/// brightness, volumes, colour, Wi-Fi and Bluetooth on or off (key=value)
pub const HW: &str = "hw.cfg";
/// the built-in apps' options: weather place and units, calculator, flashlight, clocks (key=value)
pub const APPS: &str = "apps.cfg";
/// the Clock app's alarms, one a line (hw/src/alarm.rs)
pub const ALARMS: &str = "alarms.cfg";
/// Glass, Noir or Liquid
pub const LOOK: &str = "look";
/// accent colour key
pub const ACCENT: &str = "accent";
/// how a loved song is marked: heart or star
pub const LOVE: &str = "love";
/// StandBy's clock (ui/src/standby.rs, FACES)
pub const STANDBY_FACE: &str = "standby-face";
pub const LOCK_AFTER: &str = "lock-after";
pub const LOCK_THEME: &str = "lock-theme";
pub const LOCK_LAYOUT: &str = "lock-layout";
/// font family key
pub const FONT: &str = "font";
/// glass shape: corners, smoothness, tint, edge, refraction, fringe, highlight, blur (key=value)
pub const SHAPE: &str = "shape";
/// text size (a scale, 1 = default)
pub const TEXT_SIZE: &str = "textsize";
/// Dark or light: dark, light or auto
pub const MODE: &str = "mode";
/// Colour Filters: which one, how strong (0 to 10), the tint's colour (0 to 11)
pub const FILTER: &str = "filter";
/// how vivid the wallpaper is shown, 0 to 15 (0 = the photo as it is)
pub const VIVID: &str = "vivid";
/// Now Playing style and widget style (key=value)
pub const STYLE: &str = "style.cfg";
/// default music app
pub const MUSIC_APP: &str = "music-app";
/// apps hidden from the App Library (one launch path a line)
pub const HIDDEN_APPS: &str = "hidden-apps";
/// Home mode: on, voices, quiet hours, reminders (key=value)
pub const HOME_MODE: &str = "homemode.cfg";
/// the icon chosen for each Bluetooth device (address=icon)
pub const BT_ICONS: &str = "bt-icons";
/// present: Saran's SSH server stays off
pub const SSH_OFF: &str = "ssh-off";

// private/: accounts, passwords, keys
/// Memos address and token, Claude bridge and key, TV address (key=value)
pub const ACCOUNTS: &str = "accounts.cfg";
/// Navidrome server, user, API key (or token), quality, home Wi-Fi (UIPod's format)
pub const NAVIDROME: &str = "navidrome.cfg";
/// Saran's ADB key for the TV remote
pub const ADB_KEY: &str = "adbkey";
/// Claude approvals switched on
pub const CLAUDE_APPROVALS: &str = "claude-approvals";

// state/: what Saran records itself
/// battery history, for Battery's graph
pub const BATTERY_LOG: &str = "battery-log";
/// charge cycles counted by Saran
pub const BATTERY_CYCLES: &str = "battery-cycles";
/// recently used apps (Home)
pub const RECENTS: &str = "recents.cfg";
/// side switch, headphones in, sound output (set by sysd as they change)
pub const HW_LIVE: &str = "hw-live.cfg";
/// the time zone first start set, or "kept"
pub const TZ_AUTO: &str = "tz-auto";
/// what Home mode has said today
pub const HOME_MODE_SAID: &str = "homemode-said.txt";

// cache/: worked out again when deleted
/// where the Brick is (from Weather), for Home mode's Rahu Kalam
pub const PLACE: &str = "place.cfg";
/// App Library categories looked up for apps

/// The keys of the old apps.cfg that are accounts (now in private/accounts.cfg).
pub const ACCOUNT_KEYS: [&str; 5] = ["memos_url", "memos_token", "bridge", "bridge_key", "tv"];

/// A file of the person's choices, by name ("theme.cfg").
pub fn settings(name: &str) -> String {
    format!("{SETTINGS}/{name}")
}

/// An account, password or key file.
pub fn private(name: &str) -> String {
    format!("{PRIVATE}/{name}")
}

/// A file Saran records itself.
pub fn state(name: &str) -> String {
    format!("{STATE}/{name}")
}

/// A file Saran can work out again.
pub fn cache(name: &str) -> String {
    format!("{CACHE}/{name}")
}

/// Saran's default for a settings file.
pub fn default(name: &str) -> String {
    format!("{DEFAULTS}/{name}")
}

/// A key=value settings file with the person's lines first and Saran's defaults after, so
/// whatever looks up the first "key=" line gets the person's value when there is one.
pub fn text(name: &str) -> String {
    let mine = std::fs::read_to_string(settings(name)).unwrap_or_default();
    let ours = std::fs::read_to_string(default(name)).unwrap_or_default();
    format!("{mine}\n{ours}")
}

/// One key from a key=value settings file: the person's, else Saran's default (empty = unset).
pub fn get(name: &str, key: &str) -> Option<String> {
    text(name).lines().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_string())).filter(|v| !v.is_empty())
}

/// A one-value settings file ("look", "font"): the person's choice, else Saran's default.
pub fn value(name: &str) -> Option<String> {
    let read = |p: String| std::fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    read(settings(name)).or_else(|| read(default(name)))
}

/// A key=value file with Saran's defaults first and the person's lines after, for readers
/// where the last line of a key wins.
pub fn layered(name: &str) -> String {
    let mine = std::fs::read_to_string(settings(name)).unwrap_or_default();
    let ours = std::fs::read_to_string(default(name)).unwrap_or_default();
    format!("{ours}\n{mine}")
}

/// One account value (private/accounts.cfg; empty = unset).
pub fn account(key: &str) -> Option<String> {
    std::fs::read_to_string(private(ACCOUNTS)).ok()?.lines().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_string())).filter(|v| !v.is_empty())
}

/// An address as typed, made whole: "10.0.0.5:2283" is http, a name on the internet https.
pub fn address(v: &str) -> String {
    let v = v.trim().trim_end_matches('/').trim_end_matches("/api").trim_end_matches('/');
    if v.is_empty() || v.contains("://") {
        return v.into();
    }
    let host = v.split([':', '/']).next().unwrap_or("");
    let home = host.parse::<std::net::Ipv4Addr>().is_ok() || !host.contains('.') || host.ends_with(".local");
    format!("{}://{v}", if home { "http" } else { "https" })
}

/// Set one account value (private/accounts.cfg), keeping the other lines.
pub fn set_account(key: &str, value: &str) -> std::io::Result<()> {
    let p = private(ACCOUNTS);
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    let mut out: String = old.lines().filter(|l| l.split_once('=').map(|(k, _)| k.trim() != key).unwrap_or(true)).map(|l| format!("{l}\n")).collect();
    out.push_str(&format!("{key}={value}\n"));
    write_private(&p, &out)
}

/// Write a file of the person's choices (making the folder when it's the first).
pub fn write(name: &str, body: &str) -> std::io::Result<()> {
    let _ = std::fs::create_dir_all(SETTINGS);
    std::fs::write(settings(name), body)
}

/// Write a file only its owner may read, whole or not at all.
pub fn write_private(path: &str, body: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(d) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = format!("{path}.new");
    let _ = std::fs::remove_file(&tmp);
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?.write_all(body.as_bytes())?;
    std::fs::rename(tmp, path)
}

/// Accounts and keys an earlier Saran left in settings/ go to private/ (run at each start;
/// normally there is nothing to do). What private/ already has wins.
pub fn move_private() {
    let old = settings(ACCOUNTS);
    if let Ok(t) = std::fs::read_to_string(&old) {
        let kept = t.lines().filter_map(|l| l.split_once('=')).all(|(k, v)| account(k.trim()).is_some() || v.trim().is_empty() || set_account(k.trim(), v.trim()).is_ok());
        if kept {
            let _ = std::fs::remove_file(old);
        }
    }
    for e in std::fs::read_dir(SETTINGS).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with("airplay-") && n.ends_with(".keys") {
            let to = private(&n);
            if std::path::Path::new(&to).exists() || std::fs::read_to_string(e.path()).is_ok_and(|b| write_private(&to, &b).is_ok()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// How a request signs in to Navidrome, from navidrome.cfg's text: the API key, else a salted
/// token, else (a file from an older Saran or UIPod) a token made from its password.
pub fn navidrome_auth(cfg: &str) -> String {
    let get = |k: &str| cfg.lines().find_map(|l| l.split_once('=').filter(|(a, _)| a.trim() == k).map(|(_, v)| v.trim())).unwrap_or("");
    let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    if !get("api_key").is_empty() {
        // (a user name beside a key is refused)
        return format!("apiKey={}", enc(get("api_key")));
    }
    let (token, salt) = match (get("token"), get("salt")) {
        ("", _) | (_, "") => navidrome_token(get("password")),
        (t, s) => (t.to_string(), s.to_string()),
    };
    format!("u={}&t={}&s={}", enc(get("username")), enc(&token), enc(&salt))
}

/// A salted token that stands in for a password: (token, salt).
pub fn navidrome_token(password: &str) -> (String, String) {
    let salt = random_text(16);
    (format!("{:x}", md5::compute(format!("{password}{salt}"))), salt)
}

/// Random letters and digits, from the system.
pub fn random_text(len: usize) -> String {
    use std::io::Read;
    const SET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut out = String::new();
    let mut f = std::fs::File::open("/dev/urandom").expect("/dev/urandom");
    while out.len() < len {
        let mut b = [0u8; 32];
        f.read_exact(&mut b).expect("random");
        // (248 = 4 x 62: every letter equally likely)
        out.extend(b.iter().filter(|b| **b < 248).map(|b| SET[*b as usize % 62] as char).take(len - out.len()));
    }
    out
}

/// Reduce Motion (Settings › Display) is on while this file is there.
pub const REDUCE_MOTION: &str = "reduce-motion";

pub fn reduce_motion() -> bool {
    std::path::Path::new(&settings(REDUCE_MOTION)).exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navidrome_sign_in() {
        assert_eq!(navidrome_auth("username=a b\napi_key=nds_X\npassword=p"), "apiKey=nds_X");
        assert_eq!(navidrome_auth("username=a b\ntoken=t\nsalt=s\n"), "u=a%20b&t=t&s=s");
        let q = navidrome_auth("username=me\npassword=pw");
        let salt = q.split("&s=").nth(1).unwrap();
        assert!(q.contains(&format!("&t={:x}&", md5::compute(format!("pw{salt}")))) && !q.contains("pw"));
        assert_eq!(random_text(22).len(), 22);
    }
}
