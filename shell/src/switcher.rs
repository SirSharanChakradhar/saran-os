//! The app switcher: the apps left open behind Home (Menu in one of Saran's own apps hides it),
//! and Home's own apps left with Menu (Notes, Calendar …), as cards. ← → moves, A opens it where it was, X closes it. A light button opens this.
use crate::App;
use saranpod_hw::bus::CARD_PIC;
use saranpod_ui::design::{self, color, size};
use saranpod_ui::gfx::{self, Align, Gfx, F, W};
use saranpod_ui::widgets as wd;
use tiny_skia::{IntSize, Pixmap};

pub const KEEPER: &str = "/usr/saranpod/bin/saran-keeper";
const PICS: &str = "/tmp/saran-keeper";

// the middle card, and how much smaller its neighbours are
const CARD: (f32, f32) = (CARD_PIC.0 as f32, CARD_PIC.1 as f32);
const SIDE: f32 = 0.84;
const TOP: f32 = 170.0;
const GAP: f32 = 36.0;
const ROUND: f32 = 34.0;

pub enum What {
    Hidden { n: u32, cmd: String }, // an app kept by saran-keeper, and the command that shows it
    Sheet(&'static str),            // one of Home's own apps, left with Menu
    Music,                          // Saran Music, while a song is loaded
}

pub struct Card {
    what: What,
    name: String,
    note: String,
    pic: Option<Pixmap>,
}

pub struct Switcher {
    cards: Vec<Card>,
    sel: usize,
}

/// Home's own apps that stay open when left with Menu: a picture and where you were, on disk,
/// because Home itself ends while another app runs. (B closes them, as ever.)
const KEPT: &str = "/tmp/saran-kept";
/// (Flashlight and Notifications belong to Control Centre; Fitness is a program of its own.)
const SHEETS: [&str; 17] = [SETTINGS, "storeapp", "gallery", "notes", "calapp", "calc", "clockapp", "files", "weather", "panchang", "batteryapp", "homeapp", "memos", "claude", "speed", "lan", "tv"];
const SHEETS_MOST: usize = 6;
pub const SETTINGS: &str = "settings";

/// Leave an app open; false when it is not one that can be.
pub fn keep(key: &'static str, px: &[u8], state: &str) -> bool {
    if !SHEETS.contains(&key) {
        return false;
    }
    use std::os::unix::fs::DirBuilderExt;
    let _ = std::fs::DirBuilder::new().mode(0o700).create(KEPT); // (a note may be private)
    let _ = std::fs::write(format!("{KEPT}/{key}.pic"), saranpod_ui::park::small(px, W, gfx::H));
    let ok = std::fs::write(format!("{KEPT}/{key}"), state).is_ok();
    kept().into_iter().skip(SHEETS_MOST).for_each(|(k, _)| forget(k));
    ok
}

/// The ones left open and for how many seconds, last left first.
fn kept() -> Vec<(&'static str, u64)> {
    let age = |k: &str| std::fs::metadata(format!("{KEPT}/{k}")).ok()?.modified().ok().map(|t| t.elapsed().unwrap_or_default());
    let mut v: Vec<_> = SHEETS.iter().filter_map(|k| Some((*k, age(k)?))).collect();
    v.sort_by_key(|k| k.1);
    v.into_iter().map(|(k, t)| (k, t.as_secs())).collect()
}

fn sheet_name(k: &str) -> String {
    match k {
        "memos" => "Memos".into(),
        "claude" => "Claude".into(),
        "speed" => "Speed Test".into(),
        "lan" => "Network".into(),
        "tv" => "TV Remote".into(),
        _ => crate::dock_name(&format!("app:{k}")),
    }
}

fn forget(key: &str) {
    let _ = std::fs::remove_file(format!("{KEPT}/{key}"));
    let _ = std::fs::remove_file(format!("{KEPT}/{key}.pic"));
}

/// The app is opened again: where you were in it, if it was left open.
pub fn take(key: &str) -> Option<String> {
    let s = SHEETS.contains(&key).then(|| std::fs::read_to_string(format!("{KEPT}/{key}")).ok())??;
    forget(key);
    Some(s)
}

fn picture(path: String) -> Option<Pixmap> {
    std::fs::read(path).ok().and_then(|b| Pixmap::from_vec(b, IntSize::from_wh(CARD_PIC.0, CARD_PIC.1)?))
}

fn ago(secs: u64) -> String {
    match secs / 60 {
        0 => "Open, just now".into(),
        1 => "Open, 1 minute ago".into(),
        m if m < 60 => format!("Open, {m} minutes ago"),
        m if m < 120 => "Open, 1 hour ago".into(),
        m => format!("Open, {} hours ago", m / 60),
    }
}

/// "3<tab>120<tab>command": number, seconds hidden, command.
fn line(l: &str) -> Option<(u32, u64, String)> {
    let mut p = l.splitn(3, '\t');
    Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.to_string()))
}

