//! Problem report: one short text file a person can read and send when something doesn't work.
//!
//! It picks only the trouble out of the journal (crashes, apps that failed and their last
//! errors, what the kernel complained about) and says what the device is. Nothing private goes
//! in: saved accounts, addresses, network names, keys and the names of the person's files are
//! taken out (`clean`), and Settings shows the finished text before anyone sends it.
use crate::{conf, journal};
use std::fs::read_to_string;

pub const NAME: &str = "Saran-report.txt";
/// Different problems in one report, newest first.
const MOST: usize = 30;
/// Lines kept of one problem.
const LINES: usize = 14;
/// How much of a day's journal is read (its end).
const READ: u64 = 512 * 1024;

/// Words whose value must never be shown, in "word=value", "word: value" and "word value".
const SECRET: [&str; 12] = ["pass", "token", "key", "secret", "auth", "cookie", "ssid", "psk", "user", "login", "account", "bearer"];

fn is_secret(w: &str) -> bool {
    let w = w.to_ascii_lowercase();
    SECRET.iter().any(|s| w.contains(s))
}

fn is_address(w: &str) -> bool {
    let w = w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    let host = w.split(['/', ':']).next().unwrap_or("");
    let v4 = host.split('.').count() == 4 && host.split('.').all(|p| p.parse::<u8>().is_ok());
    let hex = w.split([':', '-']).filter(|p| !p.is_empty()).all(|p| p.len() <= 4 && p.chars().all(|c| c.is_ascii_hexdigit()));
    let email = w.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.'));
    v4 || email || w.contains("://") || w.contains("www.") || (hex && w.matches([':', '-']).count() >= 4)
}

/// A key or token by its looks: long, letters and digits mixed.
fn is_key(w: &str) -> bool {
    let w = w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    w.len() >= 20 && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_+=.".contains(c)) && w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(|c| c.is_ascii_alphabetic())
}

/// Files on the card and in internal memory: an app's folder stays, the person's files don't.
fn hide_files(l: &str) -> String {
    let mut out = String::new();
    let mut rest = l;
    while let Some(i) = rest.find("/mnt/") {
        let quote = rest[..i].chars().last().filter(|c| "'\"`".contains(*c));
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        // a name may have spaces: it ends at its quote, else at ": " (no card allows a colon in a name)
        let end = match quote {
            Some(q) => rest.find(q),
            None => rest.find(": ").into_iter().chain(rest.find(['\'', '"'])).min(),
        }
        .unwrap_or(rest.len());
        match rest[..end].find(".pak") {
            Some(p) => {
                let stop = rest[p + 4..end].find(char::is_whitespace).map_or(end, |s| p + 4 + s);
                // inside an app's folder only its own start file is named
                out.push_str(&rest[..p + 4]);
                out.push_str(match &rest[p + 4..stop] {
                    "/launch.sh" => "/launch.sh",
                    "" => "",
                    _ => "/<file>",
                });
                rest = &rest[stop..];
            }
            None => {
                out.push_str("<file>");
                rest = &rest[end..];
            }
        }
    }
    out + rest
}

/// What is between double quotes is often a title or a name: only plain error words stay.
fn hide_quoted(l: &str) -> String {
    const FINE: [&str; 9] = ["no such", "not found", "denied", "refused", "failed", "invalid", "error", "timed out", "unreachable"];
    l.split('"').enumerate().map(|(i, p)| if i % 2 == 0 || FINE.iter().any(|f| p.to_ascii_lowercase().contains(f)) || p.contains("/mnt/") || p.contains("<file>") || p.contains(".pak") { p.to_string() } else { "…".into() }).collect::<Vec<_>>().join("\"")
}

