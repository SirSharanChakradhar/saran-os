//! saranpod-sysd: the one background helper Saran (the OS) needs on the TrimUI Brick.
//!
//!   saranpod-sysd init                 hardware set-up at power-on (fast, then returns)
//!   saranpod-sysd                      the daemon: volume keys, side switch, headphone jack,
//!                                      audio output, Wi-Fi / Bluetooth at start
//!   saranpod-sysd status
//!   saranpod-sysd vol <0-20|+|->       saranpod-sysd bright <0-10|+|->
//!   saranpod-sysd cpu <auto|performance|powersave>
//!   saranpod-sysd tz <Area/City>        time zone (saved, applied at once)
//!   saranpod-sysd wifi <on|off>        saranpod-sysd bt <on|off>
//!   saranpod-sysd poweroff|reboot

mod ring;
mod wifi;

use saranpod_hw as hw;
use std::fs;
use std::os::fd::AsRawFd;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

fn log(m: &str) {
    eprintln!("{} sysd: {m}", hw::journal::stamp());
    hw::journal::line("sysd", m);
}

/// Written to the sysd log file even from a one-off command (whose own output is usually
/// thrown away), with the time: for changes worth tracing later, like Wi-Fi going off.
fn note(m: &str) {
    use std::io::Write;
    let t = std::process::Command::new("date").arg("+%d %b %H:%M:%S").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    if let Ok(mut f) = fs::OpenOptions::new().append(true).create(true).open("/mnt/UDISK/userdata/tg5040/logs/saranpod-sysd.txt") {
        let _ = writeln!(f, "sysd: {t} {m}");
    }
}

/// Charge cycles, counted by Saran (the battery chip doesn't report them): every rise in the
/// battery level adds up, and each 100% of charge added is one cycle, as phones count.
/// Kept in state/battery-cycles (hw::conf) as "since=<unix time>\npercent=<total added>\nlast=<level>".
fn count_cycles(level: i32) {
    let f = hw::conf::state(hw::conf::BATTERY_CYCLES);
    let t = fs::read_to_string(&f).unwrap_or_default();
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).and_then(|v| v.trim().parse::<i64>().ok());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let since = get("since").unwrap_or(now);
    let mut total = get("percent").unwrap_or(0);
    let last = get("last").unwrap_or(level as i64);
    if level as i64 > last {
        total += level as i64 - last;
    }
    if get("last") != Some(level as i64) || get("since").is_none() {
        put(&f, &format!("since={since}\npercent={total}\nlast={level}\n"));
    }
}

/// Battery history for Saran's Battery app: "unix level charging" every 10 minutes, the
/// last two days kept (state/battery-log).
fn log_battery(level: i32, chg: bool) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let f = hw::conf::state(hw::conf::BATTERY_LOG);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if now < LAST.load(Ordering::Relaxed) + 600 {
        return;
    }
    LAST.store(now, Ordering::Relaxed);
    hw::journal::line("battery", &hw::journal::battery());
    let old = fs::read_to_string(&f).unwrap_or_default();
    let keep: Vec<&str> = old.lines().filter(|l| l.split(' ').next().and_then(|t| t.parse::<u64>().ok()).is_some_and(|t| t + 2 * 86400 > now)).collect();
    put(&f, &format!("{}{now} {level} {}\n", keep.iter().map(|l| format!("{l}\n")).collect::<String>(), chg as u8));
}

/// The program that ran this command (its parent), for the log.
fn caller() -> String {
    let pp = std::os::unix::process::parent_id();
    let cmd = fs::read(format!("/proc/{pp}/cmdline")).map(|b| String::from_utf8_lossy(&b).replace('\0', " ").trim().to_string()).unwrap_or_default();
    if cmd.is_empty() { format!("pid {pp}") } else { cmd.chars().take(80).collect() }
}

fn put(path: &str, v: &str) {
    let _ = fs::write(path, v);
}
fn get(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_default().trim().to_string()
}

/// Run a stock tool and wait for it.
/// Run a command and return what it printed. Gives up after 10 s (or its own --timeout): bluetoothctl waits for
/// ever when bluetoothd isn't answering, and a stuck call here once left Bluetooth off
/// until a restart (the start never finished, so the retry thought it was still going).
fn run(cmd: &str, args: &[&str]) -> String {
    use std::io::Read as _;
    let Ok(mut child) = Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return String::new();
    };
    // a command with its own --timeout (scan, pair, connect) gets that long and 5 s more
    let own = args.iter().position(|a| *a == "--timeout").and_then(|i| args.get(i + 1)?.parse::<u64>().ok());
    let limit = Duration::from_secs(own.map_or(10, |n| n + 5));
    let t = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t.elapsed() < limit => sleep(Duration::from_millis(20)),
            _ => {
                log(&format!("{cmd} {} took too long: stopped", args.join(" ")));
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    out
}
/// Start a stock daemon and leave it running.
fn spawn(cmd: &str, args: &[&str]) {
    if let Ok(mut c) = Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        std::thread::spawn(move || c.wait()); // collected when it ends, so that it is really gone
    }
}

/// Home has the screen (it may also be waiting behind one of Saran's own apps).
fn home_shown() -> bool {
    !pids("saranpod-shell").is_empty() && !std::path::Path::new(hw::bus::HOME_BEHIND).exists()
}

/// PIDs whose process name is `name`. One that has ended but was not collected yet (a zombie)
/// is not running: counted, Bluetooth's sound stayed off after deep sleep.
fn pids(name: &str) -> Vec<i32> {
    let mut v = vec![];
    if let Ok(d) = fs::read_dir("/proc") {
        for e in d.flatten() {
            if let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() {
                if get(&format!("/proc/{pid}/comm")) == name && !ended(&get(&format!("/proc/{pid}/stat"))) {
                    v.push(pid);
                }
            }
        }
    }
    v
}

/// From /proc/<pid>/stat, "12 (name) Z …": the state comes after the last bracket.
fn ended(stat: &str) -> bool {
    stat.rsplit(')').next().is_some_and(|t| t.trim_start().starts_with(['Z', 'X']))
}

/// Trouble the kernel reported since the last look (a program crashing, memory running out,
/// storage errors): copied into the journal, where the rest of the story is.
fn kernel_problems() {
    static SEEN: std::sync::Mutex<f64> = std::sync::Mutex::new(-1.0);
    let Ok(o) = std::process::Command::new("dmesg").output() else { return };
    let text = String::from_utf8_lossy(&o.stdout);
    let mut seen = SEEN.lock().unwrap();
    let first = *seen < 0.0;
    for l in text.lines() {
        let Some(t) = l.strip_prefix('[').and_then(|r| r.split(']').next()).and_then(|t| t.trim().parse::<f64>().ok()) else { continue };
        if t <= *seen {
            continue;
        }
        *seen = t;
        let lo = l.to_lowercase();
        let bad = ["segfault", "out of memory", "killed process", "oom-kill", "unable to handle", "bug:", "kernel panic", "i/o error", "fs error", "not properly unmounted", "ext4-fs error", "mmc1: error", "timeout waiting", "hung task", "watchdog timeout", "soft lockup"];
        if bad.iter().any(|b| lo.contains(b)) {
            hw::journal::line("kernel", l);
        }
    }
    if first {
        hw::journal::line("kernel", "(earlier kernel messages from this start checked)");
    }
}

