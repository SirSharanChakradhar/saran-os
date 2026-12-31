//! Wi-Fi networks, for Settings and any app: search, join (password, open or a university
//! eduroam-style login), connect to a saved one, forget one. Talks to wpa_supplicant with
//! wpa_cli. Passwords come in on stdin, never on the command line, so `ps` cannot see them.
use std::io::Read;
use std::thread::sleep;
use std::time::{Duration, Instant};

fn w(args: &[&str]) -> String {
    let mut a = vec!["-p", "/etc/wifi/sockets", "-i", "wlan0"];
    a.extend_from_slice(args);
    crate::run("wpa_cli", &a).trim().to_string()
}

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

fn quoted(s: &str) -> String {
    format!("\"{s}\"")
}

/// Make sure the radio and wpa_supplicant are up before talking to it.
fn ensure_on() {
    if !w(&["ping"]).contains("PONG") {
        saranpod_hw::update(|s| s.wifi = true);
        crate::wifi(true);
        let t = Instant::now();
        while !w(&["ping"]).contains("PONG") && t.elapsed() < Duration::from_secs(8) {
            sleep(Duration::from_millis(300));
        }
    }
}

fn status() -> (String, String) {
    let s = w(&["status"]);
    let f = |k: &str| s.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").to_string();
    (f("wpa_state="), f("ssid="))
}

pub fn ip() -> String {
    let o = crate::run("ifconfig", &["wlan0"]);
    o.split_whitespace().find_map(|t| t.strip_prefix("addr:")).filter(|a| a.contains('.')).unwrap_or("").to_string()
}

/// Ask for a new address on the network we just joined.
fn renew() {
    crate::kill_all("udhcpc");
    sleep(Duration::from_millis(300));
    crate::spawn("udhcpc", &["-i", "wlan0", "-b"]);
}

/// "id|ssid|current" for each saved network.
fn saved() -> Vec<(String, String, bool)> {
    w(&["list_networks"])
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 2).then(|| (f[0].to_string(), f[1].to_string(), f.get(3).is_some_and(|x| x.contains("CURRENT"))))
        })
        .collect()
}

/// Wait for network `id` to connect. Ok(ip) or Err(why), judged by how far it got.
fn wait(ssid: &str, eap: bool) -> Result<String, String> {
    let t = Instant::now();
    let mut best = 0; // 1 found it, 2 associated, 3 handshake/login
    while t.elapsed() < Duration::from_secs(30) {
        let (st, cur) = status();
        if st == "COMPLETED" && cur == ssid {
            renew();
            let t2 = Instant::now();
            while t2.elapsed() < Duration::from_secs(20) {
                let a = ip();
                if !a.is_empty() {
                    return Ok(a);
                }
                sleep(Duration::from_millis(500));
            }
            return Err("joined, but the network gave no address".into());
        }
        best = best.max(match st.as_str() {
            "AUTHENTICATING" | "ASSOCIATING" => 1,
            "ASSOCIATED" => 2,
            "4WAY_HANDSHAKE" | "GROUP_HANDSHAKE" => 3,
            _ => 0,
        });
        sleep(Duration::from_millis(500));
    }
    Err(match best {
        3 => "wrong password".into(),
        2 if eap => "username or password not accepted".into(),
        0 => "network not found".into(),
        _ => "it did not answer".into(),
    })
}

/// Switch to network `id`, then let every saved network be used again.
fn select(id: &str, ssid: &str, eap: bool) -> Result<String, String> {
    w(&["select_network", id]);
    let r = wait(ssid, eap);
    w(&["enable_network", "all"]);
    r
}

/// The chip as it answers now: connected, looking for a network, or deaf (its software doesn't
/// answer, or it can't hear a single network).
#[derive(PartialEq, Debug)]
enum Chip {
    Connected,
    Looking,
    Deaf,
}

fn chip() -> Chip {
    if !std::path::Path::new("/sys/class/net/wlan0").exists() {
        return Chip::Deaf;
    }
    match status().0.as_str() {
        "COMPLETED" => Chip::Connected,
        "" => Chip::Deaf,
        _ => {
            w(&["scan"]);
            sleep(Duration::from_secs(5));
            if w(&["scan_results"]).lines().count() > 1 { Chip::Looking } else { Chip::Deaf }
        }
    }
}

/// Load the Wi-Fi chip's driver afresh, as at power-on. It got stuck on 30 Dec 2026, some
/// minutes after a deep sleep: nothing but this (or a restart) brings it back.
pub fn reset() {
    crate::log("Wi-Fi chip stuck: loading its driver again");
    for p in ["wpa_supplicant", "udhcpc"] {
        crate::pids(p).iter().for_each(|&p| unsafe { libc::kill(p, libc::SIGKILL); });
    }
    let dir = std::fs::read_dir("/lib/modules").ok().and_then(|mut d| d.find_map(|e| e.ok().filter(|e| e.path().join("xradio_core.ko").exists()))).map(|e| e.path());
    let Some(dir) = dir else { return };
    const MODS: [&str; 3] = ["xradio_mac", "xradio_core", "xradio_wlan"];
    crate::run("ifconfig", &["wlan0", "down"]);
    MODS.iter().rev().for_each(|m| { crate::run("rmmod", &[m]); });
    sleep(Duration::from_secs(1));
    MODS.iter().for_each(|m| { crate::run("insmod", &[&dir.join(format!("{m}.ko")).to_string_lossy()]); });
    sleep(Duration::from_secs(2));
    if saranpod_hw::load().wifi {
        crate::wifi(true);
    }
}

