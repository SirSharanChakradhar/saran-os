//! Now Playing screen, shared by SaranPod Music and the SaranPod theme, in several styles.
//! The chosen style is kept in settings/style.cfg (hw::conf) so both apps agree.
use crate::design::size;
use crate::design::color;
use crate::gfx::{self, Align, F, Gfx, H, W};
use std::f32::consts::{PI, TAU};
use crate::ipc::State;
use crate::sys::Sys;
use crate::{mmss, widgets as wd};
use tiny_skia::Pixmap;

pub const STYLES: [&str; 17] = ["Classic", "Cover", "Glass", "Minimal", "Saran", "Island", "Card", "Retro", "Classic v2", "Classic v3", "Lyrics", "Square", "Noir", "StandBy", "Tinted", "Duo", "Queue"];
/// Saran's own style in STYLES.
const SARAN: usize = 4;
pub const WIDGET_STYLES: [&str; 3] = ["Cover", "Glass", "Minimal"];

/// (Now Playing style, Home music widget style)
pub fn load() -> (usize, usize) {
    let t = crate::conf::text(crate::conf::STYLE);
    let get = |k: &str, n: usize| t.lines().find_map(|l| l.strip_prefix(k)).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0) % n;
    (get("nowplaying=", STYLES.len()), get("widget=", WIDGET_STYLES.len()))
}

pub fn save(np: usize, widget: usize) {
    let _ = crate::conf::write(crate::conf::STYLE, &format!("nowplaying={np}\nwidget={widget}\n"));
}

pub struct Np<'a> {
    pub st: &'a State,
    pub art: Option<&'a Pixmap>,
    pub bg: Option<&'a Pixmap>, // blurred cover, full screen
    pub accent: u32,
    pub badge: String,  // "Hi-Res Lossless", "Lossless", "MP3", "Buffering…"
    pub detail: String, // "24-bit · 96 kHz", "320 kbps"
}

/// The honest quality of a song: (label, detail), e.g. ("Hi-Res Lossless", "24-bit · 96 kHz").
/// `transcoded` is the bit rate the server converts to ("320"), or None for the original file.
/// Follows Apple's naming: Lossless up to 48 kHz, Hi-Res Lossless above.
pub fn quality(sg: &crate::ipc::Song, transcoded: Option<&str>) -> (String, String) {
    if let Some(k) = transcoded {
        return ("MP3".into(), format!("{k} kbps"));
    }
    let khz = |r: u32| {
        let k = r as f32 / 1000.0;
        if k.fract() < 0.05 { format!("{k:.0} kHz") } else { format!("{k:.1} kHz") }
    };
    match sg.suffix.as_str() {
        "flac" | "alac" | "wav" | "aiff" | "aif" | "ape" | "wv" => {
            let label = if sg.rate > 48000 { "Hi-Res Lossless" } else { "Lossless" };
            let detail = match (sg.bits, sg.rate) {
                (0, 0) => String::new(),
                (0, r) => khz(r),
                (b, 0) => format!("{b}-bit"),
                (b, r) => format!("{b}-bit · {}", khz(r)),
            };
            (label.into(), detail)
        }
        "" => (String::new(), String::new()),
        s => (s.to_uppercase(), if sg.kbps > 0 { format!("{} kbps", sg.kbps) } else { String::new() }),
    }
}

/// Saran's sound mark: four rounded bars of a still waveform, `h` tall, from x; returns its width.
pub fn sound_mark(g: &mut Gfx, x: f32, cy: f32, h: f32, c: u32) -> f32 {
    let (bw, gap) = (h * 0.17, h * 0.11);
    for (i, k) in [0.42f32, 1.0, 0.66, 0.3].iter().enumerate() {
        let bh = h * k;
        g.pill(x + i as f32 * (bw + gap), cy - bh / 2.0, bw, bh, bw / 2.0, c);
    }
    4.0 * bw + 3.0 * gap
}

/// What is playing the sound, for a device row: the name, and over Bluetooth the codec the
/// Brick sends (SBC), so nobody thinks a lossless file reaches the earbuds untouched.
fn route_text(sys: &Sys) -> String {
    let cast = CAST_ROUTE.with(|c| c.borrow().clone());
    if !cast.is_empty() {
        return cast;
    }
    let (rk, rn) = sys.audio_out();
    if rk == "bluetooth" { format!("{rn} · SBC") } else { rn }
}

/// Something on the Now Playing screen that can be focused with the D-pad and pressed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Prev,
    Toggle,
    Next,
    Star,
    More,
    Lyrics,
    Queue,
    Shuffle,
    Repeat,
    Volume,
    Seek,
    Route,
}

#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub act: Act,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

thread_local! {
    static TARGETS: std::cell::RefCell<Vec<Target>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Register a pressable thing drawn by the current style.
fn hit(act: Act, x: f32, y: f32, w: f32, h: f32) {
    TARGETS.with(|t| t.borrow_mut().push(Target { act, x, y, w, h }));
}

/// Square hit box around a centre.
fn hit_c(act: Act, cx: f32, cy: f32, r: f32) {
    hit(act, cx - r, cy - r, r * 2.0, r * 2.0);
}

const CREAM: u32 = 0xfff4efe6;
const INK: u32 = color::BG;

fn art(g: &mut Gfx, np: &Np, x: f32, y: f32, s: f32, r: f32) {
    g.shadow(x, y, s, s, r, 2.0);
    // the album's moving cover, when it has one (Apple Music's, kept on the SD card)
    if let Some(sg) = np.st.song.as_ref() {
        if crate::motion::draw(g, &sg.artist, &sg.album, x, y, s, r) {
            return;
        }
    }
    match np.art {
        Some(img) => g.image(img, x, y, s, s, r, 1.0),
        None => {
            g.pill(x, y, s, s, r, 0xff2c2c30);
            g.note(x + s / 2.0, y + s / 2.0, s * 0.3, 0x66ffffff);
        }
    }
}

fn progress(g: &mut Gfx, st: &State, x: f32, y: f32, w: f32, thick: f32) {
    let dur = st.duration.max(1.0);
    let pos = if st.duration <= 0.0 { dur } else { st.position.min(dur) }; // live radio: full
    hit(Act::Seek, x - 8.0, y - 14.0, w + 16.0, thick + 28.0);
    g.pill(x, y, w, thick, thick / 2.0, color::FILL);
    g.pill(x, y, w * st.loaded.clamp(0.0, 1.0), thick, thick / 2.0, 0x1fffffff);
    g.pill(x, y, (w * pos / dur).max(thick), thick, thick / 2.0, 0xe6ffffff);
    g.text(F::Med, size::CAPTION, &mmss(pos), x, y + 38.0, color::TEXT2, Align::Left);
    g.text(F::Med, size::CAPTION, &crate::left(st.duration, pos), x + w, y + 38.0, color::TEXT2, Align::Right);
}

/// prev / play-pause / next. `cream` = big cream play disc (iOS 27 hero style).
fn controls(g: &mut Gfx, st: &State, c: f32, cy: f32, scale: f32, cream: bool) {
    let gap = 120.0 * scale;
    hit_c(Act::Prev, c - gap, cy, 40.0 * scale);
    hit_c(Act::Toggle, c, cy, 48.0 * scale);
    hit_c(Act::Next, c + gap, cy, 40.0 * scale);
    if cream {
        g.circle(c - gap, cy, 30.0 * scale, color::FILL);
        g.skip(c - gap, cy, 28.0 * scale, color::WHITE, false);
        g.circle(c, cy, 42.0 * scale, CREAM);
        if st.playing {
            g.pause(c, cy, 34.0 * scale, INK);
        } else {
            g.play(c + 3.0 * scale, cy, 36.0 * scale, INK);
        }
        g.circle(c + gap, cy, 30.0 * scale, color::FILL);
        g.skip(c + gap, cy, 28.0 * scale, color::WHITE, true);
    } else {
        g.skip(c - gap, cy, 46.0 * scale, color::WHITE, false);
        if st.playing {
            g.pause(c, cy, 56.0 * scale, color::WHITE);
        } else {
            g.play(c + 4.0 * scale, cy, 58.0 * scale, color::WHITE);
        }
        g.skip(c + gap, cy, 46.0 * scale, color::WHITE, true);
    }
}

fn volume(g: &mut Gfx, sys: &Sys, x: f32, y: f32, w: f32) {
    g.glyph("speaker", x + 12.0, y, 24.0, color::TEXT2);
    g.glyph("speaker", x + w - 12.0, y, 30.0, 0xccffffff);
    let (l, r) = (x + 40.0, x + w - 44.0);
    hit(Act::Volume, x, y - 22.0, w, 44.0);
    let vol = sys.volume() as f32 / 20.0;
    g.pill(l, y - 3.5, r - l, 7.0, 3.5, 0x40ffffff);
    g.pill(l, y - 3.5, (r - l) * vol, 7.0, 3.5, 0xe6ffffff);
}

thread_local! {
    /// The TV or speaker playing it while casting ("" = this Brick), for every style's route.
    static CAST_ROUTE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// The picture for what plays the sound: a TV while casting, else the Brick's own output.
fn route_icon(sys: &Sys) -> &'static str {
    if CAST_ROUTE.with(|c| c.borrow().is_empty()) { sys.audio_icon() } else { "tv" }
}

/// Audio output pill (like iOS's AirPlay button): centred at x, or starting there.
fn route_in(g: &mut Gfx, sys: &Sys, x: f32, cy: f32, align: Align) {
    let cast = CAST_ROUTE.with(|c| !c.borrow().is_empty());
    let rn = if cast { route_text(sys) } else { sys.audio_out().1 };
    let rn = g.fit(F::Semi, size::CAPTION, &rn, 270.0);
    let c = if !cast && sys.audio_out().0 == "speaker" { 0xe6ffffff } else { gfx::lighten(color::BLUE, 175) };
    let w = g.fonts.width(F::Semi, size::CAPTION, &rn) + 64.0;
    let x = if align == Align::Left { x } else { x - w / 2.0 };
    hit(Act::Route, x, cy - 20.0, w, 40.0);
    g.pill(x, cy - 20.0, w, 40.0, 20.0, color::FILL2);
    g.glyph(route_icon(sys), x + 24.0, cy, 20.0, c);
    g.text(F::Semi, size::CAPTION, &rn, x + 44.0, cy + 7.0, c, Align::Left);
}

fn route(g: &mut Gfx, sys: &Sys, cx: f32, cy: f32) {
    route_in(g, sys, cx, cy, Align::Center);
}

/// The heart's colour in every style: the accent when loved, faint when not.
fn love_ink(loved: bool) -> u32 {
    if loved { crate::theme::accent_on_dark() } else { color::TEXT3 }
}

/// Loved and how often you played it: a heart, then "124 plays". The same in every style;
/// starts, ends or is centred at x. Returns its width.
fn loved(g: &mut Gfx, sg: &crate::ipc::Song, x: f32, cy: f32, align: Align) -> f32 {
    let t = wd::plays_text(sg.plays);
    let w = 26.0 + if t.is_empty() { 0.0 } else { 12.0 + g.fonts.width(F::Med, size::CAPTION, &t) };
    let x = match align {
        Align::Left => x,
        Align::Center => x - w / 2.0,
        Align::Right => x - w,
    };
    g.love(x + 13.0, cy, 26.0, love_ink(sg.starred));
    if !t.is_empty() {
        g.text(F::Med, size::CAPTION, &t, x + 38.0, cy + 9.0, 0xb3ffffff, Align::Left);
    }
    hit(Act::Star, x - 10.0, cy - 20.0, w + 20.0, 40.0);
    w
}

/// The quality badge ("Hi-Res Lossless") centred at (cx, cy), kept on screen; left out
/// when it is wider than `room` (the space between the play times, say).
fn badge(g: &mut Gfx, np: &Np, cx: f32, cy: f32, room: f32) {
    if np.badge.is_empty() {
        return;
    }
    let lc = if np.st.error.is_some() { np.accent } else { color::TEXT2 };
    let mark = np.badge.contains("Lossless");
    let lw = g.fonts.width(F::Semi, size::CAPTION, &np.badge) + 20.0 + if mark { 22.0 } else { 0.0 };
    if lw > room {
        return;
    }
    let cx = cx.clamp(56.0 + lw / 2.0, W as f32 - 56.0 - lw / 2.0); // inside the page's margins
    g.pill(cx - lw / 2.0, cy - 16.0, lw, 32.0, 16.0, 0x1fffffff);
    let mut tx = cx - lw / 2.0 + 10.0;
    if mark {
        tx += sound_mark(g, tx, cy, 13.0, lc) + 9.0;
    }
    g.text(F::Semi, size::CAPTION, &np.badge, tx, cy + 9.0, lc, Align::Left);
}


/// The badge starting at x instead of centred.
fn badge_left(g: &mut Gfx, np: &Np, x: f32, cy: f32, room: f32) {
    let mark = if np.badge.contains("Lossless") { 22.0 } else { 0.0 };
    badge(g, np, x + (g.fonts.width(F::Semi, size::CAPTION, &np.badge) + 20.0 + mark) / 2.0, cy, room);
}

/// Track bar: rounded track, fill, optional round knob. Returns the fill end x.
fn bar(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, frac: f32, track: u32, fill: u32, knob: f32) -> f32 {
    let fx = x + w * frac.clamp(0.0, 1.0);
    g.pill(x, y, w, h, h / 2.0, track);
    g.pill(x, y, (fx - x).max(h), h, h / 2.0, fill);
    if knob > 0.0 {
        g.shadow(fx - knob, y + h / 2.0 - knob, knob * 2.0, knob * 2.0, knob, 0.8);
        g.circle(fx, y + h / 2.0, knob, color::WHITE);
    }
    fx
}

fn frac(st: &State) -> f32 {
    if st.duration <= 0.0 {
        return 1.0; // live radio: a full bar
    }
    let d = st.duration.max(1.0);
    st.position.min(d) / d
}

fn star(g: &mut Gfx, cx: f32, cy: f32, r: f32, c: u32, filled: bool) {
    let pts: Vec<(f32, f32)> = (0..=10)
        .map(|k| {
            let a = -PI / 2.0 + k as f32 * PI / 5.0;
            let rr = if k % 2 == 0 { r } else { r * 0.45 };
            (cx + rr * a.cos(), cy + rr * a.sin())
        })
        .collect();
    if filled {
        g.polygon(&pts, c);
    } else {
        g.line(&pts, r * 0.12, c);
    }
}

fn more(g: &mut Gfx, cx: f32, cy: f32, r: f32, c: u32) {
    g.arc(cx, cy, r, 0.0, TAU, r * 0.11, c);
    for k in [-1.0f32, 0.0, 1.0] {
        g.circle(cx + k * r * 0.42, cy, r * 0.1, c);
    }
}

/// Speech bubble with quote marks (lyrics).
fn lyrics(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: u32) {
    let (l, r, t, b) = (cx - s * 0.5, cx + s * 0.5, cy - s * 0.4, cy + s * 0.25);
    g.line(&[(l + s * 0.2, b), (l, b), (l, t), (r, t), (r, b), (cx - s * 0.05, b), (l + s * 0.15, cy + s * 0.48), (l + s * 0.2, b)], s * 0.09, c);
    for dx in [-0.13f32, 0.13] {
        g.circle(cx + dx * s, cy - s * 0.1, s * 0.07, c);
        g.line(&[(cx + dx * s + s * 0.06, cy - s * 0.1), (cx + dx * s + s * 0.01, cy + s * 0.04)], s * 0.06, c);
    }
}

/// Up Next list icon.
fn list(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: u32) {
    for k in -1..=1 {
        let y = cy + k as f32 * s * 0.3;
        g.circle(cx - s * 0.42, y, s * 0.07, c);
        g.line(&[(cx - s * 0.22, y), (cx + s * 0.48, y)], s * 0.09, c);
    }
}

fn airplay(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: u32) {
    for (k, r) in [0.18f32, 0.32, 0.46].iter().enumerate() {
        let _ = k;
        g.arc(cx, cy, s * r, PI * 0.8, PI * 2.2, s * 0.07, c);
    }
    g.polygon(&[(cx, cy + s * 0.12), (cx - s * 0.2, cy + s * 0.46), (cx + s * 0.2, cy + s * 0.46)], c);
}

fn repeat(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: u32) {
    let (l, r, t, b) = (cx - s * 0.42, cx + s * 0.42, cy - s * 0.22, cy + s * 0.22);
    g.line(&[(l, cy + s * 0.05), (l, t), (r - s * 0.08, t)], s * 0.08, c);
    g.line(&[(r - s * 0.2, t - s * 0.12), (r - s * 0.06, t), (r - s * 0.2, t + s * 0.12)], s * 0.08, c);
    g.line(&[(r, cy - s * 0.05), (r, b), (l + s * 0.08, b)], s * 0.08, c);
    g.line(&[(l + s * 0.2, b - s * 0.12), (l + s * 0.06, b), (l + s * 0.2, b + s * 0.12)], s * 0.08, c);
}

/// Little live waveform (moves while playing).
fn waveform(g: &mut Gfx, st: &State, x: f32, cy: f32, h: f32, c: u32) {
    let t = st.position * 6.0;
    for k in 0..5 {
        let v = if st.playing { 0.35 + 0.65 * ((t + k as f32 * 1.7).sin() * 0.5 + 0.5) } else { 0.3 };
        let bh = h * v;
        g.pill(x + k as f32 * h * 0.32, cy - bh / 2.0, h * 0.16, bh, h * 0.08, c);
    }
}

/// The soft full-screen artwork background, made once per cover.
fn soft_bg(art: &Pixmap) -> std::rc::Rc<Pixmap> {
    thread_local! {
        static CACHE: std::cell::RefCell<Option<(usize, std::rc::Rc<Pixmap>)>> = const { std::cell::RefCell::new(None) };
    }
    let key = art.data().as_ptr() as usize ^ (art.width() as usize) << 1 ^ art.data().get(art.data().len() / 2).copied().unwrap_or(0) as usize;
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((k, p)) = c.as_ref() {
            if *k == key {
                return p.clone();
            }
        }
        let p = std::rc::Rc::new(gfx::soft_backdrop(art));
        *c = Some((key, p.clone()));
        p
    })
}

