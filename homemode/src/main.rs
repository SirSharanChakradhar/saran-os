//! Home mode: at home, with a speaker connected, the Brick speaks — the time on the hour in
//! Telugu, and in English: Rahu Kalam coming, your Memos reminders and to-dos. All on the
//! Brick: the voices are Piper (offline) and the sound goes through Saran Music's player,
//! which dips the music while it speaks. sysd keeps this running; it sleeps while Home mode
//! is off.
//!
//! settings/homemode.cfg (hw::conf; defaults in defaults/homemode.cfg; Control Centre's Home mode tile writes on=):
//!   on=1
//!   wifi=<home network>        (default: navidrome.cfg's home_wifi; none = any network)
//!   speaker=bluetooth          (bluetooth: only a connected speaker; any: the Brick's too)
//!   quiet=22-7                 (no voice from 22:00 to 7:00)
//!   hourly=1  rahu=1  todo=9,18
//!   time_voice=te_IN-padmavathi-medium   say_voice=en_US-lessac-medium
//!
//! Memos: a memo with #remind and a time ("#remind 17:30 call Amma", "#remind 6pm puja")
//! is said once at that time (on the memo's date if it has one, 2026-12-20; #daily: every
//! day). Unticked "- [ ]" items are read at the todo= hours.
use saranpod_ui::panchang;
use std::collections::HashSet;
use std::process::Command;
use std::time::{Duration, Instant};

use saranpod_ui::conf;
const VOICES: &str = "/mnt/SDCARD/Saran/Voice";
const MUSIC: &str = "/usr/saranpod/SaranPod Music.pak/saranpod-music";

fn log(s: &str) {
    eprintln!("{} homemode: {s}", saranpod_hw::journal::stamp());
    saranpod_hw::journal::line("homemode", s);
}

fn cfg_in(file: &str, key: &str) -> Option<String> {
    let t = std::fs::read_to_string(file).ok()?;
    t.lines().find_map(|l| l.strip_prefix(&format!("{key}="))).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// A Home mode setting: the person's (settings/homemode.cfg), else Saran's default.
fn cfg(key: &str) -> Option<String> {
    conf::get(conf::HOME_MODE, key)
}

/// Local time now: (unix, offset from UTC in seconds, year, month, day, hour, minute).
fn local() -> (i64, i64, i32, u32, u32, u32, u32) {
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&now, &mut tm) };
    (now as i64, tm.tm_gmtoff as i64, tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32, tm.tm_hour as u32, tm.tm_min as u32)
}

fn date_of(t: i64, off: i64) -> (i32, u32, u32) {
    // days since 1970 → civil date (Howard Hinnant's algorithm)
    let z = (t + off).div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + if m <= 2 { 1 } else { 0 }) as i32, m, d)
}

/// "2026-12-18T05:30:00Z" → unix seconds.
fn parse_utc(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let (y2, m2) = if mo <= 2 { (y - 1, mo + 9) } else { (y, mo - 3) };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146097 + doe - 719468) * 86400 + h * 3600 + mi * 60 + se)
}

// ---- where we are, what plays