/// Runs for good, on its own thread (a stuck chip holds up whoever asks it anything).
pub fn watch() {
    let mut deaf = 0;
    let mut wait = 1; // checks to let pass after a reset: longer each time it didn't help
    let mut quiet = 0;
    loop {
        sleep(Duration::from_secs(20));
        if quiet > 0 {
            quiet -= 1;
            continue;
        }
        // (not while Settings is joining, or turning it on)
        if !saranpod_hw::load().wifi || crate::napping() || crate::proc_tree().iter().any(|p| p.2.contains("saranpod-sysd wifi")) {
            deaf = 0;
            continue;
        }
        match chip() {
            Chip::Connected => (deaf, wait) = (0, 1),
            Chip::Looking => deaf = 0,
            Chip::Deaf => deaf += 1,
        }
        if deaf >= 3 {
            reset();
            (deaf, quiet) = (0, wait);
            wait = (wait * 3).min(90); // (at most every half hour)
        }
    }
}

pub fn cmd(a: &[String]) {
    match a[0].as_str() {
        "wifi-reset" => {
            reset();
            println!("{:?}", chip());
        }
        // "ssid|signal dBm|security" for each network in range, strongest first;
        // security is open, psk, eap, or sae/wep (the radio's software cannot join those)
        "wifi-scan" => {
            ensure_on();
            w(&["scan"]);
            sleep(Duration::from_millis(3500));
            let mut nets: Vec<(String, i32, &str)> = vec![];
            for l in w(&["scan_results"]).lines().skip(1) {
                let f: Vec<&str> = l.split('\t').collect();
                if f.len() < 5 || f[4].is_empty() || f[4].starts_with("\\x00") {
                    continue;
                }
                let sig: i32 = f[2].parse().unwrap_or(-100);
                let fl = f[3];
                let sec = if fl.contains("EAP") {
                    "eap"
                } else if fl.contains("PSK") {
                    "psk"
                } else if fl.contains("SAE") {
                    "sae"
                } else if fl.contains("WEP") {
                    "wep"
                } else {
                    "open"
                };
                match nets.iter_mut().find(|n| n.0 == f[4]) {
                    Some(n) if n.1 < sig => n.1 = sig,
                    Some(_) => {}
                    None => nets.push((f[4].to_string(), sig, sec)),
                }
            }
            nets.sort_by_key(|n| -n.1);
            for (s, sig, sec) in nets {
                println!("{s}|{sig}|{sec}");
            }
        }
        "wifi-saved" => {
            for (id, s, cur) in saved() {
                println!("{id}|{s}|{cur}");
            }
        }
        // stdin: ssid, security (open/psk/eap), username, password, hidden (1/0)
        "wifi-join" => {
            let mut inp = String::new();
            let _ = std::io::stdin().read_to_string(&mut inp);
            let mut l = inp.split('\n');
            let mut next = || l.next().unwrap_or("").to_string();
            let (ssid, sec, user, pass, hidden) = (next(), next(), next(), next(), next() == "1");
            if ssid.is_empty() {
                println!("fail no network name");
                return;
            }
            ensure_on();
            crate::log(&format!("joining Wi-Fi {ssid} ({sec})"));
            let id = w(&["add_network"]);
            if id.parse::<u32>().is_err() {
                println!("fail Wi-Fi is not ready");
                return;
            }
            w(&["set_network", &id, "ssid", &hex(&ssid)]);
            if hidden {
                w(&["set_network", &id, "scan_ssid", "1"]);
            }
            match sec.as_str() {
                "psk" => {
                    w(&["set_network", &id, "key_mgmt", "WPA-PSK"]);
                    w(&["set_network", &id, "psk", &quoted(&pass)]);
                }
                "eap" => {
                    w(&["set_network", &id, "key_mgmt", "WPA-EAP"]);
                    w(&["set_network", &id, "eap", "PEAP TTLS"]);
                    w(&["set_network", &id, "identity", &quoted(&user)]);
                    w(&["set_network", &id, "password", &quoted(&pass)]);
                    w(&["set_network", &id, "phase2", &quoted("auth=MSCHAPV2")]);
                }
                _ => {
                    w(&["set_network", &id, "key_mgmt", "NONE"]);
                }
            }
            w(&["enable_network", &id]);
            match select(&id, &ssid, sec == "eap") {
                Ok(ip) => {
                    // it works: drop older copies of this network, keep the new one
                    for (old, s, _) in saved() {
                        if s == ssid && old != id {
                            w(&["remove_network", &old]);
                        }
                    }
                    w(&["save_config"]);
                    crate::log(&format!("joined Wi-Fi {ssid}"));
                    println!("ok {ip}");
                }
                Err(why) => {
                    w(&["remove_network", &id]);
                    w(&["reassociate"]);
                    crate::log(&format!("could not join Wi-Fi {ssid}: {why}"));
                    println!("fail {why}");
                }
            }
        }
        "wifi-use" => {
            let Some(id) = a.get(1) else { return };
            ensure_on();
            let Some((_, ssid, _)) = saved().into_iter().find(|n| &n.0 == id) else {
                println!("fail not saved");
                return;
            };
            let eap = w(&["get_network", id, "key_mgmt"]).contains("EAP");
            match select(id, &ssid, eap) {
                Ok(ip) => println!("ok {ip}"),
                Err(why) => {
                    w(&["reassociate"]);
                    println!("fail {why}");
                }
            }
        }
        "wifi-forget" => {
            let Some(id) = a.get(1) else { return };
            w(&["remove_network", id]);
            w(&["save_config"]);
            w(&["reassociate"]);
            println!("ok");
        }
        _ => {}
    }
}
