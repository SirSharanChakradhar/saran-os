//! Moving between screens (design guide §9): an app grows out of its icon and shrinks back
//! into it, Home's pages slide while the wallpaper stays, the rest fades.
//!
//! Both screens are drawn once, as always, and the graphics chip moves the two finished
//! pictures: no step is drawn by the processor, and nothing runs once it's over. Any press
//! ends it at once. With Reduce Motion everything is a short fade.
use saranpod_ui::gfx::{Gfx, H, W};
pub use saranpod_ui::conf::reduce_motion as reduced;
pub use saranpod_ui::conf::REDUCE_MOTION as REDUCE;
use saranpod_ui::filter;
use sdl2::event::Event;
use sdl2::pixels::PixelFormatEnum;
use sdl2::render::{BlendMode, Canvas, Texture, TextureCreator};
use sdl2::video::{Window, WindowContext};
use std::time::{Duration, Instant};

const ZOOM: u64 = 230;
const SLIDE: u64 = 220;
const FADE: u64 = 120;
const GLIDE: u64 = 180;
/// The status bar's height: it stays put while pages slide under it.
const BAR: usize = 60;
/// How round an app's corners are while it grows.
const ROUND: f32 = 56.0;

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
/// The screen a starting game or app waits behind: it grows out of what was chosen, wherever.
pub const OPENING: Place = Place::App("opening");
/// An open folder of the App Library: it grows out of its tile, and apps grow out of it.
pub const FOLDER: Place = Place::Over("folder");

