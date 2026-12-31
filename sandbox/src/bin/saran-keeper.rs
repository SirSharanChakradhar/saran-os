//! Which apps are open. Home's loop runs an app through `saran-keeper open <command>`; one of
//! Saran's own apps may hide (Menu) and stay open behind Home, and opening it again shows it
//! where it was. A pak or someone else's app knows nothing of this: a light button pauses it
//! whole (`pause`), and it goes on from the same spot when it is opened again.
//!
//!   saran-keeper serve                 the keeper (started by home.sh)
//!   saran-keeper open <command>        run or show; ends when the app closes (its code) or hides (88)
//!   saran-keeper list                  hidden apps, last used first: number, seconds, command
//!   saran-keeper close <number|all>
//!   saran-keeper pause                 pause the app on the screen; fails if it can't be
//!
//! Only apps recorded as Saran's own may hide: a hidden app could still read the buttons.
//! A paused one can't, and what was pressed meanwhile is thrown away before it goes on.
use saran_sandbox::{folder_of, is_music, may_hide};
use saranpod_hw::bus::{AGAIN, CARD_PIC};
use saranpod_hw::fb::{page, screen, SCREEN};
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
    guest: bool,           // not Saran's own: paused, not hidden
    held: Option<Paused>,  // paused now
    link: UnixStream,
    hidden: bool,
    since: Instant,
    ended: Option<i32>,
}

/// What a paused app needs to go on as it was.
#[derive(Default)]
struct Paused {
    pids: Vec<i32>,
    cpu: Vec<(&'static str, String)>,
    picture: Option<Vec<u8>>,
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
        ["pause"] => ask("pause").map_or(1, |t| (t != "ok\n") as i32),
        ["close", which] => ask(&format!("close {which}")).map_or(1, |_| 0),
        _ => {
            eprintln!("usage: saran-keeper serve | open <command> | list | close <number|all> | pause");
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
    if (may_hide(cmd) || is_guest(cmd)) && !cmd.contains('\n') {
        if let Some(t) = ask(&format!("open {cmd}")) {
            // no code: the keeper stopped while the app was open. Starting it again would put
            // two of it on the screen, so what was open closes and Home comes back
            return t.trim().parse().unwrap_or_else(|_| {
                orphans();
                1
            });
        }
    }
    // something else (a firmware program), or no keeper: straight, as ever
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
        env.split(|b| *b == 0).any(|v| v.starts_with(b"SARAN_HIDE_FD=") || v == GUEST.as_bytes()).then_some(pid)
    }).collect();
    let there = || pids.iter().any(|p| Path::new(&format!("/proc/{p}")).exists());
    pids.iter().for_each(|p| [libc::SIGTERM, libc::SIGCONT].iter().for_each(|s| unsafe { libc::kill(-p, *s); }));
    for _ in 0..40 {
        if !there() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    pids.iter().for_each(|p| unsafe { libc::kill(-p, libc::SIGKILL); });
}

/// The same app: Music, on whichever page.
fn same(a: &str, b: &str) -> bool {
    a == b || is_music(a) && is_music(b)
}

/// A pak, or an app from the Store that is not Saran's own.
fn is_guest(cmd: &str) -> bool {
    !may_hide(cmd) && (cmd.contains("saranpod-paks run '") || folder_of(cmd).is_some())
}

/// In a guest's environment, to know it again.
const GUEST: &str = "SARAN_GUEST=1";

// ---------------------------------------------------------------- pausing

/// A process and everything it started, itself first.
fn family(root: i32) -> Vec<i32> {
    let parent = |p: i32| -> Option<i32> { std::fs::read_to_string(format!("/proc/{p}/stat")).ok()?.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok() };
    let all: Vec<(i32, i32)> = std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).filter_map(|p| Some((p, parent(p)?))).collect();
    let mut v = vec![root];
    let mut i = 0;
    while i < v.len() {
        let p = v[i];
        v.extend(all.iter().filter(|a| a.1 == p).map(|a| a.0));
        i += 1;
    }
    v
}