/// A picture of the screen as it is now, saved as
/// SD card/Screenshots/Saran_<date>_<time>.png, with a short buzz. Returns its path.
fn screenshot() -> Option<String> {
    let dir = "/mnt/SDCARD/Screenshots";
    let dir = if fs::create_dir_all(dir).is_ok() { dir } else { "/mnt/UDISK/Screenshots" };
    let _ = fs::create_dir_all(dir);
    let name = std::process::Command::new("date").arg("+Saran_%Y-%m-%d_%H-%M-%S.png").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())?;
    let out = format!("{dir}/{name}");
    // the firmware's framebuffer grabber follows the page being shown
    let ok = std::process::Command::new("/usr/trimui/bin/fbscreencap").args(["-z", "3", &out]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    if !ok {
        return None;
    }
    buzz();
    hw::journal::line("sysd", &format!("screenshot {out}"));
    Some(out)
}

/// The battery's voltage (volts), the reading a confused fuel gauge can't fake.
fn volts() -> Option<f32> {
    fs::read_to_string("/sys/class/power_supply/axp2202-battery/voltage_now").ok()?.trim().parse::<f32>().ok().map(|uv| uv / 1_000_000.0).filter(|v| *v > 2.5)
}

fn running(name: &str) -> bool {
    !pids(name).is_empty()
}
fn kill_all(name: &str) {
    for p in pids(name) {
        unsafe { libc::kill(p, libc::SIGTERM) };
    }
}

// ---------------------------------------------------------------- start-up

fn gpio(n: u32, out: Option<u8>) {
    let d = format!("/sys/class/gpio/gpio{n}");
    if !std::path::Path::new(&d).exists() {
        put("/sys/class/gpio/export", &n.to_string());
    }
    match out {
        Some(v) => {
            put(&format!("{d}/direction"), "out");
            put(&format!("{d}/value"), &v.to_string());
        }
        None => put(&format!("{d}/direction"), "in"),
    }
}

/// The user wants the lights off unless something needs them: stop light effects that
/// apps leave running in the background (LED'oh! starts a script that keeps drawing
/// frames after the app is closed, and writes its pid to /tmp/led_anim.pid).
fn stop_light_effects() {
    let mut pids: Vec<i32> = get("/tmp/led_anim.pid").trim().parse().ok().into_iter().collect();
    for (pid, _, cmd) in proc_tree() {
        if cmd.contains("LED'oh!.pak/scripts/") || cmd.contains("led_anim") {
            pids.push(pid);
        }
    }
    let me = std::process::id() as i32;
    for p in pids.into_iter().filter(|&p| p > 1 && p != me) {
        unsafe { libc::kill(p, libc::SIGTERM) };
    }
    let _ = fs::remove_file("/tmp/led_anim.pid");
}

fn leds_off() {
    stop_light_effects();
    let l = "/sys/class/led_anim";
    for k in ["l", "r", "m", "lr", "f1", "f2"] {
        put(&format!("{l}/effect_{k}"), "0");
    }
    put(&format!("{l}/effect_enable"), "0");
    put(&format!("{l}/anim_frames_enable"), "0");
    put(&format!("{l}/frame_hex"), "000000 000000 000000 000000 000000 000000 000000");
    for k in ["max_scale", "max_scale_lr", "max_scale_f1f2"] {
        put(&format!("{l}/{k}"), "0");
    }
}

/// CPU policy: auto = schedutil up to one step below max; performance = flat out;
/// powersave = conservative up to the middle step.
fn cpu(mode: &str) {
    let p = "/sys/devices/system/cpu/cpufreq/policy0";
    let mut f: Vec<u32> = get(&format!("{p}/scaling_available_frequencies")).split_whitespace().filter_map(|x| x.parse().ok()).collect();
    f.sort();
    if f.is_empty() {
        return;
    }
    let (gov, max) = match mode {
        "performance" => ("performance", f[f.len() - 1]),
        "powersave" => ("conservative", f[(f.len() - 1) / 2]),
        _ => ("schedutil", f[f.len().saturating_sub(2)]),
    };
    put(&format!("{p}/scaling_governor"), gov);
    put(&format!("{p}/scaling_min_freq"), &f[0].to_string());
    put(&format!("{p}/scaling_max_freq"), &max.to_string());
}

/// Storage that saves in the background. The stock system mounts the SD card and the
/// internal storage "sync": every write waits for the card, about a quarter of a second for
/// one log line, so apps crawled. Async writing is what other Linux handhelds use; to keep
/// the risk small if the battery dies, changes reach the card within about 3 seconds
/// (the kernel's default is 30), and power-off / restart unmount cleanly as before.
fn storage_fast() {
    for m in ["/mnt/SDCARD", "/mnt/UDISK"] {
        let ok = std::process::Command::new("mount").args(["-o", "remount,async", m]).status().map(|s| s.success()).unwrap_or(false);
        log(&format!("{m}: {}", if ok { "background saving on" } else { "could not change saving" }));
    }
    put("/proc/sys/vm/dirty_expire_centisecs", "300");
    put("/proc/sys/vm/dirty_writeback_centisecs", "200");
}

fn init() {
    storage_fast();
    gpio(107, Some(1)); // 5 V rail on
    gpio(227, Some(0)); // rumble motor off
    gpio(243, None); // side switch
    leds_off();
    cpu("auto");
    hw::audio_defaults();
    let jack = jack_in();
    hw::update(|s| {
        s.jack = jack;
        s.sink = hw::SINK_DEVICE;
        s.mute = SWITCH_ENABLED && get("/sys/class/gpio/gpio243/value") == "1";
    });
    hw::apply_all();
    let _ = fs::remove_file(asoundrc());
}

// ---------------------------------------------------------------- Wi-Fi / Bluetooth

fn rfkill(kind: &str, on: bool) {
    if let Ok(d) = fs::read_dir("/sys/class/rfkill") {
        for e in d.flatten() {
            let p = e.path();
            if get(&format!("{}/type", p.display())) == kind {
                put(&format!("{}/soft", p.display()), if on { "0" } else { "1" });
            }
        }
    }
}

fn wifi(on: bool) {
    if on {
        rfkill("wlan", true);
        if !running("wpa_supplicant") {
            run("/etc/init.d/wpa_supplicant", &["start"]);
        }
        if !running("udhcpc") {
            run("udhcpc", &["-i", "wlan0", "-b"]);
        }
    } else {
        run("/etc/init.d/wpa_supplicant", &["stop"]);
        kill_all("udhcpc");
        rfkill("wlan", false);
    }
}

