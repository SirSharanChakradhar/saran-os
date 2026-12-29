//! saran-sandbox: runs a Store app in its own jail.
//!
//!     saran-sandbox <app folder> <command> [args…]
//!
//! What the app gets:
//! - its own user (a uid made from its folder name), never root, and no way back to root
//!   (no_new_privs; every capability is gone after setuid);
//! - its own folder, read-only, and its own data folder at the usual place
//!   (/mnt/SDCARD/Saran/Data), which inside the jail holds only that app's files;
//! - the screen, the buttons and sound (the device nodes are shared with the apps' group);
//! - the network.
//!
//! - Saran's look (glass, accent, font, text size), so it matches the rest;
//! - more only with a permission the Store recorded for it (src/lib.rs): "bluetooth", "wifi".
//!   Saran's own apps also get the wallpaper and the person's hidden words, to filter with.
//!
//! What it doesn't get: the rest of the SD card (your music, photos, other apps' data,
//! Saran's private lists), Saran's settings and saved accounts, other programs (its own
//! process space: it can't see or touch them), and the raw disks.
//! The system's own files are read-only to it.
//!
//! Needs root to set up; run as anyone else it just runs the command (for development).
use std::ffi::CString;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use saran_sandbox as trust;
use saranpod_hw::{bus, conf};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};

const SD: &str = "/mnt/SDCARD";
const DATA: &str = "/mnt/SDCARD/Saran/Data";
/// Each app's real data folder (outside the jail): Data/apps/<id>.
const APP_DATA: &str = "/mnt/SDCARD/Saran/Data/apps";
/// Folders inside hidden places that every app may read (Saran's fonts).
const SHARE_RO: [&str; 1] = ["/mnt/UDISK/saranpod/fonts"];
/// Hidden inside the jail (each covered by an empty folder). /overlay is the system's own
/// files by another path.
const HIDE: [&str; 7] = ["/usr/saranpod/data", "/mnt/UDISK", "/root", "/home", "/etc/wifi", "/overlay", "/dev/usb-ffs"];
/// Saran's services' sockets (playing sound). They check who asks: see hw/src/bus.rs.
const SOCKETS: [&str; 2] = ["saranpod-media.sock", "saranpod-music.sock"];
/// Where notifications are posted: an app may add to it, not read it.
const NOTIFY: &str = "saran-notify.jsonl";
/// The system's own files that live in /tmp on this firmware: how names are looked up on the
/// internet, and the time zone. (/etc/resolv.conf and /etc/localtime are links to them.)
const SYSTEM_TMP: [&str; 4] = ["resolv.conf", "resolv.conf.auto", "localtime", "TZ"];
/// Saran's look, copied in so that an app matches the rest: no accounts, no names.
const LOOK: [&str; 9] = ["look", "accent", "font", "shape", "textsize", "style.cfg", "filter", "vivid", "mode"];
/// …and these lines of theme.cfg.
const LOOK_KEYS: [&str; 4] = ["clock12", "wallpaper", "follow_theme", "datefmt"];
/// The group that may use the screen, buttons and sound.
const GID_APPS: u32 = 20000;
/// Apps with the Bluetooth permission share one user, named in /etc/passwd: the system bus
/// turns away users it can't look up, and lets the "audio" group send sound to headphones.
const UID_BLUETOOTH: u32 = 20000;
const GID_AUDIO: u32 = 29;
/// This kernel (Android's "paranoid network") lets only root and this group use the internet.
const GID_INET: u32 = 3003;
/// Device nodes apps need: (folder or node, name prefix).
/// (the speaker's hard mute can be left on at volume 0: whoever plays switches it off)
const DEVICES: [(&str, &str); 8] = [("/sys/class/speaker", "mute"), ("/dev/input", ""), ("/dev", "fb"), ("/dev/dri", ""), ("/dev", "mali"), ("/dev/snd", ""), ("/dev", "ion"), ("/dev/dma_heap", "")];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: saran-sandbox <app folder> <command> [args…]");
        std::process::exit(2);
    }
    if args[0] == "--trust" {
        return trust_cli(&args[1..]);
    }
    let dir = PathBuf::from(&args[0]);
    let id = dir.file_name().and_then(|n| n.to_str()).unwrap_or("app").to_string();
    if unsafe { libc::geteuid() } != 0 {
        return exec(&args[1..]); // not root: nothing to set up (a developer's machine)
    }
    if let Err(e) = jail(&dir, &id) {
        // never run an app unjailed by accident
        eprintln!("saran-sandbox: {id}: {e}");
        std::process::exit(126);
    }
    exec(&args[1..]);
}