fn ssid() -> String {
    Command::new("wpa_cli")
        .args(["-p", "/etc/wifi/sockets", "-i", "wlan0", "status"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().find_map(|l| l.strip_prefix("ssid=")).map(String::from))
        .unwrap_or_default()
}

fn at_home() -> bool {
    let now = ssid();
    if now.is_empty() {
        return false;
    }
    match cfg("wifi").or_else(|| cfg_in(&conf::private(conf::NAVIDROME), "home_wifi")) {
        Some(home) => home.split(',').any(|h| h.trim() == now),
        None => true, // no home network set: any network will do
    }
}

fn speaker_ok() -> bool {
    let any = cfg("speaker").is_some_and(|s| s == "any");
    any || saranpod_hw::load().sink == saranpod_hw::SINK_BLUETOOTH
}

fn quiet(h: u32) -> bool {
    let q = cfg("quiet").unwrap_or_else(|| "22-7".into());
    let mut it = q.split('-').filter_map(|x| x.trim().parse::<u32>().ok());
    match (it.next(), it.next()) {
        (Some(a), Some(b)) if a > b => h >= a || h < b,
        (Some(a), Some(b)) => h >= a && h < b,
        _ => false,
    }
}

// ---- speaking

/// Make the sentence with a Piper voice and hand it to Saran Music's player.
fn speak(voice: &str, text: &str) {
    let model = format!("{VOICES}/{voice}.onnx");
    if !std::path::Path::new(&model).exists() {
        log(&format!("no voice {model}"));
        return;
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let wav = format!("/tmp/homemode-{stamp}.wav");
    let made = Command::new(format!("{VOICES}/piper/piper"))
        .args(["-m", &model, "-f", &wav])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .and_then(|mut c| {
            use std::io::Write;
            c.stdin.take().map(|mut i| i.write_all(text.as_bytes()));
            c.wait()
        });
    if !made.is_ok_and(|s| s.success()) {
        log(&format!("piper failed: {text}"));
        return;
    }
    let req = serde_json::json!({"cmd": "announce", "file": wav}).to_string();
    let _ = Command::new(MUSIC).arg("--send").arg(req).output();
    log(&format!("said: {text}"));
    // the player has read the file by now
    std::thread::sleep(Duration::from_millis(500));
    let _ = std::fs::remove_file(&wav);
}

fn say(text: &str) {
    speak(&cfg("say_voice").unwrap_or_else(|| "en_US-lessac-medium".into()), text);
}

/// "సమయం సాయంత్రం నాలుగు గంటలు" — the hour in Telugu.
fn telugu_time(h: u32) -> String {
    const NUM: [&str; 13] = ["", "ఒంటి", "రెండు", "మూడు", "నాలుగు", "ఐదు", "ఆరు", "ఏడు", "ఎనిమిది", "తొమ్మిది", "పది", "పదకొండు", "పన్నెండు"];
    let part = match h {
        4 => "తెల్లవారుజామున",
        5..=11 => "ఉదయం",
        12..=15 => "మధ్యాహ్నం",
        16..=18 => "సాయంత్రం",
        _ => "రాత్రి",
    };
    let n = if h % 12 == 0 { 12 } else { h % 12 } as usize;
    let unit = if n == 1 { "గంట" } else { "గంటలు" };
    format!("సమయం {part} {} {unit}.", NUM[n])
}

fn english_time(t: i64, off: i64) -> String {
    let s = (t + off).rem_euclid(86400);
    let (h, m) = (s / 3600, s / 60 % 60);
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    let ap = if h < 12 { "A.M." } else { "P.M." };
    if m == 0 { format!("{h12} {ap}") } else { format!("{h12}:{m:02} {ap}") }
}

// ---- Memos

struct Memo {
    id: String,
    text: String,
    created: i64,
}

fn memos() -> Result<Vec<Memo>, String> {
    let (Some(url), Some(tok)) = (conf::account("memos_url"), conf::account("memos_token")) else {
        return Ok(vec![]);
    };
    // Memos 26.10+ serves /api/memos; older servers /api/v1/memos
    let get = |path: &str| ureq::get(&format!("{}{path}?pageSize=100", url.trim_end_matches('/'))).set("Authorization", &format!("Bearer {tok}")).timeout(Duration::from_secs(15)).call();
    let r = match get("/api/memos") {
        Err(ureq::Error::Status(404 | 405, _)) => get("/api/v1/memos"),
        r => r,
    }
    .map_err(|e| e.to_string().chars().take(80).collect::<String>())?;
    // an older server may answer the new address with its web page: then ask the old one
    let v: serde_json::Value = match r.into_json::<serde_json::Value>() {
        Ok(v) if v["memos"].is_array() => v,
        _ => get("/api/v1/memos").map_err(|e| e.to_string().chars().take(80).collect::<String>())?.into_json().map_err(|e| e.to_string())?,
    };
    Ok(v["memos"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| Memo {
            id: m["name"].as_str().unwrap_or("").to_string(),
            text: m["content"].as_str().unwrap_or("").to_string(),
            created: parse_utc(m["createTime"].as_str().unwrap_or("")).unwrap_or(0),
        })
        .collect())
}

/// A time in a reminder: "17:30", "5:30pm", "5 pm", "6pm" → (hour, minute), and the word(s)
/// it was written with.
fn find_time(words: &[&str]) -> Option<(u32, u32, usize, usize)> {
    for (i, w) in words.iter().enumerate() {
        let lw = w.to_lowercase();
        let (body, mut ap) = match lw.strip_suffix("am").or_else(|| lw.strip_suffix("a.m.")) {
            Some(b) => (b.to_string(), Some(false)),
            None => match lw.strip_suffix("pm").or_else(|| lw.strip_suffix("p.m.")) {
                Some(b) => (b.to_string(), Some(true)),
                None => (lw.clone(), None),
            },
        };
        let mut used = 1;
        if ap.is_none() {
            if let Some(n) = words.get(i + 1).map(|x| x.to_lowercase()) {
                if n == "am" || n == "a.m." {
                    ap = Some(false);
                    used = 2;
                } else if n == "pm" || n == "p.m." {
                    ap = Some(true);
                    used = 2;
                }
            }
        }
        let (h, m) = match body.split_once(':') {
            Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok().filter(|m| *m < 60)?),
            None if ap.is_some() => match body.parse::<u32>() {
                Ok(h) => (h, 0),
                Err(_) => continue,
            },
            None => continue,
        };
        let h = match ap {
            Some(true) if h < 12 => h + 12,
            Some(false) if h == 12 => 0,
            _ => h,
        };
        if h < 24 {
            return Some((h, m, i, used));
        }
    }
    None
}

/// A date in a reminder: "2026-12-20".
fn find_date(words: &[&str]) -> Option<((i32, u32, u32), usize)> {
    words.iter().enumerate().find_map(|(i, w)| {
        let p: Vec<&str> = w.split('-').collect();
        if p.len() == 3 && p[0].len() == 4 {
            Some(((p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?), i))
        } else {
            None
        }
    })
}

// ---- what has been said (once each)

fn said() -> HashSet<String> {
    std::fs::read_to_string(conf::state(conf::HOME_MODE_SAID)).unwrap_or_default().lines().map(String::from).collect()
}

fn mark(set: &mut HashSet<String>, key: String, today: &str) {
    set.insert(key);
    // keep only today's
    set.retain(|k| k.starts_with(today));
    let mut v: Vec<&String> = set.iter().collect();
    v.sort();
    let _ = std::fs::write(conf::state(conf::HOME_MODE_SAID), v.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n") + "\n");
}

// ---- the day's panchang, a notification at sunrise (Settings › Apps › Panchang)

/// The place Weather and Panchang use.
fn place() -> Option<(f64, f64)> {
    cfg_in(&conf::cache(conf::PLACE), "coords").and_then(|c| c.split_once(',').and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?))))
}