/// While this exists (and is fresh) the radios are off, or half on, on purpose: hands off.
const NAP: &str = "/tmp/saran-nap";

/// The Brick goes to deep sleep, is up only to look for a call, or is up for good.
fn napping() -> bool {
    let age = fs::metadata(NAP).and_then(|m| m.modified()).ok().map(|t| t.elapsed().unwrap_or_default());
    age.is_some_and(|a| a < Duration::from_secs(90))
}

/// Both radios off before deep sleep, on after it, as Settings has them (that isn't changed).
/// With them running about one sleep in six ended in a restart; the stock firmware and NextUI
/// turn them off too. "wifi": only that one, to look for a call.
fn radios(what: &str) {
    let s = hw::load();
    if what == "on" {
        let _ = fs::remove_file(NAP);
    } else {
        let _ = fs::write(NAP, "");
    }
    let (wifi_to, bt_to) = (what != "off", what == "on");
    // (side by side: Bluetooth takes a second or two to stop, more to start)
    let bt = (s.bluetooth && what != "wifi").then(|| std::thread::spawn(move || bluetooth(bt_to)));
    if s.wifi {
        wifi(wifi_to);
    }
    if let Some(t) = bt {
        let _ = t.join();
    }
}

/// One at a time, across processes: waking from deep sleep, `saranpod-sysd radios on` and the
/// daemon's own check both start Bluetooth, and two drivers on one line stop each other.
/// Whoever waited finds it running. The lock goes with the process, however that ends.
fn only_one(name: &str) -> Option<fs::File> {
    use std::os::fd::AsRawFd;
    let f = fs::File::create(format!("/tmp/saran-{name}.lock")).ok()?;
    (unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } == 0).then_some(f)
}

fn bluetooth(on: bool) {
    let _one = only_one("bluetooth");
    if on {
        rfkill("bluetooth", true);
        if !std::path::Path::new("/sys/class/bluetooth/hci0").exists() {
            kill_all("hciattach");
            put("/proc/bluetooth/sleep/btwrite", "1");
            // power-cycle the radio, then attach it on its UART
            put("/sys/class/rfkill/rfkill0/state", "0");
            sleep(Duration::from_secs(1));
            put("/sys/class/rfkill/rfkill0/state", "1");
            sleep(Duration::from_secs(1));
            spawn("hciattach", &["-n", "ttyS1", "xradio"]);
            let t = Instant::now();
            while !std::path::Path::new("/sys/class/bluetooth/hci0").exists() {
                if t.elapsed() > Duration::from_secs(7) {
                    log("Bluetooth radio did not come up");
                    return;
                }
                sleep(Duration::from_millis(100));
            }
        }
        if !running("bluetoothd") {
            run("/etc/bluetooth/bluetoothd", &["start"]);
            sleep(Duration::from_secs(1));
        }
        if !running("bluealsa") {
            spawn("bluealsa", &["-p", "a2dp-source"]);
            sleep(Duration::from_secs(1));
            run("bluetoothctl", &["power", "on"]);
            run("bluetoothctl", &["pairable", "on"]);
            run("bluetoothctl", &["agent", "NoInputNoOutput"]);
            run("bluetoothctl", &["default-agent"]);
            run("bluetoothctl", &["system-alias", "SaranPod"]);
        }
        // (the driver can be there while the radio is still down)
        if run("hciconfig", &["hci0"]).contains("DOWN") {
            run("hciconfig", &["hci0", "up"]);
            run("bluetoothctl", &["power", "on"]);
        }
    } else {
        kill_all("bluealsa");
        if running("bluetoothd") {
            run("bluetoothctl", &["power", "off"]);
            kill_all("bluetoothd");
            sleep(Duration::from_secs(1));
        }
        run("hciconfig", &["hci0", "down"]);
        kill_all("hciattach");
        put("/proc/bluetooth/sleep/btwrite", "0");
        put("/sys/class/rfkill/rfkill0/state", "0");
    }
}

// ---------------------------------------------------------------- audio output

fn asoundrc() -> String {
    format!("{}/.asoundrc", std::env::var("HOME").unwrap_or_else(|_| "/root".into()))
}

/// Address of connected Bluetooth headphones/speakers, if any. Other connected devices
/// (a phone, a TV, a controller) must not take the sound away from the Brick.
fn bt_connected() -> Option<String> {
    // the kernel adds hci0:<handle> for each live connection; checking that is far cheaper
    // than asking the Bluetooth tools every few seconds
    let any = fs::read_dir("/sys/class/bluetooth").map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().contains(':'))).unwrap_or(false);
    if !any || !running("bluealsa") {
        return None;
    }
    run("hcitool", &["con"])
        .split_whitespace()
        .filter(|w| w.len() == 17 && w.matches(':').count() == 5)
        .find(|mac| {
            let info = run("bluetoothctl", &["info", mac]);
            info.contains("Connected: yes") && info.contains("Audio Sink")
        })
        .map(String::from)
}

/// Headphones can be connected (their buttons work) without the audio link BlueALSA plays
/// through: then every app fails with "PCM not found". Ask for the profiles again when
/// that has lasted a few checks (detect_sink runs every 3 s).
fn bt_heal_audio(mac: &str) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static MISSING: AtomicU32 = AtomicU32::new(0);
    let path = format!("/org/bluealsa/hci0/dev_{}/a2dpsrc", mac.replace(':', "_"));
    let objs = run("dbus-send", &["--system", "--print-reply", "--dest=org.bluealsa", "/org/bluealsa", "org.freedesktop.DBus.ObjectManager.GetManagedObjects"]);
    if objs.contains(&path) {
        MISSING.store(0, Ordering::Relaxed);
        return;
    }
    if MISSING.fetch_add(1, Ordering::Relaxed) + 1 >= 3 {
        MISSING.store(0, Ordering::Relaxed);
        log(&format!("{mac} is connected without its audio link: connecting it again"));
        let mac = mac.to_string();
        std::thread::spawn(move || {
            run("bluetoothctl", &["disconnect", &mac]);
            sleep(Duration::from_secs(2));
            run("bluetoothctl", &["--timeout", "15", "connect", &mac]);
        });
    }
}

