//! Dark, light and Natural mode (Settings › Appearance). Natural ("none"): clear glass, nothing darkened or
//! whitened, and each word takes black or white ink from what is behind it.
//!
//! Saran is drawn for dark; in light mode every
//! neutral colour is turned over as it is painted: black glass and scrims become white, white
//! text becomes near black. Colours stay, and so do pictures, covers and icons. Something that
//! must keep its greys too (an icon, a switch's knob, Now Playing) holds an `as_is()` guard.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicI32, AtomicI64, Ordering::Relaxed};

/// (config value, shown as)
pub const MODES: [(&str, &str); 4] = [("dark", "Dark"), ("light", "Light"), ("none", "Natural · clear glass"), ("auto", "Automatic · light 6 am to 6 pm")];

static CHOICE: AtomicI32 = AtomicI32::new(-1);
static LIGHT: AtomicI32 = AtomicI32::new(-1);
static CHECKED: AtomicI64 = AtomicI64::new(0);

thread_local! {
    static KEEP: Cell<u32> = const { Cell::new(0) };
}

/// While this lives, colours on this thread are drawn as they are given.
pub struct Keep(());

pub fn as_is() -> Keep {
    KEEP.with(|k| k.set(k.get() + 1));
    Keep(())
}

impl Drop for Keep {
    fn drop(&mut self) {
        KEEP.with(|k| k.set(k.get() - 1));
    }
}

pub fn kept() -> bool {
    KEEP.with(|k| k.get() > 0)
}

/// The mode chosen, an index into MODES.
pub fn choice() -> usize {
    if CHOICE.load(Relaxed) < 0 {
        let v = crate::conf::value(crate::conf::MODE).unwrap_or_default();
        CHOICE.store(MODES.iter().position(|m| m.0 == v).unwrap_or(0) as i32, Relaxed);
    }
    CHOICE.load(Relaxed) as usize
}

pub fn set_choice(i: usize) {
    let i = i.min(MODES.len() - 1);
    CHOICE.store(i as i32, Relaxed);
    let _ = crate::conf::write(crate::conf::MODE, MODES[i].0);
    work_out();
}

fn work_out() -> bool {
    let now = unsafe { libc::time(std::ptr::null_mut()) } as i64;
    CHECKED.store(now, Relaxed);
    let on = match MODES[choice()].0 {
        "light" => true,
        "auto" => {
            let mut t: libc::tm = unsafe { std::mem::zeroed() };
            let secs = now as libc::time_t;
            unsafe { libc::localtime_r(&secs, &mut t) };
            (6..18).contains(&t.tm_hour)
        }
        _ => false,
    };
    LIGHT.store(on as i32, Relaxed);
    on
}

pub fn light() -> bool {
    match LIGHT.load(Relaxed) {
        -1 => work_out(),
        v => v == 1,
    }
}

/// No mode: glass without a tint.
pub fn clear() -> bool {
    MODES[choice()].0 == "none" && !kept()
}

/// A number for each mode, for the keys of what is kept drawn.
pub fn key() -> u32 {
    if MODES[choice()].0 == "none" { 2 } else { light() as u32 }
}

/// Called with every picture shown: Automatic changes over between two pictures, never
/// halfway through one.
pub fn tick() {
    if unsafe { libc::time(std::ptr::null_mut()) } as i64 - CHECKED.load(Relaxed) > 20 {
        work_out();
    }
}

/// Black, white or a grey (Saran's greys lean slightly blue).
pub fn neutral(c: u32) -> bool {
    let v = [(c >> 16) & 255, (c >> 8) & 255, c & 255];
    v.iter().max().unwrap() - v.iter().min().unwrap() <= 12
}

pub fn luma(c: u32) -> u32 {
    (((c >> 16) & 255) * 299 + ((c >> 8) & 255) * 587 + (c & 255) * 114) / 1000
}

