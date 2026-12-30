//! Device glue: volume, backlight, audio output, battery and Wi-Fi, through saranpod-hw.
use saranpod_hw as hw;

pub struct Sys {
    bt: std::cell::RefCell<(Option<std::time::Instant>, String, String)>, // (when, name, MAC)
}

impl Sys {
    pub fn new() -> Sys {
        Sys { bt: Default::default() }
    }
    /// Volume 0..20 of the output in use
    pub fn volume(&self) -> i32 {
        hw::load().volume()
    }
    pub fn set_volume(&self, v: i32) {
        hw::update(|s| s.set_volume(v));
    }
    /// Screen off keeps audio running.
    pub fn backlight(&self, on: bool) {
        hw::backlight(on);
    }
    /// Where sound is going: (kind, name). kind: "speaker" | "headphones" | "bluetooth" | "usb".
    pub fn audio_out(&self) -> (&'static str, String) {
        let s = hw::load();
        match s.sink {
            hw::SINK_BLUETOOTH => ("bluetooth", self.bt_name()),
            hw::SINK_USB => ("headphones", "USB Headphones".into()),
            _ if s.jack => ("headphones", "Earphones".into()),
            _ => ("speaker", "Brick Speaker".into()),
        }
    }

    /// The icon of what is playing the sound: for Bluetooth, the one chosen for that device
    /// in Settings > Bluetooth (headphones until one is chosen).
    pub fn audio_icon(&self) -> &'static str {
        let s = hw::load();
        match s.sink {
            hw::SINK_BLUETOOTH => {
                self.bt_name();
                let mac = self.bt.borrow().2.clone();
                bt_icon(&mac)
            }
            hw::SINK_USB => "headphones",
            _ if s.jack => "earpods", // wired: the EarPods symbol
            _ => "speaker",
        }
    }

    /// Name of the connected Bluetooth audio device (cached for 10 s).
    fn bt_name(&self) -> String {
        let mut c = self.bt.borrow_mut();
        if c.0.map(|t| t.elapsed().as_secs() < 10).unwrap_or(false) {
            return c.1.clone();
        }
        let run = |cmd: &str, args: &[&str]| std::process::Command::new(cmd).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        // "> ACL 41:42:43:44:45:46 handle 1 state 1 lm MASTER"
        let mac = run("hcitool", &["con"]).split_whitespace().find(|w| w.len() == 17 && w.matches(':').count() == 5).map(String::from);
        let name = mac
            .as_ref()
            .and_then(|m| run("bluetoothctl", &["info", m]).lines().find_map(|l| l.trim().strip_prefix("Name: ").map(String::from)))
            .unwrap_or_else(|| "Bluetooth".into());
        *c = (Some(std::time::Instant::now()), name.clone(), mac.unwrap_or_default());
        name
    }

    /// Brightness 0..10
    pub fn brightness(&self) -> i32 {
        hw::load().brightness
    }
    pub fn set_brightness(&self, v: i32) {
        hw::update(|s| s.brightness = v.clamp(0, hw::BRIGHTNESS_MAX));
    }
    pub fn battery(&self) -> (u32, bool) {
        hw::battery()
    }
    pub fn wifi(&self) -> bool {
        net().up
    }
    /// Keep the CPU moderate: enough for FLAC decode + UI.
    pub fn cpu(&self, min_khz: u32, max_khz: u32) {
        let p = "/sys/devices/system/cpu/cpu0/cpufreq";
        let _ = std::fs::write(format!("{p}/scaling_governor"), "ondemand");
        let _ = std::fs::write(format!("{p}/scaling_min_freq"), min_khz.to_string());
        let _ = std::fs::write(format!("{p}/scaling_max_freq"), max_khz.to_string());
    }
}

/// Icons a Bluetooth device can have: (glyph, shown as).
pub const BT_ICONS: [(&str, &str); 7] = [("headphones", "Headphones"), ("earbuds", "Earbuds"), ("earpods", "Wired earphones"), ("speaker", "Speaker"), ("car", "Car"), ("tv", "TV"), ("bluetooth", "Other")];

fn bt_icon_file() -> String {
    crate::conf::settings(crate::conf::BT_ICONS)
}