/// Pick the output: USB DAC, else Bluetooth headphones, else the Brick itself.
/// Returns (sink, contents of ~/.asoundrc).
fn detect_sink() -> (i32, String) {
    if let Some(c) = hw::sound_card(false) {
        return (hw::SINK_USB, format!("pcm.!default {{\n    type hw\n    card {c}\n}}\nctl.!default {{\n    type hw\n    card {c}\n}}\n"));
    }
    if let Some(mac) = bt_connected() {
        bt_heal_audio(&mac);
        return (
            hw::SINK_BLUETOOTH,
            format!(
                "defaults.bluealsa.device \"{mac}\"\n\npcm.!default {{\n    type plug\n    slave.pcm {{\n        type bluealsa\n        device \"{mac}\"\n        profile \"a2dp\"\n        delay 0\n    }}\n}}\nctl.!default {{\n    type bluealsa\n}}\n"
            ),
        );
    }
    (hw::SINK_DEVICE, String::new())
}

// ---------------------------------------------------------------- input

const EV_KEY: u16 = 1;
const EV_SW: u16 = 5;
const SW_HEADPHONE: u16 = 2;
const KEY_VOLDOWN: u16 = 114;
const KEY_VOLUP: u16 = 115;
// headphone buttons: Bluetooth (AVRCP, a uinput device bluetoothd adds) and the wired jack
const KEY_NEXTSONG: u16 = 163;
const KEY_PLAYPAUSE: u16 = 164;
const KEY_PREVIOUSSONG: u16 = 165;
const KEY_STOPCD: u16 = 166;
const KEY_PLAYCD: u16 = 200;
const KEY_PAUSECD: u16 = 201;
const KEY_MEDIA: u16 = 226;

const BTN_GAME: u16 = 0x130; // A, B, X, Y, L1… are this and the 11 after it
const BTN_THUMBL: u16 = 317; // the Brick's two light buttons
const BTN_THUMBR: u16 = 318;

/// Every process with its parent, from /proc.
fn proc_tree() -> Vec<(i32, i32, String)> {
    let mut v = vec![];
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() else { continue };
            let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            let ppid = stat.rsplit_once(')').and_then(|(_, r)| r.split_whitespace().nth(1)?.parse().ok()).unwrap_or(0);
            let cmd = fs::read(format!("/proc/{pid}/cmdline")).map(|b| String::from_utf8_lossy(&b).replace('\0', " ")).unwrap_or_default();
            v.push((pid, ppid, cmd));
        }
    }
    v
}

/// A light button pressed while an app (not Saran's Home, not a game) has the screen.
/// Play/pause goes to the player; the others close the app, and Home opens on the
/// matching screen (it reads the "led" line of /tmp/saranpod_resume when it starts).
fn led_in_app(which: usize) {
    let tree = proc_tree();
    if home_shown() {
        return; // Home has the screen: it handles the button itself
    }
    let cfg = hw::conf::text(hw::conf::THEME);
    let acts: Vec<usize> = cfg.lines().find_map(|l| l.strip_prefix("led=")).unwrap_or("0,1").split(',').filter_map(|x| x.trim().parse().ok()).collect();
    let act = acts.get(which).copied().unwrap_or(which);
    // one of Saran's own apps, with Home waiting behind it: it hides, as on Menu
    if let Ok(app) = fs::read_to_string(hw::bus::HOME_BEHIND) {
        match act {
            _ if app.contains("SaranPod Music") => {} // Music does this itself
            3 => media_key(KEY_PLAYPAUSE),
            5 => {}
            6 => {
                screenshot();
            }
            _ => over_app(act, true),
        }
        return;
    }
    // the app: a pak run through saranpod-paks (games run an emulator and are left alone), or Fitness
    // (not one that is paused behind the app that has the screen now)
    let paused = |p: i32| fs::read_to_string(format!("/proc/{p}/stat")).is_ok_and(|s| s.rsplit_once(')').is_some_and(|(_, r)| r.trim_start().starts_with('T')));
    let Some(root) = tree.iter().find(|(p, _, c)| (c.contains("saranpod-paks run") || c.contains("bin/saran-fit")) && !paused(*p)).map(|t| t.0) else { return };
    match act {
        3 => media_key(KEY_PLAYPAUSE),
        5 => {}
        6 => {
            screenshot();
        }
        _ => {
            log(&format!("light button {}: leaving the app for Home", which + 1));
            let mut r = fs::read_to_string("/tmp/saranpod_resume").unwrap_or_default();
            r.push_str(&format!("led={act}\n"));
            let _ = fs::write("/tmp/saranpod_resume", r);
            // it stays open, paused; an app that can't be closes
            if std::process::Command::new("/usr/saranpod/bin/saran-keeper").arg("pause").status().is_ok_and(|s| s.success()) {
                return;
            }
            // the app and everything it started (home.sh: Saran closes it, the Brick stays on)
            let _ = fs::write("/tmp/saran-closing", "");
            let mut all = vec![root];
            let mut i = 0;
            while i < all.len() {
                let p = all[i];
                all.extend(tree.iter().filter(|t| t.1 == p).map(|t| t.0));
                i += 1;
            }
            for p in &all {
                unsafe { libc::kill(*p, libc::SIGTERM) };
            }
            // then for sure, for apps that ignore the polite ask (waits here: the daemon calls
            // this on its own thread, and the test command must not exit before it)
            sleep(Duration::from_secs(2));
            for p in &all {
                unsafe { libc::kill(*p, libc::SIGKILL) };
            }
        }
    }
}

/// Control Centre (act 2), the open apps (act 0) or another of Home's screens over whatever has the
/// screen: it stays open just as it is, and Home comes back with the screen asked for (the "led" line it reads).
/// `menu`: one of Saran's own needs a Menu press to hide (Menu twice has pressed it already).
fn over_app(act: usize, menu: bool) {
    use hw::bus::HOME_BEHIND;
    if home_shown() {
        return; // Home does this itself
    }
    let behind = || std::path::Path::new(HOME_BEHIND).exists();
    let own = behind();
    log(&format!("asked for {} over an app", match act { 0 => "the open apps", 2 => "Control Centre", _ => "Home" }));
    let before = fs::read_to_string("/tmp/saranpod_resume").unwrap_or_default();
    let _ = fs::write("/tmp/saranpod_resume", format!("{before}led={act}\n"));
    // one of Saran's own hides by itself on Menu, and what it does in the background goes on
    if own {
        if menu {
            press(BTN_MENU);
        }
        for _ in 0..18 {
            sleep(Duration::from_millis(50));
            if !behind() {
                return;
            }
        }
    }
    // a game, a pak, or an app in the middle of something: it stops where it is
    let ok = std::process::Command::new("/usr/saranpod/bin/saran-keeper").arg("pause").status().is_ok_and(|s| s.success());
    if !ok && !home_shown() {
        log("this app can't be paused: it keeps the screen");
        let _ = fs::write("/tmp/saranpod_resume", before);
    }
}

