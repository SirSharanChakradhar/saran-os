//! Gallery: the pictures on the Brick, like Photos on iPhone.
//!
//! A grid of everything, newest first, with tabs for where they came from (screenshots,
//! the SD card's Pictures folder, wallpapers). A opens one full screen; left and right go
//! through them; X deletes (pressed twice). Thumbnails are made on a thread, only for the
//! rows on screen, so a big folder opens at once.
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tiny_skia::Pixmap;

const BG: u32 = 0xff000000;
const COLS: usize = 4;
const GAP: f32 = 6.0;
const TABS: [&str; 4] = ["All Photos", "Screenshots", "Pictures", "Wallpapers"];
const EXT: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

#[derive(Clone)]
struct Photo {
    path: PathBuf,
    tab: usize, // 1 screenshots, 2 pictures, 3 wallpapers
    when: u64,  // modified, seconds since 1970
    bytes: u64,
}

enum Msg {
    Thumb(PathBuf, Option<Pixmap>),
    Full(PathBuf, Option<Pixmap>),
}

pub struct Gallery {
    all: Vec<Photo>,
    tab: usize,
    sel: usize,
    top: usize, // first row shown
    view: bool, // one photo full screen
    chrome: bool,
    thumbs: HashMap<PathBuf, Option<Pixmap>>,
    asked: HashSet<PathBuf>,
    full: Option<(PathBuf, Option<Pixmap>)>,
    confirm: Option<Instant>,
    note: Option<(String, Instant)>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    work: Sender<(PathBuf, bool)>,
}

impl Default for Gallery {
    fn default() -> Self {
        let (tx, rx) = channel();
        let (work, jobs) = channel::<(PathBuf, bool)>();
        let out = tx.clone();
        // one decoder thread: thumbnails and full pictures, in the order asked
        std::thread::spawn(move || {
            while let Ok((p, full)) = jobs.recv() {
                let img = std::fs::read(&p).ok().and_then(|b| gfx::decode(&b, if full { 1024 } else { 240 }));
                let _ = out.send(if full { Msg::Full(p, img) } else { Msg::Thumb(p, img) });
            }
        });
        Gallery { all: vec![], tab: 0, sel: 0, top: 0, view: false, chrome: true, thumbs: HashMap::new(), asked: HashSet::new(), full: None, confirm: None, note: None, tx, rx, work }
    }
}

fn scan(dir: &Path, tab: usize, depth: u32, out: &mut Vec<Photo>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let Ok(md) = e.metadata() else { continue };
        if md.is_dir() {
            if depth > 0 {
                scan(&p, tab, depth - 1, out);
            }
            continue;
        }
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if EXT.contains(&ext.as_str()) {
            let when = md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            out.push(Photo { path: p, tab, when, bytes: md.len() });
        }
    }
}

