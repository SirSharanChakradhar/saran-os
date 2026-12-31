//! Gallery: the pictures on the Brick, like Photos on iPhone.
//!
//! A grid of everything, newest first, with tabs for where they came from (screenshots,
//! the SD card's Pictures folder, wallpapers). A opens one full screen; left and right go
//! through them; X moves it to the Bin; Y makes it the wallpaper. In the Bin, Y puts a photo back
//! where it was and X deletes it for good (pressed twice; in the grid, X empties the Bin). Thumbnails are made on a
//! thread, only for the rows on screen, so a big folder opens at once.
//!
//! The Immich tab is the photo library on your own server (immich.rs): to look at, and to
//! take a wallpaper from. X and Y go a year back and on. X (twice) on an open photo moves it to
//! Immich's trash, when the key allows it.
use saranpod_ui::design::{self, size};
use saranpod_ui::design::color;
use saranpod_ui::widgets::hints_center;
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tiny_skia::Pixmap;

const BG: u32 = color::BLACK;
const COLS: usize = 5;
const GAP: f32 = 6.0;
const TABS: [&str; 6] = ["All", "Immich", "Screenshots", "Pictures", "Wallpapers", "Bin"];
const IMMICH: usize = 1;
const BIN: usize = 5;
/// Each storage has its own Bin, so moving a photo there never copies it. Inside, a photo is
/// at <second it was deleted>/<its old path on that storage>, which is all Put Back needs.
/// Nothing is removed by itself: the Brick's clock can be wrong, so there is no 30-day limit.
const ROOTS: [&str; 2] = ["/mnt/SDCARD", "/mnt/UDISK"];
const BIN_DIR: &str = ".saran-bin";
const EXT: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

#[derive(Clone)]
struct Photo {
    path: PathBuf,
    tab: usize, // its place in TABS: 2 screenshots, 3 pictures, 4 wallpapers, 5 in the Bin
    when: u64,  // modified (in the Bin: deleted), seconds since 1970
    bytes: u64,
}

enum Msg {
    Thumb(PathBuf, Option<Pixmap>),
    Full(PathBuf, Option<Pixmap>),
}

pub struct Gallery {
    /// your photos on Immich
    pub cloud: crate::immich::Immich,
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
    /// the Immich photo X was pressed on: the second press deletes only that one
    sure: Option<String>,
    note: Option<(String, Instant)>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    work: Sender<(PathBuf, bool)>,
    // motion: the grid gliding, a photo zooming open
    tick: Instant,
    scroll: f32,
    zoom: Option<(Instant, (f32, f32, f32))>,
    cell_at: Option<(f32, f32, f32)>, // where the selected photo sits in the grid
    /// Y in the viewer: Home makes this the wallpaper
    pub want_wallpaper: Option<String>,
    /// A video to play: Home opens its player (saran-play) and comes back here after.
    pub play: Option<String>,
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
        Gallery { cloud: Default::default(), all: vec![], tab: 0, sel: 0, top: 0, view: false, chrome: true, thumbs: HashMap::new(), asked: HashSet::new(), full: None, confirm: None, sure: None, note: None, tx, rx, work, tick: now, scroll: 0.0, zoom: None, cell_at: None, want_wallpaper: None, play: None }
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

/// A photo's day as a round: "DEC" over "24" (over the year, for one of another year).
fn day_round(g: &mut Gfx, x: f32, y: f32, d: f32, when: u64) {
    let (_, y0, m, day, ..) = civil(when);
    let month = MON[(m - 1) as usize][..3].to_uppercase();
    let c = if gfx::noir() { color::WHITE } else { saranpod_ui::theme::accent() };
    g.circle(x + d / 2.0, y + d / 2.0, d / 2.0, color::FILL2);
    let this_year = y0 == civil(now_secs()).1;
    let over = if this_year { month } else { format!("{month} {:02}", y0 % 100) };
    design::round_in(g, x, y, d, &design::Round::Over(&over, c, &day.to_string()));
}

/// Where a photo goes in the Bin.
fn bin_path(p: &Path, now: u64) -> Option<PathBuf> {
    ROOTS.iter().find_map(|r| p.strip_prefix(r).ok().map(|rel| Path::new(r).join(BIN_DIR).join(now.to_string()).join(rel)))
}

/// (when it was deleted, where it was) for a photo in the Bin.
fn from_bin(p: &Path) -> Option<(u64, PathBuf)> {
    ROOTS.iter().find_map(|r| {
        let rel = p.strip_prefix(Path::new(r).join(BIN_DIR)).ok()?;
        let mut parts = rel.components();
        let when = parts.next()?.as_os_str().to_str()?.parse().ok()?;
        Some((when, Path::new(r).join(parts.as_path())))
    })
}

fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::rename(from, to)
}

