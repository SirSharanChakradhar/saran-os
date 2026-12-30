//! Upright videos, one after another, like the phone: Up and Down flick between them, each
//! starts over when it ends, and the next one is opened before you ask for it.
//!
//! Down next · Up the one before · A pause · B close · Menu hides (paused).
use crate::Video;
use crate::invidious::Clip;
use crate::player::Speaker;
use saranpod_ui::app::{K, Ui, signalled};
use saranpod_ui::design::{color, size};
use saranpod_ui::gfx::{Align, F, H, W};
use saranpod_ui::widgets as wd;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Where the videos come from. Both calls may take seconds; they never run on the screen's thread.
pub trait Reel: Send + Sync + 'static {
    /// How to play one, or None when it is not to be shown.
    fn clip(&self, id: &str) -> Result<Option<Clip>, String>;
    /// More ids, to follow the ones there are. Empty: that was all.
    fn more(&self) -> Result<Vec<String>, String>;
}

const SLIDE: Duration = Duration::from_millis(220);
/// A new list part is asked for with this many left.
const AHEAD: usize = 4;
/// The start is opened again this long before the end, so it starts over without a gap.
const AGAIN: f64 = 4.0;
/// A video is this wide on the Brick's screen (9:16); what is beside it stays free for words.
const SIDE: f32 = (W as f32 - H as f32 * 9.0 / 16.0) / 2.0;

enum Slot {
    Loading(Instant),
    Ready(Arc<Video>, Clip),
    Failed(String),
    Hidden,
}

#[derive(Default)]
struct State {
    ids: Vec<String>,
    at: usize,
    slots: HashMap<usize, Slot>,
    again: Option<(usize, Option<Arc<Video>>)>,
    asking: bool,
    ended: bool, // no more to ask for
    closed: bool,
}

impl State {
    fn wanted(&self, i: usize) -> bool {
        !self.closed && i + 1 >= self.at && i <= self.at + 1
    }

    /// Forget what is out of reach; returned to be closed away from the screen's thread.
    fn drop_far(&mut self) -> Vec<Slot> {
        let far: Vec<usize> = self.slots.keys().copied().filter(|&i| !self.wanted(i) && !matches!(self.slots[&i], Slot::Hidden)).collect();
        far.iter().filter_map(|i| self.slots.remove(i)).collect()
    }

    /// The next one that way, past the ones not to be shown.
    fn step(&self, d: i32) -> Option<usize> {
        let mut i = self.at as i32 + d;
        while i >= 0 && (i as usize) < self.ids.len() {
            if !matches!(self.slots.get(&(i as usize)), Some(Slot::Hidden)) {
                return Some(i as usize);
            }
            i += d;
        }
        None
    }
}

type Shared = Arc<Mutex<State>>;

/// Closing a video waits for its network: never on the screen's thread.
fn let_go<T: Send + 'static>(v: T) {
    std::thread::spawn(move || drop(v));
}

fn open(c: &Clip) -> Result<Arc<Video>, String> {
    Video::open(&c.url, c.sound.as_deref(), W, H, 0.0).map(Arc::new)
}

/// Load the one shown and the next, and ask for more ids near the end.
fn want<R: Reel>(st: &Shared, reel: &Arc<R>) {
    let mut s = st.lock().unwrap();
    let old = s.drop_far();
    if !old.is_empty() {
        let_go(old);
    }
    let next = s.step(1);
    for i in [Some(s.at), next].into_iter().flatten() {
        if s.slots.contains_key(&i) || !s.wanted(i) {
            continue;
        }
        let Some(id) = s.ids.get(i).cloned() else { continue };
        s.slots.insert(i, Slot::Loading(Instant::now()));
        let (st, reel) = (st.clone(), reel.clone());
        std::thread::spawn(move || {
            let r = match reel.clip(&id) {
                Ok(None) => Slot::Hidden,
                Err(e) => Slot::Failed(e),
                // flicked past meanwhile: don't open it at all
                Ok(Some(_)) if !st.lock().unwrap().wanted(i) => Slot::Failed(String::new()),
                Ok(Some(c)) => match open(&c) {
                    Ok(v) => Slot::Ready(v, c),
                    Err(e) => Slot::Failed(e),
                },
            };
            let mut s = st.lock().unwrap();
            let left = matches!(&r, Slot::Failed(e) if e.is_empty()) || !(s.wanted(i) || matches!(r, Slot::Hidden));
            let old = if left { (s.slots.remove(&i), Some(r)) } else { (s.slots.insert(i, r), None) };
            drop(s);
            drop(old);
        });
    }
    if s.at + AHEAD >= s.ids.len() && !s.asking && !s.ended {
        s.asking = true;
        let (st, reel) = (st.clone(), reel.clone());
        std::thread::spawn(move || {
            let r = reel.more();
            let mut s = st.lock().unwrap();
            s.asking = false;
            match r {
                Ok(v) => {
                    let new: Vec<String> = v.into_iter().filter(|i| !s.ids.contains(i)).collect();
                    s.ended = new.is_empty();
                    s.ids.extend(new);
                }
                Err(_) => s.ended = true, // what there is still plays; the list asks again
            }
        });
    }
}