/// Does it read the buttons the old way (/dev/input/js0)? Those presses can't be thrown away.
fn old_buttons(pid: i32) -> bool {
    std::fs::read_dir(format!("/proc/{pid}/fd")).into_iter().flatten().flatten().any(|f| std::fs::read_link(f.path()).is_ok_and(|t| t.starts_with("/dev/input/js")))
}

/// Throw away the presses waiting for a paused app. Each program has its own short queue
/// (64 events) for each input; when it is overfull the kernel empties it and tells the program to
/// look at the buttons afresh. What fills it here is an event that means nothing to anyone.
fn forget_presses() {
    const EV_SYN: u16 = 0;
    const SYN_REPORT: u16 = 0;
    const SYN_CONFIG: u16 = 1;
    let ev = |code: u16| -> Vec<u8> {
        let mut b = vec![0u8; std::mem::size_of::<libc::timeval>()];
        b.extend(EV_SYN.to_ne_bytes());
        b.extend(code.to_ne_bytes());
        b.extend(0i32.to_ne_bytes());
        b
    };
    let pair = [ev(SYN_CONFIG), ev(SYN_REPORT)].concat();
    for e in std::fs::read_dir("/dev/input").into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("event")) {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(e.path()) {
            (0..300).all(|_| f.write_all(&pair).is_ok());
        }
    }
}

/// A paused app may draw nothing until something changes: its last picture comes back first.
fn show(b: &[u8]) -> Option<()> {
    let f = std::fs::OpenOptions::new().write(true).open("/dev/fb0").ok()?;
    std::os::unix::fs::FileExt::write_all_at(&f, b, page()?.1).ok()
}