/// One line without anything private. `known`: values that must go wherever they are.
pub fn clean(l: &str, known: &[String]) -> String {
    let mut l = l.to_string();
    for k in known.iter().filter(|k| k.chars().count() >= 4) {
        l = l.replace(k.as_str(), "<hidden>");
    }
    let l = hide_quoted(&hide_files(&l));
    let mut next = false; // the word before said "password"
    l.split(' ')
        .map(|w| {
            if w.is_empty() {
                return String::new();
            }
            if next {
                // "login as …", "password is …": the value is still to come
                let filler = matches!(w, "=" | ":" | "is" | "as" | "for" | "name");
                next = filler || is_secret(w); // "Bearer …"
                return if filler { w.to_string() } else { "<hidden>".into() };
            }
            if is_address(w) {
                return "<address>".into();
            }
            if let Some(i) = w.find(['=', ':']).filter(|i| is_secret(&w[..*i]) && !w[*i..].starts_with("::")) {
                next = i + 1 == w.len();
                return if next { w.to_string() } else { format!("{}<hidden>", &w[..=i]) };
            }
            next = is_secret(w) && w.chars().all(|c| c.is_ascii_alphabetic());
            if is_key(w) { "<hidden>".into() } else { w.to_string() }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// "12-26 21:03:05 home: text" → (when, who, text)
fn parts(l: &str) -> Option<(&str, &str, &str)> {
    let when = l.get(..14)?;
    let (who, text) = l.get(15..)?.split_once(": ")?;
    Some((when, who, text))
}

/// The problems in a journal, oldest first: when each happened and its lines.
fn problems(text: &str) -> Vec<(String, Vec<String>)> {
    let lines: Vec<_> = text.lines().filter_map(parts).collect();
    let mut out: Vec<(String, Vec<String>)> = vec![];
    let mut opened = "";
    for (i, (when, who, t)) in lines.iter().enumerate() {
        if *who == "home" && t.starts_with("open ") {
            opened = t;
        }
        let crash = t.starts_with("CRASH");
        // (143: told to close, by Saran or the person)
        let app = *who == "home" && t.starts_with("app ended with code") && !t.starts_with("app ended with code 143 ");
        let kernel = *who == "kernel" && !t.starts_with('(');
        if !(crash || app || kernel || t.starts_with("Home screen ended") || t.starts_with("Home screen failed")) {
            continue;
        }
        let mut l = vec![format!("{who}: {t}")];
        if app && !opened.is_empty() {
            l.insert(0, opened.to_string());
        }
        // what belongs to it: an app's last errors are indented, a crash is followed by its places
        for (_, w, t) in lines[i + 1..].iter().take_while(|n| app || crash && n.1 == *who) {
            let more = if app { *w == "home" && t.starts_with("  ") } else { t.starts_with(' ') || t.contains("/src/") || t.contains("::") };
            if !more || l.len() >= LINES {
                break;
            }
            l.push(t.to_string());
        }
        out.push((when.to_string(), l));
    }
    out
}

/// The report's problems: newest first, the same one only once with how often it happened.
pub fn pick(text: &str, known: &[String]) -> String {
    let same = |l: &[String]| l.join("\n").chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
    let mut seen: Vec<(String, String, usize, Vec<String>)> = vec![];
    for (when, l) in problems(text).into_iter().rev() {
        let id = same(&l);
        match seen.iter_mut().find(|s| s.0 == id) {
            Some(s) => s.2 += 1,
            None => seen.push((id, when, 1, l)),
        }
    }
    if seen.is_empty() {
        return "No problems noticed in the last days.\n".into();
    }
    let more = seen.len().saturating_sub(MOST);
    let mut out = String::new();
    for (_, when, n, l) in seen.into_iter().take(MOST) {
        let times = if n > 1 { format!(" ({n} times)") } else { String::new() };
        out += &format!("{when}{times}\n");
        for l in l {
            out += &format!("  {}\n", clean(&l, known));
        }
        out.push('\n');
    }
    if more > 0 {
        out += &format!("and {more} older ones\n");
    }
    out
}

/// Everything the person saved that must not show up: accounts, the place, the network's name.
fn known(ssid: &str) -> Vec<String> {
    let mut v = vec![ssid.to_string()];
    let files = std::fs::read_dir(conf::PRIVATE).into_iter().flatten().flatten().map(|e| e.path()).chain([conf::cache(conf::PLACE).into()]);
    for t in files.filter_map(|p| read_to_string(p).ok()) {
        for l in t.lines() {
            let val = l.split_once('=').map_or(l, |x| x.1).trim().trim_matches('"');
            let host = val.split("://").last().unwrap_or("").split(['/', ':']).next().unwrap_or("");
            // (a list of apps is no secret: `hide_files` looks after paths)
            v.extend([val, host].iter().filter(|s| !matches!(**s, "true" | "false" | "auto") && !s.starts_with("/mnt/")).map(|s| s.to_string()));
        }
    }
    v.sort_by_key(|s| std::cmp::Reverse(s.len())); // the longest first: a part never hides a whole
    v.dedup();
    v
}

/// What this is running on: enough to tell one device from another.
fn device(version: &str) -> String {
    let one = |p: &str| read_to_string(p).unwrap_or_default().trim().trim_end_matches('\0').to_string();
    let mb = |k: &str| one("/proc/meminfo").lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) / 1024;
    let free = |p: &str| {
        let c = std::ffi::CString::new(p).unwrap();
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
            return "none".to_string();
        }
        format!("{} MB free", st.f_bavail as u64 * st.f_frsize as u64 / 1024 / 1024)
    };
    let card = if one("/proc/mounts").lines().any(|l| l.split(' ').nth(1) == Some("/mnt/SDCARD")) { free("/mnt/SDCARD") } else { "none".into() };
    // the built-in buttons and sticks; a Bluetooth one (bus 5) can carry a person's name
    let inputs = one("/proc/bus/input/devices");
    let inputs: Vec<&str> = inputs.split("\n\n").filter(|d| !d.contains("Bus=0005")).filter_map(|d| d.lines().find_map(|l| l.strip_prefix("N: Name="))).collect();
    format!(
        "Saran OS {version}\nFirmware {} · Linux {}\nBoard {}\nScreen {}\nButtons {}\nMemory {} MB, {} MB free\nInternal {}\nSD card {card}\nBattery {}\n",
        one("/etc/version"),
        one("/proc/sys/kernel/osrelease"),
        one("/proc/device-tree/model"),
        one("/sys/class/graphics/fb0/modes").lines().next().unwrap_or("").trim_start_matches(|c: char| !c.is_ascii_digit()),
        inputs.join(", "),
        mb("MemTotal:"),
        mb("MemAvailable:"),
        free("/mnt/UDISK"),
        journal::battery()
    )
}

/// The end of the last three days' journals.
fn recent() -> String {
    use std::io::{Read, Seek, SeekFrom};
    let mut days: Vec<_> = std::fs::read_dir(journal::DIR).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "log")).collect();
    days.sort();
    let mut out = String::new();
    for p in &days[days.len().saturating_sub(3)..] {
        let Ok(mut f) = std::fs::File::open(p) else { continue };
        let len = f.metadata().map_or(0, |m| m.len());
        let _ = f.seek(SeekFrom::Start(len.saturating_sub(READ)));
        let mut b = vec![];
        let _ = f.read_to_end(&mut b);
        out += &String::from_utf8_lossy(&b);
        out.push('\n');
    }
    out
}