/// The app's name, from the launch.sh in its command.
fn name_in(cmd: &str) -> String {
    // a game: its own name, not the emulator's
    if let Some(rom) = cmd.split('\'').rfind(|p| p.contains("/Roms/")) {
        return crate::display_name(rom.rsplit('/').next().unwrap_or(rom));
    }
    if cmd.starts_with("/usr/saranpod/bin/saran-play ") {
        return "Video".into();
    }
    if cmd == saran_sandbox::FITNESS {
        return "Fitness".into();
    }
    let launch = cmd.split('\'').find(|p| p.ends_with("/launch.sh")).unwrap_or("");
    crate::display_name_of(&crate::pak_name(launch))
}

fn is_music(cmd: &str) -> bool {
    cmd.contains("/SaranPod Music.pak/launch.sh'")
}

/// The last picture of the app this command opens, if it is open already.
pub fn last_look(cmd: &str) -> Option<Pixmap> {
    let out = std::process::Command::new(KEEPER).arg("list").output().ok()?;
    let n = String::from_utf8_lossy(&out.stdout).lines().filter_map(line).find(|l| l.2 == cmd)?.0;
    picture(format!("{PICS}/{n}"))
}

/// The app that had the screen a moment ago: the command that shows it again.
pub fn just_left() -> Option<String> {
    let out = std::process::Command::new(KEEPER).arg("list").output().ok()?;
    let t = String::from_utf8_lossy(&out.stdout).into_owned();
    t.lines().find_map(line).filter(|l| l.1 < 10).map(|l| l.2)
}

impl Switcher {
    pub fn open(app: &App) -> Switcher {
        let out = std::process::Command::new(KEEPER).arg("list").stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let mut open: Vec<(u64, Card)> = out
            .lines()
            .filter_map(line)
            // (a song loaded: Music has its own card, below)
            .filter(|l| app.music.song.is_none() || !is_music(&l.2))
            .map(|(n, secs, cmd)| {
                (secs, Card { name: name_in(&cmd), note: ago(secs), pic: picture(format!("{PICS}/{n}")), what: What::Hidden { n, cmd } })
            })
            .collect();
        open.extend(kept().into_iter().map(|(k, secs)| (secs, Card { name: sheet_name(k), note: ago(secs), pic: picture(format!("{KEPT}/{k}.pic")), what: What::Sheet(k) })));
        open.sort_by_key(|o| o.0);
        let last = open.first().map(|o| o.0);
        let mut cards: Vec<Card> = open.into_iter().map(|o| o.1).collect();
        if app.music.song.is_some() {
            let note = if app.music.playing { "Playing" } else { "Paused" };
            let m = Card { what: What::Music, name: "Music".into(), note: note.into(), pic: app.art.clone() };
            // playing: it is what you hear now, so first; paused: last
            cards.insert(if app.music.playing { 0 } else { cards.len() }, m);
        }
        // start on the app left last: Menu, Menu, A goes straight back to it
        let music_last = app.music.song.is_some() && out.lines().filter_map(line).any(|l| is_music(&l.2) && last.is_none_or(|t| l.1 <= t));
        let sel = cards.iter().position(|c| matches!(c.what, What::Music) == music_last).unwrap_or(0);
        Switcher { cards, sel }
    }

    pub fn step(&mut self, dx: i32) {
        self.sel = (self.sel as i32 + dx.signum()).clamp(0, self.cards.len() as i32 - 1).max(0) as usize;
    }
}

/// A: the card in the middle.
pub fn choose(app: &mut App) {
    let Some(s) = app.switcher.take() else { return };
    match s.cards.into_iter().nth(s.sel).map(|c| (c.what, c.name)) {
        Some((What::Hidden { cmd, .. }, _)) => app.launch(cmd, false),
        Some((What::Sheet(SETTINGS), _)) => app.set = Some(crate::settings::SetUi::back_to(&take(SETTINGS).unwrap_or_default())),
        Some((What::Sheet(k), _)) => app.apps.open(k),
        Some((What::Music, _)) => app.open_music(false),
        None => {}
    }
}

/// X: close the app in the middle.
pub fn close(app: &mut App) {
    let Some(s) = app.switcher.as_mut() else { return };
    match s.cards.get(s.sel) {
        Some(Card { what: What::Hidden { n, .. }, name, .. }) => {
            let (n, name) = (n.to_string(), name.clone());
            // (it may take two seconds: not on the screen's time)
            std::thread::spawn(move || std::process::Command::new(KEEPER).args(["close", &n]).status());
            s.cards.remove(s.sel);
            s.step(0);
            app.toast(&format!("Closed {name}"));
        }
        Some(Card { what: What::Sheet(k), name, .. }) => {
            forget(k);
            let name = name.clone();
            s.cards.remove(s.sel);
            s.step(0);
            app.toast(&format!("Closed {name}"));
        }
        Some(Card { what: What::Music, .. }) if app.music.playing => {
            saranpod_ui::media::send("toggle");
            app.toast("Music paused");
        }
        _ => {}
    }
}

