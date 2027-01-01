//! The picture beside a list of games: box art from the card, found and decoded out of the
//! way of the buttons, and only for the game you stop on.
use crate::{tag, Rom, SD};
use saranpod_ui::design::{color, size};
use saranpod_ui::gfx::{self, Align, Gfx, F};
use saranpod_ui::widgets as wd;
use tiny_skia::Pixmap;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

/// "Last played" among the consoles: a list like theirs, newest first.
pub const LAST: &str = "@last";
/// Flying down a list loads nothing; resting this long on a game does.
const REST: Duration = Duration::from_millis(120);
/// The list's width; the picture has the rest.
pub const LIST_W: f32 = 560.0;
const GAP: f32 = 24.0;

/// Where a game's box art can be, first to last: the .media folders most systems use, the
/// stock system's Imgs, EmulationStation's images, and a port's own cover.
fn places(r: &Rom) -> Vec<String> {
    let p = Path::new(&r.path);
    let name = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut names = vec![name(p)];
    // a disc game in its own folder goes by the folder's name too
    if let Some(d) = p.parent().and_then(|d| d.file_name()).map(|d| d.to_string_lossy().into_owned()).filter(|d| *d != r.system) {
        names.push(d);
    }
    let roms = format!("{SD}/Roms/{}", r.system);
    let short = tag(&r.system).unwrap_or_default();
    let mut v = vec![];
    for n in names {
        for dir in [format!("{roms}/.media"), format!("{roms}/Imgs"), format!("{roms}/images"), format!("{SD}/Imgs/{}", r.system), format!("{SD}/Imgs/{short}")] {
            v.extend(["png", "jpg"].map(|x| format!("{dir}/{n}.{x}")));
        }
        v.push(format!("{roms}/images/{n}-image.png"));
    }
    v
}

/// The folder a port's start file plays from (GAMEDIR="/$directory/ports/sdlpop").
fn port_folder(sh: &str) -> Option<&str> {
    let l = sh.lines().find(|l| l.trim_start().starts_with("GAMEDIR="))?;
    l.split("/ports/").nth(1)?.split(['"', '/', '\'']).next().filter(|n| !n.is_empty() && !n.contains(['$', '.']))
}

fn load(r: &Rom) -> Option<Pixmap> {
    let mut v = places(r);
    if r.path.ends_with(".sh") {
        if let Some(n) = std::fs::read_to_string(&r.path).ok().as_deref().and_then(port_folder) {
            v.extend(["cover.png", "cover.jpg", "screenshot.png", "screenshot.jpg"].map(|f| format!("{SD}/Roms/{}/.ports/{n}/{f}", r.system)));
        }
    }
    v.iter().find_map(|p| std::fs::read(p).ok()).and_then(|b| gfx::decode(&b, 400))
}

/// One game's picture at a time: nothing piles up in memory on a long list.
#[derive(Default)]
pub struct Art {
    want: Option<(Rom, Instant)>,
    loading: Option<Receiver<Option<Pixmap>>>,
    got: Option<Pixmap>,
}

impl Art {
    /// This game is the one in focus.
    fn focus(&mut self, r: &Rom) {
        if self.want.as_ref().is_none_or(|w| w.0.path != r.path) {
            *self = Art { want: Some((r.clone(), Instant::now())), loading: None, got: None };
        }
    }

    /// Waiting for a picture: Home looks again soon.
    pub fn waiting(&self) -> bool {
        self.loading.is_some() || self.want.as_ref().is_some_and(|w| w.1.elapsed() < REST * 2)
    }

    /// Start looking once the list rests; true when a picture has just come.
    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.loading {
            let Ok(p) = rx.try_recv() else { return false };
            (self.loading, self.got, self.want.as_mut().unwrap().1) = (None, p, Instant::now() - REST * 4);
            return self.got.is_some();
        }
        if let Some((r, _)) = self.want.as_ref().filter(|w| (REST..REST * 3).contains(&w.1.elapsed())) {
            let (tx, rx) = channel();
            let r = r.clone();
            std::thread::spawn(move || tx.send(load(&r)));
            self.loading = Some(rx);
        }
        false
    }
}

/// The game in focus, beside the list: its picture (or its console's icon) and its whole name.
pub fn detail(g: &mut Gfx, app: &mut crate::App, r: &Rom, card: (f32, f32, f32, f32)) {
    app.box_art.focus(r);
    let x = card.0 + LIST_W + GAP;
    let w = (wd::RAIL_EDGE - x).floor();
    let cx = x + w / 2.0;
    let lines = wd::wrap(g, F::Semi, size::BODY, &r.name, w, 3);
    let (lh, sub) = (38.0, 36.0);
    let text = lines.len() as f32 * lh + sub;
    let room = (card.3 - text - GAP).min(w);
    let (pw, ph) = match &app.box_art.got {
        Some(p) => {
            let k = (w / p.width() as f32).min(room / p.height() as f32);
            ((p.width() as f32 * k).round(), (p.height() as f32 * k).round())
        }
        None => (180.0, 180.0),
    };
    let y = (card.1 + (card.3 - ph - GAP - text) / 2.0).round();
    let px = (cx - pw / 2.0).round();
    match &app.box_art.got {
        Some(p) => g.image(p, px, y, pw, ph, 28.0, 1.0),
        None => crate::draw_launch_icon(g, app, &format!("sys:{}", r.system), px, y, pw),
    }
    let mut ty = y + ph + GAP + 26.0;
    for l in &lines {
        g.text(F::Semi, size::BODY, l, cx, ty, color::WHITE, Align::Center);
        ty += lh;
    }
    g.text(F::Med, size::CAPTION, &crate::console_name(&r.system), cx, ty, color::TEXT_DIM, Align::Center);
}

/// "Last played"'s icon.
pub fn last_icon(g: &mut Gfx, x: f32, y: f32, s: f32) {
    saranpod_ui::design::icon_body(g, x, y, s, color::ORANGE);
    g.glyph("restart", x + s / 2.0, y + s / 2.0, s * 0.5, color::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_box_art_is() {
        let rom = |path: &str, system: &str| Rom { name: String::new(), path: path.into(), system: system.into() };
        let p = places(&rom("/mnt/SDCARD/Roms/Game Boy (GB)/Libbet (USA).gb", "Game Boy (GB)"));
        assert_eq!(p[0], "/mnt/SDCARD/Roms/Game Boy (GB)/.media/Libbet (USA).png");
        assert!(p.contains(&"/mnt/SDCARD/Imgs/GB/Libbet (USA).png".to_string()) && !p.iter().any(|p| p.contains("/Game Boy (GB).png")));
        let p = places(&rom("/mnt/UDISK/Roms/Sony PlayStation (PS)/Tetrade/disc 1.cue", "Sony PlayStation (PS)"));
        assert!(p.contains(&"/mnt/SDCARD/Roms/Sony PlayStation (PS)/.media/Tetrade.png".to_string()));
        assert_eq!(port_folder("#!/bin/bash\nGAMEDIR=\"/$directory/ports/sdlpop\"\ncd $GAMEDIR"), Some("sdlpop"));
        assert_eq!(port_folder("GAMEDIR=/$directory/ports/$x"), None);
    }
}