/// Press and let go of a button, as if by hand: on the input that has it.
fn press(code: u16) {
    use std::io::Write;
    const EV_SYN: u16 = 0;
    let mut v = vec![];
    open_inputs(&mut v);
    let Some((path, _)) = v.iter().find(|(_, f)| {
        let mut bits = [0u8; 96];
        // EVIOCGBIT(EV_KEY, len) = _IOC(_IOC_READ, 'E', 0x20 + EV_KEY, len)
        let req = (2u64 << 30) | ((bits.len() as u64) << 16) | (0x45 << 8) | (0x20 + EV_KEY as u64);
        unsafe { libc::ioctl(f.as_raw_fd(), req as _, bits.as_mut_ptr()) >= 0 && bits[code as usize / 8] & (1 << (code % 8)) != 0 }
    }) else { return };
    let Ok(mut f) = fs::OpenOptions::new().write(true).open(path) else { return };
    for down in [1, 0] {
        for (kind, code, value) in [(EV_KEY, code, down), (EV_SYN, 0, 0)] {
            let mut ev: InputEvent = unsafe { std::mem::zeroed() };
            (ev.kind, ev.code, ev.value) = (kind, code, value);
            // SAFETY: a plain struct, read as its bytes
            let b = unsafe { std::slice::from_raw_parts(&ev as *const _ as *const u8, std::mem::size_of::<InputEvent>()) };
            // (written plainly: an input has no positions, so write_at is refused)
            if let Err(e) = f.write_all(b) {
                log(&format!("a button couldn't be pressed: {e}"));
                return;
            }
        }
        sleep(Duration::from_millis(40));
    }
}

/// Send a headphone button to whatever is playing, through the media service.
fn media_key(code: u16) {
    let cmd = match code {
        KEY_NEXTSONG => "next",
        KEY_PREVIOUSSONG => "prev",
        KEY_PLAYCD => "play",
        KEY_PAUSECD | KEY_STOPCD => "pause",
        _ => "toggle",
    };
    eprintln!("headphone button: {cmd}");
    media(cmd);
}

/// play, pause… for whatever plays, from any app.
fn media(cmd: &str) {
    let _ = std::process::Command::new("/usr/saranpod/bin/saranpod-media").arg(cmd).spawn().map(|mut c| std::thread::spawn(move || c.wait()));
}
const BTN_SELECT: u16 = 314;
const BTN_MENU: u16 = 316;
/// Menu pressed again within this: the open apps.
const TWICE: Duration = Duration::from_millis(450);

#[repr(C)]
struct InputEvent {
    tv: libc::timeval,
    kind: u16,
    code: u16,
    value: i32,
}

/// Open every input device not open yet (devices can appear after start-up).
fn open_inputs(have: &mut Vec<(std::path::PathBuf, fs::File)>) {
    if let Ok(d) = fs::read_dir("/dev/input") {
        for e in d.flatten() {
            let p = e.path();
            if e.file_name().to_string_lossy().starts_with("event") && !have.iter().any(|(q, _)| *q == p) {
                use std::os::unix::fs::OpenOptionsExt;
                if let Ok(f) = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&p) {
                    have.push((p, f));
                }
            }
        }
    }
}

/// Is the headphone plug in? (asks the kernel for the switch state)
fn jack_in() -> bool {
    let mut v = vec![];
    open_inputs(&mut v);
    for (_, f) in v {
        let mut bits = [0u8; 8];
        // EVIOCGSW(len) = _IOC(_IOC_READ, 'E', 0x1b, len)
        let req = (2u64 << 30) | ((bits.len() as u64) << 16) | (0x45 << 8) | 0x1b;
        if unsafe { libc::ioctl(f.as_raw_fd(), req as _, bits.as_mut_ptr()) } >= 0 && bits[0] & (1 << SW_HEADPHONE) != 0 {
            return true;
        }
    }
    false
}

/// Two short buzzes when the side switch mutes.
/// The side switch, gpio 243: 1 = mute (checked on the Brick 2026-12-11).
const SWITCH_ENABLED: bool = true;

fn buzz() {
    put("/sys/class/motor/voltage", "1500000");
    for _ in 0..2 {
        put("/sys/class/gpio/gpio227/value", "1");
        sleep(Duration::from_millis(100));
        put("/sys/class/gpio/gpio227/value", "0");
        sleep(Duration::from_millis(100));
    }
}

fn step(what: u16, dir: i32) {
    match what {
        BTN_MENU => {
            hw::update(|s| s.brightness = (s.brightness + dir).clamp(0, hw::BRIGHTNESS_MAX));
        }
        BTN_SELECT => {
            hw::update(|s| s.colortemp = (s.colortemp + dir).clamp(0, hw::COLORTEMP_MAX));
        }
        _ => {
            hw::update(|s| {
                let v = s.volume() + dir;
                s.set_volume(v)
            });
        }
    }
}

