//! First start on a fresh Brick: TrimUI's firmware comes set to China time (Asia/Shanghai),
//! which also puts Weather and Home mode in Shanghai. Unless a time zone was chosen already,
//! Saran asks the internet once which time zone the Brick is in (only that) and sets it.
//! Settings › General › Time zone changes it any time.
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

fn done() -> String {
    saranpod_ui::conf::state(saranpod_ui::conf::TZ_AUTO)
}
/// The firmware's own choice: anything else was picked by someone, and is kept
const FACTORY: &str = "Asia/Shanghai";
/// a zone that was just set: Home applies it to itself (its clock) and says so
static SET: Mutex<Option<String>> = Mutex::new(None);

pub fn start() {
    if Path::new(&done()).exists() {
        return;
    }
    // (UTC: the zone isn't set up yet this early, so the factory one is still in place)
    if !matches!(crate::settings::zone_now().as_str(), FACTORY | "UTC") {
        let _ = std::fs::create_dir_all(saranpod_ui::conf::STATE);
        let _ = std::fs::write(done(), "kept\n");
        return;
    }
    std::thread::spawn(|| {
        let mut wait = 20;
        loop {
            match detect() {
                Ok(zone) => {
                    let ok = std::process::Command::new("/usr/saranpod/bin/saranpod-sysd").args(["tz", &zone]).status().is_ok_and(|s| s.success());
                    if ok {
                        // Weather and Home mode worked out a place from the old zone
                        let _ = std::fs::remove_file(saranpod_ui::conf::cache(saranpod_ui::conf::PLACE));
                        let _ = std::fs::create_dir_all(saranpod_ui::conf::STATE);
                        let _ = std::fs::write(done(), format!("{zone}\n"));
                        eprintln!("first start: time zone {zone}");
                        *SET.lock().unwrap_or_else(|e| e.into_inner()) = Some(zone);
                        return;
                    }
                }
                Err(e) => eprintln!("first start: time zone: {e}"),
            }
            std::thread::sleep(Duration::from_secs(wait));
            wait = (wait * 2).min(1800);
        }
    });
}

/// Home calls this each frame: the zone set a moment ago, once.
pub fn take_zone() -> Option<String> {
    SET.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The time zone of this internet connection ("Australia/Brisbane"), from two free services.
fn detect() -> Result<String, String> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(8)).timeout(Duration::from_secs(15)).user_agent("saran/1").build();
    let ask = |url: &str| agent.get(url).call().ok().and_then(|r| r.into_string().ok()).map(|s| s.trim().to_string());
    let zone = ask("https://ipapi.co/timezone/")
        .filter(|z| ok_zone(z))
        .or_else(|| ask("http://ip-api.com/line/?fields=timezone").filter(|z| ok_zone(z)))
        .ok_or("no answer")?;
    Ok(zone)
}

fn ok_zone(z: &str) -> bool {
    !z.is_empty() && z.len() < 64 && !z.contains("..") && z.chars().all(|c| c.is_ascii_alphanumeric() || "/_-+".contains(c)) && Path::new(&format!("/usr/share/zoneinfo/{z}")).is_file()
}
