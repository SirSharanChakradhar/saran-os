//! The Photos widget: the pictures chosen for it in Gallery (START on an open photo), another
//! one every hour. Small copies are kept in internal memory, so it works without the SD card
//! and away from the Immich server.
use saranpod_ui::design::{color, size};
use saranpod_ui::gfx::{self, Align, Gfx, F};
use std::path::PathBuf;
use std::sync::Mutex;
use tiny_skia::Pixmap;

const DIR: &str = "/mnt/UDISK/saranpod/photos";
/// The longest side of a copy: more than the widest widget shows.
const SIDE: u32 = 800;
pub const MOST: usize = 24;

/// Where the copy of a photo is (`of`: its path, or its Immich id).
fn copy_of(of: &str) -> PathBuf {
    let h = of.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    PathBuf::from(format!("{DIR}/{h:016x}.jpg"))
}

pub fn has(of: &str) -> bool {
    copy_of(of).exists()
}

fn all() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(DIR).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jpg")).collect();
    v.sort();
    v
}

/// Put a photo in the widget, or take it out again: what to tell the person.
pub fn toggle(of: &str, pic: &Pixmap) -> String {
    let f = copy_of(of);
    if f.exists() {
        let _ = std::fs::remove_file(f);
        return "Taken off the Photos widget".into();
    }
    let n = all().len();
    if n >= MOST {
        return format!("The Photos widget holds {MOST}: take one off first");
    }
    let rgb: Vec<u8> = pic.data().chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
    let Some(img) = image::RgbImage::from_raw(pic.width(), pic.height(), rgb) else { return "That didn't work".into() };
    let img = image::DynamicImage::ImageRgb8(img);
    let img = if img.width().max(img.height()) > SIDE { img.thumbnail(SIDE, SIDE) } else { img };
    let new = f.with_extension("new");
    let ok = std::fs::create_dir_all(DIR).is_ok() && img.save_with_format(&new, image::ImageFormat::Jpeg).is_ok() && std::fs::rename(&new, &f).is_ok();
    if !ok {
        let _ = std::fs::remove_file(new);
        return "No room to keep it".into();
    }
    format!("On the Photos widget  ·  {} in all", n + 1)
}

/// The hour's photo.
fn pick(n: usize, secs: i64) -> Option<usize> {
    (n > 0).then(|| (secs.max(0) / 3600) as usize % n)
}

pub fn now() -> Option<PathBuf> {
    let v = all();
    pick(v.len(), saranpod_hw::alarm::now()).map(|i| v[i].clone())
}

/// The widget; false when there is no photo yet (its card is drawn then).
pub fn draw(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    static SHOWN: Mutex<Option<(PathBuf, Pixmap)>> = Mutex::new(None);
    let Some(f) = now() else { return false };
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if shown.as_ref().is_none_or(|s| s.0 != f) {
        *shown = std::fs::read(&f).ok().and_then(|b| gfx::decode(&b, SIDE)).map(|p| (f, p));
    }
    let Some((_, p)) = shown.as_ref() else { return false };
    let _keep = saranpod_ui::mode::as_is();
    // a tall photo in a wide widget: more of its top stays, where the faces are
    let part = part_of(p.width(), p.height(), w / h).and_then(|(top, high)| p.clone_rect(tiny_skia::IntRect::from_xywh(0, top as i32, p.width(), high)?));
    g.image(part.as_ref().unwrap_or(p), x, y, w, h, r, 1.0);
    g.ring_rrect(x, y, w, h, r, 1.5, color::FILL);
    true
}

/// The rows of a photo to show in a shape `wide` times as wide as high: from which, how many.
/// None: it isn't too tall, and is shown whole or cut at its sides.
fn part_of(w: u32, h: u32, wide: f32) -> Option<(u32, u32)> {
    let high = (w as f32 / wide).round() as u32;
    (high > 0 && high < h).then(|| (((h - high) as f32 * 0.25) as u32, high))
}

/// On its card, before any photo was chosen.
pub fn draw_empty(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
    let cx = x + w / 2.0;
    g.glyph("photo", cx, y + h * 0.36, (h * 0.24).min(64.0), color::WHITE);
    g.text(F::Semi, size::CAPTION, "Photos", cx, y + h * 0.66, color::WHITE, Align::Center);
    g.text(F::Med, size::CAPTION, "Add in Gallery", cx, y + h * 0.66 + 34.0, color::TEXT2, Align::Center);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_one_each_hour() {
        assert_eq!(pick(0, 7200), None);
        assert_eq!((0..4).map(|h| pick(3, h * 3600 + 5).unwrap()).collect::<Vec<_>>(), [0, 1, 2, 0]);
        assert_eq!(pick(3, 3599), pick(3, 0));
        assert_eq!(part_of(600, 800, 2.0), Some((125, 300)));
        assert_eq!(part_of(800, 600, 1.0), None);
        assert_ne!(copy_of("/a/b.jpg"), copy_of("/a/c.jpg"));
    }
}