/// "1:30" and "PM", or "13:30" and "".
fn short_time(t: i64, off: i64, h12: bool) -> (String, &'static str) {
    let m = (t + off).rem_euclid(86400) / 60;
    let (h, m) = (m / 60, m % 60);
    match h12 {
        true => (format!("{}:{m:02}", if h % 12 == 0 { 12 } else { h % 12 }), if h < 12 { " AM" } else { " PM" }),
        false => (format!("{h:02}:{m:02}"), ""),
    }
}

/// What it says: the tithi at sunrise (the day's own), its nakshatra, and Rahu Kalam.
fn morning(rise: i64, off: i64, place: (f64, f64), h12: bool) -> (String, String) {
    let day = panchang::compute(rise, off, Some(place));
    let rahu = day.kalam.iter().find(|k| k.0 == "Rahu Kalam").map(|k| {
        let ((a, x), (b, y)) = (short_time(k.1, off, h12), short_time(k.2, off, h12));
        format!("  ·  Rahu Kalam {a}{} – {b}{y}", if x == y { "" } else { x })
    });
    (format!("{}  ·  {}", day.tithi.0, day.paksha), format!("{}{}", day.nakshatra.0, rahu.unwrap_or_default()))
}

/// From sunrise on; not much later, when the Brick was asleep or off all morning.
fn is_morning(now: i64, rise: i64) -> bool {
    (rise..rise + 5 * 3600).contains(&now)
}