/// That picture at the card's size (each pixel the average of what it covers).
fn card(b: &[u8]) -> Vec<u8> {
    let ((w, h), stride) = (SCREEN, b.len() / SCREEN.1);
    let (cw, ch) = (CARD_PIC.0 as usize, CARD_PIC.1 as usize);
    let mut out = Vec::with_capacity(cw * ch * 4);
    for y in 0..ch {
        for x in 0..cw {
            let (x0, x1, y0, y1) = (x * w / cw, (x + 1) * w / cw, y * h / ch, (y + 1) * h / ch);
            let mut s = [0u32; 3];
            for yy in y0..y1 {
                for p in b[yy * stride + x0 * 4..yy * stride + x1 * 4].chunks_exact(4) {
                    (0..3).for_each(|k| s[k] += p[2 - k] as u32); // (blue comes first)
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as u32;
            out.extend([(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8, 255]);
        }
    }
    out
}

const CPU: &str = "/sys/devices/system/cpu/cpu0/cpufreq";

impl Paused {
    /// Stop them all; again until nothing new has appeared meanwhile.
    fn stop(root: i32) -> Paused {
        let mut pids: Vec<i32> = vec![];
        loop {
            let new: Vec<i32> = family(root).into_iter().filter(|p| !pids.contains(p)).collect();
            if new.is_empty() {
                break;
            }
            new.iter().for_each(|p| unsafe { libc::kill(*p, libc::SIGSTOP); });
            pids.extend(new);
        }
        // (a game sets its own processor speed)
        let cpu = ["scaling_governor", "scaling_max_freq", "scaling_min_freq"].into_iter().filter_map(|f| Some((f, std::fs::read_to_string(format!("{CPU}/{f}")).ok()?))).collect();
        Paused { pids, cpu, picture: screen() }
    }

    fn go_on(&mut self) {
        forget_presses();
        self.picture.take().and_then(|b| show(&b));
        for (f, v) in self.cpu.drain(..) {
            let _ = std::fs::write(format!("{CPU}/{f}"), v);
        }
        self.pids.drain(..).rev().for_each(|p| unsafe { libc::kill(p, libc::SIGCONT); });
    }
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
            ("pause", _) => if self.pause() { "ok\n" } else { "no\n" }.into(),
            _ => "?\n".into(),
        }
    }

    /// Pause the app on the screen and keep its picture; Home comes back. (One of Saran's own hides
    /// when asked; this is for the moment it can't, in the middle of a video, say.)
    fn pause(&self) -> bool {
        let mut g = self.apps.lock().unwrap();
        let Some(a) = g.1.iter_mut().find(|a| !a.hidden && a.ended.is_none()) else { return false };
        if family(a.pid).into_iter().any(old_buttons) {
            return false;
        }
        let p = Paused::stop(a.pid);
        if let Some(b) = &p.picture {
            let _ = std::fs::write(format!("{PICS}/{}", a.n), card(b));
        }
        a.held = Some(p);
        let _ = std::fs::write(format!("/proc/{}/oom_score_adj", a.pid), "500");
        // its volume, lights and colours are its own: Saran's come back
        let _ = Command::new("/usr/saranpod/bin/saranpod-sysd").arg("restore").status();
        (a.hidden, a.since) = (true, Instant::now());
        self.change.notify_all();
        true
    }

    /// Show it if it is hidden, else start it; back when it hides or ends.
    fn open(self: &Arc<Self>, cmd: &str) -> i32 {
        let mut g = self.apps.lock().unwrap();
        let shown = g.1.iter_mut().find(|a| same(&a.cmd, cmd) && a.hidden && a.ended.is_none()).and_then(|a| {
            a.hidden = false;
            if let Some(mut p) = a.held.take() {
                if a.guest {
                    let _ = std::fs::write(format!("/proc/{}/oom_score_adj", a.pid), "0");
                }
                p.go_on();
                return Some(a.n);
            }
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
        c.arg("-c").arg(cmd).process_group(0);
        let guest = !may_hide(cmd) && is_guest(cmd);
        if guest {
            let (k, v) = GUEST.split_once('=').unwrap();
            c.env(k, v);
        } else {
            c.env("SARAN_HIDE_FD", fd.to_string());
        }
        if let Ok(f) = std::fs::File::create(ERR) {
            c.stderr(f);
        }
        // SAFETY: only fcntl between fork and exec
        unsafe {
            c.pre_exec(move || if guest || libc::fcntl(fd, libc::F_SETFD, 0) == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) });
        }
        let mut child = c.spawn().map_err(|e| e.to_string())?;
        drop(theirs);
        g.0 += 1;
        let (n, pid) = (g.0, child.id() as i32);
        // short of memory, an app goes before Home and the music
        if !guest {
            let _ = std::fs::write(format!("/proc/{pid}/oom_score_adj"), "500");
        }
        let _ = std::fs::write(format!("{PICS}/pid-{n}"), pid.to_string());
        g.1.push(App { n, cmd: cmd.into(), pid, guest, held: None, link: mine.try_clone().map_err(|e| e.to_string())?, hidden: false, since: Instant::now(), ended: None });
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
        self.ask_to_close(n);
        // an emulator told to close says "power off": only this app goes, the Brick stays on
        let _ = std::fs::remove_file("/tmp/poweroff");
    }

    fn ask_to_close(&self, n: u32) {
        let alive = |k: &Keeper| k.apps.lock().unwrap().1.iter().find(|a| a.n == n && a.ended.is_none()).map(|a| a.pid);
        let Some(pid) = alive(self) else { return };
        // (a paused one hears it only when it goes on)
        let all = family(pid);
        for s in [libc::SIGTERM, libc::SIGCONT] {
            unsafe { libc::kill(-pid, s) };
            all.iter().for_each(|p| unsafe { libc::kill(*p, s); });
        }
        // (the ones it started may outlive it, or not listen)
        let left = || all.iter().any(|p| Path::new(&format!("/proc/{p}")).exists());
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(50));
            if alive(self).is_none() && !left() {
                return;
            }
        }
        unsafe { libc::kill(-pid, libc::SIGKILL) };
        all.iter().for_each(|p| unsafe { libc::kill(*p, libc::SIGKILL); });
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
        assert!(may_hide("/usr/saranpod/bin/saran-fit"));
        assert!(!may_hide("/usr/saranpod/bin/saran-fit; sh /tmp/x"));
        assert!(may_hide("'/usr/saranpod/SaranPod Music.pak/launch.sh' --now"));
        assert!(!may_hide("'/usr/saranpod/SaranPod Music.pak/launch.sh'; sh /tmp/x"));
    }

    #[test]
    fn a_pak_pauses_and_goes_on() {
        let k = Arc::new(Keeper::default());
        let f = std::env::temp_dir().join(format!("saran-pause-{}", std::process::id()));
        // counts in a program of its own, as paks do; the name makes it a pak
        let cmd = format!("(while :; do echo x >> {}; sleep 0.02; done) & wait # saranpod-paks run 'x'", f.display());
        assert!(is_guest(&cmd));
        let count = || std::fs::read_to_string(&f).map_or(0, |t| t.len());
        let (k2, c2) = (k.clone(), cmd.clone());
        let first = std::thread::spawn(move || k2.open(&c2));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(k.answer("pause"), "ok\n");
        assert_eq!(first.join().unwrap(), HIDDEN);
        let n = count();
        std::thread::sleep(Duration::from_millis(200));
        assert!(n > 0 && count() == n, "it still runs");
        assert_eq!(k.answer("pause"), "no\n");
        let (k2, c2) = (k.clone(), cmd.clone());
        let again = std::thread::spawn(move || k2.open(&c2));
        std::thread::sleep(Duration::from_millis(300));
        assert!(count() > n, "it did not go on");
        assert_eq!(k.answer("pause"), "ok\n"); // paused, then closed: no waiting for the hard way
        assert_eq!(again.join().unwrap(), HIDDEN);
        let t = Instant::now();
        k.answer("close all");
        assert!(t.elapsed() < Duration::from_secs(1) && k.answer("list").is_empty());
        // a program that won't listen, started by one that does: both are gone after a close
        let cmd = "sh -c 'trap \"\" TERM; while :; do sleep 0.1; done' & wait # saranpod-paks run 'y'";
        let k2 = k.clone();
        let deaf = std::thread::spawn(move || k2.open(cmd));
        std::thread::sleep(Duration::from_millis(300));
        let all = family(k.apps.lock().unwrap().1.last().unwrap().pid);
        assert!(all.len() > 1);
        k.answer("pause");
        assert_eq!(deaf.join().unwrap(), HIDDEN);
        k.answer("close all");
        std::thread::sleep(Duration::from_millis(100));
        let up = |p: &i32| std::fs::read_to_string(format!("/proc/{p}/stat")).is_ok_and(|s| !s.contains(") Z"));
        assert!(!all.iter().any(up), "something is still running");
        let _ = std::fs::remove_file(f);
    }

    /// One of Saran's own that is too busy to hide when asked: paused, and it goes on.
    #[test]
    fn an_app_of_sarans_pauses_too() {
        let k = Arc::new(Keeper::default());
        let f = std::env::temp_dir().join(format!("saran-own-{}", std::process::id()));
        let cmd = format!("(while :; do echo x >> {}; sleep 0.02; done) & wait", f.display());
        assert!(!is_guest(&cmd));
        let count = || std::fs::read_to_string(&f).map_or(0, |t| t.len());
        for _ in 0..2 {
            let (k2, c2, n) = (k.clone(), cmd.clone(), count());
            let t = std::thread::spawn(move || k2.open(&c2));
            std::thread::sleep(Duration::from_millis(300));
            assert!(count() > n, "it is not running");
            assert_eq!(k.answer("pause"), "ok\n");
            assert_eq!(t.join().unwrap(), HIDDEN);
            let n = count();
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(count(), n, "it still runs");
        }
        assert_eq!(k.answer("list").lines().count(), 1); // the same one, not a second
        k.answer("close all");
        let _ = std::fs::remove_file(f);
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