fn daemon() {
    hw::journal::catch_crashes("sysd");
    let up = fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split('.').next()?.parse::<u64>().ok()).unwrap_or(0);
    if up < 90 {
        log(&format!("Brick started ({}); last boot ended: {}", hw::journal::battery(), fs::read_to_string("/mnt/UDISK/saranpod/logs/last-off").unwrap_or_else(|_| "unknown (power cut, crash or held power button)".into()).trim()));
        let _ = fs::remove_file("/mnt/UDISK/saranpod/logs/last-off");
    }
    let s = hw::load();
    std::thread::spawn(move || {
        wifi(s.wifi);
        bluetooth(s.bluetooth);
    });
    std::thread::spawn(wifi::watch);

    let mut inputs = vec![];
    open_inputs(&mut inputs);
    let (mut menu, mut select) = (false, false);
    // Select held alone since; Menu pressed last
    let mut select_at: Option<Instant> = None;
    let mut menu_at: Option<Instant> = None;
    // held volume key: (direction, next repeat)
    let mut held: Option<(i32, Instant)> = None;
    let mut last = Instant::now();
    let mut next_switch = Instant::now();
    let mut next_sink = Instant::now();
    let mut next_bt = Instant::now() + Duration::from_secs(30); // after the start-up attempt
    let bt_starting = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut muted = get("/sys/class/gpio/gpio243/value") == "1";
    let mut sink = -1;
    let mut next_batt = Instant::now() + Duration::from_secs(60);
    let mut low_reads = 0;
    hw::alarm::stop(); // (left by a sysd that ended while it rang)
    let mut next_ring = Instant::now();
    let mut rung = hw::alarm::now();

    loop {
        let mut pfds: Vec<libc::pollfd> = inputs.iter().map(|(_, f)| libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 }).collect();
        // wake often only while a volume key is held (auto-repeat); otherwise 5 times a second
        let wait = if held.is_some() { 50 } else { 200 };
        unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as _, wait) };
        let now = Instant::now();
        if now >= next_ring {
            next_ring = now + Duration::from_secs(1);
            ring::check(&mut rung);
        }
        // a nearly flat battery: power off properly (save, unmount) before the battery
        // cuts the power mid-write, which damages the SD card's file system
        if now >= next_batt {
            next_batt = now + Duration::from_secs(30);
            // a card mounted after start-up (late, or inserted later) comes up slow (sync): fix it
            if fs::read_to_string("/proc/mounts").is_ok_and(|m| m.lines().any(|l| l.contains(" /mnt/SDCARD ") && l.contains(",sync"))) {
                storage_fast();
            }
            let pct = fs::read_to_string("/sys/class/power_supply/axp2202-battery/capacity").ok().and_then(|t| t.trim().parse::<i32>().ok());
            let chg = get("/sys/class/power_supply/axp2202-usb/online") == "1";
            if let Some(p) = pct {
                count_cycles(p);
                log_battery(p, chg);
            }
            kernel_problems();
            // a heartbeat each minute: after a sudden restart, the last one shows the moment
            // and the battery just before (the clue to a power dip versus a freeze)
            {
                use std::sync::atomic::{AtomicU64, Ordering};
                static BEAT: AtomicU64 = AtomicU64::new(0);
                let n = BEAT.fetch_add(1, Ordering::Relaxed);
                if n % 2 == 0 {
                    let mem = fs::read_to_string("/proc/meminfo").ok().and_then(|t| t.lines().find(|l| l.starts_with("MemAvailable")).map(|l| l.split_whitespace().nth(1).unwrap_or("").to_string())).unwrap_or_default();
                    let load = fs::read_to_string("/proc/loadavg").unwrap_or_default().split(' ').next().unwrap_or("").to_string();
                    let temp = fs::read_to_string("/sys/class/thermal/thermal_zone0/temp").ok().and_then(|t| t.trim().parse::<i32>().ok()).map(|t| format!("{} C", t / 1000)).unwrap_or_default();
                    hw::journal::line("beat", &format!("{} · free {} MB · load {load} · {temp}", hw::journal::battery(), mem.parse::<u64>().unwrap_or(0) / 1024));
                }
            }
            match pct {
                // the gauge can report a false low for a while (seen after waking from deep
                // sleep: 3% at 61%): only a low VOLTAGE too means the battery is really empty
                Some(p) if p <= 3 && !chg && volts().is_none_or(|v| v < 3.50) => {
                    low_reads += 1;
                    log(&format!("battery {p}% at {:.2} V, not charging ({low_reads})", volts().unwrap_or(0.0)));
                    if low_reads >= 2 {
                        log("battery nearly empty: powering off safely");
                        power(true);
                    }
                }
                Some(p) if p <= 3 && !chg => {
                    log(&format!("battery says {p}% but holds {:.2} V: not believed", volts().unwrap_or(0.0)));
                    low_reads = 0;
                }
                _ => low_reads = 0,
            }
        }
        // anything that queued up while the device slept is stale
        let stale = now.duration_since(last) > Duration::from_secs(1);
        last = now;
        // a device that went away reports an error forever: close it (or poll would spin)
        let gone: Vec<usize> = (0..pfds.len()).filter(|&i| pfds[i].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0).collect();
        for &i in gone.iter().rev() {
            inputs.remove(i);
            pfds.remove(i);
        }
        for (i, (path, f)) in inputs.iter().enumerate() {
            if pfds[i].revents == 0 {
                continue;
            }
            let mut ev: InputEvent = unsafe { std::mem::zeroed() };
            let sz = std::mem::size_of::<InputEvent>();
            while unsafe { libc::read(f.as_raw_fd(), &mut ev as *mut _ as *mut libc::c_void, sz) } == sz as isize {
                if stale {
                    continue;
                }
                // every press is noted (time, device, code), so the Brick's extra buttons can be
                // mapped; never which game button it was, because those spell the passcode
                if ev.kind == EV_KEY && ev.value == 1 {
                    let _ = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open("/tmp/saranpod-keys.log")
                        .and_then(|mut f| std::io::Write::write_all(&mut f, format!("{} {} {}\n", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() % 86400).unwrap_or(0), path.display(), if (BTN_GAME..BTN_GAME + 12).contains(&ev.code) { "button".into() } else { format!("key {}", ev.code) }).as_bytes()));
                }
                // Select with anything else is not a hold of Select
                if ev.kind == EV_KEY && ev.value == 1 && ev.code != BTN_SELECT {
                    select_at = None;
                }
                match (ev.kind, ev.code) {
                    (EV_SW, SW_HEADPHONE) => {
                        let on = ev.value != 0;
                        hw::update(|s| s.jack = on);
                    }
                    (EV_KEY, KEY_NEXTSONG | KEY_PLAYPAUSE | KEY_PREVIOUSSONG | KEY_STOPCD | KEY_PLAYCD | KEY_PAUSECD | KEY_MEDIA) if ev.value == 1 => media_key(ev.code),
                    (EV_KEY, BTN_THUMBL | BTN_THUMBR) if ev.value == 1 => {
                        let which = (ev.code - BTN_THUMBL) as usize;
                        std::thread::spawn(move || led_in_app(which));
                    }
                    (EV_KEY, BTN_MENU) => {
                        menu = ev.value != 0;
                        if menu {
                            ring::menu();
                            // (a game's or a pak's own menu may well be pressed twice)
                            if menu_at.replace(now).is_some_and(|t| now - t < TWICE) && std::path::Path::new(hw::bus::HOME_BEHIND).exists() {
                                std::thread::spawn(|| over_app(0, false));
                            }
                        }
                    }
                    (EV_KEY, BTN_SELECT) => {
                        select = ev.value != 0;
                        if ev.value != 2 {
                            select_at = select.then_some(now);
                        }
                    }
                    (EV_KEY, KEY_VOLUP | KEY_VOLDOWN) if ev.value <= 1 => {
                        let dir = if ev.code == KEY_VOLUP { 1 } else { -1 };
                        if ev.value == 1 {
                            step(if menu { BTN_MENU } else if select { BTN_SELECT } else { 0 }, dir);
                            held = Some((dir, now + Duration::from_millis(300)));
                        } else if held.map(|h| h.0) == Some(dir) {
                            held = None;
                        }
                    }
                    _ => {}
                }
            }
        }
        if stale {
            menu = false;
            select = false;
            select_at = None;
            held = None;
        }
        if select_at.is_some_and(|t| now - t >= hw::bus::HOLD_SELECT) {
            select_at = None;
            std::thread::spawn(|| over_app(2, true));
        }
        if let Some((dir, at)) = held {
            if now >= at {
                step(if menu { BTN_MENU } else if select { BTN_SELECT } else { 0 }, dir);
                held = Some((dir, at + Duration::from_millis(100)));
            }
        }
        if SWITCH_ENABLED && now >= next_switch {
            next_switch = now + Duration::from_millis(200);
            let v = get("/sys/class/gpio/gpio243/value");
            if v == "0" || v == "1" {
                let m = v == "1";
                if m != muted {
                    muted = m;
                    hw::update(|s| s.mute = m);
                    if m {
                        buzz();
                    }
                }
            }
        }
        if now >= next_bt {
            // Bluetooth set on but its radio or service gone (it came up too early at boot,
            // or an app stopped it): bring it back, off the input thread
            next_bt = now + Duration::from_secs(15);
            // Home mode's announcer (it sleeps while Home mode is off; the kernel keeps 15
            // letters of a process name: saranpod-homemo)
            const HOMEMODE: &str = "/usr/saranpod/bin/saranpod-homemode";
            static HM: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
            let mut hm = HM.lock().unwrap();
            if hm.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
                *hm = None; // it ended: collected, so it can start again
            }
            if hm.is_none() && std::path::Path::new(HOMEMODE).exists() && !running("saranpod-homemo") {
                *hm = std::process::Command::new(HOMEMODE)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::fs::OpenOptions::new().create(true).append(true).open("/tmp/saranpod-homemode.log").map(std::process::Stdio::from).unwrap_or(std::process::Stdio::null()))
                    .spawn()
                    .ok();
            }
            drop(hm);
            // the AirPlay receiver (it hides itself while Settings › Sharing › AirPlay is off)
            const AIRPLAY: &str = "/usr/saranpod/bin/saran-airplay";
            static AP: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
            let mut ap = AP.lock().unwrap();
            if ap.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
                *ap = None;
            }
            if ap.is_none() && std::path::Path::new(AIRPLAY).exists() && !running("saran-airplay") {
                *ap = std::process::Command::new(AIRPLAY)
                    .env("LD_LIBRARY_PATH", "/usr/trimui/lib")
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::fs::OpenOptions::new().create(true).append(true).open("/tmp/saran-airplay.log").map(std::process::Stdio::from).unwrap_or(std::process::Stdio::null()))
                    .spawn()
                    .ok();
            }
            drop(ap);
            let s = hw::load();
            if s.bluetooth && !napping() && !bt_starting.load(std::sync::atomic::Ordering::Relaxed)
                && (!std::path::Path::new("/sys/class/bluetooth/hci0").exists() || !running("bluetoothd") || !running("bluealsa"))
            {
                log("Bluetooth is on in Settings but not running: starting it");
                let flag = bt_starting.clone();
                flag.store(true, std::sync::atomic::Ordering::Relaxed);
                std::thread::spawn(move || {
                    bluetooth(true);
                    flag.store(false, std::sync::atomic::Ordering::Relaxed);
                });
            }
        }
        if now >= next_sink {
            next_sink = now + Duration::from_secs(3);
            open_inputs(&mut inputs);
            let (k, rc) = detect_sink();
            if k != sink {
                sink = k;
                if rc.is_empty() {
                    let _ = fs::remove_file(asoundrc());
                } else {
                    let _ = fs::write(asoundrc(), rc);
                }
                hw::update(|s| s.sink = k);
                log(&format!("audio output -> {}", ["device", "bluetooth", "usb"][k as usize]));
            }
        }
    }
}

