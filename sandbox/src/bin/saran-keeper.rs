//! Which apps are open. Home's loop runs an app through `saran-keeper open <command>`; one of
//! Saran's own apps may hide (Menu) and stay open behind Home, and opening it again shows it
//! where it was. Everything else runs exactly as before, and closes when it is left.
//!
//!   saran-keeper serve                 the keeper (started by home.sh)
//!   saran-keeper open <command>        run or show; ends when the app closes (its code) or hides (88)
//!   saran-keeper list                  hidden apps, last used first: number, seconds, command
//!   saran-keeper close <number|all>
//!
//! Only apps recorded as Saran's own may hide: a hidden app could still read the buttons.
use saranpod_hw::bus::{AGAIN, CARD_PIC};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const SOCK: &str = "/tmp/saran-keeper.sock";
/// The pictures hidden apps leave (raw RGBA, CARD_PIC), by number.
const PICS: &str = "/tmp/saran-keeper";
const ERR: &str = "/tmp/saran-app-err.txt";
const HIDDEN: i32 = 88;
/// Hidden at once, at most: the Brick has 1 GB. The one used longest ago closes first.
const MOST: usize = 3;

struct App {
    n: u32,
    cmd: String,
    pid: i32,
    link: UnixStream,
    hidden: bool,
    since: Instant,
    ended: Option<i32>,
}

#[derive(Default)]
struct Keeper {
    apps: Mutex<(u32, Vec<App>)>,
    change: Condvar,
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let code = match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["serve"] => serve(),
        ["open", cmd] => open(cmd),
        ["list"] => ask("list").map(|t| print!("{t}")).map_or(1, |_| 0),
        ["close", which] => ask(&format!("close {which}")).map_or(1, |_| 0),
        _ => {
            eprintln!("usage: saran-keeper serve | open <command> | list | close <number|all>");
            2
        }
    };
    std::process::exit(code);
}

// ---------------------------------------------------------------- the asking side

fn ask(what: &str) -> Option<String> {
    let mut s = UnixStream::connect(SOCK).ok()?;
    s.write_all(format!("{what}\n").as_bytes()).ok()?;
    let mut t = String::new();
    s.read_to_string(&mut t).ok()?;
    Some(t)
}

fn open(cmd: &str) -> i32 {
    if may_hide(cmd) && !cmd.contains('\n') {
        if let Some(t) = ask(&format!("open {cmd}")) {
            // no code: the keeper stopped while the app was open. Starting it again would put
            // two of it on the screen, so what was open closes and Home comes back
            return t.trim().parse().unwrap_or_else(|_| {
                orphans();
                1
            });
        }
    }
    // someone else's app, or no keeper: straight, as ever
    let e = Command::new("/bin/sh").arg("-c").arg(cmd).exec();
    eprintln!("saran-keeper: {e}");
    127
}

/// Close the apps of a keeper that is gone (their process numbers are in PICS/pid-<number>).
fn orphans() {
    let pids: Vec<i32> = std::fs::read_dir(PICS).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("pid-")).filter_map(|f| {
        let pid = std::fs::read_to_string(f.path()).ok()?.parse().ok()?;
        let _ = std::fs::remove_file(f.path());
        // still the app, not a later program with its number
        let env = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
        env.split(|b| *b == 0).any(|v| v.starts_with(b"SARAN_HIDE_FD=")).then_some(pid)
    }).collect();
    let there = || pids.iter().any(|p| Path::new(&format!("/proc/{p}")).exists());
    pids.iter().for_each(|p| unsafe { libc::kill(-p, libc::SIGTERM); });
    for _ in 0..40 {
        if !there() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    pids.iter().for_each(|p| unsafe { libc::kill(-p, libc::SIGKILL); });
}

/// The app folder in Home's command for a Store app: …/saran-sandbox '<folder>' sh '<launch.sh>'
fn folder_of(cmd: &str) -> Option<String> {
    let (_, rest) = cmd.split_once("saran-sandbox '")?;
    rest.split_once('\'').map(|(d, _)| d.to_string())
}

/// Saran Music: part of Saran itself, always there again at once.
const MUSIC: &str = "'/usr/saranpod/SaranPod Music.pak/launch.sh'";
fn is_music(cmd: &str) -> bool {
    cmd == MUSIC || cmd == format!("{MUSIC} --now")
}

/// The same app: Music, on whichever page.
fn same(a: &str, b: &str) -> bool {
    a == b || is_music(a) && is_music(b)
}

fn may_hide(cmd: &str) -> bool {
    if is_music(cmd) {
        return true;
    }
    folder_of(cmd).and_then(|d| saran_sandbox::check(Path::new(&d))).is_some_and(|t| t.by == "saran")
}

// ---------------------------------------------------------------- the keeper

