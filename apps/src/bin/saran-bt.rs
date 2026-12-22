//! Bluetooth Scanner for the Saran Store: the Bluetooth devices around you, closest first,
//! with their kind, maker and signal, and the ones this Brick knows. Read-only: it listens,
//! it never connects or sends anything.
use saran_apps::{Item, Para, Source, run};
use std::process::Command;

struct Bt;

fn ctl(args: &[&str]) -> String {
    Command::new("bluetoothctl").args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// The makers that show up most, by their Bluetooth company number.
fn maker(id: u32) -> Option<&'static str> {
    Some(match id {
        0x004c => "Apple",
        0x0075 => "Samsung",
        0x0006 => "Microsoft",
        0x00e0 | 0x018e => "Google",
        0x038f => "Xiaomi",
        0x0157 => "Huami (Amazfit)",
        0x027d => "Huawei",
        0x012d => "Sony",
        0x00d2 => "Bose",
        0x0087 => "Garmin",
        0x02e5 => "Espressif (smart-home chip)",
        0x0059 => "Nordic (a small gadget)",
        0x000f => "Broadcom",
        0x0171 => "Amazon",
        0x0310 => "SGL Italia",
        0x0499 => "Ruuvi",
        0x0822 => "Adafruit",
        _ => return None,
    })
}

fn kind(icon: &str) -> &'static str {
    match icon {
        "audio-headset" | "audio-headphones" => "Headphones",
        "audio-card" => "Speaker",
        "phone" => "Phone",
        "computer" => "Computer",
        "input-keyboard" => "Keyboard",
        "input-mouse" => "Mouse",
        "input-gaming" => "Game controller",
        "video-display" => "TV",
        "camera-photo" | "camera-video" => "Camera",
        "printer" => "Printer",
        "" => "",
        _ => "Device",
    }
}

struct Dev {
    mac: String,
    name: String,
    named: bool,
    rssi: Option<i32>,
    kind: &'static str,
    maker: Option<&'static str>,
    paired: bool,
    connected: bool,
    info: String,
}

fn field<'a>(info: &'a str, k: &str) -> Option<&'a str> {
    info.lines().find_map(|l| l.trim().strip_prefix(k)).map(str::trim)
}

fn device(mac: &str) -> Dev {
    let info = ctl(&["info", mac]);
    let name = field(&info, "Name:").map(String::from);
    let mk = field(&info, "ManufacturerData.Key:").and_then(|v| u32::from_str_radix(v.split_whitespace().next()?.trim_start_matches("0x"), 16).ok()).and_then(maker);
    Dev {
        mac: mac.to_string(),
        named: name.is_some(),
        name: name.unwrap_or_else(|| field(&info, "Alias:").unwrap_or(mac).to_string()),
        rssi: field(&info, "RSSI:").and_then(|v| v.split_whitespace().last()?.trim_matches(|c| c == '(' || c == ')').parse().ok()),
        kind: kind(field(&info, "Icon:").unwrap_or("")),
        maker: mk,
        paired: field(&info, "Paired:") == Some("yes"),
        connected: field(&info, "Connected:") == Some("yes"),
        info,
    }
}

/// Signal as a word and a percentage (-40 dBm close by … -95 far away).
fn signal(rssi: i32) -> (u32, &'static str) {
    let pct = ((rssi + 100) as f32 / 60.0 * 100.0).clamp(1.0, 99.0) as u32;
    (pct, if rssi >= -55 { "Very close" } else if rssi >= -70 { "Near" } else if rssi >= -85 { "Further away" } else { "Far" })
}

fn powered() -> bool {
    ctl(&["--timeout", "3", "show"]).contains("Powered: yes")
}

