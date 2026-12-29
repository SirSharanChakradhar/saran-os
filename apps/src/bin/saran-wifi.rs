//! Wi-Fi Scanner for the Saran Store (a Flipper-style module): the networks around you, how
//! strong each one is, its channel, band and security, and how crowded each channel is.
//! Read-only: it asks the Brick's own Wi-Fi (wpa_supplicant) to scan; it never sends anything
//! to other networks.
use saran_apps::{Item, Para, Source, run};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SOCK: &str = "/etc/wifi/sockets";

#[derive(Clone)]
struct Net {
    bssid: String,
    freq: u32,
    signal: i32,
    flags: String,
    ssid: String,
}

fn channel(freq: u32) -> u32 {
    match freq {
        2484 => 14,
        2412..=2472 => (freq - 2407) / 5,
        5000..=5900 => (freq - 5000) / 5,
        5955..=7115 => (freq - 5950) / 5,
        _ => 0,
    }
}

fn band(freq: u32) -> &'static str {
    match freq {
        0..=3000 => "2.4 GHz",
        3001..=5925 => "5 GHz",
        _ => "6 GHz",
    }
}

fn security(flags: &str) -> &'static str {
    if flags.contains("SAE") {
        "WPA3"
    } else if flags.contains("WPA2") || flags.contains("RSN") {
        "WPA2"
    } else if flags.contains("WPA") {
        "WPA"
    } else if flags.contains("WEP") {
        "WEP (unsafe)"
    } else {
        "Open"
    }
}

/// 0..100: how good a signal is (-90 dBm and below is 0, -40 and above is 100).
fn quality(dbm: i32) -> i32 {
    ((dbm + 90) * 2).clamp(0, 100)
}

/// A word for a signal, since the fonts have no bar glyphs.
fn strength(dbm: i32) -> &'static str {
    match quality(dbm) {
        75.. => "Excellent",
        50..75 => "Good",
        25..50 => "Fair",
        _ => "Weak",
    }
}

fn wpa(args: &[&str]) -> Result<String, String> {
    let o = std::process::Command::new("wpa_cli").arg("-p").arg(SOCK).arg("-s").arg(SOCK).arg("-i").arg("wlan0").args(args).output().map_err(|_| "Wi-Fi tools are missing".to_string())?;
    let s = String::from_utf8_lossy(&o.stdout).to_string();
    if s.contains("Failed to connect") {
        return Err("Wi-Fi is off: turn it on in Control Centre".into());
    }
    Ok(s)
}

fn scan() -> Result<Vec<Net>, String> {
    wpa(&["scan"])?;
    std::thread::sleep(Duration::from_secs(4));
    let out = wpa(&["scan_results"])?;
    let mut v: Vec<Net> = out
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 4).then(|| Net {
                bssid: f[0].to_string(),
                freq: f[1].parse().unwrap_or(0),
                signal: f[2].parse().unwrap_or(-100),
                flags: f[3].to_string(),
                ssid: f.get(4).map(|s| s.to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "(hidden network)".into()),
            })
        })
        .collect();
    v.sort_by_key(|n| -n.signal);
    Ok(v)
}

/// The network the Brick is joined to (its BSSID).
fn joined() -> Option<String> {
    wpa(&["status"]).ok()?.lines().find_map(|l| l.strip_prefix("bssid=")).map(|s| s.trim().to_lowercase())
}

struct Scanner {
    last: Mutex<Option<(Instant, Vec<Net>)>>,
}

impl Scanner {
    fn nets(&self, fresh: bool) -> Result<Vec<Net>, String> {
        let mut l = self.last.lock().unwrap();
        if let Some((t, v)) = l.as_ref() {
            if !fresh || t.elapsed() < Duration::from_secs(8) {
                return Ok(v.clone());
            }
        }
        let v = scan()?;
        *l = Some((Instant::now(), v.clone()));
        Ok(v)
    }
}

