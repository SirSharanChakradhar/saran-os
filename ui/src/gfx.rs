//! Drawing: tiny-skia shapes + fontdue text into one 1024x768 RGBA frame.
use crate::design::color;
use fontdue::{Font, FontSettings};
use std::collections::HashMap;
use tiny_skia::*;

pub const W: u32 = 1024;
pub const H: u32 = 768;
pub const RED: u32 = color::SARAN_RED;

pub fn col(argb: u32) -> Color {
    let argb = crate::mode::day(argb);
    Color::from_rgba8((argb >> 16) as u8, (argb >> 8) as u8, argb as u8, (argb >> 24) as u8)
}

/// Light mode: from this brightness on, what is behind text gets dark ink.
const DARK_INK_FROM: u32 = 112;

/// How much white is in a card's glass in light mode.
pub const DAY_GLASS: f32 = 0.62;
/// A card's glass in no mode: barely there.
pub const CLEAR_GLASS: u32 = 0x1fffffff;
/// Natural mode: dark ink from this brightness up.
const CLEAR_INK_FROM: u32 = 150;

pub fn paint(argb: u32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(col(argb));
    p.anti_alias = true;
    p
}

pub fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let n = shape().smooth;
    // circles and capsules (r is half the short side) stay truly round
    if n > 2.05 && r > 1.0 && r < w.min(h) / 2.0 - 0.001 {
        return squircle_path(x, y, w, h, r, n);
    }
    let mut pb = PathBuilder::new();
    // circular-ish corners via cubic beziers (k = 0.5523)
    let k = r * 0.5523;
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// A rounded rectangle whose corners are superellipses (|x|^n + |y|^n = r^n), like the
/// desktop's liquid-glass widgets: n = 2 is a circle, higher is smoother and squarer.
fn squircle_path(x: f32, y: f32, w: f32, h: f32, r: f32, n: f32) -> Option<Path> {
    const STEPS: usize = 12;
    let e = 2.0 / n;
    // one corner's points, from the end of the top edge round to the start of the side
    let pts: Vec<(f32, f32)> = (0..=STEPS)
        .map(|i| {
            let t = i as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
            (t.cos().max(0.0).powf(e), t.sin().max(0.0).powf(e))
        })
        .collect();
    let mut pb = PathBuilder::new();
    // corner centres: top-right, bottom-right, bottom-left, top-left; (sx, sy) flip the corner
    let corners = [(x + w - r, y + r, 1.0, -1.0), (x + w - r, y + h - r, 1.0, 1.0), (x + r, y + h - r, -1.0, 1.0), (x + r, y + r, -1.0, -1.0)];
    let mut first = true;
    for (k, &(cx, cy, sx, sy)) in corners.iter().enumerate() {
        // walk each corner clockwise: top-right goes from the top (sin=1) to the side (cos=1)
        let it: Box<dyn Iterator<Item = &(f32, f32)>> = if k % 2 == 0 { Box::new(pts.iter().rev()) } else { Box::new(pts.iter()) };
        for &(c, s_) in it {
            let px = cx + sx * c * r;
            let py = cy + sy * s_ * r;
            if first {
                pb.move_to(px, py);
                first = false;
            } else {
                pb.line_to(px, py);
            }
        }
    }
    pb.close();
    pb.finish()
}

// ---------------------------------------------------------------- shape and liquid glass

/// Settings > Appearance > Shape (every look) and Liquid glass (the Liquid look). Each is
/// stored as a slider step; `Shape` holds them turned into real units.
#[derive(Clone, Copy)]
pub struct Shape {
    pub radius: f32,    // corner radius of cards, px
    pub smooth: f32,    // superellipse exponent: 2 = circular corners
    pub tint: f32,      // 0..1 darkening of the glass
    pub edge: f32,      // width of the bending band at the rim, px
    pub bend: f32,      // refraction strength (the desktop's refract-scale)
    pub fringe: f32,    // colour fringing 0..1
    pub shine: f32,     // edge highlight 0..1
    pub blur: i32,      // blur of what is behind, px
}

/// (key, label, min, max, default step). Defaults are the desktop widgets' own settings.
pub const SHAPE_KEYS: [(&str, &str, i32, i32, i32); 8] = [
    ("radius", "Corners", 0, 20, 12),
    ("smooth", "Smoothness", 4, 20, 15),
    ("tint", "Tint", 0, 20, 0),
    ("edge", "Edge", 0, 20, 7),
    ("bend", "Refraction", 0, 20, 20),
    ("fringe", "Colour fringe", 0, 20, 20),
    ("shine", "Highlight", 0, 20, 20),
    ("blur", "Blur", 0, 10, 0),
];

static SHAPE_STEPS: std::sync::Mutex<Option<[i32; 8]>> = std::sync::Mutex::new(None);

fn shape_file() -> String {
    crate::conf::settings(crate::conf::SHAPE)
}

/// The stored step of each SHAPE_KEYS entry.
pub fn shape_steps() -> [i32; 8] {
    let mut g = SHAPE_STEPS.lock().unwrap();
    *g.get_or_insert_with(|| {
        // Saran's defaults (defaults/shape), then the person's (the last line of a key wins)
        let txt = crate::conf::layered(crate::conf::SHAPE);
        let mut v = SHAPE_KEYS.map(|k| k.4);
        for l in txt.lines() {
            if let Some((k, val)) = l.split_once('=') {
                if let (Some(i), Ok(n)) = (SHAPE_KEYS.iter().position(|s| s.0 == k.trim()), val.trim().parse::<i32>()) {
                    v[i] = n.clamp(SHAPE_KEYS[i].2, SHAPE_KEYS[i].3);
                }
            }
        }
        v
    })
}

/// Move one setting by `d` steps and save.
pub fn shape_step(key: &str, d: i32) {
    let Some(i) = SHAPE_KEYS.iter().position(|s| s.0 == key) else { return };
    let mut v = shape_steps();
    v[i] = (v[i] + d).clamp(SHAPE_KEYS[i].2, SHAPE_KEYS[i].3);
    *SHAPE_STEPS.lock().unwrap() = Some(v);
    let txt: String = SHAPE_KEYS.iter().zip(v.iter()).map(|(k, n)| format!("{}={n}\n", k.0)).collect();
    let _ = crate::conf::write(crate::conf::SHAPE, &txt);
}

/// Put every shape and glass setting back to Saran's defaults (read again from defaults/).
pub fn shape_reset() {
    let _ = std::fs::remove_file(shape_file());
    *SHAPE_STEPS.lock().unwrap() = None;
}

/// How a step is shown in Settings.
pub fn shape_label(key: &str, step: i32) -> String {
    match key {
        "radius" => format!("{} px", step * 10),
        "smooth" => format!("{:.1}", step as f32 / 2.0),
        "edge" => format!("{} px", step * 2),
        "blur" if step == 0 => "Off".into(),
        "blur" => format!("{step} px"),
        "bend" => format!("{}%", step * 15),
        _ => format!("{}%", step * 5),
    }
}

pub fn shape() -> Shape {
    let v = shape_steps();
    Shape {
        radius: v[0] as f32 * 10.0,
        smooth: v[1] as f32 / 2.0,
        tint: v[2] as f32 * 0.05,
        edge: v[3] as f32 * 2.0,
        bend: v[4] as f32 * 15.0,
        fringe: v[5] as f32 * 0.05,
        shine: v[6] as f32 * 0.05,
        blur: v[7],
    }
}

/// The corner radius a card gets: the Shape setting, unless the card is meant to be round
/// (a circle or a capsule keeps its own).
pub fn card_radius(w: f32, h: f32, r: f32) -> f32 {
    crate::design::radius(w, h, r)
}

/// The desktop glass shader's squircle: (signed distance, outward normal) of point (px, py)
/// from the centre of a w x h shape.
fn sq_sdf(px: f32, py: f32, bx: f32, by: f32, r: f32, n: f32) -> (f32, f32, f32) {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let (d, mut nx, mut ny);
    if qx <= 0.0 && qy <= 0.0 {
        d = qx.max(qy) - r;
        if qx >= qy { nx = 1.0; ny = 0.0 } else { nx = 0.0; ny = 1.0 }
    } else if qx <= 0.0 {
        d = qy - r;
        nx = 0.0;
        ny = 1.0;
    } else if qy <= 0.0 {
        d = qx - r;
        nx = 1.0;
        ny = 0.0;
    } else {
        let arc = (qx.powf(n) + qy.powf(n)).powf(1.0 / n);
        let gx = (qx / arc).powf(n - 1.0);
        let gy = (qy / arc).powf(n - 1.0);
        let gl = (gx * gx + gy * gy).sqrt().max(1e-3);
        d = (arc - r) / gl;
        nx = gx / gl;
        ny = gy / gl;
    }
    if px < 0.0 { nx = -nx }
    if py < 0.0 { ny = -ny }
    (d, nx, ny)
}

pub struct Fonts {
    pub bold: Font,
    pub semi: Font,
    pub med: Font,
    cache: HashMap<(u8, char, u32), (fontdue::Metrics, Vec<u8>)>,
    file: Vec<u8>,                     // the medium weight's file, for
    fine: std::cell::OnceCell<Font>, // the same with finer curves: figures that fill the screen
    dir: String,
    /// script fallbacks (Noto), loaded the first time a title needs them
    fallback: Vec<(u32, u32, &'static str, std::cell::OnceCell<Option<(Font, Font)>>)>,
}

/// Unicode ranges SF Pro doesn't cover → Noto font file prefix in res/fonts/fallback.
const FALLBACK: &[(u32, u32, &str)] = &[
    (0x0E00, 0x0E7F, "thai"),
    (0x0E80, 0x0EFF, "lao"),
    (0x1780, 0x17FF, "khmer"),
    (0x1000, 0x109F, "myanmar"),
    (0x0900, 0x097F, "devanagari"),
    (0x0B80, 0x0BFF, "tamil"),
    (0x0C00, 0x0C7F, "telugu"),
    (0x0C80, 0x0CFF, "kannada"),
    (0x1F000, 0x1FAFF, "emoji"),
    (0x2190, 0x2193, "../default/semibold"), // ← ↑ → ↓: many fonts lack them, Saran's own has them
    (0x2190, 0x21FF, "emoji"), // other arrows
    (0x25A0, 0x25FF, "emoji"), // ▶ ◀ ▲ ▼ and other shapes
    (0x2600, 0x27BF, "emoji"),
    (0x0000, 0x2FFF, "latin"),
];

#[derive(Clone, Copy)]
pub enum F {
    Bold,
    Semi,
    Med,
}

/// Font families to choose from in Settings: (folder under the fonts dir, name). "sf" = the fonts dir itself.
pub const FONT_FAMILIES: [(&str, &str); 29] = [
    ("sf", "SF Pro"),
    ("duo", "Outfit + Figtree"),
    ("figtree", "Figtree"),
    ("inter", "Inter"),
    ("jakarta", "Plus Jakarta Sans"),
    ("poppins", "Poppins"),
    ("manrope", "Manrope"),
    ("outfit", "Outfit"),
    ("dm-sans", "DM Sans"),
    ("nunito", "Nunito"),
    ("montserrat", "Montserrat"),
    ("lexend", "Lexend"),
    ("space-grotesk", "Space Grotesk"),
    ("sora", "Sora"),
    ("urbanist", "Urbanist"),
    ("rubik", "Rubik"),
    ("work-sans", "Work Sans"),
    ("quicksand", "Quicksand"),
    // from the Fontleroy pak's set (static weights from Google Fonts)
    ("atkinson-hyperlegible", "Atkinson Hyperlegible"),
    ("cabin", "Cabin"),
    ("exo-2", "Exo 2"),
    ("varela-round", "Varela Round"),
    ("rajdhani", "Rajdhani"),
    ("orbitron", "Orbitron"),
    ("jetbrains-mono", "JetBrains Mono"),
    ("space-mono", "Space Mono"),
    ("pixelify-sans", "Pixelify Sans"),
    ("press-start-2p", "Press Start 2P"),
    ("balsamiq-sans", "Balsamiq Sans"),
];


/// The families that are really there (Settings lists only these): each in its folder under
/// the fonts dir; SF Pro only when someone put its files in the fonts dir itself (Saran
/// can't ship it).
pub fn font_families() -> Vec<(&'static str, &'static str)> {
    let dir = std::env::var("SARANPOD_FONTS").unwrap_or_else(|_| "res/fonts".into());
    let has = |d: &str| ["otf", "ttf"].iter().any(|e| std::path::Path::new(&format!("{d}/bold.{e}")).exists());
    FONT_FAMILIES.iter().copied().filter(|f| if f.0 == "sf" { has(&dir) } else { has(&format!("{dir}/{}", f.0)) }).collect()
}

/// The family in use, as a key of font_families(): the chosen one when it's there, else
/// Figtree, the font Saran falls back to.
pub fn font_in_use() -> String {
    let fam = font_choice();
    let have = font_families();
    if have.iter().any(|f| f.0 == fam) { fam } else { "figtree".into() }
}

/// The chosen font family (a FONT_FAMILIES key).
pub fn font_choice() -> String {
    // the person's, else Saran's default (defaults/font); "sf" keeps SF Pro first when it's there
    crate::conf::value(crate::conf::FONT).unwrap_or_else(|| "sf".into())
}

pub fn set_font_choice(key: &str) {
    let _ = crate::conf::write(crate::conf::FONT, key);
}

// ---------------------------------------------------------------- look

/// Saran's looks: "glass" (frosted, colourful) or "noir" (black and white: near-black
/// cards with a thin bright rim, like light catching the edge).
pub const LOOKS: [(&str, &str); 4] = [("glass", "Glass"), ("noir", "Noir"), ("liquid", "Liquid · Clear"), ("tinted", "Liquid · Tinted")];
static NOIR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Liquid: clear glass over the wallpaper that bends it at the rim (a port of the desktop's
/// liquid-glass widgets).
static LIQUID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Liquid glass, tinted: the rust-glass material (github.com/MasterKPG/rust-glass, MIT/Apache):
/// the backdrop is blurred, enriched and mapped into a dark range so text on it reads well.
static TINTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Liquid glass is the tinted kind.
pub fn tinted() -> bool {
    noir();
    TINTED.load(std::sync::atomic::Ordering::Relaxed)
}
static NOIR_READ: std::sync::Once = std::sync::Once::new();


/// The chosen look's key.
pub fn look() -> &'static str {
    if noir() { "noir" } else if tinted() { "tinted" } else if liquid() { "liquid" } else { "glass" }
}

pub fn liquid() -> bool {
    noir();
    LIQUID.load(std::sync::atomic::Ordering::Relaxed)
}

/// Noir is on (read from disk once, then kept in memory).
pub fn noir() -> bool {
    NOIR_READ.call_once(|| {
        let l = crate::conf::value(crate::conf::LOOK).unwrap_or_default();
        NOIR.store(l.trim() == "noir", std::sync::atomic::Ordering::Relaxed);
        LIQUID.store(l.trim() == "liquid" || l.trim() == "tinted", std::sync::atomic::Ordering::Relaxed);
        TINTED.store(l.trim() == "tinted", std::sync::atomic::Ordering::Relaxed);
    });
    NOIR.load(std::sync::atomic::Ordering::Relaxed)
}

// ---------------------------------------------------------------- text size

/// Settings > Display > Text size: (name, scale). Big display text (over 60 px, like
/// the big clock) is already sized to its card and keeps its size.
pub const TEXT_SIZES: [(&str, f32); 4] = [("Small", 0.9), ("Default", 1.0), ("Large", 1.12), ("Larger", 1.25)];
static TEXT_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);


/// The chosen text size, as an index into TEXT_SIZES.
pub fn text_size() -> usize {
    let s = text_scale_raw();
    TEXT_SIZES.iter().position(|t| (t.1 - s).abs() < 0.001).unwrap_or(1)
}