pub fn draw(g: &mut Gfx, app: &mut App) {
    let wp = crate::wallpaper(app, None);
    wd::home_backdrop(g, wp.as_deref(), app.theme.accent);
    g.frost_behind();
    wd::status(g, &app.sys, design::MARGIN, W as f32 - design::MARGIN);
    let Some(s) = app.switcher.as_ref() else { return };
    let mid = W as f32 / 2.0;
    if s.cards.is_empty() {
        g.text(F::Bold, size::TITLE2, "No open apps", mid, 360.0, color::WHITE, Align::Center);
        g.text(F::Med, size::CAPTION, "Press Menu in an app to leave it open", mid, 404.0, color::GRAY, Align::Center);
        return wd::hints_center(g, 116.0, &[("B", "Back")]);
    }
    let (w, h) = CARD;
    // the neighbours first, so the middle card's glow lies over them
    for d in [-1i32, 1, 0] {
        let Some(c) = usize::try_from(s.sel as i32 + d).ok().and_then(|i| s.cards.get(i)) else { continue };
        let k = if d == 0 { 1.0 } else { SIDE };
        let (cw, ch) = (w * k, h * k);
        let x = mid - cw / 2.0 + d as f32 * (w / 2.0 + GAP + cw / 2.0);
        let y = TOP + (h - ch) / 2.0;
        g.shadow(x, y, cw, ch, ROUND, 1.0);
        if d == 0 {
            g.focus(x, y, cw, ch, ROUND);
        }
        let dim = if d == 0 { 1.0 } else { 0.6 };
        match (&c.pic, &c.what) {
            (Some(p), What::Music) => {
                // the song's cover on its own colour
                let _keep = saranpod_ui::mode::as_is();
                g.pill(x, y, cw, ch, ROUND, gfx::shade(gfx::avg_color(p), 0.45) | color::BLACK);
                let a = ch * 0.62;
                g.image(p, x + (cw - a) / 2.0, y + (ch - a) / 2.0, a, a, 24.0 * k, dim);
            }
            (Some(p), _) => g.image(p, x, y, cw, ch, ROUND, dim),
            (None, What::Music) => {
                // a song without a cover
                g.glass(x, y, cw, ch, ROUND);
                g.note(x + cw / 2.0, y + ch / 2.0, ch * 0.36, color::WHITE);
            }
            (None, _) => g.glass(x, y, cw, ch, ROUND),
        }
        if d == 0 {
            let t = g.fit(F::Bold, size::TITLE2, &c.name, w);
            g.text(F::Bold, size::TITLE2, &t, mid, TOP + h + 58.0, color::WHITE, Align::Center);
            g.text(F::Med, size::CAPTION, &c.note, mid, TOP + h + 96.0, color::GRAY, Align::Center);
        } else {
            // under the part of the card that shows
            let (x0, x1) = (x.max(0.0), (x + cw).min(W as f32));
            let t = g.fit(F::Med, size::CAPTION, &c.name, x1 - x0 - 12.0);
            g.text(F::Med, size::CAPTION, &t, (x0 + x1) / 2.0, y + ch + 46.0, color::GRAY, Align::Center);
        }
    }
    let x = match s.cards[s.sel].what {
        What::Music if app.music.playing => Some(("X", "Pause")),
        What::Music => None,
        _ => Some(("X", "Close")),
    };
    let hints: Vec<(&str, &str)> = [Some(("A", "Open")), x, Some(("B", "Back"))].into_iter().flatten().collect();
    wd::hints_center(g, 116.0, &hints);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeper_lines() {
        let (n, s, cmd) = line("3\t120\t/usr/saranpod/bin/saran-sandbox '/a/b c' sh '/a/b c/launch.sh'").unwrap();
        assert_eq!((n, s), (3, 120));
        assert_eq!(cmd.split('\'').find(|p| p.ends_with("/launch.sh")), Some("/a/b c/launch.sh"));
        assert!(line("").is_none());
        assert_eq!((ago(5), ago(150), ago(7300)), ("Open, just now".into(), "Open, 2 minutes ago".into(), "Open, 2 hours ago".to_string()));
    }

    /// A note half written, a day in the calendar and a running timer are there again.
    #[test]
    fn sheets_come_back_where_they_were() {
        let mut a = crate::stock::Stock::new();
        a.restore("notes", r#"{"sel":1,"view":2,"draft":"Milk and","list":[["one",1,false],["two",2,true]]}"#);
        a.restore("calapp", r#"{"day":20000,"pick":false}"#);
        let px = vec![90u8; (W * gfx::H * 4) as usize];
        assert!(keep("notes", &px, &a.state("notes")) && keep("calapp", &px, &a.state("calapp")));
        assert!(!keep("torch", &px, ""));
        assert!(!kept().is_empty());
        assert!(kept().iter().any(|k| k.0 == "notes"));
        assert!(picture(format!("{KEPT}/notes.pic")).is_some());

        let mut b = crate::stock::Stock::new(); // Home was started again
        let t = take("notes").unwrap();
        b.restore("notes", &t);
        assert_eq!(b.state("notes"), t);
        assert!(t.contains("Milk and"));
        let t = take("calapp").unwrap();
        b.restore("calapp", &t);
        assert_eq!(b.state("calapp"), t);
        assert!(take("notes").is_none());
    }
}
