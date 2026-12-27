//! The wallpaper picker (Settings › Home Screen › Wallpaper): every picture in the SD
//! card's Wallpapers folder as a grid of thumbnails, the theme's own wallpaper first.
//! D-pad moves, A sets the wallpaper, B goes back.
use saranpod_ui::design::size;
use saranpod_ui::design::color;
use saranpod_ui::gfx::{self, Align, Gfx, F, W};
use saranpod_ui::widgets as wd;
use std::collections::HashMap;
use tiny_skia::Pixmap;

/// Saran's stock wallpapers (internal memory) and the user's own (the SD card).
pub const STOCK: &str = "/mnt/UDISK/saranpod/wallpapers";
pub const DIR: &str = "/mnt/SDCARD/Wallpapers";
const COLS: usize = 4;
const ROWS: usize = 3;
const TW: f32 = 196.0;
const TH: f32 = 147.0;
const GAP: f32 = 18.0;
const Y0: f32 = 150.0;

pub struct Picker {
    files: Vec<String>, // "" = the theme's wallpaper
    pub sel: usize,
    top: usize, // first row shown
    thumbs: HashMap<usize, Option<Pixmap>>,
}

/// Stock wallpapers, then the user's, each A–Z.
pub fn list() -> Vec<String> {
    let mut v = list_dir(STOCK);
    v.extend(list_dir(DIR));
    v
}

