//! Home stays, asleep, behind Saran's own apps (Music, Saran's Store apps), so leaving one
//! shows Home at once. Before, Home ended whenever an app opened and started again after:
//! a black screen and about a second and a half. Games and other apps still get all of the memory: for
//! those Home ends, and home.sh runs them.
use saranpod_hw::{bus::HOME_BEHIND, journal};
use std::path::Path;
use std::process::Command;

/// A Home that stopped while it was behind an app: that app goes, or two would share the screen.
pub fn start() {
    if std::fs::remove_file(HOME_BEHIND).is_ok() {
        journal::line("SaranPod", "Home stopped while an app was open: closing the open apps");
        let _ = Command::new(crate::switcher::KEEPER).args(["close", "all"]).status();
    }
}

/// The command waiting for home.sh, if Home can stay behind it.
pub fn next() -> Option<String> {
    let cmd = std::fs::read_to_string("/tmp/next").ok()?;
    // (a new version of Home was installed: the loop starts it after this app)
    (Path::new(crate::switcher::KEEPER).exists() && saran_sandbox::may_hide(&cmd) && !replaced()).then_some(cmd)
}

/// This program's file was replaced since it started.
pub fn replaced() -> bool {
    std::fs::read_link("/proc/self/exe").is_ok_and(|p| p.to_string_lossy().ends_with(" (deleted)"))
}

/// An app that ended by itself (not 143: told to close) with an error within this many seconds never really opened.
const AT_ONCE: u64 = 10;
/// The app that didn't open (its command), left by home.sh or `run` for `tell`.
const FAILED: &str = "/tmp/saran-app-failed";

/// Say that an app didn't open and where to go from there, instead of just being back on Home.
pub fn tell() {
    let Ok(cmd) = std::fs::read_to_string(FAILED) else { return };
    let _ = std::fs::remove_file(FAILED);
    let name = cmd.split(".pak").next().and_then(|p| p.rsplit('/').next()).map(crate::display_name_of).filter(|n| !n.is_empty() && cmd.contains(".pak")).unwrap_or_else(|| "The app".into());
    saranpod_ui::notify::post("Settings", "info", &format!("{name} didn't open"), "See Settings › System › Report");
}

/// Run or show the app, and wait until it hides or closes (what home.sh does for the others).
pub fn run(cmd: &str) {
    let _ = std::fs::remove_file("/tmp/next");
    let _ = std::fs::write(HOME_BEHIND, cmd); // (sysd reads it: the light buttons)
    journal::line("home", &format!("open {cmd}"));
    let _ = Command::new("/usr/saranpod/bin/saranpod-sysd").args(["cpu", "performance"]).spawn().map(|mut c| std::thread::spawn(move || c.wait()));
    let t = std::time::Instant::now();
    const ERR: &str = "/tmp/saran-app-err.txt";
    let mut c = Command::new(crate::switcher::KEEPER);
    c.args(["open", cmd]);
    if let Ok(f) = std::fs::File::create(ERR) {
        c.stderr(f);
    }
    let code = c.status().ok().and_then(|s| s.code()).unwrap_or(1);
    let _ = std::fs::remove_file(HOME_BEHIND);
    let s = t.elapsed().as_secs();
    match code {
        88 => journal::line("home", &format!("app hidden after {s} s")),
        0 => journal::line("home", &format!("app closed after {s} s")),
        _ => {
            journal::line("home", &format!("app ended with code {code} after {s} s; its last errors:"));
            if s < AT_ONCE && code != 143 && !Path::new("/tmp/saran-closing").exists() {
                let _ = std::fs::write(FAILED, cmd);
            }
            let e = std::fs::read_to_string(ERR).unwrap_or_default();
            let l: Vec<&str> = e.lines().collect();
            l[l.len().saturating_sub(15)..].iter().for_each(|l| journal::line("home", &format!("  {l}")));
        }
    }
}