/// Remove the folders a photo leaves empty in the Bin (a folder with anything in it stays).
fn tidy_bin(p: &Path) {
    for d in p.ancestors().skip(1).take_while(|d| from_bin(d).is_some()) {
        if std::fs::remove_dir(d).is_err() {
            break;
        }
    }
}

impl Gallery {
    pub fn open(&mut self) {
        let mut all = vec![];
        scan(Path::new("/mnt/SDCARD/Screenshots"), 2, 0, &mut all);
        scan(Path::new("/mnt/UDISK/Screenshots"), 2, 0, &mut all);
        scan(Path::new("/mnt/SDCARD/Pictures"), 3, 2, &mut all);
        scan(Path::new("/mnt/SDCARD/Wallpapers"), 4, 1, &mut all);
        for r in ROOTS {
            let first = all.len();
            scan(&Path::new(r).join(BIN_DIR), BIN, 6, &mut all);
            all[first..].iter_mut().for_each(|p| p.when = from_bin(&p.path).map(|b| b.0).unwrap_or(p.when));
        }
        all.sort_by(|a, b| b.when.cmp(&a.when));
        self.all = all;
        if self.tab == IMMICH {
            self.cloud.open();
        }
        self.sel = 0;
        self.top = 0;
        self.view = false;
        self.full = None;
        self.confirm = None;
        self.scroll = 0.0;
        self.zoom = None;
        // forget thumbnails of pictures that are gone
        let have: HashSet<&PathBuf> = self.all.iter().map(|p| &p.path).collect();
        self.thumbs.retain(|k, _| have.contains(k));
        self.asked.retain(|k| have.contains(k));
    }

    fn shown(&self) -> Vec<&Photo> {
        self.all.iter().filter(|p| p.tab == self.tab || (self.tab == 0 && p.tab != BIN)).collect()
    }

    /// How many photos the tab shown has.
    fn count(&self) -> usize {
        if self.tab == IMMICH { self.cloud.count() } else { self.shown().len() }
    }

    /// New thumbnails or a full picture: redraw.
    pub fn poll(&mut self, open: bool) -> bool {
        let mut redraw = open && self.tab == IMMICH && self.cloud.changed();
        match self.cloud.kept() {
            Some(Ok(f)) => {
                self.want_wallpaper = Some(f);
                self.note = Some(("Set as your wallpaper".into(), Instant::now()));
                redraw = true;
            }
            Some(Err(e)) => {
                self.note = Some((e, Instant::now()));
                redraw = true;
            }
            None => {}
        }
        match self.cloud.trashed() {
            Some(Ok(k)) => {
                if self.tab == IMMICH {
                    // the ones after it moved up: stay on the same photo, or go on to the next
                    let n = self.cloud.count();
                    if k < self.sel {
                        self.sel -= 1;
                    }
                    self.sel = self.sel.min(n.saturating_sub(1));
                    self.view &= n > 0;
                }
                self.note = Some(("Moved to Immich's trash".into(), Instant::now()));
                redraw = true;
            }
            Some(Err(e)) => {
                self.note = Some((e, Instant::now()));
                redraw = true;
            }
            None => {}
        }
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
        if self.tab == IMMICH {
            if let Some(a) = self.cloud.at(self.sel) {
                self.cloud.open_full(&a.id);
            }
            return;
        }
        let Some(p) = self.shown().get(self.sel).map(|p| p.path.clone()) else { return };
        if self.full.as_ref().is_some_and(|f| f.0 == p) {
            return;
        }
        self.full = Some((p.clone(), None));
        let _ = self.work.send((p, true));
    }