/// Once a day. `now_please`: at once, to see it (saranpod-homemode morning).
fn post_morning(now_please: bool) {
    let (now, off, y, mo, d, ..) = local();
    let Some(at) = place() else { return };
    let Some((rise, _)) = panchang::compute(now, off, Some(at)).sun else { return };
    let (kept, today) = (conf::state("panchang-said"), format!("{y:04}-{mo:02}-{d:02}"));
    if !now_please {
        if !is_morning(now, rise) || std::fs::read_to_string(&kept).is_ok_and(|t| t.trim() == today) {
            return;
        }
        let _ = std::fs::write(kept, today);
    }
    let h12 = conf::get(conf::THEME, "clock12").as_deref() == Some("1");
    let (title, body) = morning(rise, off, at, h12);
    saranpod_ui::notify::post("Panchang", "moon", &title, &body);
}

// ---- Find my Brick: a memo with #findmybrick, written on the phone, makes it ring

const FIND: &str = "#findmybrick";
/// A call older than this isn't for now.
const FIND_FOR: i64 = 3 * 3600;

/// The newest call that wasn't answered yet: when it was written.
fn find_call(memos: &[Memo], now: i64, answered: i64) -> Option<i64> {
    memos.iter().filter(|m| m.text.to_lowercase().split_whitespace().any(|w| w == FIND)).map(|m| m.created).filter(|&t| t > answered && now - t < FIND_FOR).max()
}

/// Ask Memos once; ring if somebody calls. Err: Memos didn't answer.
fn find() -> Result<(), String> {
    let kept = conf::state("find-answered");
    let answered = std::fs::read_to_string(&kept).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
    if let Some(t) = find_call(&memos()?, local().0, answered) {
        let _ = std::fs::write(kept, t.to_string());
        log("Find my Brick: ringing");
        saranpod_hw::alarm::call();
    }
    Ok(())
}