/// The app's user: 20001…29999, the same for the same folder name every time.
fn uid_of(id: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in id.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    GID_APPS + 1 + h % 9999
}

/// saran-sandbox --trust <app folder> <saran|store|owner> [permission…]: record an app by
/// hand (the Store does it by itself).
fn trust_cli(a: &[String]) {
    let r = match a {
        [dir, by, perms @ ..] => trust::record(Path::new(dir), by, perms),
        _ => Err("usage: saran-sandbox --trust <app folder> <saran|store|owner> [permission…]".into()),
    };
    if let Err(e) = r {
        eprintln!("saran-sandbox: {e}");
        std::process::exit(1);
    }
}

fn jail(dir: &Path, id: &str) -> Result<(), String> {
    if id.starts_with('.') || id.contains(['/', '\n']) {
        return Err("bad app name".into());
    }
    let known = trust::check(dir);
    let saran = known.as_ref().is_some_and(|t| t.by == "saran");
    let may = |p: &str| known.as_ref().is_some_and(|t| t.permissions.iter().any(|x| x == p));
    let bluetooth = may("bluetooth");
    let uid = if bluetooth { UID_BLUETOOTH } else { uid_of(id) };
    let data = PathBuf::from(APP_DATA).join(id);
    std::fs::create_dir_all(&data).map_err(|e| format!("data folder: {e}"))?;
    if saran {
        adopt_old_data(id, &data);
    }
    share_devices();
    if bluetooth {
        bluetooth_user();
    }
    let inside = Inside::gather(saran);

    open_libraries();
    // the Wi-Fi passwords: the system's alone
    if let Ok(rd) = std::fs::read_dir("/etc/wifi") {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().ends_with(".conf") {
                let _ = std::fs::set_permissions(e.path(), std::fs::Permissions::from_mode(0o600));
            }
        }
    }

    // a world of its own: mounts, and process ids where the kernel has them (the Brick's
    // 4.9 doesn't: there the app's own user is what keeps it from other programs)
    // (only ask for process ids where the kernel lists them: a refused combined ask can
    // leave a mount space half made)
    let pidns = Path::new("/proc/self/ns/pid").exists();
    check(unsafe { libc::unshare(libc::CLONE_NEWNS | if pidns { libc::CLONE_NEWPID } else { 0 }) }, "unshare")?;
    // nothing done in here leaks out
    mount(None, "/", None, libc::MS_REC | libc::MS_PRIVATE, None)?;

    // the SD card: an empty folder, then only the app's own folder and data put back
    let app_ro = format!("/tmp/.sb-{id}");
    std::fs::create_dir_all(&app_ro).map_err(|e| format!("{app_ro}: {e}"))?;
    mount(Some(dir.to_str().unwrap_or("")), &app_ro, None, libc::MS_BIND | libc::MS_REC, None)?;
    let data_tmp = format!("/tmp/.sb-{id}-data");
    std::fs::create_dir_all(&data_tmp).map_err(|e| format!("{data_tmp}: {e}"))?;
    mount(Some(data.to_str().unwrap_or("")), &data_tmp, None, libc::MS_BIND, None)?;
    mount(Some("tmpfs"), SD, Some("tmpfs"), libc::MS_NOSUID | libc::MS_NODEV, Some("mode=755,size=9m"))?;
    let app_path = dir.to_str().unwrap_or("");
    std::fs::create_dir_all(app_path).map_err(|e| format!("{app_path}: {e}"))?;
    mount(Some(&app_ro), app_path, None, libc::MS_BIND | libc::MS_REC, None)?;
    mount(None, app_path, None, libc::MS_BIND | libc::MS_REMOUNT | libc::MS_RDONLY | libc::MS_NOSUID, None)?;
    std::fs::create_dir_all(DATA).map_err(|e| format!("{DATA}: {e}"))?;
    mount(Some(&data_tmp), DATA, None, libc::MS_BIND, None)?;

    // what apps may read from inside hidden places (Saran's fonts), held aside first
    let mut keep = vec![];
    for (k, src) in SHARE_RO.iter().enumerate() {
        if Path::new(src).is_dir() {
            let hold = format!("/tmp/.sb-{id}-ro{k}");
            std::fs::create_dir_all(&hold).map_err(|e| format!("{hold}: {e}"))?;
            mount(Some(src), &hold, None, libc::MS_BIND, None)?;
            keep.push((hold, *src));
        }
    }

    // the Wi-Fi scanner's way to ask for a scan (only with the permission)
    let wifi = "/etc/wifi/sockets";
    if may("wifi") && Path::new(wifi).is_dir() {
        let hold = format!("/tmp/.sb-{id}-wifi");
        std::fs::create_dir_all(&hold).map_err(|e| format!("{hold}: {e}"))?;
        share_wifi(wifi);
        mount(Some(wifi), &hold, None, libc::MS_BIND, None)?;
        keep.push((hold, wifi));
    }

    // Saran's settings and accounts, other people's homes: hidden
    for h in HIDE {
        if Path::new(h).is_dir() {
            mount(Some("tmpfs"), h, Some("tmpfs"), libc::MS_NOSUID | libc::MS_NODEV, Some("size=1m,mode=755"))?;
            // only the shared read-only folders come back, then it is sealed read-only
            for (hold, src) in keep.iter().filter(|(_, s)| s.starts_with(&format!("{h}/"))) {
                std::fs::create_dir_all(src).map_err(|e| format!("{src}: {e}"))?;
                mount(Some(hold.as_str()), src, None, libc::MS_BIND, None)?;
                // (wpa_cli makes its own end of the talk beside the Wi-Fi's: that one stays writable)
                if *src != wifi {
                    mount(None, src, None, libc::MS_BIND | libc::MS_REMOUNT | libc::MS_RDONLY | libc::MS_NOSUID, None)?;
                }
            }
            if h == "/usr/saranpod/data" {
                inside.write_look(h)?;
            }
            mount(None, h, None, libc::MS_REMOUNT | libc::MS_RDONLY | libc::MS_NOSUID | libc::MS_NODEV, None)?;
        }
    }

    // its own /tmp, writable. The shared one is Home's: a file there (/tmp/next) is a command
    // Home runs as root, so an app must never see it. Only Saran's services come through.
    // built beside the real one (its services are still visible there), then moved over it
    let stage = format!("/tmp/.sb-{id}-tmp");
    std::fs::create_dir_all(&stage).map_err(|e| format!("{stage}: {e}"))?;
    mount(Some("tmpfs"), &stage, Some("tmpfs"), libc::MS_NOSUID | libc::MS_NODEV, Some("mode=1777,size=32m"))?;
    // /dev/shm points at /tmp/shm
    let shm = format!("{stage}/shm");
    std::fs::create_dir_all(&shm).map_err(|e| format!("{shm}: {e}"))?;
    let _ = std::fs::set_permissions(&shm, std::fs::Permissions::from_mode(0o1777));
    // the services' folder, whole: one that starts later shows up here too
    let run = bus::RUN;
    let _ = std::fs::create_dir_all(run);
    let _ = std::fs::set_permissions(run, std::fs::Permissions::from_mode(0o755));
    let t = format!("{stage}/{}", run.trim_start_matches("/tmp/"));
    std::fs::create_dir_all(&t).map_err(|e| format!("{t}: {e}"))?;
    mount(Some(run), &t, None, libc::MS_BIND, None)?;
    for s in SOCKETS {
        let _ = std::os::unix::fs::symlink(format!("{run}/{s}"), format!("{stage}/{s}"));
    }
    // notifications: apps add, only Saran reads
    let real = format!("/tmp/{NOTIFY}");
    if std::fs::OpenOptions::new().create(true).append(true).open(&real).is_ok() {
        let _ = std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o622));
        let t = format!("{stage}/{NOTIFY}");
        std::fs::write(&t, b"").map_err(|e| format!("{t}: {e}"))?;
        mount(Some(&real), &t, None, libc::MS_BIND, None)?;
    }
    // name lookups and the time zone
    for f in SYSTEM_TMP {
        let (real, t) = (format!("/tmp/{f}"), format!("{stage}/{f}"));
        let Ok(m) = std::fs::symlink_metadata(&real) else { continue };
        if m.is_symlink() {
            if let Ok(to) = std::fs::read_link(&real) {
                let _ = std::os::unix::fs::symlink(to, &t);
            }
        } else if m.is_file() {
            std::fs::write(&t, b"").map_err(|e| format!("{t}: {e}"))?;
            mount(Some(&real), &t, None, libc::MS_BIND, None)?;
            mount(None, &t, None, libc::MS_BIND | libc::MS_REMOUNT | libc::MS_RDONLY, None)?;
        }
    }
    // the system bus (/var is /tmp here): Bluetooth, and sound to Bluetooth headphones
    if bluetooth && Path::new("/tmp/run/dbus").is_dir() {
        let t = format!("{stage}/run/dbus");
        std::fs::create_dir_all(&t).map_err(|e| format!("{t}: {e}"))?;
        mount(Some("/tmp/run/dbus"), &t, None, libc::MS_BIND, None)?;
    }
    inside.write_own(&data_tmp)?;
    mount(Some(&stage), "/tmp", None, libc::MS_MOVE, None)?;

    // the system itself, read-only: the firmware leaves files that any user could rewrite,
    // some of them run by root
    mount(None, "/", None, libc::MS_REMOUNT | libc::MS_BIND | libc::MS_RDONLY, None)?;

    // the app runs as a child; this parent stays root, waits for it, and then ends whatever
    // the app left running: with the screen to itself again, nothing of the app's may still
    // be reading the buttons (a password being typed, say)
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err("fork".into());
    }
    if pid > 0 {
        CHILD.store(pid, Ordering::SeqCst);
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            unsafe { libc::signal(s, pass_on as extern "C" fn(i32) as libc::sighandler_t) };
        }
        let mut st = 0;
        while unsafe { libc::waitpid(pid, &mut st, 0) } < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {}
        end_all(uid);
        std::process::exit(if libc::WIFEXITED(st) { libc::WEXITSTATUS(st) } else { 128 + libc::WTERMSIG(st) });
    }
    if pidns {
        let _ = mount(Some("proc"), "/proc", Some("proc"), libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC, None);
    }

    // its own user, for good
    std::env::set_var("HOME", DATA);
    std::env::set_var("SARAN_APP", id);
    std::env::set_var("SARAN_SANDBOX", "1");
    let _ = std::env::set_current_dir(app_path);
    let groups = [GID_APPS, GID_INET, GID_AUDIO];
    check(unsafe { libc::setgroups(if bluetooth { 3 } else { 2 }, groups.as_ptr()) }, "setgroups")?;
    check(unsafe { libc::setresgid(uid, uid, uid) }, "setgid")?;
    check(unsafe { libc::setresuid(uid, uid, uid) }, "setuid")?;
    check(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) }, "no_new_privs")?;
    if unsafe { libc::setuid(0) } == 0 {
        return Err("could get root back".into());
    }
    // if the parent is force-closed, so is the app
    unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) };
    Ok(())
}

