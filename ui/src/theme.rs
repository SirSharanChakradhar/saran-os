//! Reads the theme on the SD card (the .userdata theme format):
//! accent colours from minuisettings.txt, wallpapers at `<folder>/.media/bg.png`
//! (root: /mnt/SDCARD/bg.png) and icons at `<parent>/.media/<name>.png`.
use crate::design::color;
use crate::gfx;
use std::collections::HashMap;
use tiny_skia::Pixmap;

pub const SD: &str = "/mnt/SDCARD";

/// A loaded picture, shared (handing it out copies a pointer, not the pixels; and the
/// scaled-picture cache knows it again by its address).
pub type Pic = std::sync::Arc<Pixmap>;

pub struct Theme {
    /// accent colour (ARGB); SaranPod red unless the user follows the card's theme
    pub accent: u32,
    pub theme_accent: Option<u32>,
    cache: HashMap<String, Option<Pic>>,
}

fn rgba_to_argb(v: &str) -> Option<u32> {
    let h = v.trim().trim_start_matches("0x").trim_start_matches("0X");
    let n = u32::from_str_radix(h, 16).ok()?;
    if h.len() == 8 { Some((n >> 8) | color::BLACK) } else { Some(n | color::BLACK) }
}

static ACCENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(gfx::RED);

/// The accent colour (Settings › Appearance), as last loaded: for anything that is on, chosen
/// or playing. Colours that mean something (green for charging, red for delete) are not it.
pub fn accent() -> u32 {
    ACCENT.load(std::sync::atomic::Ordering::Relaxed)
}

/// The same colour at full strength, for a glow: a deep one would look like a shadow.
pub fn accent_glow() -> u32 {
    let c = accent();
    let top = [(c >> 16) & 255, (c >> 8) & 255, c & 255].into_iter().max().unwrap_or(0).max(1);
    gfx::shade(c, (240.0 / top as f32).max(1.0))
}

/// The same colour light enough for text on something dark.
pub fn accent_on_dark() -> u32 {
    gfx::lighten(accent(), 130)
}

/// 0 not read yet, 1 heart, 2 star.
static LOVE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Loved songs are marked with a star instead of a heart (Music Settings).
pub fn love_star() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    if LOVE.load(Relaxed) == 0 {
        let star = std::fs::read_to_string(crate::conf::settings(crate::conf::LOVE)).is_ok_and(|t| t.trim() == "star");
        LOVE.store(1 + star as u8, Relaxed);
    }
    LOVE.load(Relaxed) == 2
}

pub fn set_love_star(star: bool) {
    let _ = std::fs::write(crate::conf::settings(crate::conf::LOVE), if star { "star" } else { "heart" });
    LOVE.store(1 + star as u8, std::sync::atomic::Ordering::Relaxed);
}

/// Accent colours to choose from in Settings: (key, name, ARGB). "theme" = the theme's own colour.
pub const ACCENTS: [(&str, &str, u32); 14] = [
    ("red", "SaranPod red", gfx::RED),
    ("blood", "Blood red", 0xff8a0303),
    ("pink", "Pink", 0xffff375f),
    ("orange", "Orange", color::ORANGE),
    ("yellow", "Yellow", color::YELLOW),
    ("green", "Green", color::GREEN),
    ("mint", "Mint", 0xff63e6e2),
    ("teal", "Teal", 0xff40c8e0),
    ("blue", "Blue", color::BLUE),
    ("indigo", "Indigo", 0xff5e5ce6),
    ("purple", "Purple", 0xffbf5af2),
    ("brown", "Brown", 0xffac8e68),
    ("graphite", "Graphite", color::GRAY),
    ("theme", "From theme", 0),
];

/// The accent key: the person's choice, else Saran's default (defaults/accent).
pub fn accent_choice() -> Option<String> {
    crate::conf::value(crate::conf::ACCENT).filter(|s| ACCENTS.iter().any(|a| a.0 == s))
}

pub fn set_accent_choice(key: &str) {
    let _ = crate::conf::write(crate::conf::ACCENT, key);
}

impl Theme {
    /// `follow_theme` is only used until an accent is chosen in Settings.
    pub fn load(follow_theme: bool) -> Theme {
        let txt = std::fs::read_to_string("/mnt/UDISK/userdata/shared/minuisettings.txt".to_string()).unwrap_or_default();
        let theme_accent = txt.lines().find_map(|l| l.strip_prefix("color1=")).and_then(rgba_to_argb);
        let key = accent_choice().unwrap_or_else(|| if follow_theme { "theme".into() } else { "red".into() });
        let accent = match ACCENTS.iter().find(|a| a.0 == key) {
            Some(&(_, _, c)) if c != 0 => c,
            _ => theme_accent.unwrap_or(gfx::RED),
        };
        // Noir is black and white: a soft grey stands in for any colour accent
        let accent = if gfx::noir() { 0xff7c7c80 } else { accent };
        ACCENT.store(accent, std::sync::atomic::Ordering::Relaxed);
        Theme { accent, theme_accent, cache: HashMap::new() }
    }

    fn load_png(&mut self, path: String, max: u32) -> Option<Pic> {
        if let Some(p) = self.cache.get(&path) {
            return p.clone();
        }
        let px = std::fs::read(&path).ok().and_then(|b| gfx::decode(&b, max)).map(std::sync::Arc::new);
        self.cache.insert(path, px.clone());
        px
    }

    /// Any PNG file (cached).
    pub fn file(&mut self, path: &str, max: u32) -> Option<Pic> {
        self.load_png(path.to_string(), max)
    }

    /// Icon for an item `name` that lives in folder `parent` (theme: parent/.media/name.png).
    pub fn icon(&mut self, parent: &str, name: &str) -> Option<Pic> {
        self.load_png(format!("{parent}/.media/{name}.png"), 600)
    }

    /// Wallpaper for a folder (theme: folder/.media/bg.png), root = /mnt/SDCARD/bg.png.
    pub fn wallpaper(&mut self, folder: Option<&str>) -> Option<Pic> {
        match folder {
            // the card's, else the copy kept in internal memory (boot.sh), so Home looks
            // the same with no SD card
            None => self.load_png(format!("{SD}/bg.png"), 1024).or_else(|| self.load_png("/mnt/UDISK/saranpod/bg.png".into(), 1024)),
            Some(f) => self.load_png(format!("{f}/.media/bg.png"), 1024),
        }
    }

    pub fn forget(&mut self) {
        self.cache.clear();
    }
}