pub fn set_text_size(i: usize) {
    let scale = TEXT_SIZES.get(i).map(|t| t.1).unwrap_or(1.0);
    let _ = crate::conf::write(crate::conf::TEXT_SIZE, &format!("{scale}"));
    TEXT_SCALE.store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

fn text_scale_raw() -> f32 {
    let b = TEXT_SCALE.load(std::sync::atomic::Ordering::Relaxed);
    if b != 0 {
        return f32::from_bits(b);
    }
    let v = crate::conf::value(crate::conf::TEXT_SIZE).and_then(|t| t.parse::<f32>().ok()).filter(|v| (0.5..2.0).contains(v)).unwrap_or(1.0);
    TEXT_SCALE.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
    v
}

/// The size text is really drawn at.
pub fn scaled(size: f32) -> f32 {
    if size > 60.0 { size } else { size * text_scale_raw() }
}

pub fn set_look(key: &str) {
    noir();
    let _ = crate::conf::write(crate::conf::LOOK, key);
    NOIR.store(key == "noir", std::sync::atomic::Ordering::Relaxed);
    LIQUID.store(key == "liquid" || key == "tinted", std::sync::atomic::Ordering::Relaxed);
    TINTED.store(key == "tinted", std::sync::atomic::Ordering::Relaxed);
}

impl Fonts {
    /// Fonts from `dir` (bold/semibold/medium.otf), or from the chosen family's folder inside it.
    /// Script fallbacks always come from `dir`/fallback.
    pub fn load(dir: &str) -> Fonts {
        let fam = font_choice();
        let has = |d: &str| ["otf", "ttf"].iter().any(|e| std::path::Path::new(&format!("{d}/bold.{e}")).exists());
        let fam_dir = format!("{dir}/{fam}");
        // the chosen family; else the fonts folder itself (SF Pro, if you added it); else the
        // open font Saran ships (Figtree, in default/), so it always starts
        let main = if fam != "sf" && has(&fam_dir) {
            fam_dir
        } else if has(dir) {
            dir.to_string()
        } else {
            ["default", "figtree", "inter"].iter().map(|f| format!("{dir}/{f}")).find(|d| has(d)).unwrap_or_else(|| dir.to_string())
        };
        let read = |n: &str| {
            let stem = n.trim_end_matches(".otf");
            std::fs::read(format!("{main}/{stem}.otf"))
                .or_else(|_| std::fs::read(format!("{main}/{stem}.ttf")))
                .or_else(|_| std::fs::read(format!("{dir}/{stem}.otf")))
                .or_else(|_| std::fs::read(format!("{dir}/default/{stem}.otf")))
                .unwrap_or_else(|_| panic!("font {n}"))
        };
        let ld = |n: &str| Font::from_bytes(read(n), FontSettings::default()).expect("font");
        let fallback = FALLBACK.iter().map(|&(a, b, n)| (a, b, n, std::cell::OnceCell::new())).collect();
        Fonts { bold: ld("bold.otf"), semi: ld("semibold.otf"), med: ld("medium.otf"), cache: HashMap::new(), file: read("medium.otf"), fine: Default::default(), dir: dir.to_string(), fallback }
    }
    fn fine(&self) -> &Font {
        self.fine.get_or_init(|| Font::from_bytes(self.file.as_slice(), FontSettings { scale: crate::design::size::NUMERAL, ..Default::default() }).expect("font"))
    }
    fn primary(&self, f: F) -> &Font {
        match f {
            F::Bold => &self.bold,
            F::Semi => &self.semi,
            F::Med => &self.med,
        }
    }
    /// The font that has a glyph for `c`: SF Pro, else a Noto fallback for its script.
    fn font_for(&self, f: F, c: char) -> &Font {
        let p = self.primary(f);
        if c.is_whitespace() || p.lookup_glyph_index(c) != 0 {
            return p;
        }
        let u = c as u32;
        for (a, b, name, cell) in &self.fallback {
            if u < *a || u > *b {
                continue;
            }
            let pair = cell.get_or_init(|| {
                let ld = |w: &str| {
                    let one = format!("{}/fallback/{name}", self.dir);
                    let bytes = std::fs::read(format!("{one}-{w}.ttf")).or_else(|_| std::fs::read(format!("{one}.otf"))).ok()?;
                    Font::from_bytes(bytes, FontSettings::default()).ok()
                };
                // one weight only (emoji): it serves both
                let reg = ld("regular")?;
                let bold = ld("bold").or_else(|| ld("regular"))?;
                Some((reg, bold))
            });
            if let Some((reg, bold)) = pair {
                let font = if matches!(f, F::Med) { reg } else { bold };
                if font.lookup_glyph_index(c) != 0 {
                    return font;
                }
            }
        }
        p
    }
    pub fn width(&self, f: F, size: f32, s: &str) -> f32 {
        let size = scaled(size);
        s.chars().map(|c| self.font_for(f, c).metrics(c, size).advance_width).sum()
    }
    /// Truncate with an ellipsis to fit `w`.
    pub fn fit(&self, f: F, size: f32, s: &str, w: f32) -> String {
        if self.width(f, size, s) <= w {
            return s.to_string();
        }
        let k = scaled(size);
        let ell = self.primary(f).metrics('…', k).advance_width;
        let mut acc = 0.0;
        let mut out = String::new();
        for c in s.chars() {
            let a = self.font_for(f, c).metrics(c, k).advance_width;
            if acc + a + ell > w {
                break;
            }
            acc += a;
            out.push(c);
        }
        out.trim_end().to_string() + "…"
    }
}

static MARQUEE_LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MARQUEE_START: std::sync::Mutex<Option<std::collections::HashMap<String, std::time::Instant>>> = std::sync::Mutex::new(None);

/// Glass-card counters for frame timing: reused, worked out, and the time in them (µs).
pub static LENS_HIT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static LENS_MISS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static LENS_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub struct Gfx {
    pub px: Pixmap,
    pub fonts: Fonts,
    /// Pictures already scaled (and rounded) to the size they are drawn at, so a frame
    /// copies them instead of resampling the full image every time.
    scaled: std::collections::HashMap<(u64, u32, u32, u32), (Pixmap, u64)>,
    tick: u64, // use counter for the cache: least recently used goes first
    seen: std::collections::HashSet<(u64, u32, u32, u32)>, // layers asked for once so far
    /// Finished liquid-glass cards: what was behind (a hash of every pixel) and the box
    /// give the same pixels again, so they are copied instead of worked out per pixel.
    lens: Vec<(u64, Vec<u8>, Vec<u8>)>, // (key, the box's pixels after, which ones it drew)
    frost: Option<(u64, Pixmap)>, // the last frosted screen and what it was made from
    /// The screen behind was not drawn this frame: frost_behind reuses the last frosted copy.
    pub frost_keep: bool,
    /// The box in focus as last drawn, and the wallpaper layer last put down: moving between
    /// screens starts from these.
    pub focus_at: Option<(f32, f32, f32, f32)>,
    layer: Option<(u64, u32, u32, u32)>,
}

/// Memory the scaled-picture cache may use (bytes).
const CACHE_BYTES: usize = 24 << 20;

/// A fingerprint of a picture: its size and a few of its pixels, so a cached copy is
/// never mistaken for a different picture that happens to reuse the same memory.
fn fingerprint(img: &Pixmap) -> u64 {
    let d = img.data();
    let mut h: u64 = (img.width() as u64) << 32 | img.height() as u64;
    h ^= d.as_ptr() as u64;
    let n = d.len().max(1);
    for k in 0..24 {
        let i = (k * 2654435761usize) % n;
        h = h.wrapping_mul(0x100000001b3) ^ d[i] as u64;
    }
    h
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Gfx {
    /// Move the whole frame by (dx, dy) pixels, black where it left. StandBy moves a few
    /// pixels every minute so nothing sits on the same pixels for hours (screen ghosting).
    pub fn shift(&mut self, dx: i32, dy: i32) {
        let (w, h) = (self.px.width() as i32, self.px.height() as i32);
        if dx == 0 && dy == 0 || dx.abs() >= w || dy.abs() >= h {
            return;
        }
        let src = self.px.data().to_vec();
        let out = self.px.data_mut();
        out.fill(0);
        for i in out.chunks_exact_mut(4) {
            i[3] = 255;
        }
        for y in 0..h {
            let sy = y - dy;
            if sy < 0 || sy >= h {
                continue;
            }
            let (x0, x1) = (dx.max(0), (w + dx).min(w));
            let d = ((y * w + x0) * 4) as usize;
            let sidx = ((sy * w + x0 - dx) * 4) as usize;
            let n = ((x1 - x0) * 4) as usize;
            out[d..d + n].copy_from_slice(&src[sidx..sidx + n]);
        }
    }
}

impl Gfx {
    pub fn new(fonts: Fonts) -> Gfx {
        Gfx { px: Pixmap::new(W, H).unwrap(), fonts, scaled: std::collections::HashMap::new(), tick: 0, seen: std::collections::HashSet::new(), lens: Vec::new(), frost: None, frost_keep: false, focus_at: None, layer: None }
    }

    pub fn fill(&mut self, argb: u32) {
        self.px.fill(col(argb));
    }

    pub fn pill(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, argb: u32) {
        if let Some(p) = rrect(x, y, w, h, r) {
            self.px.fill_path(&p, &paint(argb), FillRule::Winding, Transform::identity(), None);
        }
    }

    /// A panel that covers what is behind it in every mode: a keyboard, a menu, a label.
    /// (Natural mode makes a dark card drawn with `pill` clear glass.)
    pub fn solid(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, argb: u32) {
        let _keep = crate::mode::clear().then(crate::mode::as_is);
        self.pill(x, y, w, h, r, argb);
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, argb: u32) {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
            self.px.fill_path(&p, &paint(argb), FillRule::Winding, Transform::identity(), None);
        }
    }

    /// A circle outline.
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, argb: u32) {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
            self.px.stroke_path(&p, &paint(argb), &Stroke { width, ..Default::default() }, Transform::identity(), None);
        }
    }

    pub fn shadow(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, a: f32) {
        // light mode: a hint of one, or it reads as a dark glow round a white card
        let a = if crate::mode::light() && !crate::mode::kept() { a * 0.2 } else { a };
        let _keep = crate::mode::as_is();
        for i in 1..=3 {
            let i = i as f32;
            self.pill(x - 2.0 * i, y + 4.0 * i, w + 4.0 * i, h + 4.0 * i, r + 3.0 * i, (((16.0 * a) as u32) << 24) & color::BLACK);
        }
    }

    /// iOS 27 "Liquid Glass" panel over an already blurred backdrop.
    pub fn glass(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        crate::design::glass(self, x, y, w, h, r, crate::design::NONE);
    }

    /// The Look's own glass, for design::glass (call that, not this).
    pub(crate) fn look_glass(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        if noir() {
            return self.noir_card(x, y, w, h, r);
        }
        if liquid() {
            return self.liquid(x, y, w, h, r); // reads what is under it: not cached
        }
        self.layered(1, x, y, w, h, r, 20.0, Self::glass_raw);
    }

    /// Natural mode: what a pane of clear glass needs so that everything on it reads in ONE ink:
    /// nothing over a dark picture, a light smoke over a mixed one, milk over a bright one.
    pub(crate) fn clear_body(&self, x: f32, y: f32, w: f32, h: f32) -> u32 {
        match self.seen(x, y, w, h) {
            Some((l, _)) if l > CLEAR_INK_FROM => 0x80ffffff,
            Some((l, _)) if l >= 30 => 0x73000000,
            _ => CLEAR_GLASS,
        }
    }

    fn glass_raw(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let body = if crate::mode::clear() {
            self.clear_body(x, y, w, h)
        } else if crate::mode::light() && !crate::mode::kept() {
            (((DAY_GLASS * 255.0) as u32) << 24) | color::RGB
        } else {
            0x78161619
        };
        let _keep = crate::mode::as_is(); // (its sheen and rim are light in both modes)
        self.shadow(x, y, w, h, r, 1.0);
        let Some(path) = rrect(x, y, w, h, r) else { return };
        self.px.fill_path(&path, &paint(body), FillRule::Winding, Transform::identity(), None);
        // top sheen
        if let Some(sh) = LinearGradient::new(
            Point::from_xy(0.0, y),
            Point::from_xy(0.0, y + h),
            vec![GradientStop::new(0.0, col(0x1effffff)), GradientStop::new(0.35, col(0x05ffffff)), GradientStop::new(1.0, col(0x00ffffff))],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let mut p = Paint::default();
            p.shader = sh;
            p.anti_alias = true;
            self.px.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
        // specular rim, bright at the top-left
        if let (Some(rim), Some(rp)) = (
            LinearGradient::new(
                Point::from_xy(x, y),
                Point::from_xy(x + w, y + h),
                vec![GradientStop::new(0.0, col(0x80ffffff)), GradientStop::new(0.45, col(0x1fffffff)), GradientStop::new(1.0, col(0x40ffffff))],
                SpreadMode::Pad,
                Transform::identity(),
            ),
            rrect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, r - 1.0),
        ) {
            let mut p = Paint::default();
            p.shader = rim;
            p.anti_alias = true;
            self.px.stroke_path(&rp, &p, &Stroke { width: 2.0, ..Default::default() }, Transform::identity(), None);
        }
    }

    /// A Noir card: near-black, a faint lift at the top, and a thin rim that is bright at
    /// the top-left and fades around the card.
    pub fn noir_card(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let r = card_radius(w, h, r);
        self.layered(2, x, y, w, h, r, 4.0, Self::noir_raw);
    }

    fn noir_raw(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let Some(path) = rrect(x, y, w, h, r) else { return };
        self.px.fill_path(&path, &paint(0xeb070708), FillRule::Winding, Transform::identity(), None);
        if let Some(sh) = LinearGradient::new(
            Point::from_xy(0.0, y),
            Point::from_xy(0.0, y + h.min(220.0)),
            vec![GradientStop::new(0.0, col(0x0dffffff)), GradientStop::new(1.0, col(0x00ffffff))],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let mut p = Paint::default();
            p.shader = sh;
            p.anti_alias = true;
            self.px.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
        if let (Some(rim), Some(rp)) = (
            LinearGradient::new(
                Point::from_xy(x, y),
                Point::from_xy(x + w * 0.6, y + h),
                vec![
                    GradientStop::new(0.0, col(0xb3ffffff)),
                    GradientStop::new(0.25, col(0x40ffffff)),
                    GradientStop::new(0.6, col(0x14ffffff)),
                    GradientStop::new(1.0, col(color::TEXT4)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ),
            rrect(x + 0.75, y + 0.75, w - 1.5, h - 1.5, r - 0.75),
        ) {
            let mut p = Paint::default();
            p.shader = rim;
            p.anti_alias = true;
            self.px.stroke_path(&rp, &p, &Stroke { width: 1.5, ..Default::default() }, Transform::identity(), None);
        }
    }

    /// A Liquid card: what is already drawn behind it, seen through clear glass that bends
    /// it at the rim (Snell's law across a dome-shaped edge band), splits the colours a
    /// little there, and catches the light on its edge and at two opposite corners. The
    /// same maths as the desktop's liquidglass shader, done on the CPU.
    /// Liquid glass, remembered: the card and its shadow over the same pixels as before
    /// come out the same, so the pixels they changed then are copied back.
    pub fn liquid(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let t0 = std::time::Instant::now();
        self.liquid_cached(x, y, w, h, r);
        LENS_US.fetch_add(t0.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    }

    fn liquid_cached(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        // the box the card and its shadow touch
        let bx = ((x - 8.0).floor(), (y - 2.0).floor(), (x + w + 8.0).ceil(), (y + h + 26.0).ceil());
        let mut params = vec![1, x.to_bits(), y.to_bits(), w.to_bits(), h.to_bits(), r.to_bits(), tinted() as u32 | crate::mode::key() << 1];
        params.extend(shape_steps().iter().map(|&s| s as u32));
        self.remembered(&params, bx, |g| g.liquid_raw(x, y, w, h, r));
    }

    /// Draw something that depends on what is under it (glass), remembered: the same
    /// drawing (`params`) over the same pixels in its box comes out the same, so the pixels
    /// it changed last time are copied back instead of worked out again.
    fn remembered(&mut self, params: &[u32], bx: (f32, f32, f32, f32), draw: impl FnOnce(&mut Gfx)) {
        let (x0, y0) = (bx.0.max(0.0) as usize, bx.1.max(0.0) as usize);
        let (x1, y1) = ((bx.2 as i64).clamp(0, W as i64) as usize, (bx.3 as i64).clamp(0, H as i64) as usize);
        if x1 <= x0 + 1 || y1 <= y0 + 1 {
            return draw(self);
        }
        let (rw, rh) = (x1 - x0, y1 - y0);
        let grab = |px: &Pixmap| {
            let s = px.data();
            let mut v = vec![0u8; rw * rh * 4];
            for row in 0..rh {
                let a = ((y0 + row) * W as usize + x0) * 4;
                v[row * rw * 4..(row + 1) * rw * 4].copy_from_slice(&s[a..a + rw * 4]);
            }
            v
        };
        let before = grab(&self.px);
        let mut key: u64 = 0xcbf29ce484222325;
        for &v in params.iter().chain([x0 as u32, y0 as u32, rw as u32, rh as u32].iter()) {
            key = (key ^ v as u64).wrapping_mul(0x100000001b3);
        }
        for c in before.chunks_exact(8) {
            key = (key ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(0x100000001b3);
        }
        if let Some(i) = self.lens.iter().position(|e| e.0 == key) {
            let e = self.lens.remove(i);
            let out = self.px.data_mut();
            for row in 0..rh {
                let a = ((y0 + row) * W as usize + x0) * 4;
                for colm in 0..rw {
                    let k = row * rw + colm;
                    if e.2[k] != 0 {
                        out[a + colm * 4..a + colm * 4 + 4].copy_from_slice(&e.1[k * 4..k * 4 + 4]);
                    }
                }
            }
            self.lens.push(e); // most recently used last
            LENS_HIT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return;
        }
        LENS_MISS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        draw(self);
        let after = grab(&self.px);
        let changed: Vec<u8> = before.chunks_exact(4).zip(after.chunks_exact(4)).map(|(a, b)| (a != b) as u8).collect();
        // a few screens' worth (Home, the App Library, Settings…): about 20 MB at most
        if self.lens.len() >= 40 || self.lens.iter().map(|e| e.1.len()).sum::<usize>() > 20 << 20 {
            self.lens.remove(0);
        }
        self.lens.push((key, after, changed));
    }

    fn liquid_raw(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let day = crate::mode::light() && !crate::mode::kept();
        let mut sh = shape();
        let clear = crate::mode::clear();
        if clear {
            sh.tint = 0.0; // no mode: only the glass itself
        }
        // …and the smoke or milk its text needs: (how much, towards what)
        let body = if clear { self.clear_body(x, y, w, h) } else { 0 };
        let (fog, fog_to) = if body >> 24 > 0x40 { ((body >> 24) as f32 / 255.0, (body & 255) as f32 / 255.0) } else { (0.0, 0.0) };
        let tint = tinted();
        let blur_r = if tint { sh.blur.max(6) } else { sh.blur };
        self.shadow(x, y, w, h, r, 0.6);
        let (x0, y0) = (x.floor().max(0.0) as i32, y.floor().max(0.0) as i32);
        let (x1, y1) = (((x + w).ceil() as i32).min(W as i32), ((y + h).ceil() as i32).min(H as i32));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (rw, rh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        // what is behind the card, copied (and blurred, if asked) so the card reads it
        let mut src = Pixmap::new(rw as u32, rh as u32).unwrap();
        {
            let sw = W as usize;
            let s = self.px.data();
            let d = src.data_mut();
            for row in 0..rh {
                let a = ((y0 as usize + row) * sw + x0 as usize) * 4;
                d[row * rw * 4..(row + 1) * rw * 4].copy_from_slice(&s[a..a + rw * 4]);
            }
        }
        if blur_r > 0 {
            blur(&mut src, blur_r);
        }
        let sd = src.data();
        let sample = |sx: f32, sy: f32, ch: usize| -> f32 {
            let ix = (sx.round() as i32).clamp(0, rw as i32 - 1) as usize;
            let iy = (sy.round() as i32).clamp(0, rh as i32 - 1) as usize;
            sd[(iy * rw + ix) * 4 + ch] as f32
        };
        let (bx, by) = (w / 2.0, h / 2.0);
        let (cx, cy) = (x + bx, y + by);
        let r = r.min(bx).min(by);
        let n = if r >= bx.min(by) - 0.001 { 2.0 } else { sh.smooth.max(2.0) };
        let ior = 4.0f32; // the desktop's refraction index
        let band = sh.edge.max(3.5);
        // light from the top-left; its echo at the bottom-right
        let (lx, ly) = (-bx * 1.2, -by * 1.2);
        let taper = w.max(h) * 0.7;
        let (ldx, ldy) = (-0.45f32 / 1.0062, -0.90f32 / 1.0062);
        let line = |row: usize, out: &mut [u8]| {
            let py = (y0 as usize + row) as f32 + 0.5 - cy;
            for colm in 0..rw {
                let px = (x0 as usize + colm) as f32 + 0.5 - cx;
                // cheap test first: deep inside with nothing to do
                let qx = px.abs() - bx + r;
                let qy = py.abs() - by + r;
                if qx <= 0.0 && qy <= 0.0 && -(qx.max(qy) - r) > band && sh.tint <= 0.0 && !day && fog == 0.0 && blur_r == 0 {
                    continue;
                }
                let (d, nx, ny) = sq_sdf(px, py, bx, by, r, n);
                if d > 1.5 {
                    continue;
                }
                let depth = -d;
                let (lu, lv) = (colm as f32, row as f32);
                let mut c = [0f32; 3];
                if sh.edge <= 0.0 || depth >= sh.edge {
                    for (k, v) in c.iter_mut().enumerate() {
                        *v = sample(lu, lv, k);
                    }
                } else {
                    let t = (depth / sh.edge).clamp(0.0, 1.0);
                    let sin_i = (1.0 - t) * (1.0 - t);
                    let ti = sin_i.clamp(0.0, 1.0).asin();
                    let tt = (sin_i / ior).clamp(0.0, 1.0).asin();
                    let mag = (ti - tt).tan();
                    // displacement in px (the shader's uv offset scale/size, times the size)
                    let (dx, dy) = (-nx * mag * sh.bend, -ny * mag * sh.bend);
                    let chroma = sh.fringe * sh.edge * 0.35 * (1.0 - t);
                    let (chx, chy) = (-nx * chroma, -ny * chroma);
                    c[0] = sample(lu + dx + chx, lv + dy + chy, 0);
                    c[1] = sample(lu + dx, lv + dy, 1);
                    c[2] = sample(lu + dx - chx, lv + dy - chy, 2);
                }
                if tint {
                    // rust-glass's REGULAR material on dark glass: richer colour, the backdrop's
                    // brightness mapped into 6-52 %, a thin dark line inside the edge and a
                    // rim lit from the top left, with a soft glow on the far side
                    let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                    let depth = depth.max(0.0);
                    let facing = nx * ldx + ny * ldy;
                    let (near, far) = (facing.max(0.0), (-facing).max(0.0));
                    // past 9 px in, the rim and the inner line are nothing (e^-14, e^-13): skip them
                    let rim_zone = depth < 9.0;
                    let prof = if rim_zone { (-((depth - 1.4) / 1.9).powi(2)).exp() } else { 0.0 };
                    let glow = if far > 0.0 { 0.16 * far * (-depth / 10.0).exp() } else { 0.0 };
                    let lit = (0.75 * (0.34 + 0.66 * near * near.sqrt()) * prof + 0.26 * far * far * prof + glow).min(1.0);
                    let dark = if rim_zone { 0.22 * (-((depth - 3.2) / 1.6).powi(2)).exp() } else { 0.0 };
                    for v in c.iter_mut() {
                        let s = (lum + (*v - lum) * 1.45).max(0.0) / 255.0;
                        // (light mode: into 64-97 %, for dark text)
                        let m = if clear { s.min(1.0) * (1.0 - fog) + fog_to * fog } else if day { 0.64 + s.min(1.0) * 0.33 } else { 0.06 + s * 0.46 } * (1.0 - dark);
                        *v = (m + (1.0 - m) * lit) * 255.0;
                    }
                } else if day {
                    // light mode: milk glass, enough white for dark text
                    let k = sh.tint.max(DAY_GLASS);
                    for v in c.iter_mut() {
                        *v += (255.0 - *v) * k;
                    }
                } else if clear {
                    for v in c.iter_mut() {
                        *v += (255.0 * fog_to - *v) * fog;
                    }
                } else {
                    // tint: towards black
                    for v in c.iter_mut() {
                        *v *= 1.0 - sh.tint;
                    }
                }
                if sh.shine > 0.0 && !tint {
                    // the lip: a thin highlight right on the edge, brighter facing the light
                    let lip = 1.0 - smooth(0.0, 3.0, depth.max(0.0));
                    let facing = 0.35 + 0.65 * ((nx * ldx + ny * ldy) * 0.5 + 0.5).clamp(0.0, 1.0);
                    let mut add = lip * facing * sh.shine * 0.10;
                    // corner glints: a stroke that widens near the light and its echo
                    let p_att = (-((px - lx).powi(2) + (py - ly).powi(2)).sqrt() / taper).exp();
                    let s_att = (-((px + lx).powi(2) + (py + ly).powi(2)).sqrt() / taper).exp() * 0.65;
                    let tpx = p_att.max(s_att) * 3.0;
                    let stroke = 1.0 - smooth(tpx - 2.0, tpx, depth);
                    add += stroke * sh.shine * 0.55;
                    c[0] += 255.0 * add;
                    c[1] += 255.0 * add * 0.98;
                    c[2] += 255.0 * add * 0.94;
                }
                // ~1 px soft silhouette over what is there
                let mask = 1.0 - smooth(-0.5, 0.5, d);
                let o = (x0 as usize + colm) * 4;
                for k in 0..3 {
                    let v = c[k].min(255.0) * mask + out[o + k] as f32 * (1.0 - mask);
                    out[o + k] = v as u8;
                }
            }
        };
        // every row stands alone, so the processor's cores share them out
        let stride = W as usize * 4;
        let rows = &mut self.px.data_mut()[y0 as usize * stride..y1 as usize * stride];
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
        if rh < 64 || cores == 1 {
            rows.chunks_exact_mut(stride).enumerate().for_each(|(i, out)| line(i, out));
            return;
        }
        let each = rh.div_ceil(cores);
        std::thread::scope(|sc| {
            for (n, part) in rows.chunks_mut(each * stride).enumerate() {
                let line = &line;
                sc.spawn(move || part.chunks_exact_mut(stride).enumerate().for_each(|(i, out)| line(n * each + i, out)));
            }
        });
    }

    /// Image scaled to fill the rect with rounded corners (aspect: cover). Drawn at whole
    /// pixels and full opacity, the scaled copy is kept and reused frame after frame.
    pub fn image(&mut self, img: &Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, alpha: f32) {
        let whole = |v: f32| (v - v.round()).abs() < 0.01;
        if alpha >= 1.0 && whole(w) && whole(h) && w >= 1.0 && h >= 1.0 && w * h <= (W * H) as f32 {
            let key = (fingerprint(img), w as u32, h as u32, (r * 4.0) as u32);
            if !self.scaled.contains_key(&key) {
                let Some(mut tmp) = Pixmap::new(w as u32, h as u32) else { return };
                Self::image_into(&mut tmp, img, 0.0, 0.0, w, h, r, 1.0);
                self.cache_put(key, tmp);
            }
            self.tick += 1;
            let t = self.tick;
            let e = self.scaled.get_mut(&key).unwrap();
            e.1 = t;
            lay(&mut self.px, &e.0, x.round() as i32, y.round() as i32);
            return;
        }
        Self::image_into(&mut self.px, img, x, y, w, h, r, alpha);
    }

    /// Draw something that only depends on its box (a card, a glow) through a cached
    /// layer: drawn once into its own transparent pixmap, then just composited. Same
    /// pixels as drawing directly, since blending onto a clear layer and then onto the
    /// frame gives the same result (the layer keeps the fractional position).
    fn layered(&mut self, tag: u32, x: f32, y: f32, w: f32, h: f32, r: f32, pad: f32, draw: fn(&mut Gfx, f32, f32, f32, f32, f32)) {
        if w < 1.0 || h < 1.0 || w * h > (W * H) as f32 {
            return draw(self, x, y, w, h, r);
        }
        let (ox, oy) = ((x - pad).floor(), (y - pad).floor());
        let (lw, lh) = ((w + 2.0 * pad).ceil() as u32 + 2, (h + 2.0 * pad).ceil() as u32 + 2);
        let mut hsh: u64 = 0xcbf29ce484222325;
        let steps = shape_steps();
        for v in [w.to_bits(), h.to_bits(), r.to_bits(), (x - ox).to_bits(), (y - oy).to_bits(), tag, noir() as u32 | crate::mode::key() << 1]
            .into_iter()
            .chain(steps.iter().map(|&s| s as u32))
        {
            hsh = (hsh ^ v as u64).wrapping_mul(0x100000001b3);
        }
        let key = (hsh, lw, lh, tag | 0x4000_0000);
        if !self.scaled.contains_key(&key) {
            // only something drawn twice in the same place is worth keeping: a card that
            // is sliding or scrolling gets a new box every frame, so it is drawn directly
            if self.seen.len() > 512 {
                self.seen.clear();
            }
            if self.seen.insert(key) {
                return draw(self, x, y, w, h, r);
            }
            let Some(layer) = Pixmap::new(lw, lh) else { return draw(self, x, y, w, h, r) };
            let frame = std::mem::replace(&mut self.px, layer);
            draw(self, x - ox, y - oy, w, h, r);
            let layer = std::mem::replace(&mut self.px, frame);
            self.cache_put(key, layer);
        }
        self.tick += 1;
        let t = self.tick;
        let e = self.scaled.get_mut(&key).unwrap();
        e.1 = t;
        lay(&mut self.px, &e.0, ox as i32, oy as i32);
    }

    /// Keep a scaled picture, dropping the least recently used ones past the budget.
    fn cache_put(&mut self, key: (u64, u32, u32, u32), pm: Pixmap) {
        let size = |p: &Pixmap| p.data().len();
        let mut total: usize = self.scaled.values().map(|e| size(&e.0)).sum::<usize>() + size(&pm);
        while total > CACHE_BYTES && !self.scaled.is_empty() {
            let old = *self.scaled.iter().min_by_key(|e| e.1 .1).unwrap().0;
            total -= size(&self.scaled.remove(&old).unwrap().0);
        }
        self.tick += 1;
        self.scaled.insert(key, (pm, self.tick));
    }

    /// A full-screen opaque layer (wallpaper + shade), composed once and then copied
    /// straight into the frame: far cheaper than blending a picture every frame.
    /// True once a frosted screen has been made (and can be reused).
    pub fn has_frost(&self) -> bool {
        self.frost.is_some()
    }

    /// Frost the whole screen as it is now (blurred and darkened, like iOS behind a sheet).
    /// Remembered: while the screen behind stays the same, the frosted copy is reused, so a
    /// sheet over Home costs a copy instead of a blur every frame.
    pub fn frost_behind(&mut self) {
        if self.frost_keep {
            if let Some(f) = self.frost.as_ref() {
                self.px.data_mut().copy_from_slice(f.1.data());
                return;
            }
        }
        // a quick look at the screen: every 7th pixel (a change anywhere big shows up)
        let mut key: u64 = 0xcbf29ce484222325;
        for c in self.px.data().chunks_exact(28) {
            key = (key ^ u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as u64).wrapping_mul(0x100000001b3);
        }
        if self.frost.as_ref().is_none_or(|f| f.0 != key) {
            self.frost = Some((key, backdrop(&self.px)));
        }
        let f = &self.frost.as_ref().unwrap().1;
        self.px.data_mut().copy_from_slice(f.data());
    }

    pub fn backdrop_layer(&mut self, img: &Pixmap, shade: u32) {
        // no mode: the picture itself, softened, and shaded only enough for one ink all over
        let soft = crate::mode::clear() && shade >> 24 != 0;
        let shade = if soft { 0x59000000 } else { crate::mode::veil(shade) };
        let _keep = crate::mode::as_is();
        let key = (fingerprint(img), W, H, shade | 0x8000_0000);
        if !self.scaled.contains_key(&key) {
            let Some(mut l) = Pixmap::new(W, H) else { return };
            l.fill(col(color::BLACK));
            Self::image_into(&mut l, img, 0.0, 0.0, W as f32, H as f32, 0.0, 1.0);
            if soft {
                blur(&mut l, 26);
            }
            if shade >> 24 != 0 {
                if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, W as f32, H as f32) {
                    l.fill_rect(rect, &paint(shade), Transform::identity(), None);
                }
            }
            self.cache_put(key, l);
        }
        self.tick += 1;
        let t = self.tick;
        let e = self.scaled.get_mut(&key).unwrap();
        e.1 = t;
        self.layer = Some(key);
        self.px.data_mut().copy_from_slice(e.0.data());
    }

    /// Which wallpaper the picture stands on (glass and names look at it).
    pub fn stands_on(&self) -> Option<(u64, u32, u32, u32)> {
        self.layer
    }

    /// The picture is put back from a copy: it stands on this again. False: the wallpaper is no
    /// longer kept, so draw it anew.
    pub fn stand_on(&mut self, key: Option<(u64, u32, u32, u32)>) -> bool {
        self.tick += 1;
        let t = self.tick;
        let there = key.is_none_or(|k| self.scaled.get_mut(&k).map(|e| e.1 = t).is_some());
        if there {
            self.layer = key;
        }
        there
    }

    /// The wallpaper as Home shows it: full brightness, colours a little richer, and only as
    /// much shade as white text needs. A dark or middling picture gets none but a soft fade
    /// behind the status bar; a bright one is brought down to a middling brightness. Worked
    /// out once per picture, then copied.
    pub fn wallpaper_layer(&mut self, img: &Pixmap) {
        // colour strength: 1 = the photo as it is. Dull colours are lifted most, strong ones
        // hardly at all, and none can clip. Skin, wood and sunsets (red to orange) are left
        // nearly as they are, as a phone does: lifted like the rest they turn orange
        let vibrance = 1.0 + vivid() as f32 / 10.0;
        let lift: Vec<f32> = (0..=255).map(|i| i as f32 / 255.0).map(|s| if s > 0.0 { (1.0 - (1.0 - s).powf(vibrance)) / s } else { 1.0 }).collect();
        const BRIGHT: f32 = 0.55; // the most average brightness white text sits well on
        let key = (fingerprint(img), W, H, 0x4000_0001 + vivid() as u32);
        if !self.scaled.contains_key(&key) {
            let Some(mut l) = Pixmap::new(W, H) else { return };
            l.fill(col(color::BLACK));
            Self::image_into(&mut l, img, 0.0, 0.0, W as f32, H as f32, 0.0, 1.0);
            let luma = |p: &[u8]| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            let d = l.data_mut();
            let mean = d.chunks_exact(4).step_by(16).map(luma).sum::<f32>() / (d.len() / 64) as f32 / 255.0;
            let keep = if mean > BRIGHT { (BRIGHT / mean).max(0.6) } else { 1.0 };
            for (y, row) in d.chunks_exact_mut(W as usize * 4).enumerate() {
                let k = keep * (0.72 + 0.28 * (y as f32 / 110.0).min(1.0));
                for p in row.chunks_exact_mut(4) {
                    let (hi, lo) = (p[0].max(p[1]).max(p[2]) as f32, p[0].min(p[1]).min(p[2]) as f32);
                    let up = if hi > 0.0 { lift[((hi - lo) / hi * 255.0) as usize] } else { 1.0 };
                    let warm = if p[0] as f32 == hi && hi > lo {
                        // 0 = red, 1 = yellow
                        if p[2] as f32 == lo { 1.0 - ((p[1] as f32 - lo) / (hi - lo) - 0.6).max(0.0) * 1.5 } else { 0.7 }
                    } else {
                        0.0
                    };
                    let up = 1.0 + (up - 1.0) * (1.0 - 0.9 * warm);
                    for c in &mut p[..3] {
                        *c = ((hi - (hi - *c as f32) * up) * k).clamp(0.0, 255.0) as u8;
                    }
                }
            }
            self.cache_put(key, l);
        }
        self.tick += 1;
        let t = self.tick;
        let e = self.scaled.get_mut(&key).unwrap();
        e.1 = t;
        self.layer = Some(key);
        self.px.data_mut().copy_from_slice(e.0.data());
    }

    /// The wallpaper as it lies under this screen, if it has one and is still kept.
    pub fn layer(&self) -> Option<&[u8]> {
        Some(self.scaled.get(&self.layer?)?.0.data())
    }

    /// An image that changes every frame (a moving cover): drawn straight, not kept in the
    /// scaled-image store (it would only fill it).
    pub fn image_live(&mut self, img: &Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32) {
        Self::image_into(&mut self.px, img, x, y, w, h, r, 1.0);
    }

    fn image_into(px: &mut Pixmap, img: &Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, alpha: f32) {
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        let s = (w / iw).max(h / ih);
        let tx = x + (w - iw * s) / 2.0;
        let ty = y + (h - ih * s) / 2.0;
        let shader = Pattern::new(img.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, alpha, Transform::from_row(s, 0.0, 0.0, s, tx, ty));
        let mut p = Paint::default();
        p.shader = shader;
        p.anti_alias = true;
        if let Some(path) = rrect(x, y, w, h, r) {
            px.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Draw something that may reach past the lines `y0..y1`; what is outside them stays as it was.
    pub fn within(&mut self, y0: f32, y1: f32, draw: impl FnOnce(&mut Gfx)) {
        let row = self.px.width() as usize * 4;
        let (a, b) = ((y0.max(0.0) as usize).min(H as usize) * row, (y1.max(0.0) as usize).min(H as usize) * row);
        let (above, below) = (self.px.data()[..a].to_vec(), self.px.data()[b..].to_vec());
        draw(self);
        self.px.data_mut()[..a].copy_from_slice(&above);
        self.px.data_mut()[b..].copy_from_slice(&below);
    }

    pub fn blit(&mut self, img: &Pixmap) {
        lay(&mut self.px, img, 0, 0);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, argb: u32) {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            self.px.fill_rect(r, &paint(argb), Transform::identity(), None);
        }
    }

    /// Draw text with baseline at y. Returns the advance width.
    pub fn text(&mut self, f: F, size: f32, s: &str, x: f32, y: f32, argb: u32, align: Align) -> f32 {
        self.text_in(f, size, s, x, y, argb, align, None)
    }

    /// Text that fits in w is drawn as usual; longer text scrolls sideways (a marquee),
    /// pausing at the start each time round. Returns the width used.
    pub fn marquee(&mut self, f: F, size: f32, s: &str, x: f32, y: f32, w: f32, argb: u32, align: Align) -> f32 {
        let tw = self.fonts.width(f, size, s);
        if tw <= w {
            return self.text(f, size, s, x, y, argb, align);
        }
        let left = match align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        // each title starts from the beginning when it first appears
        let started = {
            let mut m = MARQUEE_START.lock().unwrap();
            let m = m.get_or_insert_with(std::collections::HashMap::new);
            if m.len() > 32 {
                m.clear();
            }
            *m.entry(s.to_string()).or_insert_with(std::time::Instant::now)
        };
        let gap = size * 2.0;
        let period = tw + gap;
        let (pause, speed) = (2.0f32, 45.0f32);
        let cycle = pause + period / speed;
        let ph = started.elapsed().as_secs_f32() % cycle;
        let off = if ph < pause { 0.0 } else { (ph - pause) * speed };
        MARQUEE_LIVE.store(true, std::sync::atomic::Ordering::Relaxed);
        let clip = Some((left, left + w));
        self.text_in(f, size, s, left - off, y, argb, Align::Left, clip);
        self.text_in(f, size, s, left - off + period, y, argb, Align::Left, clip);
        w
    }

    /// True if a marquee was drawn since the last `marquee_reset` (keep redrawing).
    pub fn marquee_live() -> bool {
        MARQUEE_LIVE.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn marquee_reset() {
        MARQUEE_LIVE.store(false, std::sync::atomic::Ordering::Relaxed);
    }

    /// Text, optionally clipped to x0..x1 with soft faded edges.
    #[allow(clippy::too_many_arguments)]
    fn text_in(&mut self, f: F, size: f32, s: &str, x: f32, y: f32, argb: u32, align: Align, clip: Option<(f32, f32)>) -> f32 {
        let w = self.fonts.width(f, size, s);
        let (cx0, cx1) = clip.map(|(a, b)| (a.round() as i32, b.round() as i32)).unwrap_or((i32::MIN, i32::MAX));
        let fade = 18i32;
        let mut pen = match align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        let (argb, _keep) = {
            let (l, r) = clip.unwrap_or((pen, pen + w));
            self.ink(argb, l, y - size * 0.75, r - l, size * 0.8)
        };
        let (cr, cg, cb, ca) = ((argb >> 16) & 255, (argb >> 8) & 255, argb & 255, argb >> 24);
        let pw = self.px.width() as i32;
        let ph = self.px.height() as i32;
        let key_f = f as u8;
        let rsize = scaled(size);
        let sz = (rsize * 4.0) as u32;
        for c in s.chars() {
            let key = (key_f, c, sz);
            if !self.fonts.cache.contains_key(&key) {
                let font = if rsize > 300.0 && c.is_ascii_digit() { self.fonts.fine() } else { self.fonts.font_for(f, c) };
                let g = font.rasterize(c, rsize);
                self.fonts.cache.insert(key, g);
            }
            let (m, cov) = &self.fonts.cache[&key];
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = (y - m.height as f32 - m.ymin as f32).round() as i32;
            let data = self.px.data_mut();
            for row in 0..m.height as i32 {
                let py = gy + row;
                if py < 0 || py >= ph {
                    continue;
                }
                for colx in 0..m.width as i32 {
                    let pxx = gx + colx;
                    if pxx < 0 || pxx >= pw || pxx < cx0 || pxx >= cx1 {
                        continue;
                    }
                    let mut a = cov[(row * m.width as i32 + colx) as usize] as u32 * ca / 255;
                    if clip.is_some() {
                        let edge = (pxx - cx0).min(cx1 - 1 - pxx);
                        if edge < fade {
                            a = a * edge.max(0) as u32 / fade as u32;
                        }
                    }
                    if a == 0 {
                        continue;
                    }
                    let i = ((py * pw + pxx) * 4) as usize;
                    let ia = 255 - a;
                    // premultiplied source-over
                    data[i] = ((cr * a + data[i] as u32 * ia) / 255) as u8;
                    data[i + 1] = ((cg * a + data[i + 1] as u32 * ia) / 255) as u8;
                    data[i + 2] = ((cb * a + data[i + 2] as u32 * ia) / 255) as u8;
                    data[i + 3] = (a + data[i + 3] as u32 * ia / 255) as u8;
                }
            }
            pen += m.advance_width;
        }
        w
    }

    /// Screenshot support: `touch /tmp/saranpod_shot` and the next frame is saved
    /// to /tmp/saranpod_shot.png (for previews over SSH).
    pub fn maybe_shot(&self) -> bool {
        if std::fs::remove_file("/tmp/saranpod_shot").is_err() {
            return false;
        }
        let mut buf = self.px.data().to_vec();
        for p in buf.chunks_exact_mut(4) {
            p[3] = 255;
        }
        if let Some(img) = image::RgbaImage::from_raw(self.px.width(), self.px.height(), buf) {
            let _ = img.save_with_format("/tmp/saranpod_shot.png", image::ImageFormat::Png);
        }
        true
    }

    pub fn shot_pending() -> bool {
        std::path::Path::new("/tmp/saranpod_shot").exists()
    }

    pub fn fit(&self, f: F, size: f32, s: &str, w: f32) -> String {
        self.fonts.fit(f, size, s, w)
    }

    // ---- icons (vector, drawn at centre cx, cy with size s)

    /// Apple-style focus: a soft white halo plus a crisp white outline around a rounded rect.
    /// The focus outline for a glass card: the same corners as the card (Shape settings).
    pub fn focus_card(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        crate::design::focus(self, x, y, w, h, r);
    }

    /// The selection: a soft white glow just outside the shape, no hard outline.
    /// Subtle, but brightest at the edge so the selected thing is still plain to see.
    pub fn focus(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.focus_at = Some((x, y, w, h));
        // a white glow can't show round something on a pale page: the accent there. Judged by the
        // page's edge, not the place, so everything on one page glows alike
        if crate::mode::light() && self.seen(0.0, 0.0, 20.0, H as f32).is_some_and(|s| s.0 > 170) {
            return self.layered(0x0100_0000 | crate::theme::accent() & color::RGB, x, y, w, h, r, 22.0, |g, x, y, w, h, r| g.glow(x, y, w, h, r, crate::theme::accent_glow()));
        }
        self.layered(3, x, y, w, h, r, 22.0, |g, x, y, w, h, r| g.glow(x, y, w, h, r, color::WHITE));
    }

    /// A rounded rectangle's outline, `width` thick, centred on its edge.
    pub fn outline(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: u32) {
        if let Some(p) = rrect(x, y, w, h, r) {
            let st = Stroke { width, ..Default::default() };
            let mut pt = paint(c);
            pt.anti_alias = true;
            self.px.stroke_path(&p, &pt, &st, Transform::identity(), None);
        }
    }

    fn glow(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: u32) {
        // (a white card needs a brighter one to show)
        let peak = if crate::mode::light() { 235.0 } else { 112.0 };
        let _keep = crate::mode::as_is();
        let n = 16;
        for i in 0..n {
            let k = 1.0 + i as f32 * 1.1; // distance out from the edge
            let t = 1.0 - i as f32 / n as f32;
            let a = (peak * t * t) as u32;
            if a == 0 {
                continue;
            }
            if let Some(p) = rrect(x - k, y - k, w + 2.0 * k, h + 2.0 * k, r + k) {
                let st = Stroke { width: 1.6, ..Default::default() };
                let mut pt = paint(a << 24 | (c & color::RGB));
                pt.anti_alias = true;
                self.px.stroke_path(&p, &pt, &st, Transform::identity(), None);
            }
        }
    }

    /// A card over the artwork blurred; the whole cover, uncropped, sits in the top `art_h`,
    /// `base` below it, all inside one rounded shape: the big Now Playing card.
    pub fn art_card(&mut self, img: &Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, art_h: f32, base: u32) {
        let (cw, ch) = (w.max(1.0) as u32, h.max(1.0) as u32);
        // built once per song and size, then copied each frame
        let key = (fingerprint(img) ^ (base as u64) << 7 ^ (art_h as u64) << 40, cw, ch, (r * 4.0) as u32 | 1 << 31);
        if self.scaled.contains_key(&key) {
            self.tick += 1;
            let t = self.tick;
            let e = self.scaled.get_mut(&key).unwrap();
            e.1 = t;
            lay(&mut self.px, &e.0, x.round() as i32, y.round() as i32);
            return;
        }
        let Some(mut card) = Pixmap::new(cw, ch) else { return };
        card.fill(col(base));
        let pp = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
        // behind everything: the artwork itself, blurred (drawn tiny, then scaled up) and
        // darkened, so the card takes the cover's colours without cropping it
        let (sw, sh2) = ((cw / 24).max(2), (ch / 24).max(2));
        if let Some(mut small) = Pixmap::new(sw, sh2) {
            let k = (sw as f32 / img.width() as f32).max(sh2 as f32 / img.height() as f32);
            let (ox, oy) = ((sw as f32 - img.width() as f32 * k) / 2.0, (sh2 as f32 - img.height() as f32 * k) / 2.0);
            small.draw_pixmap(0, 0, img.as_ref(), &pp, Transform::from_row(k, 0.0, 0.0, k, ox, oy), None);
            // two bilinear steps up (tiny → a quarter → full) so it is smooth, not blocky
            let (mw, mh) = ((cw / 4).max(2), (ch / 4).max(2));
            if let Some(mut mid) = Pixmap::new(mw, mh) {
                mid.draw_pixmap(0, 0, small.as_ref(), &pp, Transform::from_scale(mw as f32 / sw as f32, mh as f32 / sh2 as f32), None);
                card.draw_pixmap(0, 0, mid.as_ref(), &pp, Transform::from_scale(cw as f32 / mw as f32, ch as f32 / mh as f32), None);
            }
            if let Some(rc) = Rect::from_xywh(0.0, 0.0, w, h) {
                card.fill_rect(rc, &paint((base & 0x00ffffff) | 0x8c000000), Transform::identity(), None);
            }
        }
        // the whole cover, uncropped: a rounded square in the top part
        let side = (art_h - 40.0).min(w - 48.0).max(1.0);
        let (ax, ay) = ((w - side) / 2.0, 28.0);
        for k in 1..=4 {
            let k = k as f32;
            if let Some(path) = rrect(ax - k * 2.0, ay + k * 3.0, side + k * 4.0, side + k * 2.0, 22.0 + k * 2.0) {
                card.fill_path(&path, &paint(0x14000000), FillRule::Winding, Transform::identity(), None);
            }
        }
        Self::image_into(&mut card, img, ax, ay, side, side, 20.0, 1.0);
        let Some(mut out) = Pixmap::new(cw, ch) else { return };
        Self::image_into(&mut out, &card, 0.0, 0.0, cw as f32, ch as f32, r, 1.0);
        lay(&mut self.px, &out, x.round() as i32, y.round() as i32);
        self.cache_put(key, out);
    }

    fn fill_path(&mut self, pb: PathBuilder, argb: u32) {
        if let Some(p) = pb.finish() {
            self.px.fill_path(&p, &paint(argb), FillRule::Winding, Transform::identity(), None);
        }
    }
    fn stroke(&mut self, pb: PathBuilder, w: f32, argb: u32) {
        if let Some(p) = pb.finish() {
            let st = Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            self.px.stroke_path(&p, &paint(argb), &st, Transform::identity(), None);
        }
    }

    pub fn play(&mut self, cx: f32, cy: f32, s: f32, c: u32) {
        let (c, _keep) = self.ink(c, cx - s / 2.0, cy - s / 2.0, s, s);
        let mut pb = PathBuilder::new();
        let h = s * 0.5;
        pb.move_to(cx - h * 0.75, cy - h);
        pb.line_to(cx + h, cy);
        pb.line_to(cx - h * 0.75, cy + h);
        pb.close();
        self.fill_path(pb, c);
    }
    pub fn pause(&mut self, cx: f32, cy: f32, s: f32, c: u32) {
        let (c, _keep) = self.ink(c, cx - s / 2.0, cy - s / 2.0, s, s);
        let w = s * 0.26;
        self.pill(cx - s * 0.36, cy - s / 2.0, w, s, w * 0.3, c);
        self.pill(cx + s * 0.1, cy - s / 2.0, w, s, w * 0.3, c);
    }
    pub fn skip(&mut self, cx: f32, cy: f32, s: f32, c: u32, fwd: bool) {
        let (c, _keep) = self.ink(c, cx - s / 2.0, cy - s / 2.0, s, s);
        let d = if fwd { 1.0 } else { -1.0 };
        for k in [0.0, 1.0] {
            let ox = cx + d * (k * s * 0.5 - s * 0.25);
            let mut pb = PathBuilder::new();
            pb.move_to(ox - d * s * 0.25, cy - s * 0.32);
            pb.line_to(ox + d * s * 0.25, cy);
            pb.line_to(ox - d * s * 0.25, cy + s * 0.32);
            pb.close();
            self.fill_path(pb, c);
        }
    }
    /// Open arrowhead pointing "up", "down", "left" or "right", `s` = size.
    pub fn arrow(&mut self, cx: f32, cy: f32, s: f32, c: u32, dir: &str) {
        let (c, _keep) = self.ink(c, cx - s / 2.0, cy - s / 2.0, s, s);
        let (ax, ay) = match dir {
            "up" => (0.0, -1.0),
            "down" => (0.0, 1.0),
            "left" => (-1.0, 0.0),
            _ => (1.0, 0.0),
        };
        // tip at +dir, arms back and to the sides
        let (px, py) = (-ay, ax);
        let h = s * 0.45;
        let mut pb = PathBuilder::new();
        pb.move_to(cx - ax * h * 0.6 + px * h, cy - ay * h * 0.6 + py * h);
        pb.line_to(cx + ax * h * 0.6, cy + ay * h * 0.6);
        pb.line_to(cx - ax * h * 0.6 - px * h, cy - ay * h * 0.6 - py * h);
        self.stroke(pb, (s * 0.16).max(2.5), c);
    }

    pub fn chevron(&mut self, cx: f32, cy: f32, c: u32) {
        let (c, _keep) = self.ink(c, cx - 12.0, cy - 12.0, 24.0, 24.0);
        let mut pb = PathBuilder::new();
        pb.move_to(cx - 4.0, cy - 9.0);
        pb.line_to(cx + 4.0, cy);
        pb.line_to(cx - 4.0, cy + 9.0);
        self.stroke(pb, 3.5, c);
    }
    pub fn note(&mut self, cx: f32, cy: f32, s: f32, c: u32) {
        let (c, _keep) = self.ink(c, cx - s / 2.0, cy - s / 2.0, s, s);
        let mut pb = PathBuilder::new();
        pb.move_to(cx - s * 0.18, cy + s * 0.28);
        pb.line_to(cx - s * 0.18, cy - s * 0.38);
        pb.line_to(cx + s * 0.32, cy - s * 0.48);
        pb.line_to(cx + s * 0.32, cy + s * 0.2);
        self.stroke(pb, s * 0.09, c);
        self.circle(cx - s * 0.3, cy + s * 0.3, s * 0.14, c);
        self.circle(cx + s * 0.2, cy + s * 0.22, s * 0.14, c);
    }
    /// Loved, in Saran's own hand: two hooks round a bindu, like the logo. A heart, or a star
    /// (theme::love_star, Music Settings).
    pub fn love(&mut self, cx: f32, cy: f32, s: f32, c: u32) {
        self.love_as(cx, cy, s, c, crate::theme::love_star());
    }

    pub fn love_as(&mut self, cx: f32, cy: f32, s: f32, c: u32, star: bool) {
        let (c, _keep) = self.ink(c, cx - s / 2.0, cy - s / 2.0, s, s);
        // a little bolder when small, or the hooks are too thin to read
        let w = s * if s < 30.0 { 0.165 } else { 0.145 };
        let p = |a: f32, b: f32| (cx + a * s, cy + b * s);
        let mut pb = PathBuilder::new();
        if star {
            // from beside the top point all the way round, left open there
            let at = |i: usize, r: f32| {
                let a = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
                p(r * a.cos(), 0.03 + r * a.sin())
            };
            let (x, y) = p(0.055, -0.27);
            pb.move_to(x, y);
            for i in 1..10 {
                let (x, y) = at(i, if i % 2 == 0 { 0.43 } else { 0.24 });
                pb.line_to(x, y);
            }
            let (x, y) = p(-0.02, -0.41);
            pb.line_to(x, y);
        } else {
            let (x, y) = p(-0.05, -0.22);
            pb.move_to(x, y);
            let mut to = |a: (f32, f32), b: (f32, f32), d: (f32, f32)| {
                let (a, b, d) = (p(a.0, a.1), p(b.0, b.1), p(d.0, d.1));
                pb.cubic_to(a.0, a.1, b.0, b.1, d.0, d.1);
            };
            to((-0.14, -0.40), (-0.42, -0.36), (-0.42, -0.10));
            to((-0.42, 0.10), (-0.18, 0.26), (0.0, 0.40));
            to((0.18, 0.26), (0.42, 0.10), (0.42, -0.10));
            to((0.42, -0.30), (0.26, -0.38), (0.14, -0.32));
        }
        self.stroke(pb, w, c);
        self.circle(cx, cy + s * if star { 0.05 } else { 0.02 }, s * if star { 0.09 } else { 0.12 }, c);
    }
    pub fn glyph(&mut self, name: &str, cx: f32, cy: f32, s: f32, c: u32) {
        let (c, _keep) = self.ink(c, cx - s / 2.0, cy - s / 2.0, s, s);
        // a detail cut into the shape: the other way round from the ink
        let cut = if crate::mode::luma(c) > 127 { color::BG } else { color::WHITE };
        match name {
            "house" => {
                // a roof and a body with a door
                let (w, top, eave, base) = (s * 0.78, cy - s * 0.42, cy - s * 0.04, cy + s * 0.38);
                self.polygon(&[(cx, top), (cx + w / 2.0 + s * 0.06, eave), (cx - w / 2.0 - s * 0.06, eave)], c);
                self.pill(cx - w * 0.38, eave - s * 0.02, w * 0.76, base - eave + s * 0.02, s * 0.05, c);
                self.pill(cx - s * 0.08, base - s * 0.26, s * 0.16, s * 0.26, s * 0.03, 0x8c000000);
            }
            "playlist" => {
                for i in 0..3 {
                    let y = cy - s * 0.3 + i as f32 * s * 0.28;
                    self.pill(cx - s * 0.42, y - s * 0.045, s * (if i == 2 { 0.45 } else { 0.7 }), s * 0.09, s * 0.045, c);
                }
                self.note(cx + s * 0.25, cy + s * 0.18, s * 0.55, c);
            }
            "artist" => {
                self.circle(cx, cy - s * 0.18, s * 0.2, c);
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.38, cy + s * 0.42);
                pb.cubic_to(cx - s * 0.38, cy + s * 0.05, cx + s * 0.38, cy + s * 0.05, cx + s * 0.38, cy + s * 0.42);
                pb.close();
                self.fill_path(pb, c);
            }
            "album" => {
                let r = s * 0.42;
                if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
                    let st = Stroke { width: s * 0.08, ..Default::default() };
                    self.px.stroke_path(&p, &paint(c), &st, Transform::identity(), None);
                }
                self.circle(cx, cy, s * 0.1, c);
            }
            "recent" => {
                if let Some(p) = PathBuilder::from_circle(cx, cy, s * 0.4) {
                    let st = Stroke { width: s * 0.08, ..Default::default() };
                    self.px.stroke_path(&p, &paint(c), &st, Transform::identity(), None);
                }
                let mut pb = PathBuilder::new();
                pb.move_to(cx, cy - s * 0.22);
                pb.line_to(cx, cy);
                pb.line_to(cx + s * 0.16, cy + s * 0.12);
                self.stroke(pb, s * 0.08, c);
            }
            "heart" => self.love(cx, cy, s * 0.9, c),
            "bell" => {
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.36, cy + s * 0.22);
                pb.cubic_to(cx - s * 0.22, cy + s * 0.08, cx - s * 0.27, cy - s * 0.06, cx - s * 0.25, cy - s * 0.16);
                pb.cubic_to(cx - s * 0.22, cy - s * 0.46, cx + s * 0.22, cy - s * 0.46, cx + s * 0.25, cy - s * 0.16);
                pb.cubic_to(cx + s * 0.27, cy - s * 0.06, cx + s * 0.22, cy + s * 0.08, cx + s * 0.36, cy + s * 0.22);
                pb.close();
                self.fill_path(pb, c);
                self.circle(cx, cy - s * 0.41, s * 0.06, c);
                self.pill(cx - s * 0.11, cy + s * 0.28, s * 0.22, s * 0.11, s * 0.055, c); // the clapper
            }
            "shuffle" => {
                let w = s * 0.08;
                let mut a = PathBuilder::new();
                a.move_to(cx - s * 0.42, cy - s * 0.22);
                a.cubic_to(cx - s * 0.05, cy - s * 0.22, cx + s * 0.05, cy + s * 0.22, cx + s * 0.38, cy + s * 0.22);
                self.stroke(a, w, c);
                let mut b = PathBuilder::new();
                b.move_to(cx - s * 0.42, cy + s * 0.22);
                b.cubic_to(cx - s * 0.05, cy + s * 0.22, cx + s * 0.05, cy - s * 0.22, cx + s * 0.38, cy - s * 0.22);
                self.stroke(b, w, c);
                for sy in [-1.0f32, 1.0] {
                    let mut t = PathBuilder::new();
                    t.move_to(cx + s * 0.3, cy + sy * s * 0.22 - s * 0.1);
                    t.line_to(cx + s * 0.44, cy + sy * s * 0.22);
                    t.line_to(cx + s * 0.3, cy + sy * s * 0.22 + s * 0.1);
                    self.stroke(t, w, c);
                }
            }
            "now" => {
                for (i, h) in [0.5f32, 0.9, 0.65, 0.35].iter().enumerate() {
                    let x = cx - s * 0.36 + i as f32 * s * 0.24;
                    self.pill(x - s * 0.06, cy - s * h / 2.0, s * 0.12, s * h, s * 0.06, c);
                }
            }
            "speaker" => {
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.4, cy - s * 0.14);
                pb.line_to(cx - s * 0.2, cy - s * 0.14);
                pb.line_to(cx + s * 0.05, cy - s * 0.38);
                pb.line_to(cx + s * 0.05, cy + s * 0.38);
                pb.line_to(cx - s * 0.2, cy + s * 0.14);
                pb.line_to(cx - s * 0.4, cy + s * 0.14);
                pb.close();
                self.fill_path(pb, c);
            }
            "apps" => {
                for k in 0..4 {
                    let (ox, oy) = ((k % 2) as f32, (k / 2) as f32);
                    self.pill(cx - s * 0.42 + ox * s * 0.46, cy - s * 0.42 + oy * s * 0.46, s * 0.38, s * 0.38, s * 0.1, c);
                }
            }
            "games" => {
                self.pill(cx - s * 0.48, cy - s * 0.26, s * 0.96, s * 0.52, s * 0.26, c);
                let bg = cut;
                self.pill(cx - s * 0.32, cy - s * 0.04, s * 0.22, s * 0.08, s * 0.03, bg);
                self.pill(cx - s * 0.25, cy - s * 0.11, s * 0.08, s * 0.22, s * 0.03, bg);
                self.circle(cx + s * 0.2, cy - s * 0.06, s * 0.055, bg);
                self.circle(cx + s * 0.3, cy + s * 0.06, s * 0.055, bg);
            }
            "restart" => {
                // nearly a whole turn, with an arrow at its end
                let (r, end) = (s * 0.35, -std::f32::consts::FRAC_PI_2);
                let from = end + 1.0;
                let mut pb = PathBuilder::new();
                pb.move_to(cx + r * from.cos(), cy + r * from.sin());
                for k in 1..=24 {
                    let a = from + (std::f32::consts::TAU - 1.0) * k as f32 / 24.0;
                    pb.line_to(cx + r * a.cos(), cy + r * a.sin());
                }
                self.stroke(pb, s * 0.1, c);
                self.polygon(&[(cx - s * 0.01, cy - r - s * 0.19), (cx + s * 0.25, cy - r), (cx - s * 0.01, cy - r + s * 0.19)], c);
            }
            "torch" => {
                // a wide head, a neck and a handle with its switch, tilted up to the right
                let at = |x: f32, y: f32| (cx + (x * 0.77 - y * 0.64) * s, cy + (x * 0.64 + y * 0.77) * s);
                self.polygon(&[at(-0.2, -0.47), at(0.2, -0.47), at(0.2, -0.36), at(-0.2, -0.36)], c);
                self.polygon(&[at(-0.2, -0.31), at(0.2, -0.31), at(0.11, -0.13), at(0.11, 0.47), at(-0.11, 0.47), at(-0.11, -0.13)], c);
                let (x, y) = at(0.0, 0.02);
                self.circle(x, y, s * 0.055, cut);
            }
            "power" => {
                let r = s * 0.36;
                let mut pb = PathBuilder::new();
                let (a0, a1) = (-std::f32::consts::FRAC_PI_2 + 0.55, 3.0 * std::f32::consts::FRAC_PI_2 - 0.55);
                pb.move_to(cx + r * a0.cos(), cy + r * a0.sin());
                for k in 1..=20 {
                    let a = a0 + (a1 - a0) * k as f32 / 20.0;
                    pb.line_to(cx + r * a.cos(), cy + r * a.sin());
                }
                self.stroke(pb, s * 0.09, c);
                let mut l = PathBuilder::new();
                l.move_to(cx, cy - s * 0.46);
                l.line_to(cx, cy - s * 0.08);
                self.stroke(l, s * 0.09, c);
            }
            "gear" => {
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::TAU / 8.0;
                    let (dx, dy) = (a.cos(), a.sin());
                    let mut pb = PathBuilder::new();
                    pb.move_to(cx + dx * s * 0.28, cy + dy * s * 0.28);
                    pb.line_to(cx + dx * s * 0.46, cy + dy * s * 0.46);
                    self.stroke(pb, s * 0.14, c);
                }
                self.circle(cx, cy, s * 0.32, c);
                self.circle(cx, cy, s * 0.12, cut);
            }
            "sliders" => {
                for (k, kx) in [(-1.0f32, 0.15f32), (1.0, -0.15)] {
                    let y = cy + k * s * 0.2;
                    self.pill(cx - s * 0.44, y - s * 0.05, s * 0.88, s * 0.1, s * 0.05, c);
                    self.circle(cx + kx * s * 1.6, y, s * 0.14, c);
                }
            }
            "sun" => {
                self.circle(cx, cy, s * 0.2, c);
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::TAU / 8.0;
                    let mut pb = PathBuilder::new();
                    pb.move_to(cx + a.cos() * s * 0.32, cy + a.sin() * s * 0.32);
                    pb.line_to(cx + a.cos() * s * 0.44, cy + a.sin() * s * 0.44);
                    self.stroke(pb, s * 0.08, c);
                }
            }
            "wifi" => self.wifi(cx, cy + s * 0.12, true, c),
            "drop" => {
                // a water drop: a point at the top, round at the bottom
                let r = s * 0.3;
                let by = cy + s * 0.14;
                let mut pb = PathBuilder::new();
                pb.move_to(cx, cy - s * 0.46);
                pb.cubic_to(cx + r * 0.5, by - r * 1.6, cx + r, by - r * 0.9, cx + r, by);
                pb.cubic_to(cx + r, by + r * 0.56, cx + r * 0.56, by + r, cx, by + r);
                pb.cubic_to(cx - r * 0.56, by + r, cx - r, by + r * 0.56, cx - r, by);
                pb.cubic_to(cx - r, by - r * 0.9, cx - r * 0.5, by - r * 1.6, cx, cy - s * 0.46);
                pb.close();
                self.fill_path(pb, c);
            }
            "bolt" => {
                let mut pb = PathBuilder::new();
                pb.move_to(cx + s * 0.08, cy - s * 0.46);
                pb.line_to(cx - s * 0.26, cy + s * 0.06);
                pb.line_to(cx - s * 0.02, cy + s * 0.06);
                pb.line_to(cx - s * 0.1, cy + s * 0.46);
                pb.line_to(cx + s * 0.26, cy - s * 0.08);
                pb.line_to(cx + s * 0.02, cy - s * 0.08);
                pb.close();
                self.fill_path(pb, c);
            }
            "palette" => {
                self.circle(cx, cy, s * 0.42, c);
                for (dx, dy) in [(-0.18f32, -0.14f32), (0.06, -0.24), (0.24, -0.06), (-0.22, 0.1)] {
                    self.circle(cx + dx * s, cy + dy * s, s * 0.07, cut);
                }
            }
            "photo" => {
                self.pill(cx - s * 0.44, cy - s * 0.34, s * 0.88, s * 0.68, s * 0.12, c);
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.36, cy + s * 0.26);
                pb.line_to(cx - s * 0.08, cy - s * 0.06);
                pb.line_to(cx + s * 0.08, cy + s * 0.1);
                pb.line_to(cx + s * 0.18, cy);
                pb.line_to(cx + s * 0.36, cy + s * 0.26);
                pb.close();
                self.fill_path(pb, cut);
                self.circle(cx + s * 0.2, cy - s * 0.16, s * 0.07, cut);
            }
            "search" => {
                self.arc(cx - s * 0.08, cy - s * 0.08, s * 0.26, 0.0, std::f32::consts::TAU, s * 0.1, c);
                let mut pb = PathBuilder::new();
                pb.move_to(cx + s * 0.12, cy + s * 0.12);
                pb.line_to(cx + s * 0.36, cy + s * 0.36);
                self.stroke(pb, s * 0.11, c);
            }
            "plus" => {
                self.pill(cx - s * 0.32, cy - s * 0.05, s * 0.64, s * 0.1, s * 0.05, c);
                self.pill(cx - s * 0.05, cy - s * 0.32, s * 0.1, s * 0.64, s * 0.05, c);
            }
            "moon" => {
                // crescent: a disc with a second disc cut out of it
                let sz = s.ceil() as u32 + 4;
                if let Some(mut pm) = Pixmap::new(sz, sz) {
                    let o = sz as f32 / 2.0;
                    let mut p = paint(c);
                    if let Some(path) = PathBuilder::from_circle(o, o, s * 0.36) {
                        pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
                    }
                    p.blend_mode = BlendMode::Clear;
                    if let Some(path) = PathBuilder::from_circle(o + s * 0.2, o - s * 0.16, s * 0.3) {
                        pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
                    }
                    lay(&mut self.px, &pm, (cx - o) as i32, (cy - o) as i32);
                }
            }
            "earbuds" => {
                // two buds: a round head with a stem, mirrored
                for side in [-1.0f32, 1.0] {
                    let bx = cx + side * s * 0.2;
                    self.circle(bx, cy - s * 0.12, s * 0.15, c);
                    self.pill(bx - s * 0.05 + side * s * 0.04, cy - s * 0.1, s * 0.1, s * 0.42, s * 0.05, c);
                }
            }
            "earpods" => {
                // wired EarPods, like Apple's symbol: two buds hanging side by side (round
                // head, stem), their cables curving in to a Y and running down as one cord
                let lw = (s * 0.055).max(1.5);
                let jy = cy + s * 0.3; // where the cables meet
                for side in [-1.0f32, 1.0] {
                    let bx = cx + side * s * 0.2;
                    self.circle(bx, cy - s * 0.3, s * 0.15, c);
                    let stem_x = bx - s * 0.045 + side * s * 0.04;
                    self.pill(stem_x, cy - s * 0.28, s * 0.09, s * 0.34, s * 0.045, c);
                    // the cable leaves the stem's foot and curves in to the Y
                    let fx = stem_x + s * 0.045;
                    let mut pb = PathBuilder::new();
                    pb.move_to(fx, cy + s * 0.04);
                    pb.quad_to(fx, jy - s * 0.04, cx, jy);
                    self.stroke(pb, lw, c);
                }
                self.line(&[(cx, jy), (cx, cy + s * 0.5)], lw, c);
                self.circle(cx, jy, lw * 1.1, c); // the splitter
            }
            "car" => {
                // body, cabin and two wheels
                self.pill(cx - s * 0.42, cy - s * 0.04, s * 0.84, s * 0.26, s * 0.08, c);
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.28, cy - s * 0.02);
                pb.line_to(cx - s * 0.18, cy - s * 0.24);
                pb.line_to(cx + s * 0.18, cy - s * 0.24);
                pb.line_to(cx + s * 0.28, cy - s * 0.02);
                pb.close();
                self.fill_path(pb, c);
                for wx in [-0.24f32, 0.24] {
                    self.circle(cx + s * wx, cy + s * 0.24, s * 0.1, c);
                }
            }
            "headphones" => {
                let mut pb = PathBuilder::new();
                let r = s * 0.36;
                let n = 16;
                for k in 0..=n {
                    let a = std::f32::consts::PI + std::f32::consts::PI * k as f32 / n as f32;
                    let (px, py) = (cx + r * a.cos(), cy + s * 0.04 + r * a.sin());
                    if k == 0 { pb.move_to(px, py) } else { pb.line_to(px, py) }
                }
                self.stroke(pb, s * 0.09, c);
                self.pill(cx - r - s * 0.07, cy, s * 0.2, s * 0.34, s * 0.07, c);
                self.pill(cx + r - s * 0.13, cy, s * 0.2, s * 0.34, s * 0.07, c);
            }
            "bluetooth" => {
                let mut pb = PathBuilder::new();
                let (u, v) = (s * 0.2, s * 0.42);
                pb.move_to(cx - u, cy - v * 0.5);
                pb.line_to(cx + u, cy + v * 0.5);
                pb.line_to(cx, cy + v);
                pb.line_to(cx, cy - v);
                pb.line_to(cx + u, cy - v * 0.5);
                pb.line_to(cx - u, cy + v * 0.5);
                self.stroke(pb, s * 0.09, c);
            }
            "usb" => {
                self.pill(cx - s * 0.05, cy - s * 0.4, s * 0.1, s * 0.75, s * 0.05, c);
                self.circle(cx, cy + s * 0.38, s * 0.1, c);
                self.pill(cx - s * 0.3, cy - s * 0.1, s * 0.6, s * 0.09, s * 0.045, c);
            }
            "info" => {
                self.circle(cx, cy, s * 0.42, c);
                self.pill(cx - s * 0.05, cy - s * 0.06, s * 0.1, s * 0.3, s * 0.05, cut);
                self.circle(cx, cy - s * 0.2, s * 0.06, cut);
            }
            "dot" => self.circle(cx, cy, s * 0.22, c),
            "tv" => {
                let (w, h) = (s * 0.9, s * 0.58);
                let mut pb = PathBuilder::new();
                pb.push_rect(Rect::from_xywh(cx - w / 2.0, cy - h / 2.0 - s * 0.06, w, h).unwrap_or(Rect::from_xywh(0.0, 0.0, 1.0, 1.0).unwrap()));
                self.stroke(pb, s * 0.09, c);
                self.pill(cx - s * 0.22, cy + h / 2.0 + s * 0.04, s * 0.44, s * 0.08, s * 0.04, c);
            }
            "airplay" => {
                // a screen open at the bottom, a triangle rising into it
                let (w, h, b) = (s * 0.86, s * 0.6, s * 0.08);
                let (l, t, r) = (cx - w / 2.0, cy - s * 0.4, cx + w / 2.0);
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.2, t + h);
                pb.line_to(l + b, t + h);
                pb.quad_to(l, t + h, l, t + h - b);
                pb.line_to(l, t + b);
                pb.quad_to(l, t, l + b, t);
                pb.line_to(r - b, t);
                pb.quad_to(r, t, r, t + b);
                pb.line_to(r, t + h - b);
                pb.quad_to(r, t + h, r - b, t + h);
                pb.line_to(cx + s * 0.2, t + h);
                self.stroke(pb, s * 0.08, c);
                let mut tri = PathBuilder::new();
                tri.move_to(cx, cy + s * 0.1);
                tri.line_to(cx + s * 0.25, cy + s * 0.44);
                tri.line_to(cx - s * 0.25, cy + s * 0.44);
                tri.close();
                self.fill_path(tri, c);
            }
            "phone" => {
                let (w, h) = (s * 0.48, s * 0.86);
                if let Some(p) = rrect(cx - w / 2.0, cy - h / 2.0, w, h, s * 0.1) {
                    self.px.stroke_path(&p, &paint(c), &Stroke { width: s * 0.09, ..Default::default() }, Transform::identity(), None);
                }
                self.pill(cx - s * 0.08, cy - h / 2.0 + s * 0.1, s * 0.16, s * 0.05, s * 0.025, c);
            }
            "laptop" => {
                let (w, h) = (s * 0.72, s * 0.46);
                if let Some(p) = rrect(cx - w / 2.0, cy - h / 2.0 - s * 0.1, w, h, s * 0.06) {
                    self.px.stroke_path(&p, &paint(c), &Stroke { width: s * 0.09, ..Default::default() }, Transform::identity(), None);
                }
                self.pill(cx - s * 0.48, cy + h / 2.0 - s * 0.02, s * 0.96, s * 0.1, s * 0.05, c);
            }
            "book" => {
                for d in [-1.0f32, 1.0] {
                    let mut pb = PathBuilder::new();
                    pb.move_to(cx, cy - s * 0.3);
                    pb.quad_to(cx + d * s * 0.2, cy - s * 0.4, cx + d * s * 0.44, cy - s * 0.34);
                    pb.line_to(cx + d * s * 0.44, cy + s * 0.32);
                    pb.quad_to(cx + d * s * 0.2, cy + s * 0.26, cx, cy + s * 0.36);
                    pb.close();
                    self.fill_path(pb, c);
                }
            }
            "server" => {
                for i in 0..3 {
                    let y = cy - s * 0.36 + i as f32 * s * 0.26;
                    self.pill(cx - s * 0.4, y, s * 0.8, s * 0.2, s * 0.06, c);
                    self.circle(cx + s * 0.26, y + s * 0.1, s * 0.035, cut);
                }
            }
            "gamepad" => {
                self.pill(cx - s * 0.46, cy - s * 0.22, s * 0.92, s * 0.48, s * 0.22, c);
                self.pill(cx - s * 0.32, cy - s * 0.03, s * 0.2, s * 0.06, s * 0.03, cut);
                self.pill(cx - s * 0.25, cy - s * 0.1, s * 0.06, s * 0.2, s * 0.03, cut);
                self.circle(cx + s * 0.18, cy - s * 0.02, s * 0.05, cut);
                self.circle(cx + s * 0.29, cy + s * 0.07, s * 0.05, cut);
            }
            "remote" => {
                let (w, h) = (s * 0.42, s * 0.9);
                self.pill(cx - w / 2.0, cy - h / 2.0, w, h, w / 2.0, c);
                self.circle(cx, cy - s * 0.2, s * 0.12, cut);
                self.circle(cx, cy - s * 0.2, s * 0.05, c);
                self.circle(cx, cy + s * 0.08, s * 0.04, cut);
                self.circle(cx, cy + s * 0.22, s * 0.04, cut);
            }
            "memo" => {
                let (w, h) = (s * 0.7, s * 0.82);
                self.pill(cx - w / 2.0, cy - h / 2.0, w, h, s * 0.12, c);
                for i in 0..3 {
                    let lw = if i == 2 { w * 0.4 } else { w * 0.64 };
                    self.pill(cx - w * 0.32, cy - h * 0.22 + i as f32 * h * 0.22, lw, s * 0.07, s * 0.035, cut);
                }
            }
            "sparkle" => {
                // eight soft rays (used for the AI assistant app)
                for k in 0..8 {
                    let th = std::f32::consts::TAU * k as f32 / 8.0 + 0.2;
                    let len = if k % 2 == 0 { s * 0.46 } else { s * 0.34 };
                    let mut pb = PathBuilder::new();
                    pb.move_to(cx, cy);
                    pb.line_to(cx + th.cos() * len, cy + th.sin() * len);
                    self.stroke(pb, s * 0.13, c);
                }
            }
            "check" => {
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.3, cy);
                pb.line_to(cx - s * 0.08, cy + s * 0.24);
                pb.line_to(cx + s * 0.32, cy - s * 0.24);
                self.stroke(pb, s * 0.13, c);
            }
            "xmark" => {
                for d in [-1.0f32, 1.0] {
                    let mut pb = PathBuilder::new();
                    pb.move_to(cx - s * 0.26, cy - d * s * 0.26);
                    pb.line_to(cx + s * 0.26, cy + d * s * 0.26);
                    self.stroke(pb, s * 0.13, c);
                }
            }
            "down" | "up" => {
                let d = if name == "down" { 1.0 } else { -1.0 };
                self.pill(cx - s * 0.05, cy - s * 0.32, s * 0.1, s * 0.6, s * 0.05, c);
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.26, cy + d * s * 0.06);
                pb.line_to(cx, cy + d * s * 0.34);
                pb.line_to(cx + s * 0.26, cy + d * s * 0.06);
                self.stroke(pb, s * 0.1, c);
            }
            _ => self.note(cx, cy, s, c),
        }
    }

    /// Arc from angle a0 to a1 (radians, 0 = 3 o'clock, clockwise).
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, w: f32, c: u32) {
        let mut pb = PathBuilder::new();
        let n = (((a1 - a0).abs() * r / 6.0) as usize).max(8);
        pb.move_to(cx + r * a0.cos(), cy + r * a0.sin());
        for k in 1..=n {
            let a = a0 + (a1 - a0) * k as f32 / n as f32;
            pb.line_to(cx + r * a.cos(), cy + r * a.sin());
        }
        self.stroke(pb, w, c);
    }

    // ---- status: wifi + battery
    /// iOS Wi-Fi: a pie wedge and two curved bands, filled. (cx, cy) = centre of the glyph.
    pub fn wifi(&mut self, cx: f32, cy: f32, on: bool, c: u32) {
        let (c, _keep) = self.ink(c, cx - 16.0, cy - 16.0, 32.0, 32.0);
        let dim = (c & 0x00ffffff) | 0x55000000;
        let col = if on { c } else { dim };
        let ay = cy + 10.0; // apex
        let (a0, a1) = (-2.36f32, -0.785f32);
        let arc = |pb: &mut PathBuilder, r: f32, from: f32, to: f32| {
            let n = 14;
            for k in 0..=n {
                let a = from + (to - from) * k as f32 / n as f32;
                pb.line_to(cx + r * a.cos(), ay + r * a.sin());
            }
        };
        // pie
        let mut pb = PathBuilder::new();
        pb.move_to(cx, ay);
        arc(&mut pb, 7.0, a0, a1);
        pb.close();
        self.fill_path(pb, col);
        for (r0, r1) in [(10.0f32, 14.5f32), (17.5, 22.0)] {
            let mut pb = PathBuilder::new();
            pb.move_to(cx + r1 * a0.cos(), ay + r1 * a0.sin());
            arc(&mut pb, r1, a0, a1);
            arc(&mut pb, r0, a1, a0);
            pb.close();
            self.fill_path(pb, col);
        }
    }

    /// (how bright, how coloured) what is already in this box looks. In a see-through layer the
    /// picture under it counts too; None if nothing is known.
    fn seen(&self, x: f32, y: f32, w: f32, h: f32) -> Option<(u32, u32)> {
        let (pw, ph) = (self.px.width() as i32, self.px.height() as i32);
        let (x0, y0) = ((x as i32).clamp(0, pw - 1), (y as i32).clamp(0, ph - 1));
        let (x1, y1) = (((x + w) as i32).clamp(x0 + 1, pw), ((y + h) as i32).clamp(y0 + 1, ph));
        let d = self.px.data();
        let (mut rgb, mut cover, mut n) = ([0u32; 3], 0u32, 0u32);
        for yy in (y0..y1).step_by(6) {
            for xx in (x0..x1).step_by(6) {
                let i = ((yy * pw + xx) * 4) as usize;
                (0..3).for_each(|k| rgb[k] += d[i + k] as u32);
                cover += d[i + 3] as u32;
                n += 1;
            }
        }
        let (rgb, cover) = (rgb.map(|v| v / n), cover / n); // (premultiplied)
        let lum = (rgb[0] * 299 + rgb[1] * 587 + rgb[2] * 114) / 1000;
        let spread = rgb.iter().max().unwrap() - rgb.iter().min().unwrap();
        if cover > 250 {
            return Some((lum, spread));
        }
        match crate::mode::behind(x, y, w, h) {
            Some(b) => Some((lum + b * (255 - cover) / 255, spread)),
            None if cover >= 90 => Some((lum * 255 / cover, spread * 255 / cover)),
            None => None,
        }
    }

    /// The colours of a line of text in this box, and of its softer part, for lines drawn in
    /// pieces that must match.
    pub fn ink_line(&self, x: f32, y: f32, w: f32, h: f32) -> (u32, u32) {
        let dark = (crate::mode::light() || crate::mode::clear()) && self.wants_dark(x, y, w, h);
        let c = |c| if dark { crate::mode::flip(c) } else { c };
        (c(color::WHITE), c(color::TEXT_SOFT))
    }

    /// Is what is in this box light enough for dark ink? White is kept for longer in dark mode.
    pub fn wants_dark(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self.seen(x, y, w, h).is_some_and(|s| s.0 > if crate::mode::light() { DARK_INK_FROM } else if crate::mode::clear() { CLEAR_INK_FROM } else { 170 })
    }

    /// The ink for text or a mark in this box. A colour is made deeper on something light and
    /// lighter on something dark, until it reads. In light mode a neutral one that would not
    /// read on what is already there is turned over (white to near black, and back). Nothing
    /// drawn there yet (a see-through layer): kept. With it, a guard that keeps the colour from
    /// being changed a second time while it is drawn.
    fn ink(&self, c: u32, x: f32, y: f32, w: f32, h: f32) -> (u32, crate::mode::Keep) {
        use crate::mode;
        let own = !mode::neutral(c);
        let faint = own && mode::luma(c) < 90; // a deep accent, say
        if mode::kept() || !(mode::light() || mode::clear() || faint) {
            return (c, mode::as_is());
        }
        let Some((lum, spread)) = self.seen(x, y, w, h) else { return (c, mode::as_is()) };
        // on a coloured badge or button white reads well until it is quite pale
        let on_light = lum > if spread > 90 { 165 } else if mode::clear() { CLEAR_INK_FROM } else { DARK_INK_FROM };
        let light_ink = mode::luma(c) > 127;
        if own {
            if faint && lum < 80 {
                return (lighten(c, 130), mode::as_is());
            }
            // a bright colour (yellow, green, saffron) as text on white: the same colour, deeper
            let k = if on_light { (105.0 / mode::luma(c).max(1) as f32).min(1.0) } else { 1.0 };
            return (shade(c, k), mode::as_is());
        }
        let c = if on_light == light_ink { mode::flip(c) } else { c };
        // clear glass over a picture: second-line greys come closer to white (or black), or
        // they would sink into the middle greys behind them
        let c = if mode::clear() && lum > 60 {
            let (v, to) = (mode::luma(c), if on_light { 0 } else { 255 });
            if (70..215).contains(&v) { lerp_grey(c, to, 0.6) } else { c }
        } else {
            c
        };
        (c, mode::as_is())
    }

    /// iOS battery with the percentage inside. x = left edge, cy = vertical centre.
    /// White or black, whichever reads better over what is already drawn in this box (status
    /// bar icons and time over a bright wallpaper or cover turn black).
    pub fn ink_behind(&self, x: f32, y: f32, w: f32, h: f32) -> u32 {
        let (pw, ph) = (self.px.width() as i32, self.px.height() as i32);
        let (x0, y0) = ((x as i32).clamp(0, pw - 1), (y as i32).clamp(0, ph - 1));
        let (x1, y1) = (((x + w) as i32).clamp(x0 + 1, pw), ((y + h) as i32).clamp(y0 + 1, ph));
        let d = self.px.data();
        let (mut sum, mut n) = (0u64, 0u64);
        for yy in (y0..y1).step_by(3) {
            for xx in (x0..x1).step_by(3) {
                let i = ((yy * pw + xx) * 4) as usize;
                sum += (d[i] as u64 * 299 + d[i + 1] as u64 * 587 + d[i + 2] as u64 * 114) / 1000;
                n += 1;
            }
        }
        if n > 0 && sum / n > 170 { color::BLACK } else { color::WHITE }
    }

    pub fn battery(&mut self, x: f32, cy: f32, pct: u32, charging: bool, c: u32) {
        let (w, h) = (50.0f32, 24.0f32);
        let y = cy - h / 2.0;
        self.pill(x, y, w, h, 7.5, (c & 0x00ffffff) | 0x59000000);
        // the level in colour: green, red when low
        let fill = if !charging && pct <= 20 { 0xffff3b30 } else { 0xff34c759 };
        let fw = (w * pct.min(100) as f32 / 100.0).max(8.0);
        if let Some(p) = rrect(x, y, w, h, 7.5) {
            // clip the level to the battery shape
            let mut mask = Mask::new(self.px.width(), self.px.height()).unwrap();
            mask.fill_path(&p, FillRule::Winding, true, Transform::identity());
            if let Some(r) = Rect::from_xywh(x, y, fw, h) {
                self.px.fill_rect(r, &paint(fill), Transform::identity(), Some(&mask));
            }
        }
        self.pill(x + w + 2.5, cy - 4.5, 3.5, 9.0, 1.75, (c & 0x00ffffff) | 0x66000000);
        // digits like iOS: dark over the filled part, white over the empty part
        let t = pct.min(100).to_string();
        let on_fill = if !charging && pct <= 20 { color::WHITE } else { color::BLACK };
        let tw = self.fonts.width(F::Bold, 17.0, &t);
        let bolt = if charging { 9.0 } else { 0.0 };
        let tx = x + w / 2.0 - (tw + bolt) / 2.0;
        let draw = |g: &mut Gfx, tc: u32| {
            g.text(F::Bold, 17.0, &t, tx, cy + 6.0, tc, Align::Left);
            if charging {
                g.glyph("bolt", tx + tw + 5.0, cy, 13.0, tc);
            }
        };
        draw(self, c);
        let (pw, ph) = (self.px.width() as i32, self.px.height() as i32);
        let (rx0, ry0, rx1, ry1) = ((x as i32).max(0), (y as i32).max(0), ((x + w) as i32 + 1).min(pw), ((y + h) as i32 + 1).min(ph));
        let saved: Vec<u8> = (ry0..ry1).flat_map(|yy| self.px.data()[((yy * pw + rx0) * 4) as usize..((yy * pw + rx1) * 4) as usize].to_vec()).collect();
        draw(self, on_fill);
        let split = (x + fw) as i32;
        let row = ((rx1 - rx0) * 4) as usize;
        for (k, yy) in (ry0..ry1).enumerate() {
            for xx in split.max(rx0)..rx1 {
                let di = ((yy * pw + xx) * 4) as usize;
                let si = k * row + ((xx - rx0) * 4) as usize;
                self.px.data_mut()[di..di + 4].copy_from_slice(&saved[si..si + 4]);
            }
        }
    }

    /// Vertical gradient rectangle (top colour → bottom colour), smooth.
    pub fn vgradient(&mut self, x: f32, y: f32, w: f32, h: f32, top: u32, bottom: u32) {
        if let (Some(r), Some(sh)) = (
            Rect::from_xywh(x, y, w, h),
            LinearGradient::new(Point::from_xy(x, y), Point::from_xy(x, y + h), vec![GradientStop::new(0.0, col(top)), GradientStop::new(1.0, col(bottom))], SpreadMode::Pad, Transform::identity()),
        ) {
            let mut p = Paint::default();
            p.shader = sh;
            self.px.fill_rect(r, &p, Transform::identity(), None);
        }
    }