/// The pictures in one folder, A–Z.
fn list_dir(dir: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.path().display().to_string())
                .filter(|p| {
                    let l = p.to_lowercase();
                    !p.rsplit('/').next().unwrap_or("").starts_with('.') && (l.ends_with(".jpg") || l.ends_with(".jpeg") || l.ends_with(".png"))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_cached_key(|p| p.to_lowercase());
    v
}

/// Copy a chosen picture into internal memory and return that copy's path ("" stays "").
pub fn keep(path: &str) -> String {
    if path.is_empty() || path.starts_with(STOCK) {
        return path.to_string(); // stock ones are already in internal memory
    }
    let ext = path.rsplit('.').next().unwrap_or("jpg").to_lowercase();
    let dest = format!("{KEPT}.{ext}");
    for e in ["jpg", "jpeg", "png"] {
        let _ = std::fs::remove_file(format!("{KEPT}.{e}"));
    }
    let _ = std::fs::create_dir_all("/mnt/UDISK/saranpod");
    match std::fs::copy(path, &dest) {
        Ok(_) => {
            let _ = std::fs::write(format!("{KEPT}.name"), name(path));
            dest
        }
        Err(_) => path.to_string(),
    }
}

/// The internal copy of the chosen wallpaper (plus .name: the picture's own name).
const KEPT: &str = "/mnt/UDISK/saranpod/wallpaper";

/// A picture's name without folder and extension.
pub fn name(path: &str) -> String {
    if path.is_empty() {
        return "Theme".into();
    }
    // the kept copy is "wallpaper.<ext>" (not the stock "wallpapers/" folder beside it)
    if path.strip_prefix(KEPT).is_some_and(|rest| rest.starts_with('.') && !rest.contains('/')) {
        if let Ok(n) = std::fs::read_to_string(format!("{KEPT}.name")) {
            return n;
        }
    }
    let f = path.rsplit('/').next().unwrap_or(path);
    f.rsplit_once('.').map(|(s, _)| s).unwrap_or(f).to_string()
}

impl Picker {
    pub fn open(current: &str) -> Picker {
        let mut files = vec![String::new()];
        files.extend(list());
        // the setting holds the internal copy: match the picture by name
        let cur = if current.is_empty() { String::new() } else { name(current) };
        let sel = files.iter().position(|f| (f.is_empty() && cur.is_empty()) || (!f.is_empty() && name(f) == cur)).unwrap_or(0);
        let mut p = Picker { files, sel, top: 0, thumbs: HashMap::new() };
        p.follow();
        p
    }

    /// Thumbnails on screen still to load (Home keeps drawing until they are in).
    pub fn loading(&self) -> bool {
        (self.top * COLS..((self.top + ROWS) * COLS).min(self.files.len())).any(|i| i > 0 && !self.thumbs.contains_key(&i))
    }

    pub fn chosen(&self) -> String {
        self.files.get(self.sel).cloned().unwrap_or_default()
    }

    fn follow(&mut self) {
        let r = self.sel / COLS;
        if r < self.top {
            self.top = r;
        } else if r >= self.top + ROWS {
            self.top = r + 1 - ROWS;
        }
    }

    pub fn hat(&mut self, dx: i32, dy: i32) {
        let n = self.files.len() as i32;
        let s = (self.sel as i32 + dx + dy * COLS as i32).clamp(0, n - 1);
        self.sel = s as usize;
        self.follow();
    }

    pub fn draw(&mut self, g: &mut Gfx, sys: &saranpod_ui::sys::Sys, theme_wp: Option<&Pixmap>, current: &str) {
        g.fill(color::BLACK);
        wd::status(g, sys, 48.0, W as f32 - 48.0);
        g.text(F::Bold, size::TITLE3, "Wallpaper", 48.0, 104.0, color::WHITE, Align::Left);
        let stock = self.files.iter().filter(|f| f.starts_with(STOCK)).count();
        let card = self.files.len() - 1 - stock;
        g.text(F::Med, size::CAPTION, &format!("{stock} Saran · {card} on SD card"), wd::RAIL_EDGE, 104.0, 0x80ffffff, Align::Right);
        let x0 = (wd::RAIL_EDGE + 26.0 - (COLS as f32 * TW + (COLS as f32 - 1.0) * GAP)) / 2.0;
        // decode at most two new thumbnails a frame, so moving stays smooth
        let mut budget = 2;
        for i in self.top * COLS..((self.top + ROWS) * COLS).min(self.files.len()) {
            let k = i - self.top * COLS;
            let (x, y) = (x0 + (k % COLS) as f32 * (TW + GAP), Y0 + (k / COLS) as f32 * (TH + GAP + 8.0));
            let r = gfx::card_radius(TW, TH, 18.0);
            if i == self.sel {
                g.focus(x, y, TW, TH, r);
            }
            if i > 0 && !self.thumbs.contains_key(&i) && budget > 0 {
                budget -= 1;
                let px = std::fs::read(&self.files[i]).ok().and_then(|b| gfx::decode(&b, 256));
                self.thumbs.insert(i, px);
            }
            let img = if i == 0 { theme_wp } else { self.thumbs.get(&i).and_then(|p| p.as_ref()) };
            match img {
                Some(p) => g.image(p, x, y, TW, TH, r, 1.0),
                None => {
                    g.pill(x, y, TW, TH, r, 0x1fffffff);
                    g.glyph("photo", x + TW / 2.0, y + TH / 2.0, 40.0, 0x66ffffff);
                }
            }
            if i == 0 {
                g.pill(x + 10.0, y + TH - 40.0, 86.0, 30.0, 15.0, 0xb3000000);
                g.text(F::Semi, size::CAPTION, "Theme", x + 53.0, y + TH - 19.0, color::WHITE, Align::Center);
            }
            let in_use = if current.is_empty() { i == 0 } else { i > 0 && name(&self.files[i]) == name(current) };
            if in_use {
                // the one in use: a tick in the corner
                g.circle(x + TW - 22.0, y + 22.0, 14.0, color::WHITE);
                g.glyph("check", x + TW - 22.0, y + 22.0, 16.0, color::BLACK);
            }
        }
        let n = g.fit(F::Semi, size::CAPTION, &name(&self.chosen()), W as f32 - 360.0);
        g.text(F::Semi, size::CAPTION, &n, 48.0, 735.0, 0xccffffff, Align::Left);
        wd::rail_hints(g, &[], &[("B", "Back"), ("A", "Set")]);
    }
}