    /// The video on the screen, if it is one.
    fn video(&self) -> Option<crate::immich::Asset> {
        self.cloud.at(self.sel).filter(|a| self.tab == IMMICH && a.video)
    }

    /// Where the person is, kept while a video plays ("tab,photo").
    pub fn place(&self) -> String {
        format!("{},{}", self.tab, self.sel)
    }

    /// Back from a video: the same one on the screen.
    pub fn back_to(&mut self, at: &str) {
        let Some((tab, sel)) = at.split_once(',').and_then(|(t, s)| Some((t.parse().ok()?, s.parse().ok()?))) else { return };
        if tab == IMMICH {
            (self.tab, self.sel, self.view, self.chrome) = (tab, sel, true, true);
            self.top = sel / COLS;
            self.scroll = self.top as f32;
            self.cloud.open();
        }
    }

    /// true: close the app
    /// One photo is open.
    pub fn viewing(&self) -> bool {
        self.view
    }

    /// START on an open photo: on the Photos widget, or off it.
    fn to_widget(&mut self) {
        let of = self.photo_id();
        let note = match &self.full {
            _ if self.tab == IMMICH => self.cloud.full(&of).map(|p| crate::photo::toggle(&of, &p)),
            Some((p, Some(img))) if p.to_string_lossy() == of => Some(crate::photo::toggle(&of, img)),
            _ => None,
        };
        self.note = Some((note.unwrap_or_else(|| "Still loading: try again".into()), Instant::now()));
    }

    /// The open photo's path, or its Immich id.
    fn photo_id(&self) -> String {
        if self.tab == IMMICH {
            return self.cloud.at(self.sel).map(|a| a.id).unwrap_or_default();
        }
        self.shown().get(self.sel).map(|p| p.path.to_string_lossy().to_string()).unwrap_or_default()
    }

