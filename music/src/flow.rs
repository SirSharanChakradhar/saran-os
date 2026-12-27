//! Album Flow: the albums as a row of covers in 3D. The chosen one faces you; the others
//! turn towards it on both sides, with their reflections on a glossy floor. D-pad left and
//! right glide through them, A opens one.
//!
//! The perspective is real: every screen column of a turned cover is scaled for its own
//! distance, so the far edge is shorter than the near one.
use saranpod_ui::design::color;
use saranpod_ui::gfx::{Gfx, H, W};
use tiny_skia::Pixmap;

/// Cover size (the middle one) and camera distance.
const S: f32 = 300.0;
const D: f32 = 760.0;

/// Where the covers sit: their centre line and middle.
pub const CX: f32 = W as f32 / 2.0;
pub const CY: f32 = 300.0;

/// One cover's place for an offset `d` from the middle (in covers, may be fractional):
/// (x of its centre, depth, turn in radians).
fn place(d: f32) -> (f32, f32, f32) {
    let t = d.abs().min(1.0);
    let sign = d.signum();
    let x = sign * (t * S * 0.70 + (d.abs() - 1.0).max(0.0) * S * 0.34);
    let z = t * S * 0.62;
    let a = sign * t * 60f32.to_radians();
    (x, z, a)
}

/// Darkens a packed RGBA pixel to k/256 (two channels per multiply).
#[inline(always)]
fn scale(p: u32, k: u32) -> u32 {
    let rb = ((p & 0x00ff00ff) * k >> 8) & 0x00ff00ff;
    let g = ((p >> 8 & 0x00ff00ff) * k) & 0xff00ff00;
    rb | g
}

/// One screen column of a cover: picture column, top, rows-per-row (1/65536ths), height.
struct Col {
    x: usize,
    u: usize,
    top: f32,
    step: u32,
    h: f32,
}

/// Draws `img` as a cover at offset `d`, with its reflection. `dim` darkens it (0..1).
/// The perspective is solved for each screen column (which point of the turned cover it
/// shows, and how tall it is there); then it's painted row by row, so memory is read and
/// written in order. Draw nearest first: `shown` marks the columns a nearer cover already
/// holds, and those are skipped (a nearer cover is taller, so it hides what's behind it).
pub fn cover(g: &mut Gfx, img: &Pixmap, d: f32, dim: f32, shown: &mut [bool]) {
    let (px, pz, a) = place(d);
    let (ca, sa) = (a.cos(), a.sin());
    let proj = |lx: f32| CX + (px + lx * ca) * D / (D + pz + lx * sa);
    let (xa, xb) = (proj(-S / 2.0), proj(S / 2.0));
    let (x0, x1) = (xa.min(xb).floor().max(0.0) as i32, xa.max(xb).ceil().min(W as f32) as i32);
    if x1 <= x0 {
        return;
    }
    let (iw, ih) = (img.width() as usize, img.height() as usize);
    let mut cols: Vec<Col> = Vec::with_capacity((x1 - x0) as usize);
    let (mut ymin, mut ymax) = (H as f32, 0.0f32);
    for x in x0..x1 {
        if shown[x as usize] {
            continue;
        }
        let q = x as f32 + 0.5 - CX;
        let den = q * sa - D * ca;
        if den.abs() < 1e-3 {
            continue;
        }
        let lx = (D * px - q * (D + pz)) / den;
        if !(-S / 2.0..=S / 2.0).contains(&lx) {
            continue;
        }
        shown[x as usize] = true;
        let h = S * D / (D + pz + lx * sa);
        let top = CY - h / 2.0;
        ymin = ymin.min(top);
        ymax = ymax.max(top + h * 1.55 + 3.0);
        let u = (((lx + S / 2.0) / S * iw as f32) as usize).min(iw - 1);
        cols.push(Col { x: x as usize, u, top, step: ((ih as f32 / h) * 65536.0) as u32, h });
    }
    if cols.is_empty() {
        return;
    }
    let src = img.data();
    let dst = g.px.data_mut();
    let sw = W as usize;
    let last = (ih - 1) as u32;
    let keep = ((1.0 - dim) * 256.0) as u32; // brightness, of 256
    let refl = (0.26 * (1.0 - dim) * 256.0) as u32;
    let get = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    for y in (ymin.max(0.0) as usize)..(ymax.min(H as f32) as usize) {
        let yf = y as f32 + 0.5;
        let row = y * sw;
        for c in &cols {
            let dy = yf - c.top;
            let di = (row + c.x) * 4;
            if dy >= 0.0 && dy < c.h {
                // the cover
                let v = ((dy * c.step as f32) as u32 >> 16).min(last) as usize;
                let mut p = get(src, (v * iw + c.u) * 4);
                if keep < 256 {
                    p = scale(p, keep);
                }
                dst[di..di + 4].copy_from_slice(&(p | color::BLACK).to_le_bytes());
            } else {
                // its reflection: upside down under it, faint, over what's there
                let r = dy - c.h - 3.0;
                if r >= 0.0 && r < c.h * 0.55 {
                    let v = (last - ((r * c.step as f32) as u32 >> 16).min(last)) as usize;
                    let o = get(dst, di);
                    let p = scale(o, 256 - refl).wrapping_add(scale(get(src, (v * iw + c.u) * 4), refl)) | color::BLACK;
                    dst[di..di + 4].copy_from_slice(&p.to_le_bytes());
                }
            }
        }
    }
}

/// The floor: the reflections fade into the background.
pub fn floor(g: &mut Gfx, bg: u32) {
    let y = CY + S / 2.0;
    g.vgradient(0.0, y - 30.0, W as f32, S * 0.55 + 40.0, bg & 0x00ffffff, bg);
    g.rect(0.0, y + S * 0.55 + 9.0, W as f32, H as f32, bg);
}

/// Covers to draw for the position `pos`: (index, offset), nearest first.
pub fn order(pos: f32, n: usize) -> Vec<(usize, f32)> {
    if n == 0 {
        return vec![];
    }
    let c = pos.round() as i64;
    let mut v: Vec<(usize, f32)> = (c - 6..=c + 6).filter(|&i| i >= 0 && (i as usize) < n).map(|i| (i as usize, i as f32 - pos)).collect();
    v.sort_by(|a, b| a.1.abs().partial_cmp(&b.1.abs()).unwrap());
    v
}

/// A plain cover for albums without art.
pub fn blank() -> Pixmap {
    let mut p = Pixmap::new(64, 64).unwrap();
    p.fill(tiny_skia::Color::from_rgba8(58, 58, 64, 255));
    p
}
