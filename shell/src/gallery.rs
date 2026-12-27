//! Gallery: the pictures on the Brick, like Photos on iPhone.
//!
//! A grid of everything, newest first, with tabs for where they came from (screenshots,
//! the SD card's Pictures folder, wallpapers). A opens one full screen; left and right go
//! through them; X deletes (pressed twice); Y makes it the wallpaper. Thumbnails are made on a
//! thread, only for the rows on screen, so a big folder opens at once. The side rail folds
//! into its Home button while you browse and comes back when you stop.
use saranpod_ui::design::size;
use saranpod_ui::design::color;
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tiny_skia::Pixmap;

const BG: u32 = color::BLACK;
const COLS: usize = 5;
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
    // motion: the rail folding (0 open, 1 folded), the grid gliding, a photo zooming open
    fold: f32,
    fold_to: f32,
    moved: Instant,
    tick: Instant,
    scroll: f32,
    zoom: Option<(Instant, (f32, f32, f32))>,
    cell_at: Option<(f32, f32, f32)>, // where the selected photo sits in the grid
    /// Y in the viewer: Home makes this the wallpaper
    pub want_wallpaper: Option<String>,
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
        let now = Instant::now();
        Gallery { all: vec![], tab: 0, sel: 0, top: 0, view: false, chrome: true, thumbs: HashMap::new(), asked: HashSet::new(), full: None, confirm: None, note: None, tx, rx, work, fold: 0.0, fold_to: 0.0, moved: now, tick: now, scroll: 0.0, zoom: None, cell_at: None, want_wallpaper: None }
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