// ---------------------------------------------------------------- power

fn stop_everything() {
    let me = std::process::id() as i32;
    let victims = || -> Vec<i32> {
        let mut v = vec![];
        if let Ok(d) = fs::read_dir("/proc") {
            for e in d.flatten() {
                let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() else { continue };
                // skip init, ourselves and kernel threads (no command line)
                if pid <= 1 || pid == me || fs::read(format!("/proc/{pid}/cmdline")).map(|c| c.is_empty()).unwrap_or(true) {
                    continue;
                }
                v.push(pid);
            }
        }
        v
    };
    for p in victims() {
        unsafe { libc::kill(p, libc::SIGTERM) };
        unsafe { libc::kill(p, libc::SIGCONT) }; // (a paused app hears it only when it goes on)
    }
    let t = Instant::now();
    while !victims().is_empty() && t.elapsed() < Duration::from_millis(1500) {
        sleep(Duration::from_millis(100));
    }
    for p in victims() {
        unsafe { libc::kill(p, libc::SIGKILL) };
    }
    unsafe { libc::sync() };
    // swap off
    for l in get("/proc/swaps").lines().skip(1) {
        if let Some(dev) = l.split_whitespace().next() {
            if let Ok(c) = std::ffi::CString::new(dev) {
                unsafe { libc::swapoff(c.as_ptr()) };
            }
        }
    }
    // unmount the SD card (and anything mounted on top of it), deepest first
    let mut mounts: Vec<String> = get("/proc/mounts").lines().filter_map(|l| l.split_whitespace().nth(1).map(|m| m.replace("\\040", " "))).filter(|m| m.starts_with("/mnt/SDCARD")).collect();
    mounts.sort_by_key(|m| std::cmp::Reverse(m.len()));
    for m in mounts {
        if let Ok(c) = std::ffi::CString::new(m) {
            unsafe { libc::umount2(c.as_ptr(), libc::MNT_DETACH) };
        }
    }
    unsafe { libc::sync() };
}

/// Tell the power chip (AXP2202 on I2C bus 6) to cut power: mask and clear its wake-up
/// interrupts, then set the power-off bit. Without this the Brick can wake straight back up.
fn pmic_off() {
    const I2C_SLAVE: u64 = 0x0703;
    const I2C_SLAVE_FORCE: u64 = 0x0706;
    let Ok(f) = fs::OpenOptions::new().read(true).write(true).open("/dev/i2c-6") else { return };
    let fd = f.as_raw_fd();
    unsafe {
        if libc::ioctl(fd, I2C_SLAVE as _, 0x34) < 0 && libc::ioctl(fd, I2C_SLAVE_FORCE as _, 0x34) < 0 {
            return;
        }
    }
    let w = |reg: u8, val: u8| unsafe { libc::write(fd, [reg, val].as_ptr() as *const libc::c_void, 2) };
    for r in 0x40..=0x44 {
        w(r, 0x00);
    }
    for r in 0x48..=0x4c {
        w(r, 0xff);
    }
    w(0x22, 0x0a);
    sleep(Duration::from_millis(50));
    w(0x27, 0x01);
    sleep(Duration::from_secs(1));
}

fn power(off: bool) -> ! {
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::sigaddset(&mut set, s);
        }
        libc::sigprocmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
    log(&format!("{} ({})", if off { "power off" } else { "restart" }, hw::journal::battery()));
    // the next start says how this one ended (a missing note = power cut or a crash)
    let _ = fs::write("/mnt/UDISK/saranpod/logs/last-off", format!("{} {} at {}", hw::journal::stamp(), if off { "powered off" } else { "restarted" }, hw::journal::battery()));
    stop_everything();
    if off {
        sleep(Duration::from_millis(500));
        pmic_off();
        unsafe { libc::reboot(libc::RB_POWER_OFF) };
    } else {
        unsafe { libc::reboot(libc::RB_AUTOBOOT) };
    }
    std::process::exit(1)
}

