//! Moving between screens (design guide §9): an app grows out of its icon and shrinks back
//! into it, Home's pages slide while the wallpaper stays, the rest fades.
//!
//! Both screens are drawn once, as always, and the graphics chip moves the two finished
//! pictures: no step is drawn by the processor, and nothing runs once it's over. Any press
//! ends it at once. With Reduce Motion everything is a short fade.
use saranpod_ui::gfx::{Gfx, H, W};
use saranpod_ui::{conf, filter};
use sdl2::event::Event;
use sdl2::pixels::PixelFormatEnum;
use sdl2::render::{BlendMode, Canvas, Texture, TextureCreator};
use sdl2::video::{Window, WindowContext};
use std::time::{Duration, Instant};

/// Reduce Motion is on while this file is there (Settings › Display).
pub const REDUCE: &str = "reduce-motion";
const ZOOM: u64 = 230;
const SLIDE: u64 = 220;
const FADE: u64 = 120;
/// The status bar's height: it stays put while pages slide under it.
const BAR: usize = 60;
/// How round an app's corners are while it grows.
const ROUND: f32 = 56.0;

pub fn reduced() -> bool {
    std::path::Path::new(&conf::settings(REDUCE)).exists()
}

/// Where you are, as far as moving between places goes.
#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    /// Home and what lies beside it, by position: the Widgets page, Home's pages, App Library.
    Page(i32),
    /// A full screen of its own, opened from one of those.
    App(&'static str),
    /// Something over the screen: Control Centre, Search, a folder, a small app.
    Over(&'static str),
    /// Never animated: the lock screen, an alarm, StandBy.
    Still,
}

pub const WIDGETS: Place = Place::Page(-1);
pub const LIBRARY: Place = Place::Page(100);

type Box4 = (f32, f32, f32, f32);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Open(Box4),
    Close(Box4),
    Slide(f32), // +1 the new page comes from the right
    Fade,
}

/// What to play from one place to another. `was` and `now` are the boxes in focus on each.
fn kind(a: &Place, b: &Place, was: Option<Box4>, now: Option<Box4>, reduce: bool) -> Option<Kind> {
    use Place::*;
    // nothing in focus to grow from: the middle of the screen, a little smaller
    let mid = (W as f32 * 0.15, H as f32 * 0.15, W as f32 * 0.7, H as f32 * 0.7);
    match (a, b) {
        _ if a == b => None,
        (Still, _) | (_, Still) => None,
        _ if reduce => Some(Kind::Fade),
        (Page(p), Page(q)) => Some(Kind::Slide(if q > p { 1.0 } else { -1.0 })),
        (Page(_), App(_)) => Some(Kind::Open(was.unwrap_or(mid))),
        (App(_), Page(_)) => Some(Kind::Close(now.unwrap_or(mid))),
        _ => Some(Kind::Fade),
    }
}

/// Quick at first, soft at the end.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The screen before the change, kept while the new one is drawn.
pub struct Before {
    place: Place,
    focus: Option<Box4>,
    px: Vec<u8>,
    layer: Option<Vec<u8>>, // the wallpaper under it
}

pub struct Anim<'a> {
    at: Place,
    to: Texture<'a>,
    old: Texture<'a>, // the things on a page, without the wallpaper
    new: Texture<'a>,
}