/// Lighten a dark artwork colour into a readable tint.
fn tint(art: Option<&Pixmap>, fallback: u32) -> u32 {
    match art {
        Some(a) => {
            let c = gfx::avg_color(a);
            let lum = ((c >> 16) & 255) * 3 + ((c >> 8) & 255) * 6 + (c & 255);
            gfx::shade(c, (1800.0 / lum.max(60) as f32).clamp(1.0, 4.0))
        }
        None => fallback,
    }
}

/// Repeat state colour: dim when off.
fn rep_col(st: &State) -> u32 {
    if st.repeat == 0 { 0x80ffffff } else { color::WHITE }
}

thread_local! {
    /// The queue for the Queue style: (serial, index, songs), asked for again when they change.
    static QUEUE: std::cell::RefCell<(u64, usize, Vec<crate::ipc::Song>)> = const { std::cell::RefCell::new((u64::MAX, 0, Vec::new())) };
}

fn queue_now(st: &State) -> Vec<crate::ipc::Song> {
    QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        if q.0 != st.serial || q.1 != st.index {
            let v = crate::ipc::request(&serde_json::json!({"cmd": "queue"}));
            q.2 = v.as_ref().and_then(|v| v["songs"].as_array()).map(|a| a.iter().map(crate::ipc::Song::from_json).collect()).unwrap_or_default();
            q.0 = st.serial;
            q.1 = st.index;
        }
        q.2.clone()
    })
}

thread_local! {
    static LYR_OFF: std::cell::Cell<f32> = const { std::cell::Cell::new(-1.0) };
}

/// Synced lyrics column from SaranPod for Android: the current line bright, the rest dimmer
/// the further away they are, gliding up as the song plays and fading under the top.
fn lyrics_column(g: &mut Gfx, st: &State, x0: f32, x1: f32) {
    use std::sync::atomic::Ordering::Relaxed;
    let Some(sg) = &st.song else { return };
    let lyr = lyrics_for(sg);
    let lines = match &lyr {
        Some((_, _, l)) if !l.is_empty() => l.clone(),
        _ => {
            let m = if lyr.is_none() { "Loading lyrics…" } else { "No lyrics for this song" };
            g.text(F::Bold, size::BODY, m, x0, 392.0, 0x80ffffff, Align::Left);
            LYR_ANIM.store(false, Relaxed);
            return;
        }
    };
    let synced = lyr.as_ref().map(|l| l.1).unwrap_or(false);
    let ms = (st.position * 1000.0) as i64;
    let cur = if synced {
        lines.iter().rposition(|l| l.0 >= 0 && l.0 <= ms + 250).unwrap_or(0)
    } else {
        ((st.position / st.duration.max(1.0)) * (lines.len() - 1) as f32).round() as usize
    };
    let (lh, gap) = (48.0f32, 26.0f32);
    let rows: Vec<Vec<String>> = lines.iter().map(|l| wd::wrap(g, F::Bold, size::TITLE3, if l.1.is_empty() { "♪" } else { &l.1 }, x1 - x0, 4)).collect();
    let mut ys = Vec::with_capacity(rows.len());
    let mut acc = 0.0;
    for r in &rows {
        ys.push(acc);
        acc += r.len() as f32 * lh + gap;
    }
    let target = ys[cur.min(ys.len() - 1)];
    let mut off = LYR_OFF.with(|o| o.get());
    if off < 0.0 || (target - off).abs() > 2000.0 {
        off = target;
    } else if (target - off).abs() > 0.5 {
        off += (target - off) * 0.16;
    } else {
        off = target;
    }
    LYR_ANIM.store((target - off).abs() > 0.5, Relaxed);
    LYR_OFF.with(|o| o.set(off));
    let base = 300.0 - off;
    for (i, r) in rows.iter().enumerate() {
        let y = base + ys[i];
        if y > H as f32 + 40.0 {
            break;
        }
        if y + r.len() as f32 * lh < 60.0 {
            continue;
        }
        let mut a: u32 = if i == cur {
            0xff
        } else {
            let d = (i as i32 - cur as i32).unsigned_abs();
            if i < cur { 0x40u32.saturating_sub(d * 8).max(0x1a) } else { 0x66u32.saturating_sub(d * 10).max(0x22) }
        };
        for (k, row) in r.iter().enumerate() {
            let ry = y + lh * (k as f32 + 1.0) - 8.0;
            if ry < 100.0 {
                continue;
            }
            if ry < 150.0 {
                a = (a as f32 * (ry - 100.0) / 50.0) as u32;
            }
            g.text(F::Bold, size::TITLE3, row, x0, ry, a << 24 | 0xffffff, Align::Left);
        }
    }
    if !synced {
        g.text(F::Med, size::CAPTION, "Lyrics not time-synced", x0, H as f32 - 24.0, 0x66ffffff, Align::Left);
    }
}

/// Round frosted button.
fn round_btn(g: &mut Gfx, cx: f32, cy: f32, r: f32) {
    g.circle(cx, cy, r, color::TEXT4);
    g.arc(cx, cy, r - 1.0, 0.0, TAU, 1.5, color::FILL);
}

/// Share icon: a box open at the top with an arrow out of it.
fn share(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: u32) {
    let w = s * 0.09;
    g.line(&[(cx - s * 0.16, cy - s * 0.12), (cx - s * 0.34, cy - s * 0.12), (cx - s * 0.34, cy + s * 0.42), (cx + s * 0.34, cy + s * 0.42), (cx + s * 0.34, cy - s * 0.12), (cx + s * 0.16, cy - s * 0.12)], w, c);
    g.line(&[(cx, cy + s * 0.14), (cx, cy - s * 0.46)], w, c);
    g.line(&[(cx - s * 0.17, cy - s * 0.29), (cx, cy - s * 0.46), (cx + s * 0.17, cy - s * 0.29)], w, c);
}

/// Draws the style and returns everything on it that can be pressed.
pub fn draw(g: &mut Gfx, sys: &Sys, style: usize, np: &Np) -> Vec<Target> {
    let _keep = crate::mode::as_is();
    CAST_ROUTE.with(|c| *c.borrow_mut() = np.st.route.clone());
    TARGETS.with(|t| t.borrow_mut().clear());
    draw_style(g, sys, style, np);
    offline_banner(g, sys, np);
    TARGETS.with(|t| std::mem::take(&mut *t.borrow_mut()))
}

/// Every style: with Wi-Fi down, a banner says so (streams stop when their buffer runs out).
/// Not for songs played from this Brick's own storage, which need no network.
fn offline_banner(g: &mut Gfx, sys: &Sys, np: &Np) {
    let Some(sg) = np.st.song.as_ref() else { return };
    if sg.id.starts_with("file:") || sys.wifi() {
        return;
    }
    wd::no_wifi(g, "No Wi-Fi · streaming needs a connection");
}