// ---------------------------------------------------------------- main

fn level(arg: Option<&String>, cur: i32, max: i32) -> i32 {
    match arg.map(|s| s.as_str()) {
        Some("+") => cur + 1,
        Some("-") => cur - 1,
        Some(n) => n.parse().unwrap_or(cur),
        None => cur,
    }
    .clamp(0, max)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let on = |i: usize| a.get(i).map(|s| s == "on" || s == "1").unwrap_or(true);
    match a.first().map(|s| s.as_str()) {
        None | Some("daemon") => daemon(),
        Some("init") => init(),
        // after a pak: put back what it may have changed (CPU, LEDs, volume, brightness, colour)
        Some("restore") => {
            leds_off();
            cpu("auto");
            hw::apply_all();
        }
        Some("status") => {
            let s = hw::load();
            let (b, c) = hw::battery();
            print!("{}", s.to_text());
            println!("battery {b}%{}", if c { " charging" } else { "" });
        }
        Some("vol") => {
            let s = hw::update(|s| {
                let v = level(a.get(1), s.volume(), hw::VOLUME_MAX);
                s.set_volume(v)
            });
            println!("volume {}", s.volume());
        }
        Some("bright") => {
            let s = hw::update(|s| s.brightness = level(a.get(1), s.brightness, hw::BRIGHTNESS_MAX));
            println!("brightness {}", s.brightness);
        }
        Some("over") => over_app(a.get(1).and_then(|v| v.parse().ok()).unwrap_or(2), true), // test: 2 Control Centre, 0 the open apps
        Some("led") => led_in_app(a.get(1).and_then(|v| v.parse().ok()).unwrap_or(0)), // test a light button
        Some("shot") => {
            if let Some(p) = screenshot() {
                println!("{p}");
            }
        }
        Some("cpu") => cpu(a.get(1).map(|s| s.as_str()).unwrap_or("auto")),
        // time zone, kept in the system settings (survives restarts) and applied now
        Some("tz") => {
            let zone = a.get(1).map(|s| s.as_str()).unwrap_or("");
            let file = format!("/usr/share/zoneinfo/{zone}");
            if zone.is_empty() || zone.contains("..") || !std::path::Path::new(&file).is_file() {
                eprintln!("unknown time zone: {zone}");
                std::process::exit(1);
            }
            run("uci", &["set", &format!("system.@system[0].zonename={zone}")]);
            run("uci", &["commit", "system"]);
            let _ = fs::remove_file("/tmp/localtime");
            let _ = std::os::unix::fs::symlink(&file, "/tmp/localtime");
            let _ = fs::remove_file("/tmp/TZ");
            run("date", &["-k"]);
            note(&format!("time zone {zone} (asked by {})", caller()));
            println!("time zone {zone}");
        }
        Some("wifi") => {
            note(&format!("Wi-Fi {} (asked by {})", if on(1) { "on" } else { "off" }, caller()));
            hw::update(|s| s.wifi = on(1));
            wifi(on(1));
        }
        Some("wifi-scan") | Some("wifi-saved") | Some("wifi-reset") => wifi::cmd(&a),
        Some("wifi-join") | Some("wifi-use") | Some("wifi-forget") => {
            // these leave the current network: worth a line in the log
            note(&format!("{} {} (asked by {})", a[0], a.get(1).map(|s| s.as_str()).unwrap_or(""), caller()));
            wifi::cmd(&a)
        }
        // Bluetooth devices, for Settings: one line each, "MAC|name|paired|connected|icon"
        Some("bt-devices") => {
            for line in run("bluetoothctl", &["devices"]).lines() {
                let mut w = line.splitn(3, ' ');
                let (Some("Device"), Some(mac), name) = (w.next(), w.next(), w.next()) else { continue };
                let info = run("bluetoothctl", &["info", mac]);
                let field = |k: &str| info.lines().find_map(|l| l.trim().strip_prefix(k)).map(|v| v.trim().to_string()).unwrap_or_default();
                let name = Some(field("Name:")).filter(|n| !n.is_empty()).unwrap_or_else(|| name.unwrap_or("").to_string());
                println!("{mac}|{name}|{}|{}|{}", field("Paired:") == "yes", field("Connected:") == "yes", field("Icon:"));
            }
        }
        // look for devices in pairing mode for a while
        Some("bt-scan") => {
            let secs = a.get(1).cloned().unwrap_or_else(|| "20".into());
            run("bluetoothctl", &["pairable", "on"]);
            run("bluetoothctl", &["--timeout", &secs, "scan", "on"]);
        }
        Some("bt-pair") | Some("bt-connect") | Some("bt-disconnect") | Some("bt-forget") => {
            let Some(mac) = a.get(1).filter(|m| m.len() == 17) else { return };
            match a[0].as_str() {
                "bt-pair" => {
                    log(&format!("pairing {mac}"));
                    run("bluetoothctl", &["--timeout", "25", "pair", mac]);
                    run("bluetoothctl", &["trust", mac]);
                    run("bluetoothctl", &["--timeout", "15", "connect", mac]);
                }
                "bt-connect" => {
                    run("bluetoothctl", &["--timeout", "15", "connect", mac]);
                }
                "bt-disconnect" => {
                    run("bluetoothctl", &["disconnect", mac]);
                }
                _ => {
                    log(&format!("forgetting {mac}"));
                    run("bluetoothctl", &["remove", mac]);
                }
            }
            let info = run("bluetoothctl", &["info", mac]);
            println!("{}", if info.contains("Connected: yes") { "connected" } else if info.contains("Paired: yes") { "paired" } else { "not paired" });
        }
        Some("bt") => {
            note(&format!("Bluetooth {} (asked by {})", a.get(1).map(|s| s.as_str()).unwrap_or(""), caller()));
            hw::update(|s| s.bluetooth = on(1));
            bluetooth(on(1));
        }
        // Home, around deep sleep: "off" before, "on" after, "wifi" to look for a call
        Some("radios") => radios(a.get(1).map(|s| s.as_str()).unwrap_or("on")),
        Some("poweroff") => power(true),
        Some("reboot") => power(false),
        Some(x) => {
            eprintln!("saranpod-sysd: unknown command {x}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod process_tests {
    #[test]
    fn a_zombie_is_not_running() {
        assert!(super::ended("2887 (bluealsa) Z 2214 0"));
        assert!(!super::ended("6935 (bluetoothd) S 1 0"));
        assert!(!super::ended("7 (odd Z) name) R 1 0"));
        assert!(!super::ended(""));
        // one of our own: seen while it runs, gone once it has ended, collected or not
        let mut c = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let (me, seen) = (c.id() as i32, |p| super::pids("sleep").contains(&p));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(seen(me));
        unsafe { libc::kill(me, libc::SIGKILL) };
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!seen(me));
        let _ = c.wait();
    }
}