/// The app, for the parent's signal handler.
static CHILD: AtomicI32 = AtomicI32::new(0);

/// Closing the jail closes the app: hand the signal on.
extern "C" fn pass_on(sig: i32) {
    let p = CHILD.load(Ordering::SeqCst);
    if p > 0 {
        unsafe { libc::kill(p, sig) };
    }
}

/// End every program of the app's user, at once: a helper becomes that user and signals
/// "everyone I may", so nothing can slip away by starting copies of itself.
fn end_all(uid: u32) {
    unsafe {
        let h = libc::fork();
        if h == 0 {
            if libc::setgroups(0, std::ptr::null()) == 0 && libc::setresgid(uid, uid, uid) == 0 && libc::setresuid(uid, uid, uid) == 0 {
                libc::kill(-1, libc::SIGKILL);
            }
            libc::_exit(0);
        }
        if h > 0 {
            libc::waitpid(h, std::ptr::null_mut(), 0);
        }
    }
}

/// What is copied into the jail, read before anything is covered.
struct Inside {
    look: Vec<(String, String)>,
    wallpaper: Option<Vec<u8>>,
    hidden: Option<Vec<u8>>, // the person's hidden words: only for Saran's own apps
    sound: Option<Vec<u8>>,  // Home's ~/.asoundrc: which headphones or speaker
}