/// "26 December 2026 · 9:50 PM" in the Brick's time zone.
fn when_text(secs: u64) -> String {
    let off = crate::zone_offset(&crate::settings::zone_now()).unwrap_or(0);
    let t = secs as i64 + off;
    let (days, sod) = (t.div_euclid(86400), t.rem_euclid(86400));
    // days since 1970 → civil date (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    const MON: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (h, mi) = (sod / 3600, sod / 60 % 60);
    let (h12, ap) = (if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" });
    format!("{d} {} {y} · {h12}:{mi:02} {ap}", MON[(m - 1) as usize])
}

impl Gallery {
    pub fn open(&mut self) {
        let mut all = vec![];
        scan(Path::new("/mnt/SDCARD/Screenshots"), 1, 0, &mut all);
        scan(Path::new("/mnt/UDISK/Screenshots"), 1, 0, &mut all);
        scan(Path::new("/mnt/SDCARD/Pictures"), 2, 2, &mut all);
        scan(Path::new("/mnt/SDCARD/Wallpapers"), 3, 1, &mut all);
        all.sort_by(|a, b| b.when.cmp(&a.when));
        self.all = all;
        self.sel = 0;
        self.top = 0;
        self.view = false;
        self.full = None;
        self.confirm = None;
        // forget thumbnails of pictures that are gone
        let have: HashSet<&PathBuf> = self.all.iter().map(|p| &p.path).collect();
        self.thumbs.retain(|k, _| have.contains(k));
        self.asked.retain(|k| have.contains(k));
    }

    fn shown(&self) -> Vec<&Photo> {
        self.all.iter().filter(|p| self.tab == 0 || p.tab == self.tab).collect()
    }

    /// New thumbnails or a full picture: redraw.
    pub fn poll(&mut self, open: bool) -> bool {
        let mut redraw = false;
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Thumb(p, img) => {
                    self.thumbs.insert(p, img);
                }
                Msg::Full(p, img) => {
                    if self.full.as_ref().is_some_and(|f| f.0 == p) {
                        self.full = Some((p, img));
                    }
                }
            }
            redraw = true;
        }
        if self.note.as_ref().is_some_and(|n| n.1.elapsed() > Duration::from_millis(1800)) {
            self.note = None;
            redraw = true;
        }
        if self.confirm.is_some_and(|t| t.elapsed() > Duration::from_secs(3)) {
            self.confirm = None;
            redraw = true;
        }
        open && redraw
    }

    fn open_full(&mut self) {
        let Some(p) = self.shown().get(self.sel).map(|p| p.path.clone()) else { return };
        if self.full.as_ref().is_some_and(|f| f.0 == p) {
            return;
        }
        self.full = Some((p.clone(), None));
        let _ = self.work.send((p, true));
    }

    /// true: close the app
    pub fn button(&mut self, b: u8) -> bool {
        use crate::{B_A, B_B, B_L1, B_MENU, B_R1, B_X};
        let n = self.shown().len();
        match b {
            B_MENU => return true,
            B_B if self.view => {
                self.view = false;
                self.full = None;
                self.confirm = None;
            }
            B_B => return true,
            B_A if self.view => self.chrome = !self.chrome,
            B_A if n > 0 => {
                self.view = true;
                self.chrome = true;
                self.open_full();
            }
            B_X if self.view && n > 0 => {
                if self.confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
                    self.delete();
                } else {
                    self.confirm = Some(Instant::now());
                }
            }
            B_L1 | B_R1 if !self.view => {
                let d = if b == B_R1 { 1 } else { TABS.len() - 1 };
                self.tab = (self.tab + d) % TABS.len();
                self.sel = 0;
                self.top = 0;
            }
            _ => {}
        }
        false
    }

    fn delete(&mut self) {
        self.confirm = None;
        let Some(p) = self.shown().get(self.sel).map(|p| p.path.clone()) else { return };
        match std::fs::remove_file(&p) {
            Ok(()) => {
                saranpod_hw::journal::line("SaranPod", &format!("gallery: deleted {}", p.display()));
                self.all.retain(|x| x.path != p);
                self.thumbs.remove(&p);
                self.note = Some(("Deleted".into(), Instant::now()));
                let n = self.shown().len();
                if n == 0 {
                    self.view = false;
                    self.full = None;
                    self.sel = 0;
                } else {
                    self.sel = self.sel.min(n - 1);
                    self.full = None;
                    self.open_full();
                }
            }
            Err(e) => self.note = Some((format!("Couldn't delete: {e}"), Instant::now())),
        }
    }

    pub fn hat(&mut self, dx: i32, dy: i32) {
        let n = self.shown().len() as i32;
        if n == 0 {
            return;
        }
        if self.view {
            let next = (self.sel as i32 + dx + dy).clamp(0, n - 1) as usize;
            if next != self.sel {
                self.sel = next;
                self.confirm = None;
                self.open_full();
            }
            return;
        }
        let next = self.sel as i32 + dx + dy * COLS as i32;
        self.sel = next.clamp(0, n - 1) as usize;
    }

    pub fn hints(&self) -> (Vec<(&'static str, &'static str)>, Vec<(&'static str, &'static str)>) {
        (vec![], vec![])
    }

    pub fn draw(&mut self, g: &mut Gfx) {
        if self.view {
            return self.draw_view(g);
        }
        use saranpod_ui::widgets::{RAIL_EDGE, RailItem, side_rail};
        g.rect(0.0, 0.0, W as f32, H as f32, BG);
        let (x0, right) = (44.0f32, RAIL_EDGE);
        let shown: Vec<Photo> = self.shown().into_iter().cloned().collect();
        g.text(F::Bold, 68.0, "Gallery", x0, 140.0, 0xffffffff, Align::Left);
        let tw = g.fonts.width(F::Bold, 68.0, "Gallery");
        let sub = match &self.note {
            Some((n, _)) => n.clone(),
            None => format!("{} {}", shown.len(), if shown.len() == 1 { "photo" } else { "photos" }),
        };
        g.text(F::Med, 24.0, &sub, x0 + tw + 24.0, 136.0, 0xa6ffffff, Align::Left);
        // tabs: L1 / R1
        let mut tx = x0;
        for (i, t) in TABS.iter().enumerate() {
            let w = g.fonts.width(F::Semi, 22.0, t) + 32.0;
            if i == self.tab {
                g.pill(tx, 168.0, w, 40.0, 20.0, 0xffffffff);
            } else {
                g.pill(tx, 168.0, w, 40.0, 20.0, 0x26ffffff);
            }
            g.text(F::Semi, 22.0, t, tx + w / 2.0, 196.0, if i == self.tab { 0xff000000 } else { 0xffffffff }, Align::Center);
            tx += w + 10.0;
        }
        g.text(F::Med, 20.0, "L1 / R1", tx + 6.0, 195.0, 0x66ffffff, Align::Left);

        let gy = 228.0f32;
        let cell = ((right - x0) - GAP * (COLS as f32 - 1.0)) / COLS as f32;
        let cell = cell.floor();
        let rows_fit = (((H as f32 - gy) + GAP) / (cell + GAP)).floor().max(1.0) as usize;
        if shown.is_empty() {
            let cx = (x0 + right) / 2.0;
            g.glyph("photo", cx, 430.0, 72.0, 0x80ffffff);
            g.text(F::Semi, 30.0, "No photos yet", cx, 520.0, 0xffffffff, Align::Center);
            g.text(F::Med, 22.0, "Screenshots (a light button) and the SD card's Pictures folder show here", cx, 560.0, 0x99ffffff, Align::Center);
        } else {
            let row = self.sel / COLS;
            if row < self.top {
                self.top = row;
            }
            if row >= self.top + rows_fit {
                self.top = row + 1 - rows_fit;
            }
            // one row more than fits shows a little of what's next
            for (k, p) in shown.iter().enumerate().skip(self.top * COLS).take((rows_fit + 1) * COLS) {
                let (r, c) = ((k / COLS - self.top) as f32, (k % COLS) as f32);
                let (x, y) = (x0 + c * (cell + GAP), gy + r * (cell + GAP));
                match self.thumbs.get(&p.path) {
                    Some(Some(img)) => g.image(img, x, y, cell, cell, 10.0, 1.0),
                    Some(None) => {
                        g.pill(x, y, cell, cell, 10.0, 0xff1c1c1e);
                        g.glyph("photo", x + cell / 2.0, y + cell / 2.0, 40.0, 0x4dffffff);
                    }
                    None => {
                        g.pill(x, y, cell, cell, 10.0, 0xff1c1c1e);
                        if self.asked.insert(p.path.clone()) {
                            let _ = self.work.send((p.path.clone(), false));
                        }
                    }
                }
                if k == self.sel {
                    g.focus(x, y, cell, cell, 10.0);
                }
            }
        }
        let rail = [RailItem { glyph: "back", key: "B", name: "Close", tint: false }, RailItem { glyph: "check", key: "A", name: "Open", tint: true }];
        side_rail(g, &rail, None);
    }

    fn draw_view(&mut self, g: &mut Gfx) {
        use saranpod_ui::widgets::{RailItem, side_rail};
        g.rect(0.0, 0.0, W as f32, H as f32, BG);
        let shown: Vec<Photo> = self.shown().into_iter().cloned().collect();
        let Some(p) = shown.get(self.sel) else { return };
        // the full picture, else the thumbnail while it loads; fitted whole on the screen
        let img = match &self.full {
            Some((fp, Some(img))) if *fp == p.path => Some(img),
            _ => self.thumbs.get(&p.path).and_then(|t| t.as_ref()),
        };
        match img {
            Some(img) => {
                let (iw, ih) = (img.width() as f32, img.height() as f32);
                let k = (W as f32 / iw).min(H as f32 / ih);
                let (w, h) = ((iw * k).round(), (ih * k).round());
                g.image(img, ((W as f32 - w) / 2.0).round(), ((H as f32 - h) / 2.0).round(), w, h, 0.0, 1.0);
            }
            None => {
                g.glyph("photo", W as f32 / 2.0, H as f32 / 2.0, 80.0, 0x4dffffff);
            }
        }
        if !self.chrome {
            return;
        }
        // date and place on a soft dark band at the bottom, like Photos
        g.vgradient(0.0, H as f32 - 170.0, W as f32, 170.0, 0x00000000, 0xcc000000);
        let name = p.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let place = ["", "Screenshots", "Pictures", "Wallpapers"][p.tab];
        g.text(F::Semi, 28.0, &when_text(p.when), 44.0, H as f32 - 76.0, 0xffffffff, Align::Left);
        let info = format!("{place} · {} of {} · {:.1} MB", self.sel + 1, shown.len(), p.bytes as f32 / 1_048_576.0);
        g.text(F::Med, 21.0, &info, 44.0, H as f32 - 42.0, 0xb3ffffff, Align::Left);
        let nm = g.fit(F::Med, 18.0, &name, 600.0);
        g.text(F::Med, 18.0, &nm, 44.0, H as f32 - 112.0, 0x80ffffff, Align::Left);
        if let Some((n, _)) = &self.note {
            let w = g.fonts.width(F::Semi, 24.0, n) + 48.0;
            g.pill(W as f32 / 2.0 - w / 2.0, 90.0, w, 48.0, 24.0, 0xe61c1c1e);
            g.text(F::Semi, 24.0, n, W as f32 / 2.0, 122.0, 0xffffffff, Align::Center);
        }
        let del = if self.confirm.is_some() { "Again" } else { "Delete" };
        let rail = [
            RailItem { glyph: "back", key: "B", name: "All Photos", tint: false },
            RailItem { glyph: "info", key: "A", name: "Hide", tint: true },
            RailItem { glyph: "xmark", key: "X", name: del, tint: self.confirm.is_some() },
        ];
        side_rail(g, &rail, None);
    }
}