fn main() {
    saranpod_hw::journal::catch_crashes("homemode");
    // the Brick woke for a moment to look (Home does that): Wi-Fi needs a few seconds
    if std::env::args().nth(1).as_deref() == Some("find") {
        let t = Instant::now();
        while find().is_err() && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_secs(1));
        }
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("morning") {
        return post_morning(true);
    }
    let mut memo_cache: Vec<Memo> = vec![];
    let mut memo_at: Option<Instant> = None;
    let mut done = said();
    let mut was_ready = false;
    let mut find_at: Option<Instant> = None;
    loop {
        std::thread::sleep(Duration::from_secs(15));
        if conf::get(conf::APPS, "find").is_some_and(|v| v != "0") && find_at.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            find_at = Some(Instant::now());
            let _ = find(); // (away from Wi-Fi: the next time)
        }
        if conf::get(conf::APPS, "panchang_morning").as_deref() == Some("1") {
            post_morning(false);
        }
        if cfg("on").as_deref() != Some("1") {
            was_ready = false;
            continue;
        }
        let (now, off, y, mo, d, h, mi) = local();
        let today = format!("{y:04}-{mo:02}-{d:02}");
        let ready = !quiet(h) && speaker_ok() && at_home();
        if ready != was_ready {
            log(if ready { "home, speaker on: speaking" } else { "not speaking (away, no speaker or quiet hours)" });
            was_ready = ready;
        }
        if !ready {
            continue;
        }
        // the hour, in Telugu
        if cfg("hourly").as_deref() != Some("0") && mi < 2 {
            let k = format!("{today} hour {h}");
            if !done.contains(&k) {
                mark(&mut done, k, &today);
                speak(&cfg("time_voice").unwrap_or_else(|| "te_IN-padmavathi-medium".into()), &telugu_time(h));
            }
        }
        // Rahu Kalam, a quarter of an hour ahead
        if cfg("rahu").as_deref() != Some("0") {
            let place = place();
            if place.is_some() {
                let day = panchang::compute(now, off, place);
                if let Some(&(_, from, to, _)) = day.kalam.iter().find(|k| k.0 == "Rahu Kalam") {
                    let k = format!("{today} rahu");
                    if now >= from - 15 * 60 && now < from - 12 * 60 && !done.contains(&k) {
                        mark(&mut done, k, &today);
                        say(&format!("Rahu Kalam starts in fifteen minutes, at {}, until {}.", english_time(from, off), english_time(to, off)));
                    }
                }
            }
        }
        // Memos, every five minutes
        if memo_at.is_none_or(|t| t.elapsed() > Duration::from_secs(300)) {
            memo_at = Some(Instant::now());
            match memos() {
                Ok(m) => memo_cache = m,
                Err(e) => log(&format!("memos: {e}")),
            }
        }
        for m in &memo_cache {
            let lower = m.text.to_lowercase();
            if !lower.contains("#remind") {
                continue;
            }
            let words: Vec<&str> = m.text.split_whitespace().collect();
            let Some((rh, rm, ti, used)) = find_time(&words) else { continue };
            let daily = lower.contains("#daily");
            let date = find_date(&words);
            let due_day = match (daily, &date) {
                (true, _) => (y, mo, d),
                (false, Some((dt, _))) => *dt,
                // no date: the next time that hour comes after the memo was written
                (false, None) => {
                    let (cy, cm, cd) = date_of(m.created, off);
                    let cmin = ((m.created + off).rem_euclid(86400) / 60) as u32;
                    if cmin < rh * 60 + rm { (cy, cm, cd) } else { date_of(m.created + 86400, off) }
                }
            };
            let mins = h * 60 + mi;
            if due_day != (y, mo, d) || mins < rh * 60 + rm || mins >= rh * 60 + rm + 10 {
                continue;
            }
            let k = format!("{today} remind {}", m.id);
            if done.contains(&k) {
                continue;
            }
            mark(&mut done, k, &today);
            let skip: HashSet<usize> = (ti..ti + used).chain(date.map(|(_, i)| i)).collect();
            let what: Vec<&str> = words.iter().enumerate().filter(|(i, w)| !skip.contains(i) && !w.starts_with('#')).map(|(_, w)| *w).collect();
            say(&format!("Reminder: {}.", what.join(" ").trim_end_matches('.')));
        }
        // to-dos at the set hours
        let hours: Vec<u32> = cfg("todo").unwrap_or_else(|| "9,18".into()).split(',').filter_map(|x| x.trim().parse().ok()).collect();
        if hours.contains(&h) && mi < 2 {
            let k = format!("{today} todo {h}");
            if !done.contains(&k) {
                mark(&mut done, k, &today);
                let items: Vec<String> = memo_cache
                    .iter()
                    .flat_map(|m| m.text.lines().filter_map(|l| l.trim().strip_prefix("- [ ]").map(|t| t.trim().to_string())).collect::<Vec<_>>())
                    .filter(|t| !t.is_empty())
                    .collect();
                if !items.is_empty() {
                    let n = items.len();
                    let first: Vec<String> = items.into_iter().take(5).collect();
                    let list = match first.len() {
                        1 => first[0].clone(),
                        k => format!("{}, and {}", first[..k - 1].join(", "), first[k - 1]),
                    };
                    let more = if n > 5 { format!(" And {} more.", n - 5) } else { String::new() };
                    say(&format!("You have {n} thing{} to do: {list}.{more}", if n == 1 { "" } else { "s" }));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_answered_once() {
        let m = |text: &str, created| Memo { id: "x".into(), text: text.into(), created };
        let v = [m("milk", 990), m("where is it #FindMyBrick", 900), m("about #findmybricks", 999)];
        assert_eq!(find_call(&v, 1000, 0), Some(900));
        assert_eq!(find_call(&v, 1000, 900), None);
        assert_eq!(find_call(&v, 900 + FIND_FOR, 0), None);
    }

    #[test]
    fn the_morning_note() {
        // Brisbane, 1 January 2027
        let (at, off) = ((-27.4, 153.1), 36000);
        let noon = 1798768800; // 12:00
        let (rise, set) = panchang::compute(noon, off, Some(at)).sun.unwrap();
        assert!(rise < noon && noon < set);
        assert_eq!(short_time(noon, off, true), ("12:00".into(), " PM"));
        assert_eq!(short_time(rise, off, false).0[..3], *"04:");
        let (title, body) = morning(rise, off, at, true);
        assert!(title.contains("Paksha") && body.contains("Rahu Kalam"), "{title} / {body}");
        assert!(!is_morning(rise - 1, rise) && is_morning(rise, rise) && !is_morning(noon + 6 * 3600, rise));
    }
}