impl<'a> Anim<'a> {
    pub fn new(tc: &'a TextureCreator<WindowContext>) -> Option<Anim<'a>> {
        let t = || {
            let mut t = tc.create_texture_streaming(PixelFormatEnum::ABGR8888, W, H).ok()?;
            t.set_blend_mode(BlendMode::Blend);
            Some(t)
        };
        Some(Anim { at: Place::Still, to: t()?, old: t()?, new: t()? })
    }

    /// Home was behind an app, whose last picture is in the shown texture: leaving it is a
    /// close like any other.
    pub fn from_app(&mut self, seen: bool) {
        self.at = if seen { Place::App("app") } else { Place::Still };
    }

    /// Before the new frame is drawn: is it another place? Then what the old one looked like.
    pub fn before(&mut self, g: &mut Gfx, place: Place) -> Option<Before> {
        let focus = g.focus_at.take();
        let from = std::mem::replace(&mut self.at, place.clone());
        kind(&from, &place, None, None, false)?;
        let pages = matches!((&from, &place), (Place::Page(_), Place::Page(_)));
        let (px, layer) = if pages { (g.px.data().to_vec(), g.layer().map(|l| l.to_vec())) } else { (vec![], None) };
        Some(Before { place: from, focus, px, layer })
    }

    /// The new frame is drawn (in `g`), the old one is still in `shown`: play the way between.
    pub fn play(&mut self, g: &Gfx, b: Before, canvas: &mut Canvas<Window>, shown: &mut Texture, events: &sdl2::EventSubsystem) {
        let Some(mut k) = kind(&b.place, &self.at, b.focus, g.focus_at, reduced()) else { return };
        let row = W as usize * 4;
        if filter::through(g.px.data(), |px| self.to.update(None, px, row)).is_err() {
            return;
        }
        if let Kind::Slide(_) = k {
            // the same wallpaper under both, or it can't stay still
            let ok = match (&b.layer, g.layer()) {
                (Some(a), Some(l)) if a == l => self.to.update(None, &under(g.px.data(), l), row).is_ok() && things(&b.px, l).zip(things(g.px.data(), l)).is_some_and(|(o, n)| self.old.update(None, &o, row).is_ok() && self.new.update(None, &n, row).is_ok()),
                _ => false,
            };
            if !ok {
                k = Kind::Fade;
            }
        }
        let long = Duration::from_millis(match k {
            Kind::Open(_) | Kind::Close(_) => ZOOM,
            Kind::Slide(_) => SLIDE,
            Kind::Fade => FADE,
        });
        shown.set_blend_mode(BlendMode::Blend);
        let (t0, mut n) = (Instant::now(), 0u32);
        // the first step already shows movement; the caller shows the last one, still
        let mut t = 16.0 / long.as_millis() as f32;
        while t < 1.0 && !pressed(events) {
            self.step(k, t, canvas, shown);
            // (demo pictures: ten even steps, each saved as it was shown)
            if let Ok(d) = std::env::var("SARAN_STEPS") {
                if let Ok(p) = canvas.read_pixels(None, PixelFormatEnum::ABGR8888) {
                    let _ = std::fs::write(format!("{d}/{:?}-{n:02}.raw", self.at), p);
                }
                n += 1;
                t = n as f32 / 10.0;
                continue;
            }
            canvas.present();
            n += 1;
            t = (t0.elapsed().as_secs_f32() + 0.016) / long.as_secs_f32();
        }
        shown.set_alpha_mod(255);
        shown.set_blend_mode(BlendMode::None);
        if std::path::Path::new("/tmp/saranpod-prof").exists() {
            saranpod_ui::log(&format!("moved {:?} -> {:?}: {n} steps in {} ms", b.place, self.at, t0.elapsed().as_millis()));
        }
    }

    fn step(&mut self, k: Kind, t: f32, canvas: &mut Canvas<Window>, shown: &mut Texture) {
        let e = ease(t);
        match k {
            Kind::Fade => {
                canvas.copy(shown, None, None).ok();
                self.to.set_alpha_mod((e * 255.0) as u8);
                canvas.copy(&self.to, None, None).ok();
            }
            Kind::Open(from) => {
                shown.set_alpha_mod(255);
                canvas.copy(shown, None, None).ok();
                window(canvas, &self.to, from, e, (t * 4.0).min(1.0));
            }
            Kind::Close(into) => {
                self.to.set_alpha_mod(255);
                canvas.copy(&self.to, None, None).ok();
                window(canvas, shown, into, 1.0 - e, ((1.0 - t) * 2.5).min(1.0));
            }
            Kind::Slide(d) => {
                let at = |x: f32| sdl2::rect::Rect::new(x as i32, 0, W, H);
                self.to.set_alpha_mod(255);
                canvas.copy(&self.to, None, None).ok(); // (the wallpaper, with the new status bar)
                canvas.copy(&self.old, None, at(-d * W as f32 * e)).ok();
                canvas.copy(&self.new, None, at(d * W as f32 * (1.0 - e))).ok();
            }
        }
    }
}

/// A press waiting to be handled (letting go of a button isn't one).
fn pressed(events: &sdl2::EventSubsystem) -> bool {
    use sdl2::joystick::HatState;
    unsafe { sdl2::sys::SDL_PumpEvents() };
    let v: Vec<Event> = events.peek_events(32);
    v.iter().any(|e| match e {
        Event::JoyButtonDown { .. } | Event::KeyDown { .. } | Event::Quit { .. } => true,
        Event::JoyHatMotion { state, .. } => *state != HatState::Centered,
        _ => false,
    })
}

/// The wallpaper alone, with the page's status bar on it.
fn under(px: &[u8], layer: &[u8]) -> Vec<u8> {
    let cut = BAR * W as usize * 4;
    let mut v = px[..cut].to_vec();
    v.extend_from_slice(&layer[cut..]);
    filter::through(&v, |p| p.to_vec())
}

/// What is on a page, see-through where only the wallpaper shows; None if the page covers it.
fn things(px: &[u8], layer: &[u8]) -> Option<Vec<u8>> {
    let mut out = filter::through(px, |p| p.to_vec());
    let mut n = 0usize;
    for (i, (o, (p, l))) in out.chunks_exact_mut(4).zip(px.chunks_exact(4).zip(layer.chunks_exact(4))).enumerate() {
        let bare = i / (W as usize) < BAR || p[..3] == l[..3];
        o[3] = if bare { 0 } else { 255 };
        n += !bare as usize;
    }
    (n < px.len() / 4 * 9 / 10).then_some(out)
}

/// A screen as a rounded window between a box (`e` 0) and the whole screen (`e` 1). The
/// window shows the middle of the screen, cut to its own shape, never squeezed.
fn window(canvas: &mut Canvas<Window>, tex: &Texture, small: Box4, e: f32, alpha: f32) {
    use sdl2::sys;
    let (sw, sh) = (W as f32, H as f32);
    let (x, y) = (lerp(small.0, 0.0, e), lerp(small.1, 0.0, e));
    let (w, h) = (lerp(small.2, sw, e), lerp(small.3, sh, e));
    let r = lerp((small.2.min(small.3) * 0.24).min(ROUND), 0.0, e * e).max(if e < 0.98 { 12.0 } else { 0.0 }).min(w.min(h) / 2.0);
    let k = (w / sw).max(h / sh);
    let (u, v) = (w / k / sw, h / k / sh); // the part of the screen that shows
    let color = sys::SDL_Color { r: 255, g: 255, b: 255, a: (alpha * 255.0) as u8 };
    let vert = |px: f32, py: f32| sys::SDL_Vertex {
        position: sys::SDL_FPoint { x: px, y: py },
        color,
        tex_coord: sys::SDL_FPoint { x: 0.5 + ((px - x) / w - 0.5) * u, y: 0.5 + ((py - y) / h - 0.5) * v },
    };
    let mut verts = vec![vert(x + w / 2.0, y + h / 2.0)];
    const N: i32 = 8;
    for (cx, cy, a0) in [(x + w - r, y + r, -90.0f32), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 90.0), (x + r, y + r, 180.0)] {
        for i in 0..=N {
            let a = (a0 + 90.0 * i as f32 / N as f32).to_radians();
            verts.push(vert(cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    let rim = verts.len() as i32 - 1;
    let idx: Vec<i32> = (0..rim).flat_map(|i| [0, 1 + i, 1 + (i + 1) % rim]).collect();
    // SAFETY: the renderer and texture live as long as `canvas` and `tex`; the arrays outlive the call
    unsafe {
        sys::SDL_RenderGeometry(canvas.raw(), tex.raw(), verts.as_ptr(), verts.len() as i32, idx.as_ptr(), idx.len() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_move_has_its_way_back() {
        let b = Some((10.0, 20.0, 90.0, 90.0));
        let (h, app) = (Place::Page(0), Place::App("notes"));
        assert_eq!(kind(&h, &app, b, None, false), Some(Kind::Open(b.unwrap())));
        assert_eq!(kind(&app, &h, None, b, false), Some(Kind::Close(b.unwrap())));
        assert_eq!(kind(&h, &LIBRARY, b, b, false), Some(Kind::Slide(1.0)));
        assert_eq!(kind(&h, &WIDGETS, b, b, false), Some(Kind::Slide(-1.0)));
        assert_eq!(kind(&h, &Place::Over("search"), b, b, false), Some(Kind::Fade));
        // the lock screen shows at once, and staying put is no move
        assert_eq!(kind(&h, &Place::Still, b, b, false), None);
        assert_eq!(kind(&h, &h, b, b, false), None);
        // Reduce Motion: nothing travels
        assert_eq!(kind(&h, &app, b, None, true), Some(Kind::Fade));
        assert_eq!(kind(&h, &LIBRARY, b, b, true), Some(Kind::Fade));
    }

    #[test]
    fn only_what_is_on_the_page_moves() {
        let n = (W * H) as usize * 4;
        let layer = vec![9u8; n];
        let mut px = layer.clone();
        let i = ((200 * W + 300) * 4) as usize;
        px[i] = 200;
        px[0] = 200; // in the status bar: stays
        let o = things(&px, &layer).unwrap();
        assert_eq!((o[i + 3], o[i + 7], o[3]), (255, 0, 0));
        assert!(things(&vec![1u8; n], &layer).is_none());
    }
}
