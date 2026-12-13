//! The wallpaper picker (Settings › Home Screen › Wallpaper): every picture in the SD
//! card's Wallpapers folder as a grid of thumbnails, the theme's own wallpaper first.
//! D-pad moves, A sets the wallpaper, B goes back.
use saranpod_ui::gfx::{self, Align, Gfx, F, W};
use saranpod_ui::widgets as wd;
use std::collections::HashMap;
use tiny_skia::Pixmap;

pub const DIR: &str = "/mnt/SDCARD/Wallpapers";
const COLS: usize = 4;
const ROWS: usize = 3;
const TW: f32 = 222.0;
const TH: f32 = 166.0;
const GAP: f32 = 18.0;
const Y0: f32 = 150.0;

pub struct Picker {
    files: Vec<String>, // "" = the theme's wallpaper
    pub sel: usize,
    top: usize, // first row shown
    thumbs: HashMap<usize, Option<Pixmap>>,
}

/// The pictures in the Wallpapers folder, A–Z.
pub fn list() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(DIR)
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

/// A picture's name without folder and extension.
pub fn name(path: &str) -> String {
    if path.is_empty() {
        return "Theme".into();
    }
    let f = path.rsplit('/').next().unwrap_or(path);
    f.rsplit_once('.').map(|(s, _)| s).unwrap_or(f).to_string()
}

impl Picker {
    pub fn open(current: &str) -> Picker {
        let mut files = vec![String::new()];
        files.extend(list());
        let sel = files.iter().position(|f| f == current).unwrap_or(0);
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
        g.fill(0xff000000);
        wd::status(g, sys, 48.0, W as f32 - 48.0);
        g.text(F::Bold, 34.0, "Wallpaper", 48.0, 104.0, 0xffffffff, Align::Left);
        g.text(F::Med, 19.0, &format!("{} pictures on the SD card", self.files.len() - 1), W as f32 - 48.0, 104.0, 0x80ffffff, Align::Right);
        let x0 = (W as f32 - (COLS as f32 * TW + (COLS as f32 - 1.0) * GAP)) / 2.0;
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
                g.text(F::Semi, 18.0, "Theme", x + 53.0, y + TH - 19.0, 0xffffffff, Align::Center);
            }
            if self.files[i] == current {
                // the one in use: a tick in the corner
                g.circle(x + TW - 22.0, y + 22.0, 14.0, 0xffffffff);
                g.glyph("check", x + TW - 22.0, y + 22.0, 16.0, 0xff000000);
            }
        }
        let n = g.fit(F::Semi, 22.0, &name(&self.chosen()), W as f32 - 360.0);
        g.text(F::Semi, 22.0, &n, 48.0, 735.0, 0xccffffff, Align::Left);
        wd::hints(g, &[], &[("B", "Back"), ("A", "Set")]);
    }
}