impl Inside {
    fn gather(saran: bool) -> Inside {
        let mut look: Vec<(String, String)> = LOOK.iter().filter_map(|n| std::fs::read_to_string(conf::settings(n)).ok().map(|t| (n.to_string(), t))).collect();
        let theme = std::fs::read_to_string(conf::settings(conf::THEME)).unwrap_or_default();
        let lines: String = theme.lines().filter(|l| l.split_once('=').is_some_and(|(k, _)| LOOK_KEYS.contains(&k.trim()))).map(|l| format!("{l}\n")).collect();
        look.push((conf::THEME.into(), lines));
        // (the wallpaper may be a private photo)
        let wallpaper = saran.then(|| std::fs::read(format!("{SD}/bg.png")).or_else(|_| std::fs::read("/mnt/UDISK/saranpod/bg.png")).ok()).flatten().filter(|b| b.len() < 8 << 20);
        let hidden = saran.then(|| std::fs::read(format!("{DATA}/hidden.txt")).ok()).flatten();
        Inside { look, wallpaper, hidden, sound: std::env::var("HOME").ok().and_then(|h| std::fs::read(format!("{h}/.asoundrc")).ok()) }
    }

    /// Saran's look, where every Saran screen reads it.
    fn write_look(&self, data: &str) -> Result<(), String> {
        let d = format!("{data}/settings");
        std::fs::create_dir_all(&d).map_err(|e| format!("{d}: {e}"))?;
        for (n, t) in &self.look {
            std::fs::write(format!("{d}/{n}"), t).map_err(|e| format!("{d}/{n}: {e}"))?;
        }
        Ok(())
    }