fn draw_style(g: &mut Gfx, sys: &Sys, style: usize, np: &Np) {
    let st = np.st;
    let Some(sg) = st.song.clone() else {
        wd::backdrop(g, np.bg, np.accent, 0);
        wd::status(g, sys, 48.0, W as f32 - 48.0);
        g.note(W as f32 / 2.0, H as f32 / 2.0 - 60.0, 120.0, 0x66ffffff);
        g.text(F::Bold, size::TITLE3, "Not Playing", W as f32 / 2.0, H as f32 / 2.0 + 70.0, color::WHITE, Align::Center);
        return;
    };
    let (wf, hf) = (W as f32, H as f32);
    match style % STYLES.len() {
        // ---- StandBy: a bedside view. The whole screen is washed in the artwork's colours;
        //      big rounded artwork on the left, the title, artist and huge controls on the right
        13 => {
            match np.art {
                Some(img) => {
                    let bg = soft_bg(img);
                    g.blit(&bg);
                    g.rect(0.0, 0.0, wf, hf, 0x40000000);
                }
                None => g.fill(0xff2a2a2e),
            }
            let tc = tint(np.art, 0xffaaaaaa);
            let soft = (gfx::lighten(tc, 190) & 0x00ffffff) | 0xe0000000; // the cover's colour, light enough to read
            let asz = 420.0;
            let (ax, ay) = (52.0, (hf - asz) / 2.0 - 10.0);
            art(g, np, ax, ay, asz, 34.0);
            let x0 = ax + asz + 40.0;
            let (x1, c) = (wf - 44.0, (x0 + wf - 44.0) / 2.0);
            // where it plays: speaker or Bluetooth, top right
            g.glyph(route_icon(sys), x1 - 24.0, 76.0, 34.0, if route_icon(sys) == "speaker" { soft } else { 0xe6ffffff });
            hit_c(Act::Route, x1 - 24.0, 76.0, 30.0);
            g.marquee(F::Bold, size::TITLE2, &sg.title, c, 250.0, x1 - x0, 0xf2ffffff, Align::Center);
            let a = g.fit(F::Bold, size::BODY, &sg.artist, x1 - x0);
            g.text(F::Bold, size::BODY, &a, c, 296.0, soft, Align::Center);
            loved(g, &sg, c, 338.0, Align::Center);
            let cy = 418.0;
            let gap = 135.0;
            hit_c(Act::Prev, c - gap, cy, 50.0);
            hit_c(Act::Toggle, c, cy, 56.0);
            hit_c(Act::Next, c + gap, cy, 50.0);
            g.skip(c - gap, cy, 60.0, 0xf2ffffff, false);
            if st.playing {
                g.pause(c, cy, 76.0, 0xf2ffffff);
            } else {
                g.play(c + 6.0, cy, 80.0, 0xf2ffffff);
            }
            g.skip(c + gap, cy, 60.0, 0xf2ffffff, true);
            let py = 520.0;
            let pw = x1 - x0 - 20.0;
            let px = x0 + 10.0;
            hit(Act::Seek, px - 8.0, py - 16.0, pw + 16.0, 52.0);
            bar(g, px, py, pw, 20.0, frac(st), 0x40ffffff, 0xf2ffffff, 0.0);
            let dur = st.duration.max(1.0);
            g.text(F::Bold, size::CAPTION, &mmss(st.position.min(dur)), px, py + 60.0, soft, Align::Left);
            g.text(F::Bold, size::CAPTION, &crate::left(st.duration, st.position.min(dur)), px + pw, py + 60.0, soft, Align::Right);
            badge(g, np, c, py + 104.0, f32::INFINITY);
        }
        // ---- Tinted: a calm player in one colour taken from the artwork; artwork left,
        //      title, artist, a heart, a long bar with the file quality, and a full row of controls
        14 => {
            let base = match np.art {
                Some(a) => gfx::shade(gfx::avg_color(a), 0.55) | color::BLACK,
                None => color::BG,
            };
            g.fill(base);
            wd::status(g, sys, 48.0, wf - 48.0);
            let asz = 470.0;
            let (ax, ay) = (48.0, 112.0);
            art(g, np, ax, ay, asz, 20.0);
            let x0 = ax + asz + 44.0;
            let x1 = wf - 44.0;
            let c = (x0 + x1) / 2.0;
            g.marquee(F::Bold, size::TITLE2, &sg.title, c, 222.0, x1 - x0, color::WHITE, Align::Center);
            let a = g.fit(F::Med, size::BODY, &sg.artist, x1 - x0);
            g.text(F::Med, size::BODY, &a, c, 266.0, 0xccffffff, Align::Center);
            // loved and plays, and "more"
            loved(g, &sg, x0, 330.0, Align::Left);
            more(g, x1 - 22.0, 330.0, 18.0, 0xe6ffffff);
            hit_c(Act::More, x1 - 22.0, 330.0, 26.0);
            let py = 392.0;
            hit(Act::Seek, x0 - 8.0, py - 16.0, x1 - x0 + 16.0, 44.0);
            bar(g, x0, py, x1 - x0, 12.0, frac(st), color::FILL, 0xe6ffffff, 0.0);
            let dur = st.duration.max(1.0);
            g.text(F::Med, size::CAPTION, &mmss(st.position.min(dur)), x0, py + 46.0, 0xccffffff, Align::Left);
            g.text(F::Med, size::CAPTION, &crate::left(st.duration, st.position.min(dur)), x1, py + 46.0, 0xccffffff, Align::Right);
            if !np.badge.is_empty() {
                let b = g.fit(F::Med, size::CAPTION, &np.badge, x1 - x0 - 200.0);
                g.text(F::Med, size::CAPTION, &b, c, py + 45.0, color::TEXT2, Align::Center);
            }
            // shuffle · prev · pause · next · repeat
            let cy = 530.0;
            let step = (x1 - x0) / 4.0;
            g.circle(x0 + 34.0, cy, 34.0, color::TEXT4);
            g.glyph("shuffle", x0 + 34.0, cy, 28.0, 0xe6ffffff);
            hit_c(Act::Shuffle, x0 + 34.0, cy, 34.0);
            controls(g, st, c, cy, step / 120.0 * 0.9, false);
            repeat(g, x1 - 15.0, cy, 30.0, rep_col(st));
            if st.repeat == 2 {
                g.text(F::Bold, size::MARK, "1", x1 - 15.0, cy + 5.0, color::WHITE, Align::Center);
            }
            hit_c(Act::Repeat, x1 - 15.0, cy, 30.0);
            // bottom row: output, lyrics, queue
            let by = 690.0;
            route(g, sys, wf / 2.0 - 120.0, by);
            lyrics(g, wf / 2.0 + 90.0, by, 30.0, 0xccffffff);
            hit_c(Act::Lyrics, wf / 2.0 + 90.0, by, 28.0);
            list(g, wf / 2.0 + 170.0, by, 30.0, 0xccffffff);
            hit_c(Act::Queue, wf / 2.0 + 170.0, by, 28.0);
        }
        // ---- Duo: the room in the cover's colours, the cover big on the left; title, artist,
        //      the lyric line now and next, the bar and L1/R1 chips on the right; the side rail
        //      carries Back, Play/Pause, Love and Lyrics & Queue (design guide §3, §11)
        15 => {
            match np.art {
                Some(img) => {
                    let bg = soft_bg(img);
                    g.blit(&bg);
                    g.rect(0.0, 0.0, wf, hf, 0x73000000);
                }
                None => g.fill(color::BG),
            }
            wd::status(g, sys, 44.0, wf - 44.0);
            let asz = 400.0;
            let (ax, ay) = (44.0, 110.0);
            g.shadow(ax, ay, asz, asz, 26.0, 1.0);
            art(g, np, ax, ay, asz, 26.0);
            let x0 = ax + asz + 36.0;
            let x1 = crate::design::CONTENT_R; // Now Playing keeps its side dock
            let tw = x1 - x0;
            g.marquee(F::Bold, size::TITLE2, &sg.title, x0, 196.0, tw, color::WHITE, Align::Left);
            let a = g.fit(F::Semi, size::BODY, &sg.artist, tw);
            g.text(F::Semi, size::BODY, &a, x0, 240.0, crate::theme::accent_on_dark(), Align::Left);
            let mut sub = sg.album.clone();
            if !np.badge.is_empty() {
                sub = if sub.is_empty() { np.badge.clone() } else { format!("{sub} · {}", np.badge) };
            }
            let sb = g.fit(F::Med, size::CAPTION, &sub, tw);
            g.text(F::Med, size::CAPTION, &sb, x0, 278.0, 0xa6ffffff, Align::Left);
            loved(g, &sg, x0, 316.0, Align::Left);
            // the lyric line now and the next one (when the song has lyrics)
            if let Some((_, synced, lines)) = lyrics_for(&sg).filter(|l| !l.2.is_empty()) {
                let ms = (st.position * 1000.0) as i64;
                let cur = if synced {
                    lines.iter().rposition(|l| l.0 >= 0 && l.0 <= ms + 250).unwrap_or(0)
                } else {
                    ((st.position / st.duration.max(1.0)) * (lines.len() - 1) as f32).round() as usize
                };
                for (k, col) in [(0usize, 0xffffffffu32), (1, 0x66ffffff)] {
                    if let Some(l) = lines.get(cur + k) {
                        let t = if l.1.is_empty() { "♪".to_string() } else { g.fit(F::Semi, size::BODY, &l.1, tw) };
                        g.text(F::Semi, size::BODY, &t, x0, 376.0 + k as f32 * 40.0, col, Align::Left);
                    }
                }
                hit(Act::Lyrics, x0, 346.0, tw, 84.0);
            }
            let py = 470.0;
            hit(Act::Seek, x0 - 8.0, py - 16.0, tw + 16.0, 44.0);
            bar(g, x0, py, tw, 10.0, frac(st), 0x40ffffff, color::WHITE, 0.0);
            g.circle(x0 + tw * frac(st), py + 5.0, 11.0, color::WHITE);
            let dur = st.duration.max(1.0);
            g.text(F::Med, size::CAPTION, &mmss(st.position.min(dur)), x0, py + 46.0, 0xa6ffffff, Align::Left);
            g.text(F::Med, size::CAPTION, &crate::left(st.duration, st.position.min(dur)), x1, py + 46.0, 0xa6ffffff, Align::Right);
            // L1 / R1 chips: previous and next
            for (k, label) in ["L1", "R1"].iter().enumerate() {
                let cw = 150.0;
                let cx = if k == 0 { x0 } else { x1 - cw };
                g.glass(cx, 566.0, cw, 64.0, 32.0);
                let (sx, kx) = if k == 0 { (cx + 104.0, cx + 40.0) } else { (cx + 46.0, cx + 110.0) };
                g.skip(sx, 598.0, 22.0, color::WHITE, k == 1);
                g.text(F::Bold, size::CAPTION, label, kx, 606.0, color::WHITE, Align::Center);
                hit(if k == 0 { Act::Prev } else { Act::Next }, cx, 566.0, cw, 64.0);
            }
            // up next, then where it plays and shuffle/repeat, small along the bottom
            if let Some(n) = &st.next {
                let t = g.fit(F::Med, size::CAPTION, &format!("Up next: {}", n.title), tw);
                g.text(F::Med, size::CAPTION, &t, x0, 668.0, 0x80ffffff, Align::Left);
            }
            route_in(g, sys, x0, 718.0, Align::Left);
            g.glyph("shuffle", x1 - 80.0, 718.0, 26.0, 0xccffffff);
            hit_c(Act::Shuffle, x1 - 80.0, 718.0, 26.0);
            repeat(g, x1 - 14.0, 718.0, 26.0, rep_col(st));
            hit_c(Act::Repeat, x1 - 14.0, 718.0, 26.0);
            let items = [
                wd::RailItem { glyph: "back", key: "B", name: "Back", tint: false },
                wd::RailItem { glyph: if st.playing { "pause" } else { "play" }, key: "A", name: if st.playing { "Pause" } else { "Play" }, tint: true },
                wd::RailItem { glyph: "heart", key: "Y", name: if sg.starred { "Loved" } else { "Love" }, tint: false },
                wd::RailItem { glyph: "playlist", key: "X", name: "More", tint: false },
            ];
            wd::side_rail_fixed(g, &items, None);
        }
        // ---- Queue: Up Next down the left, the cover and the controls on the right (iPhone Duo)
        16 => {
            match np.art {
                Some(img) => {
                    let bg = soft_bg(img);
                    g.blit(&bg);
                    g.rect(0.0, 0.0, wf, hf, 0x99000000);
                }
                None => g.fill(color::BG),
            }
            wd::status(g, sys, 44.0, wf - 44.0);
            let (lx, lw) = (32.0f32, 450.0f32);
            g.text(F::Bold, size::TITLE3, "Up Next", lx + 12.0, 112.0, color::WHITE, Align::Left);
            let q = queue_now(st);
            let rh = 78.0;
            let top = 136.0;
            let vis = ((hf - top - 16.0) / rh) as usize;
            let start = st.index.saturating_sub(1).min(q.len().saturating_sub(vis));
            for (k, s2) in q.iter().enumerate().skip(start).take(vis) {
                let y = top + (k - start) as f32 * rh;
                let cur = k == st.index;
                if cur {
                    g.pill(lx, y, lw, rh - 6.0, (rh - 6.0) / 2.0, color::FILL2);
                }
                let done = k < st.index;
                let col = if done { 0x59ffffff } else { color::WHITE };
                if cur {
                    g.note(lx + 34.0, y + 36.0, 26.0, crate::theme::accent_on_dark());
                } else {
                    g.text(F::Med, size::CAPTION, &format!("{}", k + 1), lx + 34.0, y + 45.0, 0x73ffffff, Align::Center);
                }
                let marks = wd::song_marks(g, s2.starred, false, s2.plays, lx + lw - 14.0, y + 50.0);
                let tw = lw - 182.0;
                let t = g.fit(F::Semi, size::CAPTION, &s2.title, tw);
                g.text(F::Semi, size::CAPTION, &t, lx + 64.0, y + 33.0, if cur { crate::theme::accent_on_dark() } else { col }, Align::Left);
                let a = g.fit(F::Med, size::CAPTION, &s2.artist, lw - 64.0 - 24.0 - marks);
                g.text(F::Med, size::CAPTION, &a, lx + 64.0, y + 62.0, (col & 0x00ffffff) | 0x99000000, Align::Left);
                if s2.duration > 0 {
                    g.text(F::Med, size::CAPTION, &mmss(s2.duration as f32), lx + lw - 48.0, y + 33.0, 0x80ffffff, Align::Right);
                }
            }
            if q.is_empty() {
                g.text(F::Med, size::CAPTION, "Just this song", lx + 12.0, top + 40.0, color::TEXT2, Align::Left);
            }
            // the right: cover, title, bar, controls
            let x0 = lx + lw + 28.0;
            let x1 = crate::design::CONTENT_R; // Now Playing keeps its side dock
            let tw = x1 - x0;
            let c = (x0 + x1) / 2.0;
            let asz = 300.0f32.min(tw);
            g.shadow(c - asz / 2.0, 96.0, asz, asz, 22.0, 1.0);
            art(g, np, c - asz / 2.0, 96.0, asz, 22.0);
            g.marquee(F::Bold, size::HEADLINE, &sg.title, x0, 446.0, tw, color::WHITE, Align::Left);
            let marks = loved(g, &sg, x1, 471.0, Align::Right);
            let a = g.fit(F::Semi, size::CAPTION, &sg.artist, tw - marks - 16.0);
            g.text(F::Semi, size::CAPTION, &a, x0, 480.0, crate::theme::accent_on_dark(), Align::Left);
            let py = 512.0;
            hit(Act::Seek, x0 - 8.0, py - 16.0, tw + 16.0, 44.0);
            bar(g, x0, py, tw, 8.0, frac(st), 0x40ffffff, color::WHITE, 0.0);
            let dur = st.duration.max(1.0);
            g.text(F::Med, size::CAPTION, &mmss(st.position.min(dur)), x0, py + 40.0, 0xa6ffffff, Align::Left);
            g.text(F::Med, size::CAPTION, &crate::left(st.duration, st.position.min(dur)), x1, py + 40.0, 0xa6ffffff, Align::Right);
            controls(g, st, c, 630.0, 0.75, false);
            route(g, sys, c, 718.0);
            let items = [
                wd::RailItem { glyph: "back", key: "B", name: "Back", tint: false },
                wd::RailItem { glyph: if st.playing { "pause" } else { "play" }, key: "A", name: if st.playing { "Pause" } else { "Play" }, tint: true },
                wd::RailItem { glyph: "heart", key: "Y", name: if sg.starred { "Loved" } else { "Love" }, tint: false },
                wd::RailItem { glyph: "playlist", key: "X", name: "More", tint: false },
            ];
            wd::side_rail_fixed(g, &items, None);
        }
        // ---- Noir: one black card with a thin rim light; artwork left, details right,
        //      hairlines and plain white controls (like the desktop's music widget)
        12 => {
            g.fill(color::BLACK);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cx0, cy0, cw, ch) = (36.0f32, 96.0f32, wf - 72.0, 560.0f32);
            g.noir_card(cx0, cy0, cw, ch, 44.0);
            let asz = ch - 72.0;
            art(g, np, cx0 + 36.0, cy0 + 36.0, asz, 26.0);
            let x = cx0 + 36.0 + asz + 40.0;
            let w = cx0 + cw - 40.0 - x;
            // (whether it plays shows in the button below: the quality gets the line to itself)
            let label = match (np.badge.is_empty(), st.playing) {
                (false, _) => np.badge.to_uppercase(),
                (_, true) => "NOW PLAYING".to_string(),
                _ => "PAUSED".to_string(),
            };
            let label = g.fit(F::Semi, size::CAPTION, &label, w);
            g.text(F::Semi, size::CAPTION, &label, x, cy0 + 70.0, 0x8cffffff, Align::Left);
            g.marquee(F::Semi, size::TITLE3, &sg.title, x, cy0 + 124.0, w, color::WHITE, Align::Left);
            let a = g.fit(F::Med, size::CAPTION, &sg.artist, w);
            g.text(F::Med, size::CAPTION, &a, x, cy0 + 162.0, 0xb3ffffff, Align::Left);
            if !sg.album.is_empty() && sg.album != sg.title {
                let al = g.fit(F::Med, size::CAPTION, &sg.album, w);
                g.text(F::Med, size::CAPTION, &al, x, cy0 + 194.0, 0x66ffffff, Align::Left);
            }
            loved(g, &sg, x, cy0 + if sg.album.is_empty() || sg.album == sg.title { 196.0 } else { 226.0 }, Align::Left);
            let py = cy0 + 272.0;
            bar(g, x, py, w, 4.0, frac(st), color::FILL2, color::WHITE, 0.0);
            hit(Act::Seek, x - 8.0, py - 18.0, w + 16.0, 40.0);
            let dur = st.duration.max(1.0);
            g.text(F::Med, size::CAPTION, &mmss(st.position.min(dur)), x, py + 38.0, 0x8cffffff, Align::Left);
            g.text(F::Med, size::CAPTION, &crate::left(st.duration, st.position.min(dur)), x + w, py + 38.0, 0x8cffffff, Align::Right);
            controls(g, st, x + w / 2.0, cy0 + 390.0, 0.8, false);
            // volume: a hairline between two small speakers
            let vy = cy0 + ch - 64.0;
            g.glyph("speaker", x + 10.0, vy, 20.0, 0x8cffffff);
            g.glyph("speaker", x + w - 10.0, vy, 26.0, 0xccffffff);
            let (l, r) = (x + 36.0, x + w - 40.0);
            hit(Act::Volume, x, vy - 22.0, w, 44.0);
            bar(g, l, vy - 2.0, r - l, 4.0, sys.volume() as f32 / 20.0, color::FILL2, color::WHITE, 0.0);
            // where it plays, small and grey
            let rn = route_text(sys);
            let rn = g.fit(F::Med, size::CAPTION, &rn, cw - 200.0);
            let tw = g.fonts.width(F::Med, size::CAPTION, &rn);
            hit(Act::Route, wf / 2.0 - tw / 2.0 - 40.0, cy0 + ch + 20.0, tw + 64.0, 44.0);
            g.glyph(route_icon(sys), wf / 2.0 - tw / 2.0 - 16.0, cy0 + ch + 42.0, 20.0, color::TEXT2);
            g.text(F::Med, size::CAPTION, &rn, wf / 2.0 + 4.0, cy0 + ch + 49.0, color::TEXT2, Align::Center);
        }
        // ---- Cover: the artwork is the screen, as on an iPod made today. Only its lowest part
        //      darkens, for the title, the artist and one thin line. L1 R1 skip, START pauses
        1 => {
            match np.art {
                Some(img) => g.image(img, 0.0, 0.0, wf, hf, 0.0, 1.0),
                None => wd::backdrop(g, np.bg, np.accent, 0),
            }
            g.vgradient(0.0, hf * 0.42, wf, hf * 0.33, color::NOTHING, color::COVER_FADE);
            g.vgradient(0.0, hf * 0.75, wf, hf * 0.25, color::COVER_FADE, color::BLACK);
            g.vgradient(0.0, 0.0, wf, 96.0, color::SCRIM, color::NOTHING);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (x, end) = (56.0, wf - 56.0);
            // the title, with where it plays and play or pause at its end
            g.marquee(F::Bold, size::TITLE1, &sg.title, x, hf - 190.0, end - x - 152.0, color::WHITE, Align::Left);
            let ty = hf - 208.0;
            if st.playing {
                g.pause(end - 22.0, ty, 46.0, color::WHITE);
            } else {
                g.play(end - 20.0, ty, 48.0, color::WHITE);
            }
            hit_c(Act::Toggle, end - 22.0, ty, 38.0);
            g.glyph(route_icon(sys), end - 98.0, ty, 38.0, color::TEXT_SOFT);
            hit_c(Act::Route, end - 98.0, ty, 34.0);
            // the artist, with the quality at the line's end
            let bw = if np.badge.is_empty() { 0.0 } else { g.fonts.width(F::Semi, size::CAPTION, &np.badge) + 66.0 };
            let a = g.fit(F::Med, size::BODY, &sg.artist, end - x - bw);
            g.text(F::Med, size::BODY, &a, x, hf - 146.0, color::TEXT_SOFT, Align::Left);
            badge(g, np, wf, hf - 156.0, f32::INFINITY);
            // one thin line; the times under its ends, love between them
            bar(g, x, hf - 110.0, end - x, 4.0, frac(st), color::TEXT3, color::WHITE, 0.0);
            hit(Act::Seek, x - 8.0, hf - 124.0, end - x + 16.0, 32.0);
            let pos = if st.duration <= 0.0 { st.position } else { st.position.min(st.duration) };
            g.text(F::Med, size::CAPTION, &mmss(pos), x, hf - 62.0, color::TEXT2, Align::Left);
            g.text(F::Med, size::CAPTION, &crate::left(st.duration, pos), end, hf - 62.0, color::TEXT2, Align::Right);
            loved(g, &sg, wf / 2.0, hf - 71.0, Align::Center);
        }
        // ---- Glass: frosted landscape card (iOS Control Centre, expanded)
        2 => {
            wd::backdrop(g, np.bg, np.accent, 0x33000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cx0, cy0, cw, ch) = (40.0f32, 140.0f32, wf - 80.0, 500.0f32);
            g.shadow(cx0, cy0, cw, ch, 56.0, 2.0);
            g.glass(cx0, cy0, cw, ch, 56.0);
            g.pill(cx0, cy0, cw, ch, 56.0, color::TEXT4);
            let asz = ch - 64.0;
            art(g, np, cx0 + 32.0, cy0 + 32.0, asz, 22.0);
            let x = cx0 + 32.0 + asz + 44.0;
            let w = cx0 + cw - 44.0 - x;
            g.marquee(F::Semi, size::TITLE3, &sg.title, x, cy0 + 84.0, w - 60.0, color::WHITE, Align::Left);
            let a = g.fit(F::Med, size::BODY, &sg.artist, w - 60.0);
            g.text(F::Med, size::BODY, &a, x, cy0 + 124.0, 0xb3ffffff, Align::Left);
            waveform(g, st, x + w - 46.0, cy0 + 72.0, 26.0, 0xccffffff);
            bar(g, x, cy0 + 168.0, w, 10.0, frac(st), color::TEXT3, 0xf2ffffff, 0.0);
            hit(Act::Seek, x - 8.0, cy0 + 152.0, w + 16.0, 42.0);
            let dur = st.duration.max(1.0);
            g.text(F::Med, size::CAPTION, &mmss(st.position.min(dur)), x, cy0 + 208.0, 0xb3ffffff, Align::Left);
            g.text(F::Med, size::CAPTION, &crate::left(st.duration, st.position.min(dur)), x + w, cy0 + 208.0, 0xb3ffffff, Align::Right);
            controls(g, st, x + w / 2.0, cy0 + 280.0, 0.95, false);
            volume(g, sys, x, cy0 + 366.0, w);
            route(g, sys, x + w / 2.0, cy0 + 432.0);
            loved(g, &sg, 56.0, cy0 + ch + 50.0, Align::Left);
            badge(g, np, wf, cy0 + ch + 50.0, f32::INFINITY);
        }
        // ---- Minimal: big type, small artwork
        3 => {
            wd::backdrop(g, np.bg, np.accent, 0x33000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let x = 64.0;
            art(g, np, x, 96.0, 150.0, 18.0);
            g.text(F::Semi, size::CAPTION, if st.playing { "NOW PLAYING" } else { "PAUSED" }, x + 176.0, 130.0, crate::theme::accent_on_dark(), Align::Left);
            let al = g.fit(F::Med, size::CAPTION, &sg.album, wf - x - 240.0);
            g.text(F::Med, size::CAPTION, &al, x + 176.0, 164.0, color::TEXT2, Align::Left);
            badge_left(g, np, x + 176.0, 204.0, f32::INFINITY); // under the text
            g.marquee(F::Bold, 64.0, &sg.title, x, 380.0, wf - 2.0 * x, color::WHITE, Align::Left);
            let marks = loved(g, &sg, wf - x, 420.0, Align::Right);
            let a = g.fit(F::Semi, size::TITLE3, &sg.artist, wf - 2.0 * x - marks - 20.0);
            g.text(F::Semi, size::TITLE3, &a, x, 432.0, 0xb3ffffff, Align::Left);
            progress(g, st, x, 500.0, wf - 2.0 * x, 6.0);
            controls(g, st, wf / 2.0, 610.0, 1.0, true);
            route(g, sys, wf / 2.0, 700.0);
        }
        // ---- Classic v2: dark card, artwork left, details right (iOS media card)
        8 => {
            wd::backdrop(g, np.bg, np.accent, 0x66000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cx0, cy0, cw, ch) = (36.0f32, 104.0f32, wf - 72.0, 600.0f32);
            g.glass(cx0, cy0, cw, ch, 60.0); // follows the look: glass, Noir or liquid
            let asz = ch - 72.0;
            art(g, np, cx0 + 36.0, cy0 + 36.0, asz, 24.0);
            let x = cx0 + 36.0 + asz + 40.0;
            let w = cx0 + cw - 40.0 - x;
            let rn = route_text(sys);
            let src = g.fit(F::Semi, size::CAPTION, &rn, w - 60.0);
            g.text(F::Semi, size::CAPTION, &src, x, cy0 + 66.0, 0x8cffffff, Align::Left);
            airplay(g, x + w - 18.0, cy0 + 58.0, 36.0, 0xe6ffffff);
            hit_c(Act::Route, x + w - 18.0, cy0 + 58.0, 30.0);
            g.marquee(F::Bold, size::HEADLINE, &sg.title, x, cy0 + 116.0, w, color::WHITE, Align::Left);
            let sub = if sg.album.is_empty() || sg.album == sg.title { sg.artist.clone() } else { format!("{} — {}", sg.artist, sg.album) };
            let a = g.fit(F::Med, size::CAPTION, &sub, w);
            g.text(F::Med, size::CAPTION, &a, x, cy0 + 151.0, 0xe6ffffff, Align::Left);
            loved(g, &sg, x, cy0 + 184.0, Align::Left);
            bar(g, x, cy0 + 232.0, w, 5.0, frac(st), 0x40ffffff, 0xd9ffffff, 9.0);
            hit(Act::Seek, x - 8.0, cy0 + 214.0, w + 16.0, 40.0);
            let dur = st.duration.max(1.0);
            g.text(F::Med, size::CAPTION, &mmss(st.position.min(dur)), x, cy0 + 274.0, 0x8cffffff, Align::Left);
            g.text(F::Med, size::CAPTION, &crate::left(st.duration, st.position.min(dur)), x + w, cy0 + 274.0, 0x8cffffff, Align::Right);
            badge(g, np, x + w / 2.0, cy0 + 266.0, w - 160.0);
            controls(g, st, x + w / 2.0, cy0 + 372.0, 0.85, false);
            let vy = cy0 + 486.0;
            g.glyph("speaker", x + 10.0, vy, 22.0, color::TEXT2);
            g.glyph("speaker", x + w - 12.0, vy, 28.0, color::TEXT2);
            bar(g, x + 38.0, vy - 3.0, w - 82.0, 6.0, sys.volume() as f32 / 20.0, 0x40ffffff, 0xd9ffffff, 15.0);
            hit(Act::Volume, x, vy - 22.0, w, 44.0);
            if let Some(nx) = &st.next {
                let s = g.fit(F::Med, size::CAPTION, &format!("Up next: {} — {}", nx.title, nx.artist), w);
                let tw = g.text(F::Med, size::CAPTION, &s, x, cy0 + ch - 36.0, 0x73ffffff, Align::Left);
                hit(Act::Queue, x - 8.0, cy0 + ch - 62.0, tw + 16.0, 38.0);
            }
        }
        // ---- Saran: the blue iPod screen. Artwork melts into a background of its own colour.
        4 => {
            // measured from the iPod classic concept (scaled to 1024 × 768): a deep tint of the
            // cover's colour, the cover fading into it on the left, text on the right
            let avg = np.art.map(gfx::avg_color).unwrap_or(0xff1d3a55);
            let base = gfx::shade(avg, 0.72);
            let (top, low) = (gfx::shade(avg, 0.55) & 0xffffff, gfx::shade(avg, 0.34) & 0xffffff);
            match np.art {
                Some(img) => {
                    let bg = soft_bg(img);
                    g.blit(&bg);
                    g.vgradient(0.0, 0.0, wf, hf, 0xc8000000 | top, 0xeb000000 | low);
                    g.faded_art_top(img, -24.0, 52.0, 470.0, 0.42, 0.36, 0.22);
                }
                None => {
                    g.vgradient(0.0, 0.0, wf, hf, color::BLACK | top, color::BLACK | low);
                    g.note(210.0, 270.0, 140.0, 0x40ffffff);
                }
            }
            // status bar: time … wifi, battery
            let ap = crate::ampm();
            let tm = format!("{}{}{}", crate::clock(), if ap.is_empty() { "" } else { " " }, ap);
            let left = g.ink_behind(46.0, 26.0, 170.0, 36.0);
            g.text(F::Semi, size::BODY, &tm, 46.0, 56.0, left, Align::Left);
            let (pct, chg) = sys.battery();
            let ink = g.ink_behind(wf - 160.0, 26.0, 110.0, 36.0);
            g.battery(wf - 54.0 - 50.0, 44.0, pct, chg, ink);
            g.wifi(wf - 54.0 - 82.0, 44.0, sys.wifi(), ink);
            // title, artist, album
            let x = 450.0;
            let tw = wf - 54.0 - x;
            g.marquee(F::Bold, size::TITLE1, &sg.title, x, 218.0, tw, color::WHITE, Align::Left);
            let a = g.fit(F::Med, size::TITLE3, &sg.artist, tw);
            g.text(F::Med, size::TITLE3, &a, x, 288.0, 0xd9ffffff, Align::Left);
            if !sg.album.is_empty() && sg.album != sg.title {
                let al = g.fit(F::Med, size::TITLE3, &sg.album, tw);
                g.text(F::Med, size::TITLE3, &al, x, 357.0, 0x80ffffff, Align::Left);
            }
            // quality: Saran's sound mark, its name and the numbers (24-bit · 44.1 kHz)
            let lc = if st.error.is_some() { np.accent } else { 0xf2ffffff };
            let mut qx = 46.0;
            if np.badge.contains("Lossless") {
                qx += sound_mark(g, qx, 510.0, 38.0, lc) + 14.0;
            }
            if !np.badge.is_empty() {
                let b = g.fit(F::Semi, size::TITLE3, &np.badge, 480.0);
                g.text(F::Semi, size::TITLE3, &b, qx, 524.0, lc, Align::Left);
                qx += g.fonts.width(F::Semi, size::TITLE3, &b) + 16.0;
            }
            // love in its own place beside "more", with how often you played it
            let marks = loved(g, &sg, 884.0, 510.0, Align::Right);
            let room = qx + g.fonts.width(F::Med, size::CAPTION, &np.detail) < 884.0 - marks - 20.0;
            if !np.detail.is_empty() && st.error.is_none() && room {
                g.text(F::Med, size::CAPTION, &np.detail, qx, 522.0, 0x80ffffff, Align::Left);
            }
            more(g, 938.0, 510.0, 22.0, color::WHITE);
            hit_c(Act::More, 938.0, 510.0, 34.0);
            // time + progress
            let dur = st.duration.max(1.0);
            g.text(F::Med, size::BODY, &mmss(st.position.min(dur)), 46.0, 582.0, 0x80ffffff, Align::Left);
            g.text(F::Med, size::BODY, &crate::left(st.duration, st.position.min(dur)), wf - 54.0, 582.0, 0x80ffffff, Align::Right);
            bar(g, 46.0, 621.0, wf - 100.0, 14.0, frac(st), 0x40ffffff, 0xffd3e2f0, 0.0);
            hit(Act::Seek, 38.0, 600.0, wf - 84.0, 50.0);
            // where it's playing, lyrics, up next
            let rn = route_text(sys);
            g.glyph(route_icon(sys), 75.0, 688.0, 36.0, 0xccffffff);
            let r = g.fit(F::Med, size::BODY, &rn, 640.0);
            let rw = g.text(F::Med, size::BODY, &r, 123.0, 699.0, 0xccffffff, Align::Left);
            hit(Act::Route, 38.0, 664.0, rw + 92.0, 48.0);
            lyrics(g, 830.0, 688.0, 40.0, 0xccffffff);
            hit_c(Act::Lyrics, 830.0, 688.0, 34.0);
            list(g, 938.0, 688.0, 40.0, 0xccffffff);
            hit_c(Act::Queue, 938.0, 688.0, 34.0);
            let _ = base;
        }
        // ---- Island: black expanded Dynamic Island card
        5 => {
            wd::backdrop(g, np.bg, np.accent, 0x99000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cx0, cy0, cw, ch) = (60.0f32, 170.0f32, wf - 120.0, 430.0f32);
            g.glass(cx0, cy0, cw, ch, 100.0);
            let x = cx0 + 60.0;
            art(g, np, x, cy0 + 54.0, 150.0, 30.0);
            let tx = x + 186.0;
            let tw = cx0 + cw - 160.0 - tx;
            g.marquee(F::Semi, size::TITLE3, &sg.title, tx, cy0 + 120.0, tw, color::WHITE, Align::Left);
            let a = g.fit(F::Med, size::HEADLINE, &sg.artist, tw);
            g.text(F::Med, size::HEADLINE, &a, tx, cy0 + 166.0, color::TEXT2, Align::Left);
            waveform(g, st, cx0 + cw - 124.0, cy0 + 112.0, 44.0, tint(np.art, np.accent));
            let dur = st.duration.max(1.0);
            let py = cy0 + 262.0;
            g.text(F::Med, size::CAPTION, &mmss(st.position.min(dur)), x, py + 9.0, color::TEXT2, Align::Left);
            g.text(F::Med, size::CAPTION, &crate::left(st.duration, st.position.min(dur)), cx0 + cw - 60.0, py + 9.0, color::TEXT2, Align::Right);
            bar(g, x + 80.0, py - 8.0, cw - 120.0 - 180.0, 16.0, frac(st), color::FILL, 0xd9ffffff, 0.0);
            hit(Act::Seek, x + 72.0, py - 24.0, cw - 120.0 - 164.0, 48.0);
            hit_c(Act::Lyrics, cx0 + cw - 92.0, cy0 + 112.0, 36.0);
            let cyy = cy0 + 352.0;
            let c = wf / 2.0;
            loved(g, &sg, x, cyy, Align::Left);
            hit_c(Act::Prev, c - 140.0, cyy, 46.0);
            hit_c(Act::Toggle, c, cyy, 50.0);
            hit_c(Act::Next, c + 140.0, cyy, 46.0);
            hit_c(Act::Route, cx0 + cw - 96.0, cyy, 36.0);
            g.skip(c - 140.0, cyy, 58.0, color::WHITE, false);
            if st.playing { g.pause(c, cyy, 64.0, color::WHITE) } else { g.play(c + 5.0, cyy, 66.0, color::WHITE) }
            g.skip(c + 140.0, cyy, 58.0, color::WHITE, true);

            g.glyph(route_icon(sys), cx0 + cw - 96.0, cyy, 40.0, color::TEXT2);
            badge(g, np, wf / 2.0, cy0 + ch + 54.0, f32::INFINITY);
        }
        // ---- Card: square dark music card
        6 => {
            wd::backdrop(g, np.bg, np.accent, 0x80000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cw, ch) = (560.0f32, 600.0f32);
            let (cx0, cy0) = (wf / 2.0 - cw / 2.0, 108.0);
            g.glass(cx0, cy0, cw, ch, 60.0);
            g.circle(cx0 + 72.0, cy0 + 72.0, 32.0, color::FILL2);
            g.love(cx0 + 72.0, cy0 + 72.0, 26.0, love_ink(sg.starred));
            hit_c(Act::Star, cx0 + 72.0, cy0 + 72.0, 34.0);
            g.text(F::Med, size::CAPTION, &wd::plays_text(sg.plays), cx0 + 118.0, cy0 + 81.0, 0xb3ffffff, Align::Left);
            hit_c(Act::Route, cx0 + cw - 72.0, cy0 + 72.0, 34.0);
            g.circle(cx0 + cw - 72.0, cy0 + 72.0, 32.0, color::FILL2);
            g.glyph(route_icon(sys), cx0 + cw - 72.0, cy0 + 72.0, 26.0, 0xccffffff);
            let asz = 230.0;
            let (ax, ay) = (cx0 + 44.0, cy0 + 170.0);
            art(g, np, ax, ay, asz, 20.0);
            let tx = ax + asz + 28.0;
            let tw = cx0 + cw - 40.0 - tx;
            let a = g.fit(F::Med, size::CAPTION, &sg.artist, tw);
            g.text(F::Med, size::CAPTION, &a, tx, ay + 30.0, color::TEXT2, Align::Left);
            for (k, l) in wd::wrap(g, F::Bold, size::HEADLINE, &sg.title, tw, 2).iter().enumerate() {
                g.text(F::Bold, size::HEADLINE, l, tx, ay + 74.0 + k as f32 * 38.0, color::WHITE, Align::Left);
            }
            let by = ay + asz - 38.0;
            hit_c(Act::Toggle, tx + 38.0, by, 40.0);
            hit_c(Act::Prev, tx + 118.0, by, 31.0);
            hit_c(Act::Next, tx + 186.0, by, 31.0);
            g.circle(tx + 38.0, by, 38.0, color::FILL2);
            if st.playing { g.pause(tx + 38.0, by, 30.0, color::WHITE) } else { g.play(tx + 41.0, by, 32.0, color::WHITE) }
            g.circle(tx + 118.0, by, 29.0, color::FILL2);
            g.skip(tx + 118.0, by, 24.0, color::WHITE, false);
            g.circle(tx + 186.0, by, 29.0, color::FILL2);
            g.skip(tx + 186.0, by, 24.0, color::WHITE, true);
            let (px, pw, py) = (ax, cw - 88.0, cy0 + ch - 112.0);
            hit(Act::Seek, px - 8.0, py - 14.0, pw + 16.0, 34.0);
            g.pill(px, py, pw, 6.0, 3.0, color::FILL);
            let fw = (pw * frac(st)).max(6.0);
            g.pill(px, py, fw, 6.0, 3.0, 0xe6ffffff);
            let dur = st.duration.max(1.0);
            g.text(F::Med, size::CAPTION, &mmss(st.position.min(dur)), px, py + 52.0, color::TEXT2, Align::Left);
            g.text(F::Med, size::CAPTION, &mmss(dur), px + pw, py + 52.0, color::TEXT2, Align::Right);
            g.glyph("shuffle", wf / 2.0 - 30.0, py + 44.0, 28.0, 0xe6ffffff);
            hit_c(Act::Shuffle, wf / 2.0 - 30.0, py + 44.0, 24.0);
            repeat(g, wf / 2.0 + 30.0, py + 44.0, 28.0, rep_col(st));
            if st.repeat == 2 {
                g.text(F::Bold, size::MARK, "1", wf / 2.0 + 30.0, py + 49.0, color::WHITE, Align::Center);
            }
            hit_c(Act::Repeat, wf / 2.0 + 30.0, py + 44.0, 24.0);
        }
        // ---- Lyrics: SaranPod for Android — art + controls on the left, synced lyrics on the right
        10 => {
            wd::backdrop(g, np.bg, np.accent, 0x40000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let rn = route_text(sys);
            g.glyph(route_icon(sys), 514.0, 44.0, 26.0, 0xb3ffffff);
            let r = g.fit(F::Semi, size::CAPTION, &rn, 300.0);
            let rw = g.text(F::Semi, size::CAPTION, &r, 536.0, 52.0, 0xb3ffffff, Align::Left);
            hit(Act::Route, 498.0, 26.0, rw + 50.0, 38.0);
            let lx = 236.0;
            let sz = 250.0;
            art(g, np, lx - sz / 2.0, 84.0, sz, 22.0);
            g.marquee(F::Bold, size::BODY, &sg.title, lx, 384.0, 2.0 * (lx - 48.0), color::WHITE, Align::Center);
            let a = g.fit(F::Med, size::CAPTION, &sg.artist, 2.0 * (lx - 48.0));
            g.text(F::Med, size::CAPTION, &a, lx, 416.0, 0xb3ffffff, Align::Center);
            g.text(F::Med, size::CAPTION, &wd::plays_text(sg.plays), lx, 448.0, 0x99ffffff, Align::Center);
            let (px, pw) = (48.0, 2.0 * lx - 96.0);
            bar(g, px, 474.0, pw, 7.0, frac(st), color::FILL, 0xe6ffffff, 0.0);
            hit(Act::Seek, px - 8.0, 458.0, pw + 16.0, 38.0);
            let dur = st.duration.max(1.0);
            g.text(F::Med, size::CAPTION, &mmss(st.position.min(dur)), px, 516.0, 0xb3ffffff, Align::Left);
            g.text(F::Med, size::CAPTION, &crate::left(st.duration, st.position.min(dur)), px + pw, 516.0, 0xb3ffffff, Align::Right);
            badge(g, np, lx, 508.0, pw - 160.0);
            let cy = 590.0;
            hit_c(Act::Prev, lx - 116.0, cy, 42.0);
            hit_c(Act::Toggle, lx, cy, 50.0);
            hit_c(Act::Next, lx + 116.0, cy, 42.0);
            g.skip(lx - 116.0, cy, 54.0, 0xb3ffffff, false);
            if st.playing { g.pause(lx, cy, 70.0, color::WHITE) } else { g.play(lx + 5.0, cy, 72.0, color::WHITE) }
            g.skip(lx + 116.0, cy, 54.0, 0xb3ffffff, true);
            let by = 692.0;
            for (k, act) in [Act::Shuffle, Act::Repeat, Act::Star].iter().enumerate() {
                let bx = lx - 104.0 + k as f32 * 104.0;
                round_btn(g, bx, by, 38.0);
                hit_c(*act, bx, by, 40.0);
                match act {
                    Act::Shuffle => g.glyph("shuffle", bx, by, 32.0, color::WHITE),
                    Act::Repeat => {
                        repeat(g, bx, by, 32.0, rep_col(st));
                        if st.repeat == 2 {
                            g.text(F::Bold, size::MARK, "1", bx, by + 5.0, color::WHITE, Align::Center);
                        }
                    }
                    _ => g.love(bx, by, 28.0, love_ink(sg.starred)),
                }
            }
            lyrics_column(g, st, 500.0, wf - 48.0);
            hit(Act::Lyrics, 490.0, 260.0, wf - 528.0, 120.0);
        }
        // ---- Square: a square artwork card with a glass name pill, share and heart
        11 => {
            wd::backdrop(g, np.bg, np.accent, 0x26000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let s = 600.0f32;
            let (x, y) = (wf / 2.0 - s / 2.0, 104.0);
            g.shadow(x - 22.0, y - 22.0, s + 44.0, s + 44.0, 80.0, 3.0);
            g.pill(x - 22.0, y - 22.0, s + 44.0, s + 44.0, 80.0, 0x80181818);
            match np.art {
                Some(img) => g.image(img, x, y, s, s, 58.0, 1.0),
                None => g.pill(x, y, s, s, 58.0, 0xff2c2c30),
            }
            g.vgradient(x, y + s * 0.55, s, s * 0.45 - 30.0, 0x00000000, 0xd9000000);
            g.pill(x, y + s - 60.0, s, 60.0, 58.0, 0x00000000);
            // name pill: little round art, artist + album
            let pw = 340.0;
            g.glass(x + 22.0, y + 22.0, pw, 84.0, 42.0);
            g.pill(x + 22.0, y + 22.0, pw, 84.0, 42.0, 0x4d000000);
            if let Some(img) = np.art {
                g.image(img, x + 32.0, y + 32.0, 64.0, 64.0, 32.0, 1.0);
            }
            g.marquee(F::Bold, size::CAPTION, &sg.title, x + 110.0, y + 60.0, pw - 110.0, color::WHITE, Align::Left);
            let al = g.fit(F::Med, size::CAPTION, &sg.artist, pw - 110.0);
            g.text(F::Med, size::CAPTION, &al, x + 110.0, y + 88.0, 0xccffffff, Align::Left);
            let (c1, c2, cy) = (x + s - 180.0, x + s - 74.0, y + 64.0);
            g.glass(c1 - 42.0, cy - 42.0, 84.0, 84.0, 42.0);
            g.pill(c1 - 42.0, cy - 42.0, 84.0, 84.0, 42.0, 0x4d000000);
            share(g, c1, cy, 36.0, color::WHITE);
            hit_c(Act::More, c1, cy, 44.0);
            g.glass(c2 - 42.0, cy - 42.0, 84.0, 84.0, 42.0);
            g.pill(c2 - 42.0, cy - 42.0, 84.0, 84.0, 42.0, 0x4d000000);
            g.love(c2, cy, 32.0, love_ink(sg.starred));
            hit_c(Act::Star, c2, cy, 44.0);
            // time + bar + controls
            let dur = st.duration.max(1.0);
            let (bx, bw) = (x + 40.0, s - 80.0);
            g.text(F::Semi, size::CAPTION, &mmss(st.position.min(dur)), bx, y + s - 168.0, color::WHITE, Align::Left);
            g.text(F::Semi, size::CAPTION, &crate::left(st.duration, st.position.min(dur)), bx + bw, y + s - 168.0, color::WHITE, Align::Right);
            g.text(F::Semi, size::CAPTION, &wd::plays_text(sg.plays), wf / 2.0, y + s - 168.0, color::WHITE, Align::Center);
            bar(g, bx, y + s - 146.0, bw, 6.0, frac(st), color::TEXT3, color::WHITE, 0.0);
            hit(Act::Seek, bx - 8.0, y + s - 164.0, bw + 16.0, 40.0);
            let ccy = y + s - 72.0;
            let c = wf / 2.0;
            for (dx, r) in [(-112.0f32, 40.0f32), (0.0, 46.0), (112.0, 40.0)] {
                g.glass(c + dx - r, ccy - r, r * 2.0, r * 2.0, r);
                g.pill(c + dx - r, ccy - r, r * 2.0, r * 2.0, r, 0x4d000000);
            }
            hit_c(Act::Prev, c - 112.0, ccy, 42.0);
            hit_c(Act::Toggle, c, ccy, 48.0);
            hit_c(Act::Next, c + 112.0, ccy, 42.0);
            g.rect(c - 112.0 - 15.0, ccy - 13.0, 4.0, 26.0, color::WHITE);
            g.polygon(&[(c - 112.0 + 14.0, ccy - 14.0), (c - 112.0 + 14.0, ccy + 14.0), (c - 112.0 - 9.0, ccy)], color::WHITE);
            g.rect(c + 112.0 + 11.0, ccy - 13.0, 4.0, 26.0, color::WHITE);
            g.polygon(&[(c + 112.0 - 14.0, ccy - 14.0), (c + 112.0 - 14.0, ccy + 14.0), (c + 112.0 + 9.0, ccy)], color::WHITE);
            if st.playing { g.pause(c, ccy, 34.0, color::WHITE) } else { g.play(c + 3.0, ccy, 36.0, color::WHITE) }
        }
        // ---- Classic: the original — big art on the left, details on the right
        0 => {
            wd::backdrop(g, np.bg, np.accent, 0);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (m, asz) = (48.0f32, 456.0f32);
            let size = asz * if st.playing { 1.0 } else { 0.9 };
            let (acx, acy) = (m + asz / 2.0, 392.0);
            art(g, np, acx - size / 2.0, acy - size / 2.0, size, 30.0);
            let x = m + asz + 56.0;
            let w = wf - m - x;
            g.marquee(F::Bold, size::TITLE3, &sg.title, x, 236.0, w, color::WHITE, Align::Left);
            let a = g.fit(F::Semi, size::BODY, &sg.artist, w);
            g.text(F::Semi, size::BODY, &a, x, 276.0, 0xb3ffffff, Align::Left);
            if !sg.album.is_empty() && sg.album != sg.artist && sg.album != sg.title {
                let al = g.fit(F::Med, size::CAPTION, &sg.album, w);
                g.text(F::Med, size::CAPTION, &al, x, 310.0, 0x80ffffff, Align::Left);
            }
            let has_album = !sg.album.is_empty() && sg.album != sg.artist && sg.album != sg.title;
            loved(g, &sg, x, if has_album { 344.0 } else { 314.0 }, Align::Left);
            progress(g, st, x, 388.0, w, 8.0);
            badge(g, np, x + w / 2.0, 454.0, f32::INFINITY);
            controls(g, st, x + w / 2.0, 520.0, 1.0, false);
            volume(g, sys, x, 600.0, w);
            route(g, sys, x + w / 2.0, 652.0);
            if let Some(nx) = &st.next {
                let s = g.fit(F::Med, size::CAPTION, &format!("Up next: {} — {}", nx.title, nx.artist), w);
                let tw = g.text(F::Med, size::CAPTION, &s, x, 708.0, 0x80ffffff, Align::Left);
                hit(Act::Queue, x - 8.0, 684.0, tw + 16.0, 36.0);
            }
            g.text(F::Med, size::CAPTION, &format!("{} of {}", st.index + 1, st.count), acx, 698.0, 0x80ffffff, Align::Center);
        }
        // ---- Classic v3: the original Glass — the iOS 27 Control Centre media card
        9 => {
            wd::backdrop(g, np.bg, np.accent, 0);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cw, ch) = (540.0f32, 664.0f32);
            let (cx0, cy0) = (wf / 2.0 - cw / 2.0, 80.0);
            g.glass(cx0, cy0, cw, ch, 48.0);
            let asz = 290.0;
            art(g, np, wf / 2.0 - asz / 2.0, cy0 + 30.0, asz, 24.0);
            let (x, w) = (cx0 + 40.0, cw - 80.0);
            g.marquee(F::Bold, size::BODY, &sg.title, x, cy0 + 370.0, w - 56.0, color::WHITE, Align::Left);
            g.text(F::Bold, size::CAPTION, "•••", x + w, cy0 + 364.0, color::TEXT2, Align::Right);
            hit_c(Act::More, x + w - 16.0, cy0 + 358.0, 24.0);
            let marks = loved(g, &sg, x + w, cy0 + 393.0, Align::Right);
            let a = g.fit(F::Semi, size::CAPTION, &sg.artist, w - marks - 16.0);
            g.text(F::Semi, size::CAPTION, &a, x, cy0 + 402.0, 0xb3ffffff, Align::Left);
            progress(g, st, x, cy0 + 430.0, w, 8.0);
            controls(g, st, wf / 2.0, cy0 + 520.0, 0.85, false);
            volume(g, sys, x, cy0 + 584.0, w);
            route(g, sys, wf / 2.0, cy0 + 628.0);
        }
        // ---- Retro: glossy 2010s skeuomorphic player
        _ => {
            wd::backdrop(g, np.bg, np.accent, 0x80000000);
            let (px0, py0, pw, ph) = (100.0f32, 150.0f32, wf - 200.0, 470.0f32);
            g.glass(px0, py0, pw, ph, 28.0);
            let top = 340.0;
            let asz = 280.0;
            g.rect(px0 + 28.0, py0 + 28.0, asz + 4.0, asz + 4.0, color::FILL);
            art(g, np, px0 + 30.0, py0 + 30.0, asz, 2.0);
            let x = px0 + asz + 66.0;
            let w = px0 + pw - 30.0 - x;
            g.marquee(F::Bold, size::TITLE3, &sg.title, x, py0 + 74.0, w, color::WHITE, Align::Left);
            let a = g.fit(F::Bold, size::CAPTION, &sg.artist, w);
            g.text(F::Bold, size::CAPTION, &a, x, py0 + 112.0, 0xff8c8c8c, Align::Left);
            hit(Act::Star, x, py0 + 130.0, 190.0, 40.0);
            for k in 0..5 {
                let on = sg.starred;
                star(g, x + 16.0 + k as f32 * 36.0, py0 + 150.0, 14.0, if on { 0xffffc93c } else { 0x55ffffff }, true);
            }
            g.text(F::Med, size::CAPTION, &wd::plays_text(sg.plays), x + w, py0 + 159.0, 0xffcfcfcf, Align::Right);
            let vy = py0 + 220.0;
            g.glyph("speaker", x + 12.0, vy, 24.0, 0xffcfcfcf);
            g.glyph("speaker", x + w - 12.0, vy, 30.0, 0xffcfcfcf);
            let (vl, vw) = (x + 40.0, w - 84.0);
            hit(Act::Volume, x, vy - 22.0, w, 44.0);
            g.pill(vl, vy - 5.0, vw, 10.0, 5.0, 0x40000000);
            let vf = vw * sys.volume() as f32 / 20.0;
            g.vgradient(vl, vy - 4.0, vf.max(8.0), 8.0, 0xff7cc4ff, 0xff1f74d1);
            g.circle(vl + vf, vy, 14.0, 0xff9a9a9a);
            g.circle(vl + vf, vy - 1.0, 12.0, 0xfff2f2f2);
            // control bar
            let by = py0 + top;
            g.rect(px0 + 24.0, by, pw - 48.0, 1.0, color::FILL2);
            let cy = by + (ph - top) / 2.0;
            hit_c(Act::Prev, px0 + 62.0, cy, 30.0);
            hit_c(Act::Toggle, px0 + 126.0, cy, 30.0);
            hit_c(Act::Next, px0 + 190.0, cy, 30.0);
            g.skip(px0 + 62.0, cy, 34.0, 0xffe6e6e6, false);
            if st.playing { g.pause(px0 + 126.0, cy, 36.0, 0xffe6e6e6) } else { g.play(px0 + 129.0, cy, 38.0, 0xffe6e6e6) }
            g.skip(px0 + 190.0, cy, 34.0, 0xffe6e6e6, true);
            g.rect(px0 + 240.0, by + 22.0, 1.0, ph - top - 44.0, color::FILL2);
            let dur = st.duration.max(1.0);
            g.text(F::Med, size::CAPTION, &mmss(st.position.min(dur)), px0 + 270.0, cy + 8.0, 0xffcfcfcf, Align::Left);
            g.text(F::Med, size::CAPTION, &mmss(dur), px0 + pw - 30.0, cy + 8.0, 0xffcfcfcf, Align::Right);
            let (bl, bw) = (px0 + 340.0, pw - 30.0 - 80.0 - 340.0);
            hit(Act::Seek, bl - 8.0, cy - 20.0, bw + 16.0, 40.0);
            g.pill(bl, cy - 6.0, bw, 12.0, 6.0, 0x40000000);
            let bf = (bw * frac(st)).max(12.0);
            g.vgradient(bl + 1.0, cy - 5.0, bf - 2.0, 10.0, 0xff6cc0ff, 0xff1d6fcf);
        }
    }
}

// ======================================================================== controls
// Shared by SaranPod Music and the theme: D-pad focus over the pressable parts of every
// style, and the sheets they open (lyrics, Up Next, the ••• menu).

const B_B: u8 = 0;
const B_A: u8 = 1;
const B_Y: u8 = 2;
const B_X: u8 = 3;
const B_L1: u8 = 4;
const B_R1: u8 = 5;
const B_SELECT: u8 = 6;
const B_START: u8 = 7;
const B_MENU: u8 = 8;

/// What the app should do after a button.
#[derive(PartialEq, Debug)]
pub enum Out {
    Used,
    /// leave Now Playing
    Back,
    /// show audio output settings (theme: Control Centre)
    Route,
    /// switch to the next style
    NextStyle,
    /// open the playing song's album (the ⋯ menu's Go to Album)
    Album,
}

/// A TV or speaker the Play on… sheet lists.
#[derive(Clone)]
struct Dev {
    id: String,
    name: String,
    airplay: bool,
    paired: bool,
}

/// Typing an AirPlay code: four digits, the one being changed, and how it is going
/// ("starting", "ready", "checking", "wrong: …", "ok").
struct Pin {
    dev: Dev,
    digits: [u8; 4],
    at: usize,
    state: std::sync::Arc<std::sync::Mutex<String>>,
}

#[derive(PartialEq, Clone, Copy)]
enum Sheet {
    None,
    Lyrics,
    Queue,
    More,
    Cast,
}

type Lyr = Option<(String, bool, Vec<(i64, String)>)>; // song id, synced, lines

// Lyrics are shared by the Lyrics style and the lyrics sheet.
static LYR: std::sync::Mutex<Lyr> = std::sync::Mutex::new(None);
static LYR_REQ: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static LYR_LOADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the Lyrics style is scrolling: draw every frame
static LYR_ANIM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Lyrics for this song, fetching them in the background the first time.
fn lyrics_for(sg: &crate::ipc::Song) -> Lyr {
    use std::sync::atomic::Ordering::Relaxed;
    let have = LYR.lock().unwrap().clone().filter(|l| l.0 == sg.id);
    if have.is_some() {
        return have;
    }
    let mut req = LYR_REQ.lock().unwrap();
    if *req != sg.id {
        *req = sg.id.clone();
        LYR_LOADING.store(true, Relaxed);
        let sg = sg.clone();
        std::thread::spawn(move || {
            let v = crate::ipc::request_wait(&serde_json::json!({"cmd": "lyrics", "id": sg.id, "artist": sg.artist, "title": sg.title}), 20_000);
            let ok = v.is_some();
            let v = v.unwrap_or_default();
            let lines: Vec<(i64, String)> = v["lines"].as_array().map(|a| a.iter().map(|l| (l[0].as_i64().unwrap_or(-1), l[1].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
            *LYR.lock().unwrap() = Some((sg.id.clone(), v["synced"].as_bool().unwrap_or(false), lines));
            if !ok {
                LYR_REQ.lock().unwrap().clear(); // try again later
            }
            LYR_LOADING.store(false, Relaxed);
        });
    }
    None
}

pub struct NpUi {
    sel: Option<usize>,
    targets: Vec<Target>,
    sheet: Sheet,
    osel: usize,
    queue: Vec<crate::ipc::Song>,
    toast: Option<(String, std::time::Instant)>,
    /// the Play on… sheet: the TVs and speakers found (None while looking)
    devs: std::sync::Arc<std::sync::Mutex<Option<Vec<Dev>>>>,
    /// Pairing with an AirPlay TV: the code it shows, typed in here
    pin: Option<Pin>,
    /// play/pause as last seen (song id, playing)
    last_play: Option<(String, bool)>,
    /// what a press just did: its icon shows over the cover for a moment, then fades away
    flash: Option<(std::time::Instant, Mark)>,
    style: usize, // as last drawn
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Play,
    Pause,
    Next,
    Prev,
    Love(bool),
    Shuffle,
    Repeat(u8), // 0 off, 1 all, 2 this song
    Seek(i32),  // seconds jumped, back or forward (held presses add up)
}

impl Mark {
    /// In the accent colour on a dark round, centred at (cx, cy); k: how much of it shows,
    /// 0 to 1; z: its size (it grows the last bit as it arrives).
    fn draw(self, g: &mut Gfx, cx: f32, cy: f32, k: f32, z: f32) {
        let a = |c: u32, max: f32| ((max * k) as u32) << 24 | (c & color::RGB);
        let (ink, faint) = (a(crate::theme::accent_on_dark(), 255.0), a(color::WHITE, 120.0));
        g.circle(cx, cy, 66.0 * z, a(color::BLACK, 170.0));
        let mut word = |t: &str, y: f32| {
            g.text(F::Bold, size::CAPTION, t, cx, y, ink, Align::Center);
        };
        match self {
            Mark::Play => g.play(cx + 6.0 * z, cy, 60.0 * z, ink),
            Mark::Pause => g.pause(cx, cy, 56.0 * z, ink),
            Mark::Next => g.skip(cx, cy, 62.0 * z, ink, true),
            Mark::Prev => g.skip(cx, cy, 62.0 * z, ink, false),
            Mark::Love(on) => g.love(cx, cy + 3.0, 68.0 * z, if on { ink } else { faint }),
            Mark::Shuffle => g.glyph("shuffle", cx, cy, 60.0 * z, ink),
            Mark::Repeat(m) => {
                if m == 2 {
                    word("1", cy + 9.0);
                }
                repeat(g, cx, cy, 60.0 * z, if m == 0 { faint } else { ink });
            }
            Mark::Seek(d) => {
                word(&format!("{} s", d.abs()), cy + 40.0);
                g.skip(cx, cy - 12.0, 54.0 * z, ink, d > 0);
            }
        }
    }
}

impl Default for NpUi {
    fn default() -> Self {
        Self::new()
    }
}

const MORE: [&str; 7] = ["Favourite", "Go to Album", "Lyrics", "Up Next", "Shuffle Up Next", "Repeat", "Change style"];

impl NpUi {
    pub fn new() -> NpUi {
        NpUi { sel: None, targets: vec![], sheet: Sheet::None, osel: 0, queue: vec![], toast: None, devs: Default::default(), pin: None, last_play: None, flash: None, style: 0 }
    }

    /// Leaving Now Playing: forget the focus and close sheets.
    pub fn reset(&mut self) {
        self.sel = None;
        self.sheet = Sheet::None;
    }

    /// True while something moves on screen (toast / loading lyrics), so the app keeps drawing.
    pub fn busy(&self) -> bool {
        self.flash.is_some() || LYR_LOADING.load(std::sync::atomic::Ordering::Relaxed) || LYR_ANIM.load(std::sync::atomic::Ordering::Relaxed) || self.toast.as_ref().map(|t| t.1.elapsed().as_millis() < 1800).unwrap_or(false) || self.sheet == Sheet::Lyrics || (self.sheet == Sheet::Cast && (self.devs.lock().unwrap().is_none() || self.pin.is_some()))
    }

    fn mark(&mut self, m: Mark) {
        self.flash = Some((std::time::Instant::now(), m));
    }

    fn say(&mut self, s: &str) {
        self.toast = Some((s.to_string(), std::time::Instant::now()));
    }

    pub fn draw(&mut self, g: &mut Gfx, sys: &Sys, style: usize, np: &Np) {
    let _keep = crate::mode::as_is();
        self.targets = draw(g, sys, style, np);
        self.style = style;
        // play / pause changed (from here, earphones or a light button): flash it
        let now_play = np.st.song.as_ref().map(|s| (s.id.clone(), np.st.playing));
        if let (Some((pid, pp)), Some((id, p))) = (&self.last_play, &now_play) {
            if pid == id && pp != p {
                self.flash = Some((std::time::Instant::now(), if *p { Mark::Play } else { Mark::Pause }));
            }
        }
        self.last_play = now_play;
        if let Some((t, m)) = self.flash {
            let s = t.elapsed().as_secs_f32();
            let k = if s < 0.12 { s / 0.12 } else if s < 0.9 { 1.0 } else { (1.0 - (s - 0.9) / 0.4).max(0.0) };
            if k <= 0.0 {
                self.flash = None;
            } else {
                // over the cover in Saran style, else the middle of the screen
                let (cx, cy) = if style == SARAN { (211.0, 287.0) } else { (W as f32 / 2.0, H as f32 / 2.0) };
                m.draw(g, cx, cy, k, 0.86 + 0.14 * (s / 0.12).min(1.0));
            }
        }
        if let Some(i) = self.sel {
            if i >= self.targets.len() {
                self.sel = None;
            }
        }
        if self.sheet == Sheet::None {
            if let Some(t) = self.sel.and_then(|i| self.targets.get(i)).copied() {
                g.focus(t.x, t.y, t.w, t.h, (t.h / 2.0).min(26.0));
            }
        }
        match self.sheet {
            Sheet::None => {}
            Sheet::Lyrics => self.draw_lyrics(g, np),
            Sheet::Queue => self.draw_queue(g, np),
            Sheet::More => self.draw_more(g, np),
            Sheet::Cast => self.draw_cast(g, sys, np),
        }
        if let Some((t, at)) = self.toast.clone() {
            if at.elapsed().as_millis() < 1800 {
                wd::toast(g, &t);
            } else {
                self.toast = None;
            }
        }
    }

    pub fn hat(&mut self, dx: i32, dy: i32, sys: &Sys, st: &State) {
        if let Some(p) = self.pin.as_mut() {
            // up and down change the digit, left and right move between them
            if dy != 0 {
                p.digits[p.at] = ((p.digits[p.at] as i32 - dy).rem_euclid(10)) as u8;
            }
            if dx != 0 {
                p.at = (p.at as i32 + dx).clamp(0, 3) as usize;
            }
            return;
        }
        if self.sheet != Sheet::None {
            let n = match self.sheet {
                Sheet::Queue => self.queue.len(),
                Sheet::More => MORE.len(),
                Sheet::Cast => 1 + self.devs.lock().unwrap().as_ref().map(|v| v.len()).unwrap_or(0),
                _ => self.lyr_lines(),
            };
            if dy != 0 && n > 0 {
                self.osel = (self.osel as i32 + dy).clamp(0, n as i32 - 1) as usize;
            }
            if self.sheet == Sheet::Lyrics && dx != 0 {
                crate::ipc::request(&serde_json::json!({"cmd": "seek_by", "d": dx as f32 * 10.0}));
            }
            return;
        }
        let Some(i) = self.sel else {
            // first press: focus play/pause (or whatever is nearest the bottom middle)
            self.sel = self.targets.iter().position(|t| t.act == Act::Toggle).or_else(|| {
                self.targets.iter().enumerate().min_by_key(|(_, t)| ((t.x + t.w / 2.0 - W as f32 / 2.0).abs() + (H as f32 - t.y) * 0.5) as i32).map(|(k, _)| k)
            });
            return;
        };
        let cur = self.targets[i];
        if dx != 0 && dy == 0 {
            match cur.act {
                Act::Volume => {
                    sys.set_volume(sys.volume() + dx);
                    return;
                }
                Act::Seek => {
                    let _ = st;
                    crate::ipc::request(&serde_json::json!({"cmd": "seek_by", "d": dx as f32 * 10.0}));
                    // the same way again while it still shows: 10, 20, 30 s
                    let so_far = match self.flash {
                        Some((_, Mark::Seek(s))) if s.signum() == dx.signum() => s,
                        _ => 0,
                    };
                    self.mark(Mark::Seek(so_far + 10 * dx.signum()));
                    return;
                }
                _ => {}
            }
        }
        // geometric move: nearest target in that direction, preferring ones in line
        let (cx, cy) = (cur.x + cur.w / 2.0, cur.y + cur.h / 2.0);
        let mut best: Option<(f32, usize)> = None;
        for (k, t) in self.targets.iter().enumerate() {
            if k == i {
                continue;
            }
            let (tx, ty) = (t.x + t.w / 2.0, t.y + t.h / 2.0);
            let (along, across) = if dx != 0 { ((tx - cx) * dx as f32, (ty - cy).abs()) } else { ((ty - cy) * dy as f32, (tx - cx).abs()) };
            if along <= 4.0 {
                continue;
            }
            let overlap = if dx != 0 { t.y < cur.y + cur.h && cur.y < t.y + t.h } else { t.x < cur.x + cur.w && cur.x < t.x + t.w };
            let score = along + across * if overlap { 0.3 } else { 2.0 };
            if best.map(|b| score < b.0).unwrap_or(true) {
                best = Some((score, k));
            }
        }
        if let Some((_, k)) = best {
            self.sel = Some(k);
        }
    }

    pub fn button(&mut self, b: u8, sys: &Sys, st: &State) -> Out {
        if let Some(p) = self.pin.as_mut() {
            match b {
                B_B | B_MENU => self.pin = None,
                B_A => {
                    let now = p.state.lock().unwrap().clone();
                    if now == "ready" || now.starts_with("wrong") {
                        // a wrong code ends that try: the TV shows a new one
                        let again = now.starts_with("wrong");
                        *p.state.lock().unwrap() = if again { "starting".into() } else { "checking".into() };
                        let (state, id) = (p.state.clone(), p.dev.id.clone());
                        let pin: String = p.digits.iter().map(|d| char::from(b'0' + d)).collect();
                        if again {
                            p.digits = [0; 4];
                            p.at = 0;
                        }
                        std::thread::spawn(move || {
                            if again {
                                pin_start(&id, &state);
                                return;
                            }
                            let v = crate::ipc::request_wait(&serde_json::json!({"cmd": "air_pair_finish", "pin": pin}), 12_000);
                            let ok = v.as_ref().is_some_and(|v| v["ok"].as_bool() == Some(true));
                            if ok {
                                crate::ipc::request_wait(&serde_json::json!({"cmd": "cast_to", "id": id}), 12_000);
                            }
                            *state.lock().unwrap() = if ok { "ok".into() } else { "wrong: That code didn't work".into() };
                        });
                    }
                }
                _ => {}
            }
            return Out::Used;
        }
        if self.sheet != Sheet::None {
            match b {
                B_B | B_MENU => self.sheet = Sheet::None,
                B_A => match self.sheet {
                    Sheet::Queue => {
                        if self.osel < self.queue.len() {
                            crate::ipc::request(&serde_json::json!({"cmd": "jump", "index": self.osel}));
                            self.sheet = Sheet::None;
                        }
                    }
                    Sheet::Cast => {
                        let dev = if self.osel == 0 { None } else { self.devs.lock().unwrap().as_ref().and_then(|v| v.get(self.osel - 1).cloned()) };
                        if let Some(d) = dev.as_ref().filter(|d| d.airplay && !d.paired) {
                            // first time with this TV: it shows a code to type in
                            let state = std::sync::Arc::new(std::sync::Mutex::new("starting".to_string()));
                            let (s2, id) = (state.clone(), d.id.clone());
                            std::thread::spawn(move || pin_start(&id, &s2));
                            self.pin = Some(Pin { dev: d.clone(), digits: [0; 4], at: 0, state });
                            return Out::Used;
                        }
                        let (id, name) = match &dev {
                            Some(d) => (d.id.clone(), d.name.clone()),
                            None => ("brick".to_string(), "this Brick".to_string()),
                        };
                        if dev.is_some() || !st.route.is_empty() {
                            let id = id.clone();
                            // (AirPlay takes a moment to set up: don't hold the screen)
                            std::thread::spawn(move || {
                                crate::ipc::request_wait(&serde_json::json!({"cmd": "cast_to", "id": id}), 12_000);
                            });
                            self.say(&format!("Playing on {name}"));
                        }
                        self.sheet = Sheet::None;
                    }
                    Sheet::More => {
                        self.sheet = Sheet::None;
                        return match self.osel {
                            0 => self.act(Act::Star, sys, st),
                            1 => Out::Album,
                            2 => self.act(Act::Lyrics, sys, st),
                            3 => self.act(Act::Queue, sys, st),
                            4 => self.act(Act::Shuffle, sys, st),
                            5 => self.act(Act::Repeat, sys, st),
                            _ => Out::NextStyle,
                        };
                    }
                    _ => {
                        crate::ipc::send("toggle");
                    }
                },
                B_START => {
                    crate::ipc::send("toggle");
                }
                _ => {}
            }
            return Out::Used;
        }
        match b {
            B_A => {
                let a = self.sel.and_then(|i| self.targets.get(i)).map(|t| t.act).unwrap_or(Act::Toggle);
                self.act(a, sys, st)
            }
            B_B => {
                if self.sel.is_some() {
                    self.sel = None;
                    Out::Used
                } else {
                    Out::Back
                }
            }
            B_MENU => Out::Back,
            B_START => self.act(Act::Toggle, sys, st),
            B_L1 => self.act(Act::Prev, sys, st),
            B_R1 => self.act(Act::Next, sys, st),
            B_Y => self.act(Act::Star, sys, st),
            B_X => self.act(Act::More, sys, st),
            B_SELECT => Out::NextStyle,
            _ => Out::Used,
        }
    }

    fn act(&mut self, a: Act, sys: &Sys, st: &State) -> Out {
        match a {
            Act::Prev => {
                crate::ipc::send("prev");
                self.mark(Mark::Prev);
            }
            Act::Next => {
                crate::ipc::send("next");
                self.mark(Mark::Next);
            }
            Act::Toggle => {
                crate::ipc::send("toggle");
            }
            Act::Star => {
                let on = !st.song.as_ref().map(|s| s.starred).unwrap_or(false);
                crate::ipc::send("star");
                self.mark(Mark::Love(on));
                if self.style != SARAN {
                    self.say(if on { "Added to Favourites" } else { "Removed from Favourites" });
                }
            }
            Act::Shuffle => {
                crate::ipc::send("shuffle_rest");
                self.mark(Mark::Shuffle);
                self.say("Up Next shuffled");
            }
            Act::Repeat => {
                crate::ipc::send("repeat");
                self.mark(Mark::Repeat(((st.repeat as usize + 1) % 3) as u8));
                self.say(["Repeat all", "Repeat this song", "Repeat off"][st.repeat as usize % 3]);
            }
            Act::Volume => self.say(&format!("Volume {}", sys.volume())),
            Act::Seek => {
                crate::ipc::send("toggle");
            }
            Act::Route => {
                // Play on…: this Brick, or a TV or speaker on the Wi-Fi (looked for now)
                self.sheet = Sheet::Cast;
                self.osel = 0;
                *self.devs.lock().unwrap() = None;
                let devs = self.devs.clone();
                std::thread::spawn(move || {
                    let v = crate::ipc::request_wait(&serde_json::json!({"cmd": "cast_scan"}), 10_000);
                    let list = v
                        .as_ref()
                        .and_then(|v| v["devices"].as_array())
                        .map(|a| {
                            a.iter()
                                .map(|d| Dev {
                                    id: d["id"].as_str().unwrap_or("").to_string(),
                                    name: d["name"].as_str().unwrap_or("TV").to_string(),
                                    airplay: d["kind"].as_str() == Some("airplay"),
                                    paired: d["paired"].as_bool().unwrap_or(true),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    *devs.lock().unwrap() = Some(list);
                });
            }
            Act::More => {
                self.sheet = Sheet::More;
                self.osel = 0;
            }
            Act::Queue => {
                let v = crate::ipc::request(&serde_json::json!({"cmd": "queue"}));
                self.queue = v.as_ref().and_then(|v| v["songs"].as_array()).map(|a| a.iter().map(crate::ipc::Song::from_json).collect()).unwrap_or_default();
                let idx = v.as_ref().and_then(|v| v["index"].as_u64()).unwrap_or(0) as usize;
                self.osel = (idx + 1).min(self.queue.len().saturating_sub(1));
                self.sheet = Sheet::Queue;
            }
            Act::Lyrics => {
                self.sheet = Sheet::Lyrics;
                self.osel = 0;
                if let Some(sg) = &st.song {
                    lyrics_for(sg);
                }
            }
        }
        Out::Used
    }

    fn lyr_lines(&self) -> usize {
        LYR.lock().unwrap().as_ref().map(|l| l.2.len()).unwrap_or(0)
    }

    fn sheet_bg(g: &mut Gfx, np: &Np, title: &str, sub: &str) {
        let behind = gfx::backdrop(&g.px);
        g.blit(&behind);
        g.rect(0.0, 0.0, W as f32, H as f32, 0x59000000);
        if let Some(a) = np.art {
            g.image(a, 48.0, 40.0, 72.0, 72.0, 12.0, 1.0);
        }
        let t = g.fit(F::Bold, size::BODY, title, W as f32 - 300.0);
        g.text(F::Bold, size::BODY, &t, 140.0, 70.0, color::WHITE, Align::Left);
        let s = g.fit(F::Med, size::CAPTION, sub, W as f32 - 300.0);
        g.text(F::Med, size::CAPTION, &s, 140.0, 102.0, color::TEXT2, Align::Left);
    }

    fn draw_lyrics(&mut self, g: &mut Gfx, np: &Np) {
        let st = np.st;
        let (title, artist) = st.song.as_ref().map(|s| (s.title.clone(), s.artist.clone())).unwrap_or_default();
        Self::sheet_bg(g, np, &title, &artist);
        let lyr = st.song.as_ref().and_then(lyrics_for);
        let (wf, hf) = (W as f32, H as f32);
        match lyr {
            None => {
                g.text(F::Semi, size::BODY, "Loading lyrics…", wf / 2.0, hf / 2.0, color::TEXT2, Align::Center);
            }
            Some((_, _, lines)) if lines.is_empty() => {
                g.text(F::Bold, size::HEADLINE, "No lyrics for this song", wf / 2.0, hf / 2.0 - 10.0, color::WHITE, Align::Center);
                g.text(F::Med, size::CAPTION, "Add an .lrc file next to it on the server", wf / 2.0, hf / 2.0 + 30.0, color::TEXT2, Align::Center);
            }
            Some((_, synced, lines)) => {
                let cur = if synced {
                    let ms = (st.position * 1000.0) as i64;
                    lines.iter().rposition(|l| l.0 >= 0 && l.0 <= ms).unwrap_or(0)
                } else {
                    self.osel.min(lines.len() - 1)
                };
                // current line sits a third of the way down; the rest flow around it
                let mut y = 330.0;
                for (k, (_, text)) in lines.iter().enumerate().skip(cur) {
                    let on = k == cur && synced;
                    let rows = wd::wrap(g, F::Bold, size::TITLE3, if text.is_empty() { "♪" } else { text }, wf - 140.0, 3);
                    for r in &rows {
                        g.text(F::Bold, size::TITLE3, r, 70.0, y, if on { color::WHITE } else { 0x66ffffff }, Align::Left);
                        y += 48.0;
                    }
                    y += 14.0;
                    if y > hf - 60.0 {
                        break;
                    }
                }
                let mut y = 330.0 - 62.0;
                for (_, text) in lines[..cur].iter().rev() {
                    let r = g.fit(F::Bold, size::TITLE3, if text.is_empty() { "♪" } else { text }, wf - 140.0);
                    if y < 160.0 {
                        break;
                    }
                    g.text(F::Bold, size::TITLE3, &r, 70.0, y, 0x40ffffff, Align::Left);
                    y -= 62.0;
                }
            }
        }
        wd::hints(g, &[("←→", "Seek")], &[("B", "Close")]);
    }

    fn draw_queue(&mut self, g: &mut Gfx, np: &Np) {
        let st = np.st;
        Self::sheet_bg(g, np, "Up Next", &format!("{} songs", self.queue.len()));
        let row = 78.0;
        let top = 136.0;
        let vis = ((H as f32 - top - 70.0) / row) as usize;
        let start = self.osel.saturating_sub(vis / 2).min(self.queue.len().saturating_sub(vis));
        let right = W as f32 - 64.0;
        for (k, sg) in self.queue.iter().enumerate().skip(start).take(vis) {
            let y = top + (k - start) as f32 * row;
            if k == self.osel {
                g.pill(40.0, y, W as f32 - 80.0, row - 6.0, 22.0, color::FILL);
            }
            let playing = k == st.index;
            let ink = crate::theme::accent_on_dark();
            if playing {
                g.play(92.0, y + 36.0, 22.0, ink);
            } else {
                g.text(F::Semi, size::CAPTION, &format!("{}", k + 1), 90.0, y + 45.0, 0x80ffffff, Align::Center);
            }
            let tw = right - 130.0 - wd::song_marks(g, sg.starred, false, sg.plays, right, y + 36.0) - 16.0;
            let t = g.fit(F::Semi, size::CAPTION, &sg.title, tw);
            g.text(F::Semi, size::CAPTION, &t, 130.0, y + 32.0, if playing { ink } else { color::WHITE }, Align::Left);
            let a = g.fit(F::Med, size::CAPTION, &sg.artist, tw);
            g.text(F::Med, size::CAPTION, &a, 130.0, y + 61.0, color::TEXT2, Align::Left);
        }
        wd::hints(g, &[("A", "Play")], &[("B", "Close")]);
    }

    /// Play on…: this Brick first, then the TVs and speakers found, a tick on the one playing.
    fn draw_cast(&mut self, g: &mut Gfx, sys: &Sys, np: &Np) {
        let behind = gfx::backdrop(&g.px);
        g.blit(&behind);
        g.rect(0.0, 0.0, W as f32, H as f32, 0x40000000);
        let devs = self.devs.lock().unwrap().clone();
        let mut rows: Vec<(String, String, &str, bool)> = vec![]; // name, under it, glyph, playing here
        let (_, out) = sys.audio_out();
        rows.push(("This Brick".into(), out, sys.audio_icon(), np.st.route.is_empty()));
        if self.pin.is_some() {
            return self.draw_pin(g, np);
        }
        for d in devs.iter().flatten() {
            let sub = match (d.airplay, d.paired) {
                (true, true) => "AirPlay",
                (true, false) => "AirPlay · enter the TV's code once",
                _ => "Direct · plays from your music server",
            };
            rows.push((d.name.clone(), sub.into(), if d.airplay { "airplay" } else { "tv" }, np.st.route == d.name && np.st.route_air == d.airplay));
        }
        // as wide as its longest line needs (within the screen), rows with room between lines
        const SUB: &str = "AirScreen, smart TVs and speakers on your Wi-Fi";
        const HELP: &str = "Open AirScreen or the TV's DLNA / casting app";
        let longest = [SUB, HELP].iter().map(|t| g.fonts.width(F::Med, size::CAPTION, t)).fold(0.0f32, f32::max);
        let w = (longest + 60.0).clamp(540.0, W as f32 - 96.0);
        let row = 84.0f32;
        let extra = if devs.as_ref().is_none_or(|v| v.is_empty()) { 84.0 } else { 0.0 };
        let h = 104.0 + row * rows.len() as f32 + extra + 18.0;
        let (x, y) = (W as f32 / 2.0 - w / 2.0, (H as f32 / 2.0 - h / 2.0).max(20.0));
        g.shadow(x, y, w, h, 36.0, 2.5);
        g.glass(x, y, w, h, 36.0);
        g.pill(x, y, w, h, 36.0, 0x40000000);
        g.text(F::Bold, size::BODY, "Play on", x + 30.0, y + 54.0, color::WHITE, Align::Left);
        g.text(F::Med, size::CAPTION, SUB, x + 30.0, y + 86.0, color::TEXT2, Align::Left);
        for (k, (name, sub, gl, on)) in rows.iter().enumerate() {
            let ry = y + 104.0 + k as f32 * row;
            if k == self.osel {
                g.pill(x + 12.0, ry, w - 24.0, row - 6.0, 22.0, color::FILL);
            }
            g.circle(x + 54.0, ry + row / 2.0 - 3.0, 24.0, if *on { np.accent | color::BLACK } else { color::FILL });
            g.glyph(gl, x + 54.0, ry + row / 2.0 - 3.0, 24.0, color::WHITE);
            let t = g.fit(F::Semi, size::CAPTION, name, w - 180.0);
            g.text(F::Semi, size::CAPTION, &t, x + 96.0, ry + 36.0, color::WHITE, Align::Left);
            let s = g.fit(F::Med, size::CAPTION, sub, w - 180.0);
            g.text(F::Med, size::CAPTION, &s, x + 96.0, ry + 66.0, color::TEXT2, Align::Left);
            if *on {
                g.glyph("check", x + w - 44.0, ry + row / 2.0 - 3.0, 26.0, color::WHITE);
            }
        }
        let fy = y + 104.0 + row * rows.len() as f32;
        match &devs {
            None => {
                let dots = ".".repeat((std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() / 400).unwrap_or(0) % 4) as usize);
                g.text(F::Med, size::CAPTION, &format!("Looking for TVs and speakers{dots}"), x + 30.0, fy + 40.0, 0xb3ffffff, Align::Left);
            }
            Some(v) if v.is_empty() => {
                g.text(F::Semi, size::CAPTION, "No TVs or speakers found", x + 30.0, fy + 36.0, color::GLYPH_DIM, Align::Left);
                g.text(F::Med, size::CAPTION, HELP, x + 30.0, fy + 68.0, color::TEXT2, Align::Left);
            }
            _ => {}
        }
        wd::hints(g, &[("A", "Choose")], &[("B", "Close")]);
    }

    /// AirPlay Code: four boxes, like the iPhone's.
    fn draw_pin(&mut self, g: &mut Gfx, np: &Np) {
        let Some(p) = self.pin.as_ref() else { return };
        let state = p.state.lock().unwrap().clone();
        if state == "ok" {
            let name = p.dev.name.clone();
            self.pin = None;
            self.sheet = Sheet::None;
            self.say(&format!("Playing on {name}"));
            return;
        }
        let (w, h) = (540.0f32, 330.0f32);
        let (x, y) = (W as f32 / 2.0 - w / 2.0, H as f32 / 2.0 - h / 2.0);
        g.shadow(x, y, w, h, 36.0, 2.5);
        g.glass(x, y, w, h, 36.0);
        g.pill(x, y, w, h, 36.0, 0x40000000);
        g.glyph("airplay", W as f32 / 2.0, y + 50.0, 40.0, color::WHITE);
        g.text(F::Bold, size::BODY, "AirPlay Code", W as f32 / 2.0, y + 108.0, color::WHITE, Align::Center);
        let sub = match state.as_str() {
            "starting" => "Asking the TV for a code…".to_string(),
            "checking" => "Checking…".to_string(),
            s if s.starts_with("wrong") => format!("{} · A for a new code", s.trim_start_matches("wrong: ")),
            _ => format!("Enter the code shown on {}", p.dev.name),
        };
        let sub = g.fit(F::Med, size::CAPTION, &sub, w - 60.0);
        g.text(F::Med, size::CAPTION, &sub, W as f32 / 2.0, y + 140.0, if state.starts_with("wrong") { 0xffff6b6b } else { color::TEXT2 }, Align::Center);
        let (bw, gap) = (78.0f32, 18.0f32);
        let bx = W as f32 / 2.0 - (bw * 4.0 + gap * 3.0) / 2.0;
        let ready = state == "ready";
        for (i, d) in p.digits.iter().enumerate() {
            let cx = bx + i as f32 * (bw + gap);
            let on = ready && i == p.at;
            g.pill(cx, y + 170.0, bw, 96.0, 20.0, if on { 0x40ffffff } else { 0x1fffffff });
            if on {
                g.pill(cx + bw / 2.0 - 14.0, y + 254.0, 28.0, 4.0, 2.0, np.accent | color::BLACK);
            }
            g.text(F::Bold, size::TITLE2, &d.to_string(), cx + bw / 2.0, y + 234.0, if ready { color::WHITE } else { 0x66ffffff }, Align::Center);
        }
        wd::hints(g, &[("A", "Done"), ("↕", "Digit")], &[("B", "Cancel")]);
    }

    fn draw_more(&mut self, g: &mut Gfx, np: &Np) {
        let st = np.st;
        let (title, artist) = st.song.as_ref().map(|s| (s.title.clone(), s.artist.clone())).unwrap_or_default();
        let behind = gfx::backdrop(&g.px);
        g.blit(&behind);
        g.rect(0.0, 0.0, W as f32, H as f32, 0x40000000);
        let (w, row) = (480.0f32, 62.0f32);
        let h = 110.0 + row * MORE.len() as f32 + 16.0;
        let (x, y) = (W as f32 / 2.0 - w / 2.0, H as f32 / 2.0 - h / 2.0);
        g.shadow(x, y, w, h, 36.0, 2.5);
        g.glass(x, y, w, h, 36.0);
        g.pill(x, y, w, h, 36.0, 0x40000000);
        if let Some(a) = np.art {
            g.image(a, x + 24.0, y + 22.0, 66.0, 66.0, 12.0, 1.0);
        }
        let t = g.fit(F::Bold, size::CAPTION, &title, w - 140.0);
        g.text(F::Bold, size::CAPTION, &t, x + 108.0, y + 52.0, color::WHITE, Align::Left);
        let plays = wd::plays_text(st.song.as_ref().map_or(0, |s| s.plays));
        let pw = g.text(F::Med, size::CAPTION, &plays, x + w - 32.0, y + 80.0, color::TEXT2, Align::Right);
        let a = g.fit(F::Med, size::CAPTION, &artist, w - 140.0 - if plays.is_empty() { 0.0 } else { pw + 14.0 });
        g.text(F::Med, size::CAPTION, &a, x + 108.0, y + 80.0, color::TEXT2, Align::Left);
        let starred = st.song.as_ref().map(|s| s.starred).unwrap_or(false);
        for (k, label) in MORE.iter().enumerate() {
            let ry = y + 110.0 + k as f32 * row;
            if k == self.osel {
                g.pill(x + 12.0, ry, w - 24.0, row - 4.0, 18.0, color::FILL);
            }
            let text = match k {
                0 if starred => "Remove from Favourites".to_string(),
                0 => "Add to Favourites".to_string(),
                5 => format!("Repeat: {}", ["Off", "All", "This song"][st.repeat as usize % 3]),
                _ => label.to_string(),
            };
            g.text(F::Semi, size::CAPTION, &text, x + 36.0, ry + 38.0, color::WHITE, Align::Left);
            let gl = ["heart", "album", "now", "playlist", "shuffle", "", "palette"].get(k).copied().unwrap_or("");
            if k == 5 {
                repeat(g, x + w - 48.0, ry + 29.0, 28.0, 0xccffffff);
            } else if k == 0 {
                g.love(x + w - 48.0, ry + 29.0, 24.0, if starred { love_ink(true) } else { 0xccffffff });
            } else {
                g.glyph(gl, x + w - 48.0, ry + 29.0, 28.0, 0xccffffff);
            }
        }
        wd::hints(g, &[("A", "Choose")], &[("B", "Close")]);
    }
}

/// For the PC preview only: Up Next, for the Queue style and its sheet.
#[doc(hidden)]
pub fn preview_queue(st: &State, songs: Vec<crate::ipc::Song>) {
    QUEUE.with(|q| *q.borrow_mut() = (st.serial, st.index, songs));
}

impl NpUi {
    /// For the PC preview only: open the Up Next (true) or ••• sheet.
    #[doc(hidden)]
    pub fn preview_sheet(&mut self, songs: Option<Vec<crate::ipc::Song>>) {
        self.sheet = if songs.is_some() { Sheet::Queue } else { Sheet::More };
        self.osel = 3;
        self.queue = songs.unwrap_or_default();
    }
}

/// For the PC preview only: pretend these lyrics came from the server.
#[doc(hidden)]
pub fn preview_lyrics(id: &str, lines: Vec<(i64, String)>) {
    *LYR_REQ.lock().unwrap() = id.to_string();
    *LYR.lock().unwrap() = Some((id.to_string(), true, lines));
}

/// Ask the TV to show its AirPlay code.
fn pin_start(id: &str, state: &std::sync::Mutex<String>) {
    let v = crate::ipc::request_wait(&serde_json::json!({"cmd": "air_pair_start", "id": id}), 12_000);
    *state.lock().unwrap() = match v {
        Some(v) if v["ok"].as_bool() == Some(true) => "ready".into(),
        Some(v) => format!("wrong: {}", v["error"].as_str().unwrap_or("The TV didn't answer")),
        None => "wrong: The TV didn't answer".into(),
    };
}