/// The icon chosen for a device (MAC), headphones if none.
pub fn bt_icon(mac: &str) -> &'static str {
    let txt = std::fs::read_to_string(bt_icon_file()).unwrap_or_default();
    txt.lines()
        .find_map(|l| l.split_once('=').filter(|(m, _)| m.eq_ignore_ascii_case(mac)).map(|(_, k)| k.trim().to_string()))
        .and_then(|k| BT_ICONS.iter().find(|i| i.0 == k).map(|i| i.0))
        .unwrap_or("headphones")
}

pub fn set_bt_icon(mac: &str, icon: &str) {
    let txt = std::fs::read_to_string(bt_icon_file()).unwrap_or_default();
    let mut lines: Vec<String> = txt.lines().filter(|l| !l.split_once('=').is_some_and(|(m, _)| m.eq_ignore_ascii_case(mac))).map(String::from).collect();
    lines.push(format!("{mac}={icon}"));
    let _ = crate::conf::write(crate::conf::BT_ICONS, &lines.join("\n"));
}

// ---------------------------------------------------------------- input boost

/// While something moves on screen (a press, an animation) the processor is kept at a brisk
/// speed, like phones do: the automatic setting only speeds up after a moment, so the first
/// frames of every movement were drawn slowly. Only in the Auto setting (schedutil); it lets
/// go 1.5 s after things are still.
static BOOST: std::sync::Mutex<Option<(std::time::Instant, String)>> = std::sync::Mutex::new(None);
const CPU: &str = "/sys/devices/system/cpu/cpufreq/policy0";
const BOOST_KHZ: u32 = 1_416_000;

/// Something is moving: keep the processor quick.
pub fn boost() {
    let mut b = BOOST.lock().unwrap();
    match b.as_mut() {
        Some(on) => on.0 = std::time::Instant::now(),
        None => {
            let rd = |f: &str| std::fs::read_to_string(format!("{CPU}/{f}")).unwrap_or_default().trim().to_string();
            if rd("scaling_governor") != "schedutil" || rd("scaling_max_freq").parse::<u32>().unwrap_or(0) < BOOST_KHZ {
                return;
            }
            let was = rd("scaling_min_freq");
            if std::fs::write(format!("{CPU}/scaling_min_freq"), BOOST_KHZ.to_string()).is_ok() {
                *b = Some((std::time::Instant::now(), was));
            }
        }
    }
}