type Box4 = (f32, f32, f32, f32);
use crate::alive::Part;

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
        (_, o) if *o == OPENING => Some(Kind::Open(was.unwrap_or(mid))),
        (Page(p), Page(q)) => Some(Kind::Slide(if q > p { 1.0 } else { -1.0 })),
        (Page(_), App(_)) => Some(Kind::Open(was.unwrap_or(mid))),
        (App(_), Page(_)) => Some(Kind::Close(now.unwrap_or(mid))),
        (Page(_), f) | (f, App(_)) if *f == FOLDER => Some(Kind::Open(was.unwrap_or(mid))),
        (f, Page(_)) | (App(_), f) if *f == FOLDER => Some(Kind::Close(now.unwrap_or(mid))),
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

    /// Only the wallpaper is in the shown texture: the first screen fades in on it.
    pub fn from_wall(&mut self) {
        self.at = Place::Over("wall");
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
        let to = self.at.clone();
        let (n, ms) = steps(long, &format!("{to:?}"), canvas, events, |canvas, t| self.step(k, t, canvas, shown));
        shown.set_alpha_mod(255);
        shown.set_blend_mode(BlendMode::None);
        if std::path::Path::new("/tmp/saranpod-prof").exists() {
            saranpod_ui::log(&format!("moved {:?} -> {:?}: {n} steps in {ms} ms", b.place, self.at));
        }
    }

    /// Edit mode: what moved on the page (from box, to box) glides to its new place, the rest
    /// stays. The new frame is in `g`.
    pub fn glide(&mut self, g: &Gfx, moved: &[(Part, Part)], canvas: &mut Canvas<Window>, events: &sdl2::EventSubsystem) {
        if moved.is_empty() || reduced() {
            return;
        }
        let Some((layer, items)) = g.layer().and_then(|l| Some((l, things(g.px.data(), l)?))) else { return };
        // the page without them: bare wallpaper where they are going
        let row = W as usize * 4;
        let mut rest = g.px.data().to_vec();
        for (_, [x0, y0, x1, y1]) in moved {
            for y in *y0..*y1 {
                let r = y * row + x0 * 4..y * row + x1 * 4;
                rest[r.clone()].copy_from_slice(&layer[r]);
            }
        }
        if filter::through(&rest, |px| self.to.update(None, px, row)).is_err() || self.new.update(None, &items, row).is_err() {
            return;
        }
        self.to.set_alpha_mod(255);
        let (n, ms) = steps(Duration::from_millis(GLIDE), "glide", canvas, events, |canvas, t| {
            let e = ease(t);
            canvas.copy(&self.to, None, None).ok();
            for (a, b) in moved {
                let (w, h) = ((b[2] - b[0]) as u32, (b[3] - b[1]) as u32);
                let at = |i: usize| lerp(a[i] as f32, b[i] as f32, e).round() as i32;
                canvas.copy(&self.new, sdl2::rect::Rect::new(b[0] as i32, b[1] as i32, w, h), sdl2::rect::Rect::new(at(0), at(1), w, h)).ok();
            }
        });
        if std::path::Path::new("/tmp/saranpod-prof").exists() {
            saranpod_ui::log(&format!("glide of {}: {n} steps in {ms} ms", moved.len()));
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

/// Draw the steps of a move until it is over or a button is pressed; how many, and how long it took.
fn steps(long: Duration, name: &str, canvas: &mut Canvas<Window>, events: &sdl2::EventSubsystem, mut draw: impl FnMut(&mut Canvas<Window>, f32)) -> (u32, u128) {
    let (t0, mut n) = (Instant::now(), 0u32);
    // the first step already shows movement; the caller shows the last one, still
    let mut t = 16.0 / long.as_millis() as f32;
    while t < 1.0 && !pressed(events) {
        draw(canvas, t);
        // (demo pictures: ten even steps, each saved as it was shown)
        if let Ok(d) = std::env::var("SARAN_STEPS") {
            if let Ok(p) = canvas.read_pixels(None, PixelFormatEnum::ABGR8888) {
                let _ = std::fs::write(format!("{d}/{name}-{n:02}.raw"), p);
            }
            n += 1;
            t = n as f32 / 10.0;
            continue;
        }
        canvas.present();
        saranpod_ui::hud::tick();
        n += 1;
        t = (t0.elapsed().as_secs_f32() + 0.016) / long.as_secs_f32();
    }
    (n, t0.elapsed().as_millis())
}

/// What is on both lists in another place: from where to where.
pub fn moved(was: &[(String, Part)], now: &[(String, Part)]) -> Vec<(Part, Part)> {
    let mut v: Vec<(Part, Part)> = now.iter().filter_map(|(k, b)| was.iter().find(|(o, _)| o == k).filter(|(_, a)| a != b && a[2] - a[0] == b[2] - b[0]).map(|(_, a)| (*a, *b))).collect();
    v.sort_by_key(|(_, b)| (b[2] - b[0]) * (b[3] - b[1])); // a widget in your hand passes over the apps
    v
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
        // a folder: out of its tile and back, and its apps out of their icons
        assert_eq!(kind(&LIBRARY, &FOLDER, b, None, false), Some(Kind::Open(b.unwrap())));
        assert_eq!(kind(&FOLDER, &LIBRARY, None, b, false), Some(Kind::Close(b.unwrap())));
        assert_eq!(kind(&FOLDER, &app, b, None, false), Some(Kind::Open(b.unwrap())));
        // a game out of its row in a list, and out of the app switcher
        assert_eq!(kind(&Place::App("screen"), &OPENING, b, None, false), Some(Kind::Open(b.unwrap())));
        assert_eq!(kind(&Place::Over("switcher"), &OPENING, b, None, false), Some(Kind::Open(b.unwrap())));
        assert_eq!(kind(&Place::Still, &OPENING, b, None, false), None);
        assert_eq!(kind(&app, &FOLDER, None, b, false), Some(Kind::Close(b.unwrap())));
        assert_eq!(kind(&FOLDER, &Place::Over("search"), b, b, false), Some(Kind::Fade));
        // the lock screen shows at once, and staying put is no move
        assert_eq!(kind(&h, &Place::Still, b, b, false), None);
        assert_eq!(kind(&h, &h, b, b, false), None);
        // Reduce Motion: nothing travels
        assert_eq!(kind(&h, &app, b, None, true), Some(Kind::Fade));
        assert_eq!(kind(&h, &LIBRARY, b, b, true), Some(Kind::Fade));
    }

    #[test]
    fn what_moved_is_found_by_name() {
        let at = |k: &str, x: usize| (k.to_string(), [x, 0, x + 100, 100]);
        // b removed: c closes up; d is new and doesn't fly in from anywhere
        assert_eq!(moved(&[at("a", 0), at("b", 100), at("c", 200)], &[at("a", 0), at("c", 100), at("d", 200)]), [([200, 0, 300, 100], [100, 0, 200, 100])]);
        // the big one last: drawn over the others
        let two = |a: usize, w: usize| [("music".to_string(), [a, 0, a + 300, 100]), ("notes".to_string(), [w, 0, w + 100, 100])];
        assert_eq!(moved(&two(100, 0), &two(0, 300)), [([0, 0, 100, 100], [300, 0, 400, 100]), ([100, 0, 400, 100], [0, 0, 300, 100])]);
        // a widget that changed size just shows
        assert!(moved(&[("w".into(), [0, 0, 100, 100])], &[("w".into(), [0, 0, 200, 100])]).is_empty());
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