    /// Files put over the app's data folder and the empty card. They are in memory: the
    /// person's words are never written into an app's folder.
    fn write_own(&self, data: &str) -> Result<(), String> {
        let sound = format!("{data}/.asoundrc");
        match &self.sound {
            Some(b) => std::fs::write(&sound, b).map_err(|e| format!("{sound}: {e}"))?,
            None => {
                let _ = std::fs::remove_file(&sound);
            }
        }
        if let Some(b) = &self.wallpaper {
            let _ = std::fs::write(format!("{SD}/bg.png"), b);
        }
        if let Some(b) = &self.hidden {
            let d = "/usr/saranpod/data/shared";
            // (that folder is sealed already: open it for this one file)
            let h = "/usr/saranpod/data";
            mount(None, h, None, libc::MS_REMOUNT | libc::MS_NOSUID | libc::MS_NODEV, None)?;
            std::fs::create_dir_all(d).map_err(|e| format!("{d}: {e}"))?;
            std::fs::write(format!("{d}/hidden.txt"), b).map_err(|e| format!("{d}: {e}"))?;
            mount(None, h, None, libc::MS_REMOUNT | libc::MS_RDONLY | libc::MS_NOSUID | libc::MS_NODEV, None)?;
        }
        Ok(())
    }
}

/// The user apps with the Bluetooth permission run as, in /etc/passwd once.
fn bluetooth_user() {
    let line = format!("saran-bt:x:{UID_BLUETOOTH}:{GID_AUDIO}::/:/bin/false\n");
    let t = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    if !t.is_empty() && !t.lines().any(|l| l.starts_with("saran-bt:")) {
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open("/etc/passwd") {
            let _ = std::io::Write::write_all(&mut f, format!("{}{line}", if t.ends_with('\n') { "" } else { "\n" }).as_bytes());
        }
    }
}

/// The apps' group may ask the Wi-Fi for a scan. (Everyone in the group could reach it, but
/// only an app with the permission has the folder in its jail.)
fn share_wifi(dir: &str) {
    let own = |p: &Path, mode: u32| {
        if let Ok(c) = CString::new(p.to_string_lossy().as_bytes()) {
            unsafe { libc::chown(c.as_ptr(), u32::MAX, GID_APPS) };
        }
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode));
    };
    own(Path::new(dir), 0o770);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        own(&e.path(), 0o770);
    }
}

