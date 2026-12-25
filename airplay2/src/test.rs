//! Try AirPlay 2 by hand on the Brick:
//!   saran-airplay-test pair <ip:port>          (shows the code on the TV, reads it from stdin)
//!   saran-airplay-test play <ip:port> <url>    (plays it, prints where it is, stops after 8 s)
//! The keys go to /usr/saranpod/data/settings/airplay-test.keys (mode 600).
use std::io::BufRead;
use std::os::unix::fs::PermissionsExt;

const KEYS: &str = "/usr/saranpod/data/settings/airplay-test.keys";

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(String::as_str) == Some("browse") {
        return browse(a.get(2).map(String::as_str).unwrap_or("_googlecast._tcp"));
    }
    let addr: std::net::SocketAddr = a.get(2).and_then(|s| s.parse().ok()).expect("ip:port");
    match a.get(1).map(String::as_str) {
        Some("pair") => {
            let mut c = saran_airplay2::Conn::open(addr).expect("connect");
            let (salt, pk) = saran_airplay2::pair_start(&mut c).expect("start");
            eprintln!("code on the TV? type it:");
            let mut pin = String::new();
            std::io::stdin().lock().read_line(&mut pin).ok();
            let k = saran_airplay2::pair_finish(&mut c, &salt, &pk, pin.trim()).expect("finish");
            std::fs::write(KEYS, k.to_text()).expect("save");
            let _ = std::fs::set_permissions(KEYS, std::fs::Permissions::from_mode(0o600));
            eprintln!("paired");
        }
        Some("play") => {
            let k = saran_airplay2::Keys::from_text(&std::fs::read_to_string(KEYS).expect("keys")).expect("keys");
            let url = a.get(3).expect("url");
            let mut p = saran_airplay2::Player::play(addr, &k, url, 0.0, "SaranPod").expect("play");
            for i in 0..8 {
                std::thread::sleep(std::time::Duration::from_secs(1));
                if i % 2 == 0 {
                    let _ = p.feedback();
                }
                eprintln!("{:?}", p.info());
            }
            p.stop();
            eprintln!("stopped");
        }
        Some("stream") => {
            // a WAV-less test: plays a file decoded elsewhere? no: a soft 440 Hz tone, 6 s
            let k = saran_airplay2::Keys::from_text(&std::fs::read_to_string(KEYS).expect("keys")).expect("keys");
            let mut t = 0f32;
            let s = saran_airplay2::Stream::start(addr, &k, "SaranPod", Some(0.3), move |out: &mut [i16]| {
                for f in out.chunks_mut(2) {
                    let v = ((t * 440.0 * std::f32::consts::TAU / 44100.0).sin() * 6000.0) as i16;
                    f[0] = v;
                    f[1] = v;
                    t += 1.0;
                }
            }).expect("stream");
            for _ in 0..8 {
                std::thread::sleep(std::time::Duration::from_secs(1));
                eprintln!("alive {}", s.alive());
            }
            drop(s);
            std::thread::sleep(std::time::Duration::from_millis(500));
            eprintln!("stopped");
        }
        Some("probe") => {
            // try other ways of asking for /play (nothing plays unless the TV accepts)
            let k = saran_airplay2::Keys::from_text(&std::fs::read_to_string(KEYS).expect("keys")).expect("keys");
            let url = a.get(3).expect("url").clone();
            for variant in 0..3 {
                let mut c = saran_airplay2::Conn::open(addr).expect("connect");
                let shared = saran_airplay2::verify(&mut c, &k).expect("verify");
                let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                if variant > 0 {
                    // without SETUP/RECORD: plain old AirPlay video on the verified connection
                } else {
                    let tport = saran_airplay2::timing_server(stop.clone()).unwrap();
                    let setup = saran_airplay2::d(&[("deviceID", "AA:BB:CC:DD:EE:FF".into()), ("sessionUUID", "A1B2C3D4-0000-1111-2222-333344445555".into()), ("timingPort", (tport as u64).into()), ("timingProtocol", "NTP".into()), ("name", "SaranPod".into()), ("model", "iPhone14,3".into())]);
                    let r = c.rtsp("SETUP", None, Some(&setup)).unwrap();
                    eprintln!("v{variant} SETUP {} {:?}", r.code, r.plist());
                    let _ = shared;
                }
                let (ct, body): (&str, Vec<u8>) = if variant == 2 {
                    ("text/parameters", format!("Content-Location: {url}\nStart-Position: 0.0\n").into_bytes())
                } else {
                    let mut b = vec![];
                    plist::to_writer_binary(&mut b, &saran_airplay2::d(&[("Content-Location", url.as_str().into()), ("Start-Position", 0.0f64.into())])).unwrap();
                    ("application/x-apple-binary-plist", b)
                };
                let r = c.req("POST", "/play", "HTTP/1.1", Some(ct), &[("X-Apple-Session-ID", "A1B2C3D4-0000-1111-2222-333344445555".into())], &body);
                match r {
                    Ok(r) => eprintln!("v{variant} /play -> {} {}", r.code, String::from_utf8_lossy(&r.body).chars().take(200).collect::<String>()),
                    Err(e) => eprintln!("v{variant} /play -> {e}"),
                }
                if let Ok(r) = c.req("GET", "/server-info", "HTTP/1.1", None, &[], &[]) {
                    eprintln!("v{variant} server-info {} {}", r.code, r.body.len());
                }
                let _ = c.req("POST", "/stop", "HTTP/1.1", None, &[], &[]);
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        _ => eprintln!("pair <ip:port> | play <ip:port> <url> | probe <ip:port> <url>"),
    }
}

/// What answers to a service type on the network: browse _googlecast._tcp
fn browse(kind: &str) {
    let svc = format!("{kind}.local.");
    let d = mdns_sd::ServiceDaemon::new().expect("mdns");
    let rx = d.browse(&svc).expect("browse");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(6);
    while let Some(left) = end.checked_duration_since(std::time::Instant::now()) {
        let Ok(ev) = rx.recv_timeout(left) else { break };
        if let mdns_sd::ServiceEvent::ServiceResolved(info) = ev {
            let model = info.get_property_val_str("md").unwrap_or("");
            let name = info.get_property_val_str("fn").unwrap_or("");
            println!("found: {} model={model} name={name} port={}", info.get_fullname().split('.').next().unwrap_or(""), info.get_port());
        }
    }
    let _ = d.shutdown();
}