impl Source for Bt {
    fn name(&self) -> &str {
        "Bluetooth"
    }
    fn tabs(&self) -> Vec<String> {
        vec!["Nearby".into(), "Known".into()]
    }
    fn open_label(&self) -> &str {
        "Details"
    }
    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        if !powered() {
            return Err("Bluetooth is off: turn it on in Control Centre".into());
        }
        // listen for 8 seconds; the signal of each device is only in what the scan prints
        // ("[CHG] Device <mac> RSSI: 0xffffffc4 (-60)"): bluetoothd forgets it when it stops
        let mut heard: std::collections::HashMap<String, Option<i32>> = Default::default();
        let mut live: Vec<Dev> = vec![];
        if tab == 0 {
            // read the devices while still listening, when bluetoothd still has their signal
            let child = Command::new("bluetoothctl").args(["--timeout", "9", "scan", "on"]).stdout(std::process::Stdio::piped()).spawn().map_err(|e| e.to_string())?;
            std::thread::sleep(std::time::Duration::from_secs(7));
            live = ctl(&["devices"]).lines().filter_map(|l| l.strip_prefix("Device ")?.split_whitespace().next()).map(device).collect();
            let out = child.wait_with_output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
            for l in out.lines() {
                let l: String = l.chars().filter(|c| !c.is_control()).collect();
                let Some(rest) = l.split("Device ").nth(1) else { continue };
                let mac = rest.split_whitespace().next().unwrap_or("").to_string();
                if mac.len() != 17 {
                    continue;
                }
                let rssi = rest.split("RSSI:").nth(1).and_then(|v| v.split('(').nth(1)?.split(')').next()?.trim().parse().ok());
                let e = heard.entry(mac).or_insert(None);
                if rssi.is_some() {
                    *e = rssi;
                }
            }
        }
        let mut devs: Vec<Dev> = if tab == 0 {
            live
        } else {
            ctl(&["devices", "Paired"]).lines().filter_map(|l| l.strip_prefix("Device ")?.split_whitespace().next()).map(device).collect()
        };
        if tab == 0 {
            for d in devs.iter_mut() {
                if let Some(Some(r)) = heard.get(&d.mac) {
                    d.rssi = d.rssi.or(Some(*r));
                }
            }
            devs.retain(|d| d.rssi.is_some() || heard.contains_key(&d.mac) || d.connected);
        }
        devs.sort_by_key(|d| (!d.connected, !d.named, -d.rssi.unwrap_or(-200)));
        if devs.is_empty() {
            return Err(if tab == 0 { "Nothing heard nearby. Press Y to listen again" } else { "No known devices yet" }.into());
        }
        Ok(devs
            .iter()
            .map(|d| {
                let mut sub = vec![];
                if d.connected {
                    sub.push("Connected".to_string());
                } else if d.paired {
                    sub.push("Paired".to_string());
                }
                if !d.kind.is_empty() {
                    sub.push(d.kind.to_string());
                }
                if let Some(m) = d.maker {
                    sub.push(m.to_string());
                }
                if let Some(r) = d.rssi {
                    sub.push(signal(r).1.to_string());
                }
                Item {
                    id: format!("{}|{}", d.mac, d.rssi.map(|r| r.to_string()).unwrap_or_default()),
                    title: if d.named { d.name.clone() } else { format!("Unnamed {}", d.maker.map(|m| format!("{m} device")).unwrap_or("device".into())) },
                    sub: sub.join(" · "),
                    badge: d.rssi.map(|r| format!("{}%", signal(r).0)).unwrap_or_default(),
                }
            })
            .collect())
    }
    fn page(&self, it: &Item) -> Result<Vec<Para>, String> {
        // the id is "<mac>|<signal heard in the scan>": after the scan bluetoothd has no signal
        let (mac, heard) = it.id.split_once('|').unwrap_or((&it.id, ""));
        let mut d = device(mac);
        d.rssi = d.rssi.or(heard.parse().ok());
        let mut out = vec![];
        out.push(Para::Head("Signal".into()));
        out.push(Para::Text(match d.rssi {
            Some(r) => format!("{} ({r} dBm, {}%). Walk around: the number goes up as you get closer.", signal(r).1, signal(r).0),
            None => "Not heard in the last scan: press Y in the list to listen again.".into(),
        }));
        out.push(Para::Head("About".into()));
        let mut lines = vec![format!("Address: {}", d.mac)];
        if d.info.contains("(random)") || it.title.starts_with("Unnamed") {
            lines.push("Uses a private address that changes now and then, so phones and earbuds can't be followed around.".into());
        }
        if !d.kind.is_empty() {
            lines.push(format!("Kind: {}", d.kind));
        }
        if let Some(m) = d.maker {
            lines.push(format!("Made by: {m}"));
        }
        lines.push(format!("Paired with this Brick: {}", if d.paired { "yes" } else { "no" }));
        lines.push(format!("Connected: {}", if d.connected { "yes" } else { "no" }));
        for l in lines {
            out.push(Para::Text(l));
        }
        let services = d.info.lines().filter_map(|l| l.trim().strip_prefix("UUID: ")).map(|u| u.split('(').next().unwrap_or(u).trim().to_string()).filter(|u| !u.is_empty() && !u.starts_with("Vendor") && !u.starts_with("Unknown")).collect::<Vec<_>>();
        if !services.is_empty() {
            out.push(Para::Head("What it offers".into()));
            out.push(Para::Text(services.join(", ")));
        }
        Ok(out)
    }
}

fn main() {
    run(Bt);
}