/// Data the app saved before it was jailed (Data/<id>.cfg, Data/<id>-…, Data/<id>/) moves
/// into its own folder, once; the folder becomes the app's.
fn adopt_old_data(id: &str, data: &Path) {
    if let Ok(rd) = std::fs::read_dir(DATA) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            // (the browser's bookmarks came before files were named after their app)
            let mine = n == id || (id == "browser" && n == "bookmarks.txt") || n.starts_with(&format!("{id}.")) || n.starts_with(&format!("{id}-")) || n.starts_with(&format!("{id}_"));
            if mine && n != "apps" {
                let _ = std::fs::rename(e.path(), data.join(&n));
            }
        }
    }
    // FAT cards ignore owners; on a Unix card the folder is the app's alone
    let uid = uid_of(id);
    if let Ok(p) = CString::new(data.to_string_lossy().as_bytes()) {
        unsafe { libc::chown(p.as_ptr(), uid, uid) };
    }
    let _ = std::fs::set_permissions(data, std::fs::Permissions::from_mode(0o700));
}

/// The firmware leaves some system libraries (the C library, the loader, FFmpeg) readable by
/// root alone, so no other user could run anything. Libraries hold no secrets: everyone may
/// read and run them (never write them), as on any Linux.
fn open_libraries() {
    for d in ["/lib", "/usr/lib"] {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
            if m.is_file() && m.mode() & 0o005 != 0o005 {
                let _ = std::fs::set_permissions(e.path(), std::fs::Permissions::from_mode((m.mode() & 0o7777) | 0o005));
            }
        }
    }
}

/// The screen, buttons and sound: the apps' group may use them (only them).
fn share_devices() {
    for (dir, prefix) in DEVICES {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if !n.starts_with(prefix) || (prefix.is_empty() && dir == "/dev") {
                continue;
            }
            let p = e.path();
            let Ok(m) = std::fs::metadata(&p) else { continue };
            if m.is_dir() {
                continue;
            }
            if m.gid() != GID_APPS || m.mode() & 0o060 != 0o060 {
                if let Ok(c) = CString::new(p.to_string_lossy().as_bytes()) {
                    unsafe { libc::chown(c.as_ptr(), u32::MAX, GID_APPS) };
                }
                let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode((m.mode() & 0o7777) | 0o060));
            }
        }
    }
}

fn mount(src: Option<&str>, target: &str, fs: Option<&str>, flags: libc::c_ulong, data: Option<&str>) -> Result<(), String> {
    let c = |s: &str| CString::new(s).unwrap_or_default();
    let (s, t, f, d) = (src.map(c), c(target), fs.map(c), data.map(c));
    let r = unsafe {
        libc::mount(
            s.as_ref().map_or(std::ptr::null(), |x| x.as_ptr()),
            t.as_ptr(),
            f.as_ref().map_or(std::ptr::null(), |x| x.as_ptr()),
            flags,
            d.as_ref().map_or(std::ptr::null(), |x| x.as_ptr() as *const libc::c_void),
        )
    };
    check(r, &format!("mount {target}"))
}

fn check(r: i32, what: &str) -> Result<(), String> {
    if r < 0 {
        Err(format!("{what}: {}", std::io::Error::last_os_error()))
    } else {
        Ok(())
    }
}

fn exec(cmd: &[String]) {
    let c: Vec<CString> = cmd.iter().filter_map(|s| CString::new(s.as_str()).ok()).collect();
    let mut p: Vec<*const libc::c_char> = c.iter().map(|s| s.as_ptr()).collect();
    p.push(std::ptr::null());
    unsafe { libc::execvp(p[0], p.as_ptr()) };
    eprintln!("saran-sandbox: can't run {}: {}", cmd[0], std::io::Error::last_os_error());
    std::process::exit(127);
}

#[cfg(test)]
mod tests {
    #[test]
    fn uids_are_stable_and_in_range() {
        let a = super::uid_of("news");
        assert_eq!(a, super::uid_of("news"));
        assert!((20001..30000).contains(&a));
        assert_ne!(super::uid_of("news"), super::uid_of("hn"));
    }
}