fn serve() -> i32 {
    if UnixStream::connect(SOCK).is_ok() {
        return 0; // one is running
    }
    let _ = std::fs::remove_file(SOCK);
    orphans();
    let _ = std::fs::remove_dir_all(PICS);
    let _ = std::fs::create_dir_all(PICS);
    let Ok(l) = UnixListener::bind(SOCK) else {
        eprintln!("saran-keeper: no {SOCK}");
        return 1;
    };
    // Home's alone: opening here runs a command as root
    let _ = std::fs::set_permissions(SOCK, std::fs::Permissions::from_mode(0o600));
    let _ = std::fs::set_permissions(PICS, std::fs::Permissions::from_mode(0o700));
    let k = Arc::new(Keeper::default());
    for s in l.incoming().flatten() {
        let k = k.clone();
        std::thread::spawn(move || {
            let mut line = String::new();
            if BufReader::new(&s).read_line(&mut line).is_err() {
                return;
            }
            let reply = k.answer(line.trim_end_matches('\n'));
            let _ = (&s).write_all(reply.as_bytes());
        });
    }
    1
}

impl Keeper {
    fn answer(self: &Arc<Self>, q: &str) -> String {
        match q.split_once(' ').unwrap_or((q, "")) {
            ("open", cmd) => format!("{}\n", self.open(cmd)),
            ("list", _) => {
                let g = self.apps.lock().unwrap();
                let mut v: Vec<&App> = g.1.iter().filter(|a| a.hidden && a.ended.is_none()).collect();
                v.sort_by_key(|a| a.since.elapsed());
                v.iter().map(|a| format!("{}\t{}\t{}\n", a.n, a.since.elapsed().as_secs(), a.cmd)).collect()
            }
            ("close", which) => {
                let v: Vec<u32> = self.apps.lock().unwrap().1.iter().filter(|a| which == "all" || which == a.n.to_string()).map(|a| a.n).collect();
                v.into_iter().for_each(|n| self.close(n));
                "ok\n".into()
            }
            _ => "?\n".into(),
        }
    }

    /// Show it if it is hidden, else start it; back when it hides or ends.
    fn open(self: &Arc<Self>, cmd: &str) -> i32 {
        let mut g = self.apps.lock().unwrap();
        let shown = g.1.iter_mut().find(|a| same(&a.cmd, cmd) && a.hidden && a.ended.is_none()).and_then(|a| {
            a.hidden = false;
            a.link.write_all(b"S").ok().map(|_| a.n)
        });
        let mut n = match shown {
            Some(n) => n,
            None => match self.start(&mut g, cmd) {
                Ok(n) => n,
                Err(e) => {
                    eprintln!("saran-keeper: {e}");
                    return 127;
                }
            },
        };
        loop {
            let Some(i) = g.1.iter().position(|a| a.n == n) else { return 0 };
            if let Some(code) = g.1[i].ended {
                g.1.remove(i);
                let _ = std::fs::remove_file(format!("{PICS}/{n}"));
                if code == AGAIN {
                    if let Ok(k) = self.start(&mut g, cmd) {
                        n = k;
                        continue;
                    }
                }
                return code;
            }
            if g.1[i].hidden {
                // too many open: the ones used longest ago close
                let mut old: Vec<(Duration, u32)> = g.1.iter().filter(|a| a.hidden && a.ended.is_none() && !is_music(&a.cmd)).map(|a| (a.since.elapsed(), a.n)).collect();
                old.sort();
                drop(g);
                old.iter().skip(MOST).for_each(|o| self.close(o.1));
                return HIDDEN;
            }
            g = self.change.wait(g).unwrap();
        }
    }