/// A rounded rectangle outline.
    pub fn ring_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, argb: u32) {
        if let Some(p) = rrect(x + width / 2.0, y + width / 2.0, w - width, h - width, (r - width / 2.0).max(0.0)) {
            self.px.stroke_path(&p, &paint(argb), &Stroke { width, ..Default::default() }, Transform::identity(), None);
        }
    }

    /// A rounded card filled top to bottom with a gradient (the colour widgets).
    pub fn pill_gradient(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, top: u32, bottom: u32) {
        if let (Some(path), Some(sh)) = (
            rrect(x, y, w, h, r),
            LinearGradient::new(Point::from_xy(x, y), Point::from_xy(x, y + h), vec![GradientStop::new(0.0, col(top)), GradientStop::new(1.0, col(bottom))], SpreadMode::Pad, Transform::identity()),
        ) {
            let mut p = Paint::default();
            p.shader = sh;
            p.anti_alias = true;
            self.px.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    /// A filled outline, shaded from `top` at y0 to `bottom` at y1.
    pub fn polygon_gradient(&mut self, pts: &[(f32, f32)], y0: f32, y1: f32, top: u32, bottom: u32) {
        let mut pb = PathBuilder::new();
        for (i, &(x, y)) in pts.iter().enumerate() {
            if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        pb.close();
        let stops = vec![GradientStop::new(0.0, col(top)), GradientStop::new(1.0, col(bottom))];
        if let (Some(path), Some(sh)) = (pb.finish(), LinearGradient::new(Point::from_xy(0.0, y0), Point::from_xy(0.0, y1), stops, SpreadMode::Pad, Transform::identity())) {
            let p = Paint { shader: sh, anti_alias: true, ..Default::default() };
            self.px.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn hgradient(&mut self, x: f32, y: f32, w: f32, h: f32, left: u32, right: u32) {
        if let (Some(r), Some(sh)) = (
            Rect::from_xywh(x, y, w, h),
            LinearGradient::new(Point::from_xy(x, y), Point::from_xy(x + w, y), vec![GradientStop::new(0.0, col(left)), GradientStop::new(1.0, col(right))], SpreadMode::Pad, Transform::identity()),
        ) {
            let mut p = Paint::default();
            p.shader = sh;
            self.px.fill_rect(r, &p, Transform::identity(), None);
        }
    }

    /// Open polyline (round caps).
    pub fn line(&mut self, pts: &[(f32, f32)], w: f32, c: u32) {
        let mut pb = PathBuilder::new();
        for (k, (x, y)) in pts.iter().enumerate() {
            if k == 0 { pb.move_to(*x, *y) } else { pb.line_to(*x, *y) }
        }
        self.stroke(pb, w, c);
    }

    /// Filled polygon.
    pub fn polygon(&mut self, pts: &[(f32, f32)], c: u32) {
        let mut pb = PathBuilder::new();
        for (k, (x, y)) in pts.iter().enumerate() {
            if k == 0 { pb.move_to(*x, *y) } else { pb.line_to(*x, *y) }
        }
        pb.close();
        if let Some(path) = pb.finish() {
            let mut pt = paint(c);
            pt.anti_alias = true;
            self.px.fill_path(&path, &pt, FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Square artwork that melts into the background: fades out over the right `fr`
    /// and bottom `fb` fractions (and a little at the top), like the iPod "Saran" screen.
    pub fn faded_art(&mut self, img: &Pixmap, x: f32, y: f32, s: f32, fr: f32, fb: f32) {
        self.faded_art_top(img, x, y, s, fr, fb, 0.08);
    }

    /// faded_art with the top fade's length too (`ft`, a fraction of the size).
    #[allow(clippy::too_many_arguments)]
    pub fn faded_art_top(&mut self, img: &Pixmap, x: f32, y: f32, s: f32, fr: f32, fb: f32, ft: f32) {
        let n = s.max(1.0) as u32;
        let Some(mut tmp) = Pixmap::new(n, n) else { return };
        let k = s / (img.width() as f32).min(img.height() as f32);
        let ox = (s - img.width() as f32 * k) / 2.0;
        let oy = (s - img.height() as f32 * k) / 2.0;
        let pp = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
        tmp.draw_pixmap(0, 0, img.as_ref(), &pp, Transform::from_row(k, 0.0, 0.0, k, ox, oy), None);
        let fade = |tmp: &mut Pixmap, a: Point, b: Point, stops: Vec<GradientStop>| {
            if let (Some(r), Some(sh)) = (Rect::from_xywh(0.0, 0.0, s, s), LinearGradient::new(a, b, stops, SpreadMode::Pad, Transform::identity())) {
                let mut p = Paint::default();
                p.shader = sh;
                p.blend_mode = tiny_skia::BlendMode::DestinationIn;
                tmp.fill_rect(r, &p, Transform::identity(), None);
            }
        };
        let o = col(color::WHITE);
        let z = col(0x00ffffff);
        fade(&mut tmp, Point::from_xy(0.0, 0.0), Point::from_xy(s, 0.0), vec![GradientStop::new(0.0, o), GradientStop::new(1.0 - fr, o), GradientStop::new(1.0, z)]);
        fade(&mut tmp, Point::from_xy(0.0, 0.0), Point::from_xy(0.0, s), vec![GradientStop::new(0.0, z), GradientStop::new(ft, o), GradientStop::new(1.0 - fb, o), GradientStop::new(1.0, z)]);
        lay(&mut self.px, &tmp, x as i32, y as i32);
    }

    /// The new Apple Music style app icon: pink→red squircle, glassy sheen, white notes.
    pub fn music_app_icon(&mut self, x: f32, y: f32, s: f32) {
        let _keep = crate::mode::as_is();
        // Apple Music style: a flat tile, light coral at the top to deep red at the bottom,
        // with a white pair of beamed eighth notes (tilted oval heads, slanted beam)
        if let Some(p) = rrect(x, y, s, s, s * 0.225) {
            if let Some(sh) = LinearGradient::new(
                Point::from_xy(x, y),
                Point::from_xy(x, y + s),
                vec![GradientStop::new(0.0, col(0xfffb5c74)), GradientStop::new(1.0, col(0xfffa233b))],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut pt = Paint::default();
                pt.shader = sh;
                pt.anti_alias = true;
                self.px.fill_path(&p, &pt, FillRule::Winding, Transform::identity(), None);
            }
        }
        let at = |u: f32, v: f32| (x + s * u, y + s * v);
        let mut pb = PathBuilder::new();
        // the two stems and the beam as one outline: left stem, up the beam, right stem
        let (sw, bt) = (0.056, 0.105); // stem width, beam thickness
        let (l0, r1) = (0.420, 0.735); // left stem's left edge, right stem's right edge
        let (ly, ry) = (0.300, 0.225); // beam top at the left and right
        let slope = (ry - ly) / (r1 - l0);
        let beam_at = |u: f32| ly + (u - l0) * slope;
        for (u, v) in [
            (l0, 0.70),
            (l0, ly),
            (r1, ry),
            (r1, 0.63),
            (r1 - sw, 0.63),
            (r1 - sw, beam_at(r1 - sw) + bt),
            (l0 + sw, beam_at(l0 + sw) + bt),
            (l0 + sw, 0.70),
        ]
        .iter()
        .enumerate()
        .map(|(i, &(u, v))| (i, at(u, v)))
        {
            if u == 0 { pb.move_to(v.0, v.1) } else { pb.line_to(v.0, v.1) }
        }
        pb.close();
        // note heads: ovals tilted up to the right, their right edge on the stem
        for (cu, cv) in [(l0 + sw - 0.112, 0.700), (r1 - 0.112, 0.630)] {
            let (cx, cy) = at(cu, cv);
            let (rx, ry) = (s * 0.118, s * 0.086);
            if let Some(r) = Rect::from_xywh(-rx, -ry, rx * 2.0, ry * 2.0) {
                pb.push_path(&PathBuilder::from_oval(r).unwrap().transform(Transform::from_rotate(-22.0).post_translate(cx, cy)).unwrap());
            }
        }
        if let Some(path) = pb.finish() {
            self.px.fill_path(&path, &paint(color::WHITE), FillRule::Winding, Transform::identity(), None);
        }
    }

    /// iOS 27 Liquid Glass text: see-through fill with a bright bevelled rim (like the
    /// lock-screen clock). Returns the text width.
    pub fn glass_text(&mut self, f: F, size: f32, s: &str, x: f32, y: f32, tint: u32, align: Align) -> f32 {
        if noir() || crate::mode::clear() || (crate::mode::light() && !crate::mode::kept()) {
            // light mode: plain ink that reads on what is behind it (glass letters would be pale
            // on pale). Noir: plain white; big numbers in a lighter weight, like a watch face
            return self.text(if noir() && size > 80.0 { F::Med } else { f }, size, s, x, y, tint, align);
        }
        let w = self.fonts.width(f, size, s);
        let left = match align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        let pad = 6.0;
        let (lw, lh) = ((w + 2.0 * pad).ceil() as u32, (scaled(size) * 1.4).ceil() as u32);
        let (ox, oy) = ((left - pad).floor() as i32, (y - scaled(size) * 1.1).floor() as i32);
        // remembered, like glass cards (the same words over the same pixels look the same)
        let mut params = vec![2u32, f as u32, size.to_bits(), x.to_bits(), y.to_bits(), tint, align as u32];
        params.extend(s.chars().map(|c| c as u32));
        let s = s.to_string();
        self.remembered(&params, (ox as f32, oy as f32, (ox + lw as i32) as f32, (oy + lh as i32) as f32), |g| g.glass_text_raw(f, size, &s, left, y, tint, lw, lh, ox, oy));
        w
    }

    #[allow(clippy::too_many_arguments)]
    fn glass_text_raw(&mut self, f: F, size: f32, s: &str, left: f32, y: f32, tint: u32, lw: u32, lh: u32, ox: i32, oy: i32) {
        let Some(layer) = Pixmap::new(lw.max(1), lh.max(1)) else { return };
        // draw the text alone into a layer to get its shape
        let saved = std::mem::replace(&mut self.px, layer);
        self.text(f, size, s, left - ox as f32, y - oy as f32, color::WHITE, Align::Left);
        let layer = std::mem::replace(&mut self.px, saved);
        let a = |xx: i32, yy: i32| -> f32 {
            if xx < 0 || yy < 0 || xx >= lw as i32 || yy >= lh as i32 { 0.0 } else { layer.data()[((yy * lw as i32 + xx) * 4 + 3) as usize] as f32 / 255.0 }
        };
        let d = (scaled(size) / 40.0).round().max(1.0) as i32; // bevel depth
        let (tr, tg, tb) = (((tint >> 16) & 255) as f32, ((tint >> 8) & 255) as f32, (tint & 255) as f32);
        let (pw, ph) = (self.px.width() as i32, self.px.height() as i32);
        let data = self.px.data_mut();
        for yy in 0..lh as i32 {
            let vy = yy as f32 / lh as f32; // 0 top → 1 bottom
            for xx in 0..lw as i32 {
                let c = a(xx, yy);
                if c <= 0.0 {
                    continue;
                }
                let (px_, py_) = (ox + xx, oy + yy);
                if px_ < 0 || py_ < 0 || px_ >= pw || py_ >= ph {
                    continue;
                }
                let rim = (c - a(xx - d, yy - d)).max(0.0); // lit top-left edges
                let shade = (c - a(xx + d, yy + d)).max(0.0); // bottom-right edges
                let body = 0.42 + 0.3 * (1.0 - vy); // brighter at the top
                let i = ((py_ * pw + px_) * 4) as usize;
                let (dr, dg, db) = (data[i] as f32, data[i + 1] as f32, data[i + 2] as f32);
                // tinted translucent body
                let ab = body * c;
                let mut r = dr + (tr - dr) * ab;
                let mut g_ = dg + (tg - dg) * ab;
                let mut b = db + (tb - db) * ab;
                // bright rim and a soft inner shadow
                let ar = (rim * 0.85).min(1.0);
                r += (255.0 - r) * ar;
                g_ += (255.0 - g_) * ar;
                b += (255.0 - b) * ar;
                let as_ = shade * 0.2;
                r *= 1.0 - as_;
                g_ *= 1.0 - as_;
                b *= 1.0 - as_;
                data[i] = r.clamp(0.0, 255.0) as u8;
                data[i + 1] = g_.clamp(0.0, 255.0) as u8;
                data[i + 2] = b.clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Fast box blur on a small pixmap (3 passes ≈ gaussian), used for backdrops.
/// A bright, busy little scene for previewing Liquid glass in Settings: a sunset with a
/// sun, coloured balls and white stripes, so the bending at the rim is easy to see.
pub fn preview_scene(w: u32, h: u32) -> Pixmap {
    let mut px = Pixmap::new(w, h).unwrap();
    let (fw, fh) = (w as f32, h as f32);
    if let (Some(r), Some(sh)) = (
        Rect::from_xywh(0.0, 0.0, fw, fh),
        LinearGradient::new(
            Point::from_xy(0.0, 0.0),
            Point::from_xy(fw * 0.3, fh),
            vec![GradientStop::new(0.0, col(0xff3a7bd5)), GradientStop::new(0.45, col(0xffd96c8c)), GradientStop::new(0.75, col(0xffffa45c)), GradientStop::new(1.0, col(0xff2b1a3d))],
            SpreadMode::Pad,
            Transform::identity(),
        ),
    ) {
        let mut p = Paint::default();
        p.shader = sh;
        px.fill_rect(r, &p, Transform::identity(), None);
    }
    // white diagonal stripes
    for i in 0..14 {
        let x = -fh + i as f32 * 60.0;
        let mut pb = PathBuilder::new();
        pb.move_to(x, fh);
        pb.line_to(x + fh, 0.0);
        if let Some(path) = pb.finish() {
            px.stroke_path(&path, &paint(0x40ffffff), &Stroke { width: 6.0, ..Default::default() }, Transform::identity(), None);
        }
    }
    let balls = [(0.72, 0.16, 0.14, 0xffffe066), (0.2, 0.42, 0.09, 0xff34c759), (0.8, 0.55, 0.11, color::BLUE), (0.35, 0.8, 0.12, 0xffff3b30), (0.75, 0.88, 0.07, color::WHITE)];
    for (bx, by, br, c) in balls {
        if let Some(path) = PathBuilder::from_circle(fw * bx, fh * by, fw * br) {
            px.fill_path(&path, &paint(c), FillRule::Winding, Transform::identity(), None);
        }
    }
    px
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn blur(img: &mut Pixmap, r: i32) {
    // three box passes each way (about a gaussian); all four channels at once
    let (w, h) = (img.width() as usize, img.height() as usize);
    if r <= 0 || w == 0 || h == 0 {
        return;
    }
    let r = r as usize;
    let div = (2 * r + 1) as u32;
    let mut a = img.data().to_vec();
    let mut b = vec![0u8; a.len()];
    // one line: `n` pixels, `step` bytes apart, starting at `start`
    let line = |src: &[u8], dst: &mut [u8], start: usize, step: usize, n: usize| {
        let at = |i: isize| start + (i.clamp(0, n as isize - 1) as usize) * step;
        let mut acc = [0u32; 4];
        for k in -(r as isize)..=(r as isize) {
            let o = at(k);
            for c in 0..4 {
                acc[c] += src[o + c] as u32;
            }
        }
        for i in 0..n {
            let o = start + i * step;
            for c in 0..4 {
                dst[o + c] = (acc[c] / div) as u8;
            }
            let (add, sub) = (at(i as isize + r as isize + 1), at(i as isize - r as isize));
            for c in 0..4 {
                acc[c] = acc[c] + src[add + c] as u32 - src[sub + c] as u32;
            }
        }
    };
    for _ in 0..3 {
        for y in 0..h {
            line(&a, &mut b, y * w * 4, 4, w);
        }
        std::mem::swap(&mut a, &mut b);
        for x in 0..w {
            line(&a, &mut b, x * 4, w * 4, h);
        }
        std::mem::swap(&mut a, &mut b);
    }
    img.data_mut().copy_from_slice(&a);
}

/// Decode JPEG/PNG bytes into a premultiplied pixmap, scaled to fit `max`.
pub fn decode(bytes: &[u8], max: u32) -> Option<Pixmap> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > max || img.height() > max { img.thumbnail(max, max) } else { img };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut px = Pixmap::new(w, h)?;
    for (d, s) in px.data_mut().chunks_exact_mut(4).zip(rgba.as_raw().chunks_exact(4)) {
        let a = s[3] as u32;
        d[0] = (s[0] as u32 * a / 255) as u8;
        d[1] = (s[1] as u32 * a / 255) as u8;
        d[2] = (s[2] as u32 * a / 255) as u8;
        d[3] = s[3];
    }
    Some(px)
}

/// Full-screen blurred, darkened backdrop from a cover.
pub fn backdrop(cover: &Pixmap) -> Pixmap {
    let _keep = crate::mode::as_is(); // Now Playing and its sheets are dark in every mode
    let mut small = Pixmap::new(64, 48).unwrap();
    let s = (64.0 / cover.width() as f32).max(48.0 / cover.height() as f32);
    let tx = (64.0 - cover.width() as f32 * s) / 2.0;
    let ty = (48.0 - cover.height() as f32 * s) / 2.0;
    small.draw_pixmap(0, 0, cover.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(s, 0.0, 0.0, s, tx, ty), None);
    blur(&mut small, 4);
    let mut big = Pixmap::new(W, H).unwrap();
    let k = W as f32 / 64.0;
    big.draw_pixmap(0, 0, small.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(k, H as f32 / 48.0), None);
    big.fill_rect(Rect::from_xywh(0.0, 0.0, W as f32, H as f32).unwrap(), &paint(0x73000000), Transform::identity(), None);
    big
}

/// The album art stretched over the whole screen, softly blurred and only lightly faded
/// (the "Saran" Now Playing background).
pub fn soft_backdrop(cover: &Pixmap) -> Pixmap {
    let _keep = crate::mode::as_is(); // Now Playing is dark in both modes
    let (sw, sh) = (160u32, 120u32);
    let mut small = Pixmap::new(sw, sh).unwrap();
    let s = (sw as f32 / cover.width() as f32).max(sh as f32 / cover.height() as f32);
    let tx = (sw as f32 - cover.width() as f32 * s) / 2.0;
    let ty = (sh as f32 - cover.height() as f32 * s) / 2.0;
    small.draw_pixmap(0, 0, cover.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(s, 0.0, 0.0, s, tx, ty), None);
    blur(&mut small, 3);
    let mut big = Pixmap::new(W, H).unwrap();
    big.draw_pixmap(0, 0, small.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(W as f32 / sw as f32, H as f32 / sh as f32), None);
    big.fill_rect(Rect::from_xywh(0.0, 0.0, W as f32, H as f32).unwrap(), &paint(0x2e000000), Transform::identity(), None);
    big
}

/// Average colour of an image (for backgrounds that match the artwork).
pub fn avg_color(img: &Pixmap) -> u32 {
    let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
    for p in img.pixels().iter().step_by(7) {
        r += p.red() as u64;
        g += p.green() as u64;
        b += p.blue() as u64;
        n += 1;
    }
    let n = n.max(1);
    color::BLACK | ((r / n) as u32) << 16 | ((g / n) as u32) << 8 | (b / n) as u32
}

/// Scale an ARGB colour's brightness (keeps alpha).
pub fn shade(c: u32, k: f32) -> u32 {
    let f = |v: u32| ((v as f32 * k).clamp(0.0, 255.0)) as u32;
    (c & color::BLACK) | f((c >> 16) & 255) << 16 | f((c >> 8) & 255) << 8 | f(c & 255)
}

/// The colour mixed with white until it is at least this bright (0-255).
pub fn lighten(c: u32, to: u32) -> u32 {
    let l = crate::mode::luma(c);
    if l >= to {
        return c;
    }
    let up = |v: u32| v + (255 - v) * (to - l) / (255 - l);
    (c & color::BLACK) | up((c >> 16) & 255) << 16 | up((c >> 8) & 255) << 8 | up(c & 255)
}

/// A grey moved `k` of the way towards `to` (0 black, 255 white), keeping its see-through part.
fn lerp_grey(c: u32, to: u32, k: f32) -> u32 {
    let f = |v: u32| (v as f32 + (to as f32 - v as f32) * k) as u32;
    (c & color::BLACK) | f((c >> 16) & 255) << 16 | f((c >> 8) & 255) << 8 | f(c & 255)
}

/// How vivid the wallpaper is shown: 0 = the photo as it is.
pub const VIVID_MAX: i32 = 15;
pub const VIVID: i32 = 8;
static VIVID_NOW: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

/// Lay see-through pixels (premultiplied) over others: a plain "over" per pixel, skipping the
/// empty ones, many times quicker than a general draw.
pub fn over(src: &[u8], dst: &mut [u8]) {
    for (sp, dp) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        match sp[3] as u32 {
            0 => {}
            255 => dp.copy_from_slice(sp),
            a => {
                let k = 255 - a;
                for i in 0..4 {
                    dp[i] = (sp[i] as u32 + (dp[i] as u32 * k + 127) / 255) as u8;
                }
            }
        }
    }
}

/// Lay a picture over another, at whole pixels; what falls outside is left off.
fn lay(to: &mut Pixmap, pic: &Pixmap, x: i32, y: i32) {
    let (tw, th, pw, ph) = (to.width() as i32, to.height() as i32, pic.width() as i32, pic.height() as i32);
    let (x0, x1) = (x.max(0), (x + pw).min(tw));
    if x1 <= x0 {
        return;
    }
    let n = (x1 - x0) as usize * 4;
    for row in y.max(0)..(y + ph).min(th) {
        let (s, d) = ((((row - y) * pw + x0 - x) * 4) as usize, ((row * tw + x0) * 4) as usize);
        over(&pic.data()[s..s + n], &mut to.data_mut()[d..d + n]);
    }
}

pub fn vivid() -> i32 {
    use std::sync::atomic::Ordering::Relaxed;
    if VIVID_NOW.load(Relaxed) < 0 {
        VIVID_NOW.store(crate::conf::value(crate::conf::VIVID).and_then(|v| v.parse().ok()).unwrap_or(VIVID).clamp(0, VIVID_MAX), Relaxed);
    }
    VIVID_NOW.load(Relaxed)
}

pub fn set_vivid(v: i32) {
    let v = v.clamp(0, VIVID_MAX);
    VIVID_NOW.store(v, std::sync::atomic::Ordering::Relaxed);
    let _ = crate::conf::write(crate::conf::VIVID, &v.to_string());
}

#[cfg(test)]
mod lay_tests {
    use super::*;

    /// The quick way comes out as the general one does, inside the screen and over every edge,
    /// and leaves the rest alone.
    #[test]
    fn as_the_general_one() {
        let mut pic = Pixmap::new(60, 40).unwrap();
        for (i, p) in pic.data_mut().chunks_exact_mut(4).enumerate() {
            let a = [0, 255, 90, 200][i % 4] as u32;
            p.copy_from_slice(&[(a * 7 / 9) as u8, (a / 3) as u8, (a * (i as u32 % 11) / 11) as u8, a as u8]);
        }
        for (x, y) in [(10, 10), (-20, -10), (80, 50), (0, 0), (-60, 0), (100, 0), (0, -40), (5, 60), (-500, 9)] {
            let mut a = Pixmap::new(100, 60).unwrap();
            a.data_mut().chunks_exact_mut(4).enumerate().for_each(|(i, p)| p.copy_from_slice(&[i as u8, (i * 3) as u8, 77, 255]));
            let before = a.clone();
            let mut b = a.clone();
            lay(&mut a, &pic, x, y);
            b.draw_pixmap(x, y, pic.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            // (the general one paints a column too many past a picture that starts off the left)
            for i in 0..100 * 60 {
                let (px, py) = (i as i32 % 100 - x, i as i32 / 100 - y);
                let inside = (0..60).contains(&px) && (0..40).contains(&py);
                let want = if inside { &b } else { &before };
                let same = (i * 4..i * 4 + 4).all(|k| a.data()[k].abs_diff(want.data()[k]) <= if inside { 2 } else { 0 });
                assert!(same, "at {x},{y}: pixel {px},{py}");
            }
        }
    }
}