/// Call now and then: lets the processor slow down again once things have been still.
/// Every Saran loop waits here, not in SDL: SDL 2.30 can't sleep while a game controller
/// is open (its wait checks every millisecond, ~10% CPU doing nothing).
/// Sleep until a button device has something to read, or `ms` pass. The devices are the
/// ones SDL opened (/dev/input/event*), looked up again every few seconds (Bluetooth
/// remotes come and go).
pub fn input_wait(ms: i32) {
    static FDS: std::sync::Mutex<(Option<std::time::Instant>, Vec<i32>)> = std::sync::Mutex::new((None, Vec::new()));
    let mut f = FDS.lock().unwrap();
    if f.0.map(|t| t.elapsed() > std::time::Duration::from_secs(3)).unwrap_or(true) {
        f.1 = std::fs::read_dir("/proc/self/fd")
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| std::fs::read_link(e.path()).map(|l| l.to_string_lossy().starts_with("/dev/input/")).unwrap_or(false))
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
            .collect();
        f.0 = Some(std::time::Instant::now());
    }
    if f.1.is_empty() {
        std::thread::sleep(std::time::Duration::from_millis(ms.min(16) as u64));
        return;
    }
    let mut p: Vec<libc::pollfd> = f.1.iter().map(|&fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
    drop(f);
    // SAFETY: p is a valid array of pollfd for its length
    let n = unsafe { libc::poll(p.as_mut_ptr(), p.len() as libc::nfds_t, ms) };
    // a closed device (unplugged): look the list up again next time
    if n > 0 && p.iter().any(|x| x.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0) {
        FDS.lock().unwrap().0 = None;
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
}

pub fn boost_tick() {
    let mut b = BOOST.lock().unwrap();
    if b.as_ref().is_some_and(|on| on.0.elapsed() > std::time::Duration::from_millis(1500)) {
        let (_, was) = b.take().unwrap();
        let _ = std::fs::write(format!("{CPU}/scaling_min_freq"), if was.is_empty() { "408000".into() } else { was });
    }
}

/// Let go now (leaving the screen, or an app takes over).
pub fn boost_end() {
    if let Some((_, was)) = BOOST.lock().unwrap().take() {
        let _ = std::fs::write(format!("{CPU}/scaling_min_freq"), if was.is_empty() { "408000".into() } else { was });
    }
}

/// At start: a boost left on by a screen that was killed is let go.
pub fn boost_reset_stale() {
    let rd = |f: &str| std::fs::read_to_string(format!("{CPU}/{f}")).unwrap_or_default().trim().to_string();
    if rd("scaling_governor") == "schedutil" && rd("scaling_min_freq") == BOOST_KHZ.to_string() {
        let low = rd("scaling_available_frequencies").split_whitespace().filter_map(|x| x.parse::<u32>().ok()).min().unwrap_or(408_000);
        let _ = std::fs::write(format!("{CPU}/scaling_min_freq"), low.to_string());
    }
}

/// The Wi-Fi network the Brick is on ("" if none).
pub fn ssid() -> String {
    net().ssid
}

/// Wi-Fi as it is now.
#[derive(Clone, Default)]
pub struct Net {
    pub up: bool,
    pub ip: String,
    pub ssid: String,
}

/// The last known state, at once. A thread of its own asks the driver: a stuck Wi-Fi chip
/// holds up whoever asks it anything (22 s once), and that must never be the screen.
pub fn net() -> Net {
    use std::sync::{Condvar, LazyLock, Mutex};
    use std::time::Duration;
    static NET: Mutex<Option<Net>> = Mutex::new(None);
    static FIRST: Condvar = Condvar::new();
    static ASKING: LazyLock<()> = LazyLock::new(|| {
        std::thread::spawn(|| {
            let mut n = 0u32;
            loop {
                // up or not, each second; the name and address when that changes, and now and then
                let up = wlan_up();
                let was = NET.lock().unwrap().clone();
                let new = match was {
                    Some(w) if w.up == up && n % 10 != 0 && (!up || !w.ip.is_empty()) => w,
                    _ if up => Net { up, ip: wlan_ip(), ssid: wlan_ssid() },
                    _ => Net::default(),
                };
                *NET.lock().unwrap() = Some(new);
                FIRST.notify_all();
                n = n.wrapping_add(1);
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    });
    LazyLock::force(&ASKING);
    let n = NET.lock().unwrap();
    // (the very first time: a moment for the first answer)
    let (n, _) = FIRST.wait_timeout_while(n, Duration::from_millis(400), |n| n.is_none()).unwrap();
    n.clone().unwrap_or_default()
}

fn wlan_up() -> bool {
    // up with a carrier (the Brick has no /proc/net/wireless)
    let rd = |f: &str| std::fs::read_to_string(format!("/sys/class/net/wlan0/{f}")).unwrap_or_default();
    rd("operstate").trim() == "up" && rd("carrier").trim() == "1"
}

fn wlan_ip() -> String {
    let mut ip = String::new();
    // SAFETY: walks the list getifaddrs made, then frees it
    unsafe {
        let mut ifs: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifs) == 0 {
            let mut p = ifs;
            while !p.is_null() {
                let a = (*p).ifa_addr;
                if !a.is_null() && (*a).sa_family as i32 == libc::AF_INET && std::ffi::CStr::from_ptr((*p).ifa_name).to_bytes() == b"wlan0" {
                    let sin = a as *const libc::sockaddr_in;
                    ip = std::net::Ipv4Addr::from(u32::from_be((*sin).sin_addr.s_addr)).to_string();
                }
                p = (*p).ifa_next;
            }
            libc::freeifaddrs(ifs);
        }
    }
    ip
}

fn wlan_ssid() -> String {
    let out = std::process::Command::new("iw").args(["dev", "wlan0", "link"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    out.lines().find_map(|l| l.trim().strip_prefix("SSID: ").map(|v| v.to_string())).unwrap_or_default()
}