/// A neutral colour turned over, as iPhone does it: a black page becomes a soft grey (ee), a
/// card on it (1c1c1e) nearly white, a raised control grey again, white text near black.
pub fn flip(c: u32) -> u32 {
    let f = |v: u32| {
        let v = v as f32;
        if v < 32.0 {
            return (238.0 + v * 0.55) as u32;
        }
        (255.0 - v * (0.4 + 0.6 * (v / 128.0).min(1.0))).round() as u32
    };
    (c & crate::design::color::BLACK) | f((c >> 16) & 255) << 16 | f((c >> 8) & 255) << 8 | f(c & 255)
}

// ---- what is behind a see-through layer
// Home draws its names into a layer of their own; this is how bright the picture under it is.

pub const CELL: usize = 32;

/// Cells in a row, and how bright each cell is.
pub type Behind = Option<(usize, Vec<u8>)>;

thread_local! {
    static BEHIND: RefCell<Behind> = const { RefCell::new(None) };
}

/// Remember how bright this picture is, cell by cell. Returns a word that changes when the ink
/// on it might, for the layer's key.
pub fn look_behind(px: &tiny_skia::Pixmap) -> u64 {
    let (w, h, d) = (px.width() as usize, px.height() as usize, px.data());
    let cols = w.div_ceil(CELL);
    let mut map = Vec::with_capacity(cols * h.div_ceil(CELL));
    let mut key = 0xcbf2_9ce4_8422_2325u64;
    for cy in (0..h).step_by(CELL) {
        for cx in (0..w).step_by(CELL) {
            let (mut sum, mut n) = (0u32, 0u32);
            for y in (cy + 4..(cy + CELL).min(h)).step_by(8) {
                for x in (cx + 4..(cx + CELL).min(w)).step_by(8) {
                    let i = (y * w + x) * 4;
                    sum += luma((d[i] as u32) << 16 | (d[i + 1] as u32) << 8 | d[i + 2] as u32);
                    n += 1;
                }
            }
            let v = (sum / n.max(1)) as u8;
            key = (key ^ (v / 32) as u64).wrapping_mul(0x0100_0000_01b3);
            map.push(v);
        }
    }
    BEHIND.with(|b| *b.borrow_mut() = Some((cols, map)));
    key
}

/// The same picture as before is under the layer: its brightness, as `behind_now` gave it.
pub fn set_behind(b: Behind) {
    BEHIND.with(|x| *x.borrow_mut() = b);
}

pub fn behind_now() -> Behind {
    BEHIND.with(|b| b.borrow().clone())
}

pub fn forget_behind() {
    BEHIND.with(|b| *b.borrow_mut() = None);
}

/// How bright the picture under the layer is in this box, if a layer is being drawn.
pub fn behind(x: f32, y: f32, w: f32, h: f32) -> Option<u32> {
    BEHIND.with(|b| {
        let b = b.borrow();
        let (cols, map) = b.as_ref()?;
        let rows = map.len() / cols;
        let c = |v: f32, n: usize| ((v.max(0.0) as usize) / CELL).min(n - 1);
        let (mut sum, mut n) = (0u32, 0u32);
        for r in c(y, rows)..=c(y + h, rows) {
            for k in c(x, *cols)..=c(x + w, *cols) {
                sum += map[r * cols + k] as u32;
                n += 1;
            }
        }
        Some(sum / n)
    })
}

/// The shade over a wallpaper behind text. In light mode it is white, and thicker: a dark
/// picture needs more white before dark text reads than a bright one needs black.
pub fn veil(shade: u32) -> u32 {
    if !light() || kept() || shade >> 24 == 0 {
        return shade;
    }
    (255 - (255 - (shade >> 24)) / 2) << 24 | day(shade) & crate::design::color::RGB
}

/// The colour to paint a surface, line or shade with.
pub fn day(c: u32) -> u32 {
    if kept() || !neutral(c) {
        return c;
    }
    if clear() {
        // a solid dark card becomes a pane of glass (not black: that is a page)
        let card = c >> 24 > 0x80 && (0x18..0x40).contains(&luma(c));
        return if card { crate::design::color::GLASS_CARD } else { c };
    }
    if light() { flip(c) } else { c }
}