/// A finished picture and its size.
#[derive(Clone, Default)]
struct Pic {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Pic {
    fn take(&mut self, v: &Video) {
        (self.w, self.h) = (v.w as usize, v.h as usize);
        self.px.resize(self.w * self.h * 4, 0);
        let stride = self.w * 4;
        v.take(Some((&mut self.px, stride)));
    }

    /// In the middle of the screen, moved down by `dy`.
    fn draw(&self, out: &mut [u8], dy: i32) {
        let (sw, sh) = (W as usize, H as i32);
        let (x, y) = ((sw - self.w.min(sw)) / 2, (sh - self.h as i32) / 2 + dy);
        for r in 0..self.h as i32 {
            if (0..sh).contains(&(y + r)) {
                let (o, i) = (((y + r) as usize * sw + x) * 4, r as usize * self.w * 4);
                out[o..o + self.w * 4].copy_from_slice(&self.px[i..i + self.w * 4]);
            }
        }
    }
}

/// Play `ids` from `start` on. Gives back the ids with those that came along and the one last
/// shown, or why nothing could play.
pub fn flick<R: Reel>(ui: &mut Ui, reel: Arc<R>, ids: Vec<String>, start: usize) -> (Vec<String>, usize) {
    let st: Shared = Arc::new(Mutex::new(State { at: start.min(ids.len().saturating_sub(1)), ids, ..Default::default() }));
    ui.own_menu = true;
    show(ui, &reel, &st);
    ui.own_menu = false;
    let mut s = st.lock().unwrap();
    s.closed = true;
    let old = std::mem::take(&mut s.slots);
    let again = s.again.take();
    let r = (std::mem::take(&mut s.ids), s.at);
    drop(s);
    let_go((old, again));
    r
}

/// What to draw of the one shown now.
enum Now {
    Loading(Duration),
    Ready(Arc<Video>, Clip),
    Failed(String),
    Hidden,
}

fn now(st: &Shared) -> (usize, Now) {
    let s = st.lock().unwrap();
    let n = match s.slots.get(&s.at) {
        Some(Slot::Ready(v, c)) => Now::Ready(v.clone(), c.clone()),
        Some(Slot::Failed(e)) => Now::Failed(e.clone()),
        Some(Slot::Hidden) => Now::Hidden,
        Some(Slot::Loading(t)) => Now::Loading(t.elapsed()),
        None => Now::Loading(Duration::ZERO),
    };
    (s.at, n)
}

fn show<R: Reel>(ui: &mut Ui, reel: &Arc<R>, st: &Shared) {
    let mut sound = Speaker::default();
    let mut pic = Pic::default();
    let mut paused = false;
    let mut playing: Option<Arc<Video>> = None; // whose sound the speaker has
    let mut trouble: Option<String> = None; // the speaker's
    let mut pressed: Vec<K> = vec![];
    let mut hints = Instant::now();
    let mut said = String::new(); // what the sides show, to draw them only when it changes
    want(st, reel);
    loop {
        if signalled().is_some() {
            break;
        }
        let (at, what) = now(st);
        if matches!(what, Now::Loading(Duration::ZERO)) {
            want(st, reel); // given up on while flicking past, and wanted again
        }
        let mut clock = 0.0;
        let mut dirty = false;
        match &what {
            Now::Hidden => {
                // not to be shown: the next one, or the one before at the end
                let mut s = st.lock().unwrap();
                match s.step(1).or_else(|| s.step(-1)) {
                    Some(i) => s.at = i,
                    None if s.ended => break,
                    None => {}
                }
                drop(s);
                want(st, reel);
            }
            Now::Ready(v, c) => {
                if !playing.as_ref().is_some_and(|p| Arc::ptr_eq(p, v)) {
                    sound.set(Some(v.clone()));
                    playing = Some(v.clone());
                    trouble = if paused { None } else { sound.play(ui).err() };
                }
                clock = v.clock().unwrap_or(0.0);
                while let Some(t) = v.peek() {
                    let first = pic.px.is_empty();
                    if t > clock + 0.01 && !first {
                        break;
                    }
                    if t < clock - 0.15 && !first {
                        v.take(None);
                        continue;
                    }
                    pic.take(v);
                    dirty = true;
                    if paused || first {
                        break;
                    }
                }
                let mut s = st.lock().unwrap();
                if v.duration > 0.0 && v.duration - clock < AGAIN && s.again.as_ref().is_none_or(|a| a.0 != at) {
                    s.again = Some((at, None));
                    let (st, c) = (st.clone(), c.clone());
                    std::thread::spawn(move || {
                        let v = open(&c).ok();
                        let mut s = st.lock().unwrap();
                        let old = match s.again.as_mut().filter(|a| a.0 == at) {
                            Some(a) => std::mem::replace(&mut a.1, v),
                            None => v, // moved on: close it
                        };
                        drop(s);
                        drop(old);
                    });
                }
                // the end: from the start again, as soon as that is there
                if v.finished() && v.peek().is_none() {
                    if let Some(n) = s.again.as_mut().filter(|a| a.0 == at).and_then(|a| a.1.take()) {
                        s.again = None;
                        if let Some(old) = s.slots.insert(at, Slot::Ready(n, c.clone())) {
                            let_go(old);
                        }
                    }
                }
            }
            _ => {}
        }

        // the picture, and beside it what it is
        let words = match &what {
            Now::Ready(_, c) => format!("{}\n{}\n{paused}\n{trouble:?}", c.by, c.title),
            Now::Failed(e) => e.clone(),
            Now::Loading(t) => format!("loading {}", t.as_millis() > 300),
            Now::Hidden => String::new(),
        };
        let key = format!("{at}\n{words}\n{}", hints.elapsed().as_secs() < 4);
        let sides = key != said;
        if sides || dirty {
            if sides {
                said = key;
                let _keep = saranpod_ui::mode::as_is();
                ui.g.fill(color::BLACK);
                beside(ui, &what, paused, trouble.as_deref(), hints.elapsed().as_secs() < 4);
            }
            pic.draw(ui.g.px.data_mut(), 0);
            over(ui, &what, clock, paused);
            ui.present();
        }

        let keys = if pressed.is_empty() { ui.keys(Duration::from_millis(8)) } else { std::mem::take(&mut pressed) };
        for k in keys {
            hints = Instant::now();
            match k {
                K::B => return sound.set(None),
                K::Menu => {
                    paused = true;
                    if !sound.leave(ui) {
                        return sound.set(None);
                    }
                    said.clear();
                }
                K::A | K::Start => {
                    paused = !paused;
                    trouble = None;
                    if paused {
                        sound.pause();
                    } else if playing.is_some() {
                        trouble = sound.play(ui).err();
                    }
                }
                // one press, one video: held down it would race through them
                K::Up | K::Down if ui.fresh() => {
                    let d = if k == K::Down { 1 } else { -1 };
                    let mut s = st.lock().unwrap();
                    let Some(to) = s.step(d) else { continue };
                    s.at = to;
                    let old = s.again.take();
                    let next = match s.slots.get(&to) {
                        Some(Slot::Ready(v, _)) => Some(v.clone()),
                        _ => None,
                    };
                    drop(s);
                    let_go(old);
                    sound.pause();
                    sound.set(None);
                    playing = None;
                    paused = false;
                    trouble = None;
                    want(st, reel);
                    let mut new = Pic::default();
                    if let Some(v) = next.filter(|v| v.peek().is_some()) {
                        new.take(&v);
                    }
                    pressed = slide(ui, &pic, &new, d);
                    pic = new;
                    said.clear();
                }
                _ => {}
            }
        }
    }
    sound.set(None);
}

/// The old one leaves the way you flick and the new one follows it. Any press ends it.
fn slide(ui: &mut Ui, old: &Pic, new: &Pic, d: i32) -> Vec<K> {
    if saranpod_ui::conf::reduce_motion() {
        return vec![];
    }
    let _keep = saranpod_ui::mode::as_is();
    let t0 = Instant::now();
    loop {
        let t = (t0.elapsed().as_secs_f32() / SLIDE.as_secs_f32()).min(1.0);
        if t >= 1.0 {
            return vec![];
        }
        let p = ((1.0 - (1.0 - t).powi(3)) * H as f32) as i32 * d;
        ui.g.fill(color::BLACK);
        old.draw(ui.g.px.data_mut(), -p);
        new.draw(ui.g.px.data_mut(), H as i32 * d - p);
        ui.present();
        let k = ui.keys(Duration::from_millis(1));
        if k.iter().any(|k| !matches!(k, K::Up | K::Down) || ui.fresh()) {
            return k;
        }
    }
}

/// Right of the video: whose it is and what it is called. Left: the buttons, for a moment.
fn beside(ui: &mut Ui, what: &Now, paused: bool, trouble: Option<&str>, hints: bool) {
    let _keep = saranpod_ui::mode::as_is(); // black in both modes, like its picture
    let (x, w, bottom) = (W as f32 - SIDE + 24.0, SIDE - 48.0, H as f32 - 56.0);
    let line = size::CAPTION * 1.3;
    if let Now::Ready(_, c) = what {
        let title = wd::wrap(&mut ui.g, F::Med, size::CAPTION, &c.title, w, 6);
        let mut y = bottom - title.len() as f32 * line;
        let by = ui.g.fit(F::Bold, size::CAPTION, &c.by, w);
        ui.g.text(F::Bold, size::CAPTION, &by, x, y, color::WHITE, Align::Left);
        for l in &title {
            y += line;
            ui.g.text(F::Med, size::CAPTION, l, x, y, color::GLYPH_DIM, Align::Left);
        }
        if let Some(t) = trouble {
            for (i, l) in wd::wrap(&mut ui.g, F::Med, size::CAPTION, t, w, 4).iter().enumerate() {
                ui.g.text(F::Med, size::CAPTION, l, x, 90.0 + i as f32 * line, color::RED, Align::Left);
            }
        }
    }
    if hints || paused {
        let keys = [("DOWN", "Next"), ("UP", "Back"), ("A", if paused { "Play" } else { "Pause" }), ("B", "Close")];
        for (i, (k, l)) in keys.iter().enumerate() {
            let y = bottom - (keys.len() - 1 - i) as f32 * 48.0;
            ui.g.text(F::Bold, size::CAPTION, k, 48.0, y, color::WHITE, Align::Left);
            ui.g.text(F::Med, size::CAPTION, l, 146.0, y, color::GLYPH_DIM, Align::Left);
        }
    }
}

/// On the video: a thin line for how far it is, and a word when it isn't moving.
fn over(ui: &mut Ui, what: &Now, clock: f64, paused: bool) {
    let _keep = saranpod_ui::mode::as_is();
    let (x, w, mid) = (SIDE, W as f32 - 2.0 * SIDE, H as f32 / 2.0);
    let word = |ui: &mut Ui, s: &str| {
        for (i, l) in wd::wrap(&mut ui.g, F::Semi, size::BODY, s, w - 48.0, 4).iter().enumerate() {
            ui.g.text(F::Semi, size::BODY, l, W as f32 / 2.0, mid + i as f32 * 40.0, color::TEXT_SOFT, Align::Center);
        }
    };
    match what {
        Now::Ready(v, _) => {
            if v.duration > 0.0 {
                let f = (clock / v.duration).clamp(0.0, 1.0) as f32;
                ui.g.pill(x, H as f32 - 6.0, w, 6.0, 0.0, color::TEXT3);
                ui.g.pill(x, H as f32 - 6.0, w * f, 6.0, 0.0, color::WHITE);
            }
            if paused {
                ui.g.pill(W as f32 / 2.0 - 90.0, mid - 40.0, 180.0, 60.0, 30.0, color::SCRIM);
                ui.g.text(F::Bold, size::BODY, "Paused", W as f32 / 2.0, mid, color::WHITE, Align::Center);
            }
        }
        Now::Failed(e) => word(ui, e),
        Now::Loading(t) if t.as_millis() > 300 => word(ui, "Loading…"),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(n: usize, at: usize) -> State {
        State { ids: (0..n).map(|i| i.to_string()).collect(), at, ..Default::default() }
    }

    #[test]
    fn steps_past_what_is_not_shown_and_stops_at_the_ends() {
        let mut s = state(5, 1);
        s.slots.insert(2, Slot::Hidden);
        assert_eq!((s.step(1), s.step(-1)), (Some(3), Some(0)));
        s.at = 0;
        assert_eq!(s.step(-1), None);
        s.at = 4;
        assert_eq!(s.step(1), None);
    }

    #[test]
    fn keeps_only_the_neighbours_open() {
        let mut s = state(9, 4);
        for i in 0..9 {
            s.slots.insert(i, if i == 0 { Slot::Hidden } else { Slot::Failed("x".into()) });
        }
        assert_eq!(s.drop_far().len(), 5);
        let mut left: Vec<_> = s.slots.keys().copied().collect();
        left.sort();
        assert_eq!(left, [0, 3, 4, 5]); // what is not to be shown is remembered
        s.closed = true;
        assert!(!s.wanted(4));
    }
}