impl Source for Scanner {
    fn name(&self) -> &str {
        "Wi-Fi Scanner"
    }
    fn open_label(&self) -> &str {
        "Details"
    }
    fn tabs(&self) -> Vec<String> {
        vec!["Networks".into(), "2.4 GHz".into(), "5 GHz".into()]
    }
    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        let nets = self.nets(true)?;
        if tab == 0 {
            let me = joined();
            return Ok(nets
                .iter()
                .map(|n| Item {
                    id: n.bssid.clone(),
                    title: if me.as_deref() == Some(n.bssid.to_lowercase().as_str()) { format!("{}  (joined)", n.ssid) } else { n.ssid.clone() },
                    sub: format!("{} · channel {} · {} · {} dBm", strength(n.signal), channel(n.freq), security(&n.flags), n.signal),
                    badge: format!("{}%", quality(n.signal)),
                })
                .collect());
        }
        // channels of one band: how many networks, and the strongest
        let want = if tab == 1 { "2.4 GHz" } else { "5 GHz" };
        let mut chans: Vec<u32> = if tab == 1 { (1..=13).collect() } else { nets.iter().filter(|n| band(n.freq) == want).map(|n| channel(n.freq)).collect() };
        chans.sort();
        chans.dedup();
        if chans.is_empty() {
            return Ok(vec![]);
        }
        Ok(chans
            .into_iter()
            .map(|c| {
                // 2.4 GHz channels overlap their neighbours (±2)
                let here: Vec<&Net> = nets.iter().filter(|n| band(n.freq) == want && channel(n.freq) == c).collect();
                let near = if tab == 1 { nets.iter().filter(|n| band(n.freq) == want && channel(n.freq).abs_diff(c) <= 2 && channel(n.freq) != c).count() } else { 0 };
                let strongest = here.iter().map(|n| n.signal).max();
                let sub = match (here.len(), strongest) {
                    (0, _) if near == 0 => "Free".to_string(),
                    (0, _) => format!("Free, {near} overlapping nearby"),
                    (k, Some(s)) => format!("{k} network{} · strongest {s} dBm{}", if k == 1 { "" } else { "s" }, if near > 0 { format!(" · {near} overlapping") } else { String::new() }),
                    _ => String::new(),
                };
                Item { id: format!("ch{c}"), title: format!("Channel {c}"), sub, badge: here.len().to_string() }
            })
            .collect())
    }
    fn page(&self, it: &Item) -> Result<Vec<Para>, String> {
        let nets = self.nets(false)?;
        if let Some(c) = it.id.strip_prefix("ch") {
            let c: u32 = c.parse().unwrap_or(0);
            let mut out = vec![Para::Head(format!("Networks on channel {c}"))];
            for n in nets.iter().filter(|n| channel(n.freq) == c) {
                out.push(Para::Note(format!("{} dBm · {}", n.signal, security(&n.flags)), n.ssid.clone()));
            }
            if out.len() == 1 {
                out.push(Para::Text("No networks here: a good channel for a router.".into()));
            }
            return Ok(out);
        }
        let Some(n) = nets.iter().find(|n| n.bssid == it.id) else { return Err("That network is gone: press Y to scan again".into()) };
        Ok(vec![
            Para::Head("Signal".into()),
            Para::Text(format!("{} dBm  ·  {}% · {}", n.signal, quality(n.signal), strength(n.signal))),
            Para::Head("Radio".into()),
            Para::Text(format!("{} · channel {} · {} MHz", band(n.freq), channel(n.freq), n.freq)),
            Para::Head("Security".into()),
            Para::Text(format!("{}{}", security(&n.flags), if n.flags.contains("WPS") { " · WPS on" } else { "" })),
            Para::Meta(n.flags.clone()),
            Para::Head("Access point".into()),
            Para::Text(n.bssid.to_uppercase()),
        ])
    }
}

fn main() {
    run(Scanner { last: Mutex::new(None) });
}
