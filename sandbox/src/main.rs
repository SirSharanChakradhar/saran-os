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
//! What it doesn't get: the rest of the SD card (your music, photos, other apps' data,
//! Saran's private lists), Saran's settings and saved accounts, other programs (its own
//! process space: it can't see or touch them), and the raw disks.
//!
//! Needs root to set up; run as anyone else it just runs the command (for development).
use std::ffi::CString;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

const SD: &str = "/mnt/SDCARD";
const DATA: &str = "/mnt/SDCARD/Saran/Data";
/// Each app's real data folder (outside the jail): Data/apps/<id>.
const APP_DATA: &str = "/mnt/SDCARD/Saran/Data/apps";
/// Hidden inside the jail (each covered by an empty folder).
/// Folders inside hidden places that every app may read (Saran's fonts).
const SHARE_RO: [&str; 1] = ["/mnt/UDISK/saranpod/fonts"];
const HIDE: [&str; 6] = ["/usr/saranpod/data", "/mnt/UDISK", "/root", "/home", "/etc/wifi", "/tmp/saranpod"];
/// Saran's services in /tmp that apps may use: playing sound, notifications.
const SHARED_TMP: [&str; 3] = ["saranpod-media.sock", "saranpod-music.sock", "saran-notify.jsonl"];
/// The group that may use the screen, buttons and sound.
const GID_APPS: u32 = 20000;
/// Device nodes apps need: (folder or node, name prefix).
const DEVICES: [(&str, &str); 7] = [("/dev/input", ""), ("/dev", "fb"), ("/dev/dri", ""), ("/dev", "mali"), ("/dev/snd", ""), ("/dev", "ion"), ("/dev/dma_heap", "")];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: saran-sandbox <app folder> <command> [args…]");
        std::process::exit(2);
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

fn jail(dir: &Path, id: &str) -> Result<(), String> {
    let uid = uid_of(id);
    let data = PathBuf::from(APP_DATA).join(id);
    std::fs::create_dir_all(&data).map_err(|e| format!("data folder: {e}"))?;
    adopt_old_data(id, &data);
    share_devices();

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
    mount(Some("tmpfs"), SD, Some("tmpfs"), libc::MS_NOSUID | libc::MS_NODEV, Some("mode=755,size=64k"))?;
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

    // Saran's settings and accounts, other people's homes: hidden
    for h in HIDE {
        if Path::new(h).is_dir() {
            mount(Some("tmpfs"), h, Some("tmpfs"), libc::MS_NOSUID | libc::MS_NODEV, Some("size=64k,mode=755"))?;
            // only the shared read-only folders come back, then it is sealed read-only
            for (hold, src) in keep.iter().filter(|(_, s)| s.starts_with(&format!("{h}/"))) {
                std::fs::create_dir_all(src).map_err(|e| format!("{src}: {e}"))?;
                mount(Some(hold.as_str()), src, None, libc::MS_BIND, None)?;
                mount(None, src, None, libc::MS_BIND | libc::MS_REMOUNT | libc::MS_RDONLY | libc::MS_NOSUID, None)?;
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
    for f in SHARED_TMP {
        let real = format!("/tmp/{f}");
        if !Path::new(&real).exists() {
            continue;
        }
        // the app's user may talk to the service (the socket is the only way in)
        let _ = std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o666));
        let t = format!("{stage}/{f}");
        std::fs::write(&t, b"").map_err(|e| format!("{t}: {e}"))?;
        mount(Some(&real), &t, None, libc::MS_BIND, None)?;
    }
    mount(Some(&stage), "/tmp", None, libc::MS_MOVE, None)?;

    // the app's process space: fork, so the child is process 1 of the new space, with its
    // own /proc that shows only it
    let pid = if pidns { unsafe { libc::fork() } } else { 0 };
    if pid < 0 {
        return Err("fork".into());
    }
    if pid > 0 {
        // the parent waits and passes on how the app ended
        let mut st = 0;
        unsafe { libc::waitpid(pid, &mut st, 0) };
        std::process::exit(if libc::WIFEXITED(st) { libc::WEXITSTATUS(st) } else { 1 });
    }
    if pidns {
        let _ = mount(Some("proc"), "/proc", Some("proc"), libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC, None);
    }

    // its own user, for good
    std::env::set_var("HOME", DATA);
    std::env::set_var("SARAN_APP", id);
    std::env::set_var("SARAN_SANDBOX", "1");
    let _ = std::env::set_current_dir(app_path);
    let groups = [GID_APPS];
    check(unsafe { libc::setgroups(1, groups.as_ptr()) }, "setgroups")?;
    check(unsafe { libc::setresgid(uid, uid, uid) }, "setgid")?;
    check(unsafe { libc::setresuid(uid, uid, uid) }, "setuid")?;
    check(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) }, "no_new_privs")?;
    if unsafe { libc::setuid(0) } == 0 {
        return Err("could get root back".into());
    }
    Ok(())
}

/// Data the app saved before it was jailed (Data/<id>.cfg, Data/<id>-…, Data/<id>/) moves
/// into its own folder, once; the folder becomes the app's.
fn adopt_old_data(id: &str, data: &Path) {
    if let Ok(rd) = std::fs::read_dir(DATA) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            let mine = n == id || n.starts_with(&format!("{id}.")) || n.starts_with(&format!("{id}-")) || n.starts_with(&format!("{id}_"));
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