const MON: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// (days since 1970, year, month, day, hour, minute) in the Brick's time zone.
fn civil(secs: u64) -> (i64, i64, i64, i64, i64, i64) {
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
    (days, y, m, d, sod / 3600, sod / 60 % 60)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// "Today", "Yesterday" or "26 December 2026".
fn day_text(secs: u64) -> String {
    let (day, y, m, d, ..) = civil(secs);
    let today = civil(now_secs()).0;
    match today - day {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => format!("{d} {} {y}", MON[(m - 1) as usize]),
    }
}

/// "Today · 9:50 PM"
fn when_text(secs: u64) -> String {
    let (.., h, mi) = civil(secs);
    let (h12, ap) = (if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" });
    format!("{} · {h12}:{mi:02} {ap}", day_text(secs))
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
        self.scroll = 0.0;
        self.zoom = None;
        self.fold = 0.0;
        self.fold_to = 0.0;
        self.moved = Instant::now();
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
        // motion
        let dt = self.tick.elapsed().as_secs_f32().min(0.1);
        self.tick = Instant::now();
        if open {
            // the grid: the rail folds while you move, back 4 s after you stop. A photo: its
            // controls show and hide with A only, never on a timer
            let idle = self.moved.elapsed() > Duration::from_millis(4000);
            self.fold_to = if self.view { if self.chrome { 0.0 } else { 1.0 } } else if idle { 0.0 } else { 1.0 };
            if (self.fold - self.fold_to).abs() > 0.001 {
                let step = dt / 0.3;
                self.fold = if self.fold < self.fold_to { (self.fold + step).min(self.fold_to) } else { (self.fold - step).max(self.fold_to) };
                redraw = true;
            }
            let target = self.top as f32;
            if (self.scroll - target).abs() > 0.002 {
                self.scroll += (target - self.scroll) * (dt * 14.0).min(1.0);
                if (self.scroll - target).abs() < 0.01 {
                    self.scroll = target;
                }
                redraw = true;
            }
            if self.zoom.is_some_and(|z| z.0.elapsed() < Duration::from_millis(320)) {
                redraw = true;
            }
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
        use crate::{B_A, B_B, B_L1, B_MENU, B_R1, B_X, B_Y};
        let n = self.shown().len();
        self.moved = Instant::now() - Duration::from_secs(10); // a face button: the rail comes back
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
                self.zoom = self.cell_at.map(|c| (Instant::now(), c));
                self.open_full();
            }
            B_Y if self.view && n > 0 => {
                if let Some(p) = self.shown().get(self.sel) {
                    self.want_wallpaper = Some(p.path.to_string_lossy().to_string());
                    self.note = Some(("Set as your wallpaper".into(), Instant::now()));
                }
            }
            B_L1 | B_R1 if self.view && n > 0 => {
                let d = if b == B_R1 { 1 } else { -1 };
                self.hat(d, 0);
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
        self.moved = Instant::now();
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
        use saranpod_ui::widgets::{RailItem, side_rail_fold};
        g.rect(0.0, 0.0, W as f32, H as f32, BG);
        let (x0, right) = (44.0f32, W as f32 - 44.0);
        let shown: Vec<Photo> = self.shown().into_iter().cloned().collect();
        let gy = 232.0f32;
        let cell = (((right - x0) - GAP * (COLS as f32 - 1.0)) / COLS as f32).floor();
        let pitch = cell + GAP;
        // whole rows kept in view (the next one peeks in below)
        let rows_fit = ((H as f32 - gy - 40.0) / pitch).floor().max(1.0) as usize;
        if shown.is_empty() {
            let cx = W as f32 / 2.0;
            g.glyph("photo", cx, 430.0, 72.0, 0x80ffffff);
            g.text(F::Semi, size::BODY, "No photos yet", cx, 520.0, color::WHITE, Align::Center);
            g.text(F::Med, size::CAPTION, "Screenshots (a light button) and the SD card's Pictures folder show here", cx, 560.0, color::TEXT2, Align::Center);
            self.cell_at = None;
        } else {
            let row = self.sel / COLS;
            if row < self.top {
                self.top = row;
            }
            if row >= self.top + rows_fit {
                self.top = row + 1 - rows_fit;
            }
            // gliding: rows are placed from the animated scroll, not the target
            let first = (self.scroll.floor() as usize).saturating_sub(1);
            let shift = self.scroll * pitch;
            for (k, p) in shown.iter().enumerate().skip(first * COLS).take((rows_fit + 3) * COLS) {
                let (r, c) = ((k / COLS) as f32, (k % COLS) as f32);
                let (x, y) = (x0 + c * pitch, (gy + r * pitch - shift).round());
                if y > H as f32 || y + cell < gy - pitch {
                    continue;
                }
                match self.thumbs.get(&p.path) {
                    Some(Some(img)) => g.image(img, x, y, cell, cell, 10.0, 1.0),
                    Some(None) => {
                        g.pill(x, y, cell, cell, 10.0, color::BG);
                        g.glyph("photo", x + cell / 2.0, y + cell / 2.0, 40.0, color::TEXT3);
                    }
                    None => {
                        g.pill(x, y, cell, cell, 10.0, color::BG);
                        if self.asked.insert(p.path.clone()) {
                            let _ = self.work.send((p.path.clone(), false));
                        }
                    }
                }
                if k == self.sel {
                    g.focus(x, y, cell, cell, 10.0);
                    self.cell_at = Some((x, y, cell));
                }
            }
        }
        // the header sits over the grid as it glides up under it
        g.rect(0.0, 0.0, W as f32, gy - 10.0, BG);
        g.vgradient(0.0, gy - 10.0, W as f32, 14.0, color::BLACK, 0x00000000);
        g.text(F::Bold, 68.0, "Gallery", x0, 140.0, color::WHITE, Align::Left);
        let tw = g.fonts.width(F::Bold, 68.0, "Gallery");
        let sub = match (&self.note, shown.get(self.sel)) {
            (Some((n, _)), _) => n.clone(),
            (None, Some(p)) => format!("{} · {} of {}", day_text(p.when), self.sel + 1, shown.len()),
            (None, None) => String::new(),
        };
        g.text(F::Med, size::CAPTION, &sub, x0 + tw + 24.0, 136.0, 0xa6ffffff, Align::Left);
        // tabs: L1 / R1
        let mut tx = x0;
        for (i, t) in TABS.iter().enumerate() {
            let w = g.fonts.width(F::Semi, size::CAPTION, t) + 32.0;
            g.pill(tx, 170.0, w, 40.0, 20.0, if i == self.tab { color::WHITE } else { color::FILL2 });
            g.text(F::Semi, size::CAPTION, t, tx + w / 2.0, 198.0, if i == self.tab { color::BLACK } else { color::WHITE }, Align::Center);
            tx += w + 10.0;
        }
        g.text(F::Med, size::CAPTION, "L1 / R1", tx + 6.0, 197.0, 0x66ffffff, Align::Left);
        let rail = [RailItem { glyph: "back", key: "B", name: "Close", tint: false }, RailItem { glyph: "check", key: "A", name: "Open", tint: true }];
        side_rail_fold(g, &rail, self.fold);
    }

    fn draw_view(&mut self, g: &mut Gfx) {
        use saranpod_ui::widgets::{RailItem, side_rail_fold};
        g.rect(0.0, 0.0, W as f32, H as f32, BG);
        // opening: the photo grows from its place in the grid (0.28 s, eased)
        let z = self.zoom.and_then(|(t, c)| {
            let k = t.elapsed().as_secs_f32() / 0.28;
            (k < 1.0).then(|| (1.0 - (1.0 - k).powi(3), c))
        });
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
                let (x, y) = (((W as f32 - w) / 2.0).round(), ((H as f32 - h) / 2.0).round());
                match z {
                    Some((e, (cx, cy, cs))) => {
                        let l = |a: f32, b: f32| a + (b - a) * e;
                        g.image(img, l(cx, x), l(cy, y), l(cs, w), l(cs, h), l(10.0, 0.0), 1.0);
                        return; // the details come once it has landed
                    }
                    None => g.image(img, x, y, w, h, 0.0, 1.0),
                }
            }
            None => {
                g.glyph("photo", W as f32 / 2.0, H as f32 / 2.0, 80.0, color::TEXT3);
            }
        }
        let del = if self.confirm.is_some() { "Again" } else { "Delete" };
        let rail = [
            RailItem { glyph: "back", key: "B", name: "All Photos", tint: false },
            RailItem { glyph: "info", key: "A", name: "Hide", tint: true },
            RailItem { glyph: "xmark", key: "X", name: del, tint: self.confirm.is_some() },
            RailItem { glyph: "photo", key: "Y", name: "Wallpaper", tint: false },
        ];
        if !self.chrome {
            if self.fold < 0.999 {
                side_rail_fold(g, &rail, self.fold);
            }
            return;
        }
        // date and place on a soft dark band at the bottom, like Photos
        g.vgradient(0.0, H as f32 - 170.0, W as f32, 170.0, 0x00000000, 0xcc000000);
        let name = p.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let place = ["", "Screenshots", "Pictures", "Wallpapers"][p.tab];
        g.text(F::Semi, size::BODY, &when_text(p.when), 44.0, H as f32 - 76.0, color::WHITE, Align::Left);
        if self.confirm.is_some() {
            g.text(F::Semi, size::CAPTION, "Press X again to delete this photo", 44.0, H as f32 - 150.0, 0xffff6961, Align::Left);
        }
        let info = format!("{place} · {} of {} · {:.1} MB", self.sel + 1, shown.len(), p.bytes as f32 / 1_048_576.0);
        g.text(F::Med, size::CAPTION, &info, 44.0, H as f32 - 42.0, 0xb3ffffff, Align::Left);
        let nm = g.fit(F::Med, size::CAPTION, &name, 600.0);
        g.text(F::Med, size::CAPTION, &nm, 44.0, H as f32 - 112.0, 0x80ffffff, Align::Left);
        if let Some((n, _)) = &self.note {
            let w = g.fonts.width(F::Semi, size::CAPTION, n) + 48.0;
            g.pill(W as f32 / 2.0 - w / 2.0, 90.0, w, 48.0, 24.0, 0xe61c1c1e);
            g.text(F::Semi, size::CAPTION, n, W as f32 / 2.0, 122.0, color::WHITE, Align::Center);
        }
        side_rail_fold(g, &rail, self.fold);
    }
}