/// Write the report: on the SD card, or in internal memory without one. Returns its path.
pub fn make(version: &str, ssid: &str) -> std::io::Result<String> {
    let text = format!(
        "SARAN OS PROBLEM REPORT\nMade {}\n\nPrivate things are taken out. Please read it before you send it.\nSend it at github.com/SirSharanChakradhar/saran-os/issues and say what you did\nand what went wrong.\n\nDEVICE\n{}\nPROBLEMS, NEWEST FIRST\n{}",
        journal::stamp(),
        device(version),
        pick(&recent(), &known(ssid))
    );
    let card = read_to_string("/proc/mounts").unwrap_or_default().lines().any(|l| l.split(' ').nth(1) == Some("/mnt/SDCARD"));
    let dirs = ["/mnt/SDCARD", "/mnt/UDISK"];
    let mut last = Err(std::io::Error::other("no place to save it"));
    for d in &dirs[if card { 0 } else { 1 }..] {
        let p = format!("{d}/{NAME}");
        last = std::fs::write(&p, &text).map(|_| p);
        if last.is_ok() {
            break;
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    const J: &str = "01-02 00:10:00 home: open '/mnt/SDCARD/Tools/tg5040/Thing.pak/launch.sh'
01-02 00:10:02 home: app ended with code 1 after 2 s; its last errors:
01-02 00:10:02 home:   ./thing: /mnt/SDCARD/Tools/tg5040/Thing.pak/lib/libz.so: cannot open shared object file
01-02 00:10:02 home:   login as sharan password=hunter22 at http://10.1.2.3:4533/x
01-02 00:10:03 sysd: screenshot /mnt/SDCARD/Screenshots/Saran_1.png
01-02 00:11:00 home: open '/mnt/SDCARD/Tools/tg5040/Thing.pak/launch.sh'
01-02 00:11:05 home: app ended with code 1 after 5 s; its last errors:
01-02 00:11:05 home:   ./thing: /mnt/SDCARD/Tools/tg5040/Thing.pak/lib/libz.so: cannot open shared object file
01-02 00:11:05 home:   login as sharan password=hunter22 at http://10.1.2.3:4533/x
01-02 00:12:00 music: CRASH in thread main at music/src/main.rs:12: no song \"My Secret Song\"
01-02 00:12:00 music:    4: saranpod_music::play
01-02 00:12:01 music: started (pid 9)
01-02 00:13:00 kernel: [   12.5] mmc1: error -110
01-02 00:14:00 home: app closed after 9 s
01-02 00:15:00 home: app ended with code 143 after 5 s; its last errors:
";

    #[test]
    fn only_trouble_newest_first() {
        let r = pick(J, &[]);
        assert!(r.find("mmc1").unwrap() < r.find("CRASH").unwrap() && r.find("CRASH").unwrap() < r.find("code 1").unwrap(), "{r}");
        assert!(r.contains("(2 times)") && r.matches("code 1").count() == 1, "{r}");
        assert!(r.contains("open '/mnt/SDCARD/Tools/tg5040/Thing.pak/launch.sh'") && r.contains("cannot open shared object file"), "{r}");
        assert!(r.contains("saranpod_music::play"), "{r}");
        for no in ["screenshot", "started", "closed after", "code 143"] {
            assert!(!r.contains(no), "{no}: {r}");
        }
        assert!(pick("", &[]).starts_with("No problems"));
    }

    #[test]
    fn nothing_private() {
        let r = pick(J, &["Home Net 5G".into()]);
        for no in ["hunter22", "as sharan", "10.1.2.3", "My Secret Song"] {
            assert!(!r.contains(no), "{no}: {r}");
        }
        let c = |l: &str| clean(l, &["Home Net 5G".into(), "abc".into()]);
        assert_eq!(c("joined Home Net 5G, abc"), "joined <hidden>, abc");
        assert_eq!(c("can't read /mnt/SDCARD/Music/Some Artist/A Song.flac: No such file"), "can't read <file>: No such file");
        assert_eq!(c("open '/mnt/SDCARD/Emus/tg5040/GBA.pak/launch.sh' '/mnt/SDCARD/Roms/GBA/My Game.gba'"), "open '/mnt/SDCARD/Emus/tg5040/GBA.pak/launch.sh' '<file>'");
        assert_eq!(c("Authorization: Bearer abcdef"), "Authorization: <hidden> <hidden>");
        assert_eq!(c("token = xyz"), "token = <hidden>");
        assert_eq!(c("from aa:bb:cc:dd:ee:ff to me@mail.com"), "from <address> to <address>");
        assert_eq!(c("got eyJhbGciOiJIUzI1NiJ9abc12"), "got <hidden>");
        // what helps to find the problem stays
        for l in ["Os { code: 2, kind: NotFound, message: \"No such file or directory\" }", "[   12.5] mmc1: error -110", "at shell/src/main.rs:4251: index out of bounds", "saranpod_shell::settings::open"] {
            assert_eq!(c(l), l);
        }
    }
}