    fn start(self: &Arc<Self>, g: &mut (u32, Vec<App>), cmd: &str) -> Result<u32, String> {
        let (mine, theirs) = UnixStream::pair().map_err(|e| e.to_string())?;
        let theirs = OwnedFd::from(theirs);
        let fd = theirs.as_raw_fd();
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(cmd).env("SARAN_HIDE_FD", fd.to_string()).process_group(0);
        if let Ok(f) = std::fs::File::create(ERR) {
            c.stderr(f);
        }
        // SAFETY: only fcntl between fork and exec
        unsafe {
            c.pre_exec(move || if libc::fcntl(fd, libc::F_SETFD, 0) == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) });
        }
        let mut child = c.spawn().map_err(|e| e.to_string())?;
        drop(theirs);
        g.0 += 1;
        let (n, pid) = (g.0, child.id() as i32);
        // short of memory, an app goes before Home and the music
        let _ = std::fs::write(format!("/proc/{pid}/oom_score_adj"), "500");
        let _ = std::fs::write(format!("{PICS}/pid-{n}"), pid.to_string());
        g.1.push(App { n, cmd: cmd.into(), pid, link: mine.try_clone().map_err(|e| e.to_string())?, hidden: false, since: Instant::now(), ended: None });
        let k = self.clone();
        std::thread::spawn(move || k.listen(n, mine));
        let k = self.clone();
        std::thread::spawn(move || {
            use std::os::unix::process::ExitStatusExt;
            let code = child.wait().map(|s| s.code().unwrap_or(128 + s.signal().unwrap_or(0))).unwrap_or(1);
            let _ = std::fs::remove_file(format!("{PICS}/pid-{n}"));
            let mut g = k.apps.lock().unwrap();
            // hidden: nobody is waiting for it, so it goes from the list here
            if let Some(i) = g.1.iter().position(|a| a.n == n) {
                if g.1[i].hidden {
                    g.1.remove(i);
                    let _ = std::fs::remove_file(format!("{PICS}/{n}"));
                } else {
                    g.1[i].ended = Some(code);
                }
            }
            k.change.notify_all();
        });
        Ok(n)
    }

    /// "H" and a picture from the app: it is hidden now.
    fn listen(&self, n: u32, mut s: UnixStream) {
        let mut b = [0u8; 1];
        let mut pic = vec![0u8; (CARD_PIC.0 * CARD_PIC.1 * 4) as usize];
        while s.read_exact(&mut b).is_ok() && b[0] == b'H' && s.read_exact(&mut pic).is_ok() {
            let f = format!("{PICS}/{n}");
            let _ = std::fs::write(format!("{f}.new"), &pic).and_then(|_| std::fs::rename(format!("{f}.new"), &f));
            let mut g = self.apps.lock().unwrap();
            if let Some(a) = g.1.iter_mut().find(|a| a.n == n) {
                (a.hidden, a.since) = (true, Instant::now());
            }
            self.change.notify_all();
        }
    }

    /// Ask the app to close; after two seconds, make it.
    fn close(&self, n: u32) {
        let alive = |k: &Keeper| k.apps.lock().unwrap().1.iter().find(|a| a.n == n && a.ended.is_none()).map(|a| a.pid);
        let Some(pid) = alive(self) else { return };
        unsafe { libc::kill(-pid, libc::SIGTERM) };
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(50));
            if alive(self).is_none() {
                return;
            }
        }
        unsafe { libc::kill(-pid, libc::SIGKILL) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_read_from_homes_command() {
        assert_eq!(folder_of("/usr/saranpod/bin/saran-sandbox '/mnt/SDCARD/Apps/hn' sh '/mnt/SDCARD/Apps/hn/launch.sh'").as_deref(), Some("/mnt/SDCARD/Apps/hn"));
        assert_eq!(folder_of("/usr/saranpod/bin/saranpod-paks run '/x/launch.sh'"), None);
        assert!(!may_hide("sh /tmp/x"));
        assert!(may_hide("'/usr/saranpod/SaranPod Music.pak/launch.sh' --now"));
        assert!(!may_hide("'/usr/saranpod/SaranPod Music.pak/launch.sh'; sh /tmp/x"));
    }

    /// An app that hides, is shown again, and closes; another that is closed while hidden.
    #[test]
    fn hide_show_close() {
        let _ = std::fs::create_dir_all(PICS);
        let k = Arc::new(Keeper::default());
        // the app: send H + picture, wait for a byte, end with code 7
        let n = CARD_PIC.0 * CARD_PIC.1 * 4;
        let cmd = format!("python3 -c 'import os;f=int(os.environ[\"SARAN_HIDE_FD\"]);d=b\"H\"+bytes({n})\nwhile d: d=d[os.write(f,d):]\nraise SystemExit(7 if os.read(f,1)==b\"S\" else 9)'");
        assert_eq!(k.open(&cmd), HIDDEN);
        assert_eq!(k.answer("list").lines().next().map(|l| l.starts_with("1\t0\t")), Some(true));
        assert_eq!(std::fs::metadata(format!("{PICS}/1")).unwrap().len(), n as u64);
        assert_eq!(k.open(&cmd), 7); // shown where it was, then it ended
        assert_eq!(k.answer("list"), "");
        assert_eq!(k.open(&cmd), HIDDEN); // a new one
        k.answer("close all");
        assert_eq!(k.answer("list"), "");
        assert!(!Path::new(&format!("{PICS}/2")).exists());
        // the keeper gone while an app is open: the app closes; a stranger's number is left alone
        let mut g = k.apps.lock().unwrap();
        let n = k.start(&mut g, "exec sleep 30").unwrap();
        let pid = g.1.last().unwrap().pid;
        drop(g);
        std::thread::sleep(Duration::from_millis(200));
        std::fs::write(format!("{PICS}/pid-99"), std::process::id().to_string()).unwrap();
        orphans();
        assert!(!Path::new(&format!("/proc/{pid}")).exists(), "app {n} is still open");
    }
}