    pub fn button(&mut self, b: u8) -> bool {
        use crate::{B_A, B_B, B_L1, B_MENU, B_R1, B_START, B_X, B_Y};
        let n = self.count();
        match b {
            B_MENU => return true,
            B_B if self.view => {
                self.view = false;
                self.full = None;
                self.cloud.close_full();
                self.confirm = None;
            }
            B_B => return true,
            B_A if self.view && self.video().is_some() => {
                self.play = self.video().map(|a| format!("/usr/saranpod/bin/saran-play '{}' '{}'", a.id, when_text(a.when)));
            }
            B_START if self.view && self.tab != BIN && self.video().is_none() => self.to_widget(),
            B_A if self.view => self.chrome = !self.chrome,
            B_A if self.tab == IMMICH && n == 0 => self.cloud.open(), // try again
            B_A if n > 0 => {
                self.view = true;
                self.chrome = true;
                self.zoom = self.cell_at.map(|c| (Instant::now(), c));
                self.open_full();
            }
            B_Y if self.view && self.tab == IMMICH => {
                if let Some(a) = self.cloud.at(self.sel) {
                    self.cloud.keep(&a);
                    self.note = Some(("Saving…".into(), Instant::now()));
                }
            }
            B_X if self.view && self.tab == IMMICH => {
                if let Some(a) = self.cloud.at(self.sel) {
                    if self.confirm.take().is_some_and(|t| t.elapsed() < Duration::from_secs(3)) && self.sure.take().as_ref() == Some(&a.id) {
                        self.cloud.trash(&a.id);
                        self.note = Some(("Deleting…".into(), Instant::now()));
                    } else {
                        self.confirm = Some(Instant::now());
                        self.sure = Some(a.id);
                    }
                }
            }
            B_X | B_Y if self.tab == IMMICH => {
                if let Some(k) = self.cloud.year(self.sel, b == B_X) {
                    self.sel = k;
                    self.top = k / COLS;
                    self.scroll = self.top as f32; // (a jump, not a long glide past everything)
                }
            }
            B_Y if self.view && n > 0 && self.tab == BIN => self.put_back(),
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
            B_X if self.view && n > 0 && self.tab != BIN => self.to_bin(),
            B_X if n > 0 && self.tab == BIN => {
                if self.confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
                    if self.view { self.delete() } else { self.empty_bin() }
                } else {
                    self.confirm = Some(Instant::now());
                }
            }
            B_L1 | B_R1 if !self.view => {
                let d = if b == B_R1 { 1 } else { TABS.len() - 1 };
                self.confirm = None;
                self.tab = (self.tab + d) % TABS.len();
                self.sel = 0;
                self.top = 0;
                if self.tab == IMMICH {
                    self.cloud.open();
                }
            }
            _ => {}
        }
        false
    }

    /// The photo shown went somewhere else: on to the next one.
    fn gone(&mut self, p: &Path, note: &str) {
        self.all.retain(|x| x.path != p);
        self.thumbs.remove(p);
        self.asked.remove(p);
        self.note = Some((note.into(), Instant::now()));
        self.full = None;
        let n = self.shown().len();
        self.sel = self.sel.min(n.saturating_sub(1));
        if n == 0 {
            self.view = false;
        } else if self.view {
            self.open_full();
        }
    }

    fn to_bin(&mut self) {
        let Some(p) = self.shown().get(self.sel).map(|p| (*p).clone()) else { return };
        let now = now_secs();
        let Some(to) = bin_path(&p.path, now) else { return };
        match move_file(&p.path, &to) {
            Ok(()) => {
                self.gone(&p.path, "Moved to Bin");
                self.all.insert(0, Photo { path: to, tab: BIN, when: now, bytes: p.bytes });
            }
            Err(e) => self.note = Some((format!("Couldn't move it: {e}"), Instant::now())),
        }
    }

    fn put_back(&mut self) {
        self.confirm = None;
        let Some(p) = self.shown().get(self.sel).map(|p| p.path.clone()) else { return };
        let Some((_, old)) = from_bin(&p) else { return };
        // never over a newer photo of the same name
        let (stem, ext) = (old.file_stem().unwrap_or_default().to_string_lossy().to_string(), old.extension().unwrap_or_default().to_string_lossy().to_string());
        let to = (1..).map(|i| if i == 1 { old.clone() } else { old.with_file_name(format!("{stem} {i}.{ext}")) }).find(|t| !t.exists()).unwrap();
        match move_file(&p, &to) {
            Ok(()) => {
                tidy_bin(&p);
                let (view, sel) = (self.view, self.sel);
                self.gone(&p, "Put back");
                // read everything again, so it is back in its own tab, with its own date
                let (note, still) = (self.note.take(), self.view);
                self.open();
                self.note = note;
                self.sel = sel.min(self.shown().len().saturating_sub(1));
                self.view = view && still;
                if self.view {
                    self.open_full();
                }
            }
            Err(e) => self.note = Some((format!("Couldn't put it back: {e}"), Instant::now())),
        }
    }

    /// For good. Only ever a photo that is in the Bin.
    fn delete(&mut self) {
        self.confirm = None;
        let Some(p) = self.shown().get(self.sel).map(|p| p.path.clone()) else { return };
        if from_bin(&p).is_none() {
            return;
        }
        match std::fs::remove_file(&p) {
            Ok(()) => {
                saranpod_hw::journal::line("SaranPod", &format!("gallery: deleted {}", p.display()));
                tidy_bin(&p);
                self.gone(&p, "Deleted");
            }
            Err(e) => self.note = Some((format!("Couldn't delete: {e}"), Instant::now())),
        }
    }

    fn empty_bin(&mut self) {
        self.sel = 0;
        for _ in 0..self.shown().len() {
            self.delete();
        }
        if self.shown().is_empty() {
            self.note = Some(("Bin emptied".into(), Instant::now()));
        }
    }

    pub fn hat(&mut self, dx: i32, dy: i32) {
        let n = self.count() as i32;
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
        self.confirm = None;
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
        g.rect(0.0, 0.0, W as f32, H as f32, BG);
        let (x0, right) = (44.0f32, W as f32 - 44.0);
        let cloud = self.tab == IMMICH;
        let shown: Vec<Photo> = if cloud { vec![] } else { self.shown().into_iter().cloned().collect() };
        let count = if cloud { self.cloud.count() } else { shown.len() };
        self.sel = self.sel.min(count.saturating_sub(1)); // (the library may have got smaller)
        let gy = 232.0f32;
        let cell = (((right - x0) - GAP * (COLS as f32 - 1.0)) / COLS as f32).floor();
        let pitch = cell + GAP;
        // whole rows kept in view (the next one peeks in below)
        let rows_fit = ((H as f32 - gy - 40.0) / pitch).floor().max(1.0) as usize;
        if cloud && count == 0 {
            let cx = W as f32 / 2.0;
            let (t, s) = if !crate::immich::set_up() {
                ("Your Immich photos".to_string(), "Add your server in Settings › Accounts")
            } else if let Some(e) = self.cloud.error() {
                (e, "A tries again")
            } else if self.cloud.loading() {
                ("Loading your photos…".to_string(), "")
            } else {
                ("No photos yet".to_string(), "Photos you add to Immich show here")
            };
            g.glyph("photo", cx, 430.0, 72.0, color::TEXT2);
            g.text(F::Semi, size::BODY, &t, cx, 520.0, color::WHITE, Align::Center);
            g.text(F::Med, size::CAPTION, s, cx, 560.0, color::TEXT2, Align::Center);
            self.cell_at = None;
        } else if shown.is_empty() && !cloud {
            let cx = W as f32 / 2.0;
            g.glyph("photo", cx, 430.0, 72.0, color::TEXT2);
            g.text(F::Semi, size::BODY, if self.tab == BIN { "The Bin is empty" } else { "No photos yet" }, cx, 520.0, color::WHITE, Align::Center);
            g.text(F::Med, size::CAPTION, if self.tab == BIN { "Photos you delete wait here until you empty it" } else { "Screenshots (a light button) and the SD card's Pictures folder show here" }, cx, 560.0, color::TEXT2, Align::Center);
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
            let on_screen = first * COLS..((first + rows_fit + 3) * COLS).min(count);
            if cloud {
                self.cloud.want(on_screen.clone());
            }
            for k in on_screen {
                let (r, c) = ((k / COLS) as f32, (k % COLS) as f32);
                let (x, y) = (x0 + c * pitch, (gy + r * pitch - shift).round());
                if y > H as f32 || y + cell < gy - pitch {
                    continue;
                }
                // its picture: None while it is on its way, Some(None) when there is none
                let asset = if cloud { self.cloud.at(k) } else { None };
                let far = asset.as_ref().and_then(|a| self.cloud.small(&a.id));
                let pic: Option<Option<&Pixmap>> = if cloud { far.as_ref().map(|p| p.as_deref()) } else { self.thumbs.get(&shown[k].path).map(|p| p.as_ref()) };
                match pic {
                    Some(Some(img)) => g.image(img, x, y, cell, cell, 10.0, 1.0),
                    Some(None) => {
                        g.pill(x, y, cell, cell, 10.0, color::BG);
                        g.glyph("photo", x + cell / 2.0, y + cell / 2.0, 40.0, color::TEXT3);
                    }
                    None => g.pill(x, y, cell, cell, 10.0, color::BG),
                }
                if !cloud && pic.is_none() && self.asked.insert(shown[k].path.clone()) {
                    let _ = self.work.send((shown[k].path.clone(), false));
                }
                if asset.is_some_and(|a| a.video) {
                    g.circle(x + cell - 26.0, y + cell - 26.0, 17.0, color::SCRIM);
                    g.play(x + cell - 25.0, y + cell - 26.0, 18.0, color::WHITE);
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
            _ if self.confirm.is_some() => format!("Press X again to delete all {} for good", shown.len()),
            (Some((n, _)), _) => n.clone(),
            _ if cloud && count > 0 => {
                let d = match (self.cloud.at(self.sel), self.cloud.month(self.sel)) {
                    (Some(_), _) => String::new(), // (its day is in the round)
                    (None, Some((y, m))) => format!("{} {y}", MON[(m.max(1) - 1).min(11)]),
                    _ => String::new(),
                };
                format!("{d}{}{} of {count}", if d.is_empty() { "" } else { " · " }, self.sel + 1)
            }
            (None, Some(_)) => format!("{} of {}", self.sel + 1, shown.len()),
            (None, None) => String::new(),
        };
        g.text(F::Med, size::CAPTION, &sub, x0 + tw + 24.0, 136.0, 0xa6ffffff, Align::Left);
        // the day of the photo in focus, at a glance
        if let Some(when) = if cloud { self.cloud.at(self.sel).map(|a| a.when) } else { shown.get(self.sel).map(|p| p.when) } {
            const D: f32 = 110.0; // (it ends above the tabs)
            day_round(g, right - D, 57.0, D, when);
        }
        // tabs: L1 / R1
        let mut tx = x0;
        for (i, t) in TABS.iter().enumerate() {
            let w = g.fonts.width(F::Semi, size::CAPTION, t) + 32.0;
            g.pill(tx, 170.0, w, 40.0, 20.0, if i == self.tab { color::WHITE } else { color::FILL2 });
            g.text(F::Semi, size::CAPTION, t, tx + w / 2.0, 198.0, if i == self.tab { color::BLACK } else { color::WHITE }, Align::Center);
            tx += w + 10.0;
        }
        g.text(F::Med, size::CAPTION, "L1 / R1", tx + 6.0, 197.0, 0x66ffffff, Align::Left);
        if cloud && count > 0 {
            hints_center(g, 44.0, &[("X", "Older year"), ("Y", "Newer")]);
        }
        if self.tab == BIN && !shown.is_empty() {
            hints_center(g, 44.0, &[("X", if self.confirm.is_some() { "Again: delete all" } else { "Empty Bin" })]);
        }
    }

    fn draw_view(&mut self, g: &mut Gfx) {
        let _keep = saranpod_ui::mode::as_is(); // a photo is shown on black in both modes
        g.rect(0.0, 0.0, W as f32, H as f32, BG);
        // opening: the photo grows from its place in the grid (0.28 s, eased)
        let z = self.zoom.and_then(|(t, c)| {
            let k = t.elapsed().as_secs_f32() / 0.28;
            (k < 1.0).then(|| (1.0 - (1.0 - k).powi(3), c))
        });
        let cloud = self.tab == IMMICH;
        let asset = if cloud { self.cloud.at(self.sel) } else { None };
        if let Some(a) = &asset {
            self.cloud.open_full(&a.id); // (its month may have arrived only now)
        } else if cloud {
            self.cloud.want(self.sel..self.sel + 1);
        }
        let shown: Vec<Photo> = match &asset {
            // (as a photo of the Brick's own, for what is written under it)
            Some(a) => vec![Photo { path: PathBuf::from(&a.id), tab: IMMICH, when: a.when, bytes: 0 }],
            None if cloud => {
                g.text(F::Med, size::BODY, "Loading…", W as f32 / 2.0, H as f32 / 2.0, color::TEXT2, Align::Center);
                return;
            }
            None => self.shown().into_iter().cloned().collect(),
        };
        let count = if cloud { self.cloud.count() } else { shown.len() };
        let Some(p) = shown.get(if cloud { 0 } else { self.sel }) else { return };
        let far = asset.as_ref().and_then(|a| self.cloud.full(&a.id).or_else(|| self.cloud.small(&a.id).flatten()));
        // the full picture, else the thumbnail while it loads; fitted whole on the screen
        let img = match &self.full {
            _ if cloud => far.as_deref(),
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
        let video = asset.as_ref().is_some_and(|a| a.video);
        if video {
            let (cx, cy) = (W as f32 / 2.0, H as f32 / 2.0);
            g.circle(cx, cy, 62.0, color::SCRIM);
            g.play(cx + 4.0, cy, 64.0, color::WHITE);
        } else if !self.chrome {
            return;
        }
        // what the buttons do, at the top between the time and the status icons
        let start = ("START", if crate::photo::has(&self.photo_id()) { "Off widget" } else { "To widget" });
        let keys: &[(&str, &str)] = if video { &[("A", "Play"), ("X", if self.confirm.is_some() { "Again" } else { "Delete" })] } else if cloud { &[start, ("Y", "Wallpaper"), ("X", if self.confirm.is_some() { "Again" } else { "Delete" })] } else { match (self.tab == BIN, self.confirm.is_some()) {
            (true, true) => &[("Y", "Put Back"), ("X", "Again")],
            (true, false) => &[("Y", "Put Back"), ("X", "Delete")],
            _ => &[start, ("Y", "Wallpaper"), ("X", "Delete")],
        } };
        hints_center(g, 44.0, keys);
        // date and place on a soft dark band at the bottom, like Photos
        g.vgradient(0.0, H as f32 - 170.0, W as f32, 170.0, 0x00000000, 0xcc000000);
        let name = match &asset {
            Some(_) => String::new(),
            None => p.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        };
        let place = ["", "", "Screenshots", "Pictures", "Wallpapers", "Deleted"][p.tab];
        const D: f32 = 118.0;
        day_round(g, 44.0, H as f32 - 30.0 - D, D, p.when);
        let tx = 44.0 + D + 24.0;
        g.text(F::Semi, size::BODY, &when_text(p.when), tx, H as f32 - 76.0, color::WHITE, Align::Left);
        let info = if cloud { format!("Immich · {} of {count}", self.sel + 1) } else { format!("{place} · {} of {count} · {:.1} MB", self.sel + 1, p.bytes as f32 / 1_048_576.0) };
        g.text(F::Med, size::CAPTION, &info, tx, H as f32 - 42.0, 0xb3ffffff, Align::Left);
        let nm = g.fit(F::Med, size::CAPTION, &name, 600.0);
        g.text(F::Med, size::CAPTION, &nm, tx, H as f32 - 112.0, color::ON_ART2, Align::Left);
        let ask = match (self.confirm.is_some(), cloud) {
            (false, _) => None,
            (true, true) => Some("Press X again to move it to Immich's trash"),
            (true, false) => Some("Press X again to delete this photo for good"),
        };
        if let Some(n) = ask.or(self.note.as_ref().map(|n| n.0.as_str())) {
            let w = g.fonts.width(F::Semi, size::CAPTION, n) + 48.0;
            g.solid(W as f32 / 2.0 - w / 2.0, 90.0, w, 48.0, 24.0, 0xe61c1c1e);
            g.text(F::Semi, size::CAPTION, n, W as f32 / 2.0, 122.0, color::WHITE, Align::Center);
        }
    }
}
