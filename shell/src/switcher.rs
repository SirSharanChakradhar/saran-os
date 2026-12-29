//! The app switcher: the apps left open behind Home (Menu in one of Saran's own apps hides it),
//! as cards. ← → moves, A opens it where it was, X closes it. A light button opens this.
use crate::App;
use saranpod_hw::bus::CARD_PIC;
use saranpod_ui::design::{self, color, size};
use saranpod_ui::gfx::{self, Align, Gfx, F, W};
use saranpod_ui::widgets as wd;
use tiny_skia::{IntSize, Pixmap};

const KEEPER: &str = "/usr/saranpod/bin/saran-keeper";
const PICS: &str = "/tmp/saran-keeper";

// the middle card, and how much smaller its neighbours are
const CARD: (f32, f32) = (CARD_PIC.0 as f32, CARD_PIC.1 as f32);
const SIDE: f32 = 0.84;
const TOP: f32 = 170.0;
const GAP: f32 = 36.0;
const ROUND: f32 = 34.0;

pub enum What {
    Hidden { n: u32, cmd: String }, // an app kept by saran-keeper, and the command that shows it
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
    let launch = cmd.split('\'').find(|p| p.ends_with("/launch.sh")).unwrap_or("");
    crate::display_name_of(&crate::pak_name(launch))
}

fn is_music(cmd: &str) -> bool {
    cmd.contains("/SaranPod Music.pak/launch.sh'")
}

/// Is an app open behind Home? (the keeper keeps a picture of each)
pub fn any_open() -> bool {
    std::fs::read_dir(PICS).is_ok_and(|mut d| d.next().is_some())
}

impl Switcher {
    pub fn open(app: &App) -> Switcher {
        let out = std::process::Command::new(KEEPER).arg("list").stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let mut cards: Vec<Card> = out
            .lines()
            .filter_map(line)
            // (a song loaded: Music has its own card, below)
            .filter(|l| app.music.song.is_none() || !is_music(&l.2))
            .map(|(n, secs, cmd)| {
                let pic = std::fs::read(format!("{PICS}/{n}")).ok().and_then(|b| Pixmap::from_vec(b, IntSize::from_wh(CARD_PIC.0, CARD_PIC.1)?));
                Card { name: name_in(&cmd), note: ago(secs), pic, what: What::Hidden { n, cmd } }
            })
            .collect();
        if app.music.song.is_some() {
            let note = if app.music.playing { "Playing" } else { "Paused" };
            let m = Card { what: What::Music, name: "Music".into(), note: note.into(), pic: app.art.clone() };
            // playing: it is what you hear now, so first; paused: last
            cards.insert(if app.music.playing { 0 } else { cards.len() }, m);
        }
        // start on the app left last: Menu, Menu, A goes straight back to it
        let music_last = out.lines().next().and_then(line).is_some_and(|l| is_music(&l.2));
        let sel = cards.iter().position(|c| matches!(c.what, What::Hidden { .. }) != (music_last && app.music.song.is_some())).unwrap_or(0);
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
}
