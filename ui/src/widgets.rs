//! Shared SaranPod widgets: status bar, list card, headers, button hints, toast.
use crate::design::{self, size};
use crate::design::color;
use crate::gfx::{Align, F, Gfx, H, W};
use crate::sys::Sys;
use tiny_skia::Pixmap;

pub const ROWS: usize = 7;
pub const EDGE: f32 = 32.0;
pub const RADIUS: f32 = 40.0;
pub const FG: u32 = color::WHITE;
pub const DIM: u32 = color::TEXT2;

#[derive(Clone)]
pub enum Icon {
    None,
    Glyph(&'static str),     // accent coloured
    Dim(&'static str),       // grey
    Image(std::sync::Arc<Pixmap>, f32), // image (shared) + corner radius
    Placeholder(&'static str, f32),
    Letter(String),
    Playing,
}

#[derive(Clone)]
pub struct Row {
    pub icon: Icon,
    pub title: String,
    pub sub: String,
    pub chevron: bool,
    pub heart: bool,
}

impl Row {
    pub fn new(icon: Icon, title: impl Into<String>) -> Row {
        Row { icon, title: title.into(), sub: String::new(), chevron: false, heart: false }
    }
    pub fn sub(mut self, s: impl Into<String>) -> Row {
        self.sub = s.into();
        self
    }
    pub fn chevron(mut self, on: bool) -> Row {
        self.chevron = on;
        self
    }
    pub fn heart(mut self, on: bool) -> Row {
        self.heart = on;
        self
    }
}

/// Selection + smooth scroll of a list.
#[derive(Clone, Default)]
pub struct ListState {
    pub sel: usize,
    pub scroll: f32, // < 0 = not placed yet
    pub pair: bool,  // first two rows are Play / Shuffle side by side
}

impl ListState {
    pub fn new() -> ListState {
        ListState { sel: 0, scroll: -1.0, pair: false }
    }
    fn vrow(&self, i: usize) -> usize {
        if self.pair { i.saturating_sub(1) } else { i }
    }
    fn vrows(&self, n: usize) -> usize {
        if self.pair { n.saturating_sub(1) } else { n }
    }
    pub fn target(&self, n: usize) -> f32 {
        (self.vrow(self.sel) as f32 - (ROWS / 2) as f32).clamp(0.0, (self.vrows(n) as f32 - ROWS as f32).max(0.0))
    }
    pub fn animating(&self, n: usize) -> bool {
        self.scroll >= 0.0 && (self.scroll - self.target(n)).abs() > 0.01
    }
    /// d = ±1 (row, wraps) or ±ROWS (page, clamps).
    pub fn step(&mut self, n: usize, d: i32) {
        if n == 0 {
            return;
        }
        let n = n as i32;
        let mut s = self.sel as i32;
        if d.abs() == 1 {
            let step = if self.pair && d == 1 && s <= 1 { 2 - s } else if self.pair && d == -1 && s == 2 { -2 } else { d };
            s = (s + step).rem_euclid(n);
        } else {
            s = (s + d).clamp(0, n - 1);
        }
        self.sel = s as usize;
    }
    /// Left / right between Play and Shuffle.
    pub fn side(&mut self, d: i32) -> bool {
        if self.pair && self.sel <= 1 {
            self.sel = if d > 0 { 1 } else { 0 };
            return true;
        }
        false
    }
}

pub fn status(g: &mut Gfx, sys: &Sys, x0: f32, x1: f32) {
    status_bar(g, sys, x0, x1, true)
}

/// The status bar; `time` false leaves the clock out (Home shows a big one instead).
pub fn status_bar(g: &mut Gfx, sys: &Sys, x0: f32, x1: f32, time: bool) {
    status_bar_with(g, sys, x0, x1, time, true)
}

/// The status bar without the headphones pill in the middle (something else is there).
pub fn status_side(g: &mut Gfx, sys: &Sys, x0: f32, x1: f32) {
    status_bar_with(g, sys, x0, x1, true, false)
}

fn status_bar_with(g: &mut Gfx, sys: &Sys, x0: f32, x1: f32, time: bool, pill: bool) {
    let _keep = crate::mode::as_is();
    // iOS status bar: semibold time on the left; Wi-Fi + battery (with % inside) on the right
    // black over a bright background, white otherwise (each side looks at what is behind it)
    let pick = |dark| if dark { color::BLACK } else { color::WHITE };
    let left = pick(g.wants_dark(x0, 26.0, 100.0, 36.0));
    let ink = pick(g.wants_dark(x1 - 150.0, 26.0, 150.0, 36.0));
    let w = if time { g.text(F::Semi, size::BODY, &crate::clock_line(), x0, 54.0, left, Align::Left) } else { 0.0 };
    // like iOS: headphones / Bluetooth icon next to the time
    let (kind, name) = sys.audio_out();
    let (pct, chg) = sys.battery();
    // the battery with its percentage inside, Wi-Fi beside it (no ring: the user's choice)
    let bx = x1 - 56.0;
    g.battery(bx, 44.0, pct, chg, ink);
    g.wifi(bx - 30.0, 44.0, sys.wifi(), ink);
    // Bluetooth on: its symbol next to Wi-Fi
    let mut right = bx - 30.0 - 22.0;
    if saranpod_hw::load().bluetooth {
        g.glyph("bluetooth", right - 8.0, 44.0, 24.0, ink);
        right -= 34.0;
    }
    // the headphones in use: a pill in the middle with the icon and name
    if pill && (kind == "headphones" || kind == "bluetooth") {
        let edge = (x0 + w + 16.0).max(W as f32 - right + 16.0); // clear of the time and the icons
        let max = (W as f32 - 2.0 * edge).max(120.0);
        let t = g.fit(F::Med, size::CAPTION, &name, max - 58.0);
        let pw = g.fonts.width(F::Med, size::CAPTION, &t) + 58.0;
        let px = W as f32 / 2.0 - pw / 2.0;
        g.pill(px, 25.0, pw, 38.0, 19.0, 0x40000000);
        g.glyph(sys.audio_icon(), px + 22.0, 44.0, 22.0, FG);
        g.text(F::Med, size::CAPTION, &t, px + 40.0, 53.0, FG, Align::Left);
    }
}

/// Big title + red breadcrumb, with an optional small cover.
pub fn header(g: &mut Gfx, title: &str, crumb: &str, back: bool, accent: u32, cover: Option<&Pixmap>, count: Option<usize>) {
    let mut hx = 48.0;
    if let Some(img) = cover {
        g.image(img, hx, 72.0, 86.0, 86.0, 14.0, 1.0);
        hx += 106.0;
    }
    let t = g.fit(F::Bold, size::TITLE1, title, W as f32 - 48.0 - hx);
    g.glass_text(F::Bold, size::TITLE1, &t, hx, 126.0, color::WHITE, Align::Left);
    let c = g.fit(F::Semi, size::CAPTION, crumb, 600.0);
    let w = g.text(if back { F::Semi } else { F::Med }, size::CAPTION, &c, hx, 157.0, if back { accent } else { DIM }, Align::Left);
    if let Some(n) = count {
        g.text(F::Med, size::CAPTION, &format!("   ·   {n} item{}", if n == 1 { "" } else { "s" }), hx + w, 156.0, DIM, Align::Left);
    }
}

/// Album / playlist page: big cover and title on the left. Returns the list card rect.
pub fn collection_panel(g: &mut Gfx, title: &str, back: &str, accent: u32, cover: Option<&Pixmap>, placeholder: &str, count: usize) -> (f32, f32, f32, f32) {
    let (lx, lw, cs) = (EDGE, 330.0f32, 290.0f32);
    let (cx, cy) = (lx + (lw - cs) / 2.0, 84.0);
    g.shadow(cx, cy, cs, cs, 18.0, 1.6);
    match cover {
        Some(img) => g.image(img, cx, cy, cs, cs, 18.0, 1.0),
        None => {
            g.pill(cx, cy, cs, cs, 18.0, color::FILL2);
            g.glyph(placeholder, cx + cs / 2.0, cy + cs / 2.0, 90.0, DIM);
        }
    }
    let tx = lx + lw / 2.0;
    let t = g.fit(F::Bold, size::HEADLINE, title, lw);
    g.text(F::Bold, size::HEADLINE, &t, tx, cy + cs + 46.0, FG, Align::Center);
    let b = g.fit(F::Semi, size::CAPTION, back, lw);
    g.text(F::Semi, size::CAPTION, &b, tx, cy + cs + 80.0, accent, Align::Center);
    g.text(F::Med, size::CAPTION, &format!("{count} song{}", if count == 1 { "" } else { "s" }), tx, cy + cs + 110.0, DIM, Align::Center);
    let top = 92.0;
    (lx + lw + 20.0, top - 8.0, W as f32 - EDGE - (lx + lw + 20.0), ROWS as f32 * 78.0 + 16.0)
}

pub fn card_rect() -> (f32, f32, f32, f32) {
    // ends where the side rail begins: every list screen has the rail now
    (EDGE, 172.0 - 8.0, RAIL_EDGE - EDGE, ROWS as f32 * 68.0 + 16.0)
}

/// The glass list. `rows` may start with two Play/Shuffle entries when st.pair.
pub fn list(g: &mut Gfx, accent: u32, rows: &[Row], st: &mut ListState, card: (f32, f32, f32, f32), empty: &str) {
    let (cx0, cy0, cw, ch) = card;
    let row_h = (ch - 16.0) / ROWS as f32;
    let top = cy0 + 8.0;
    g.glass(cx0, cy0, cw, ch, RADIUS);
    let n = rows.len();
    if n == 0 {
        let m = g.fit(F::Semi, size::BODY, empty, cw - 80.0);
        g.text(F::Semi, size::BODY, &m, cx0 + cw / 2.0, cy0 + ch / 2.0 + 10.0, DIM, Align::Center);
        return;
    }
    st.sel = st.sel.min(n - 1);
    let target = st.target(n);
    if st.scroll < 0.0 || (st.scroll - target).abs() <= 0.01 {
        st.scroll = target;
    } else {
        st.scroll += (target - st.scroll) * 0.35;
    }
    let vrows = st.vrows(n);
    let text_x = cx0 + 92.0;
    let text_w = cx0 + cw - 70.0 - text_x;
    let first = st.scroll.floor().max(0.0) as usize;
    let last = (first + ROWS).min(vrows.saturating_sub(1));
    for vr in first..=last {
        let y = top + (vr as f32 - st.scroll) * row_h;
        if y < cy0 - row_h * 0.5 || y + row_h > cy0 + ch + row_h * 0.5 {
            continue;
        }
        let cyr = y + row_h / 2.0;
        if st.pair && vr == 0 {
            let gap = 12.0;
            let bw = (cw - 24.0 - gap) / 2.0;
            for k in 0..2 {
                let bx = cx0 + 12.0 + k as f32 * (bw + gap);
                let on = st.sel == k;
                g.pill(bx, y + 6.0, bw, row_h - 12.0, (row_h - 12.0) / 2.0, if on { accent } else { 0x24ffffff });
                let c = if on { FG } else { accent };
                let word = if k == 0 { "Play" } else { "Shuffle" };
                let tw = g.fonts.width(F::Bold, size::BODY, word);
                let gx = bx + bw / 2.0 - (tw + 40.0) / 2.0;
                if k == 0 {
                    g.play(gx + 12.0, cyr, 24.0, c);
                } else {
                    g.glyph("shuffle", gx + 12.0, cyr, 28.0, c);
                }
                g.text(F::Bold, size::BODY, word, gx + 40.0, cyr + 10.0, c, Align::Left);
            }
            continue;
        }
        let i = if st.pair { vr + 1 } else { vr };
        let r = &rows[i];
        let sel = i == st.sel;
        if sel {
            g.pill(cx0 + 12.0, y + 4.0, cw - 24.0, row_h - 8.0, (row_h - 8.0) / 2.0, color::TEXT4);
            g.focus_at = Some((cx0 + 12.0, y + 4.0, cw - 24.0, row_h - 8.0)); // (what opens grows from its row)
        }
        let ix = cx0 + 50.0;
        let cz = (29.0f32).min(row_h / 2.0 - 6.0);
        match &r.icon {
            Icon::None => {}
            Icon::Glyph(name) => g.glyph(name, ix, cyr, 30.0, accent),
            Icon::Dim(name) => g.glyph(name, ix, cyr, 28.0, DIM),
            Icon::Image(img, rad) => g.image(img, ix - cz, cyr - cz, cz * 2.0, cz * 2.0, rad.min(cz), 1.0),
            Icon::Placeholder(name, rad) => {
                g.pill(ix - cz, cyr - cz, cz * 2.0, cz * 2.0, rad.min(cz), color::FILL2);
                g.glyph(name, ix, cyr, 26.0, DIM);
            }
            Icon::Letter(s) => {
                g.pill(ix - 24.0, cyr - 24.0, 48.0, 48.0, 14.0, color::FILL2);
                g.text(F::Bold, size::CAPTION, s, ix, cyr + 9.0, FG, Align::Center);
            }
            Icon::Playing => g.glyph("now", ix, cyr, 26.0, accent),
        }
        if r.sub.is_empty() {
            let t = g.fit(F::Semi, size::HEADLINE, &r.title, text_w);
            g.text(F::Semi, size::HEADLINE, &t, text_x, cyr + 11.0, FG, Align::Left);
        } else {
            let t = g.fit(F::Semi, size::BODY, &r.title, text_w);
            g.text(F::Semi, size::BODY, &t, text_x, cyr - 3.0, FG, Align::Left);
            let s = g.fit(F::Med, size::CAPTION, &r.sub, text_w);
            g.text(F::Med, size::CAPTION, &s, text_x, cyr + 25.0, DIM, Align::Left);
        }
        if r.heart {
            g.love(cx0 + cw - (if r.chevron { 78.0 } else { 46.0 }), cyr, 20.0, accent);
        }
        if r.chevron {
            g.chevron(cx0 + cw - 46.0, cyr, if sel { FG } else { DIM });
        }
        if !sel && i + 1 != st.sel && i + 1 < n {
            g.rect(text_x, y + row_h - 1.0, cx0 + cw - 40.0 - text_x, 1.0, 0x1fffffff);
        }
    }
    if vrows > ROWS {
        let tr = ch - 48.0;
        let th = (tr * ROWS as f32 / vrows as f32).max(40.0);
        let ty = cy0 + 24.0 + (tr - th) * (st.scroll / (vrows - ROWS) as f32);
        g.pill(cx0 + cw - 14.0, ty, 5.0, th, 3.0, 0x66ffffff);
    }
}

/// Button hints in the bottom corners, ("POWER Sleep", "A Open").
/// Button hints in one row centred at height `y` (edit modes: the top, between the time and
/// the status icons, where nothing else sits).
pub fn hints_center(g: &mut Gfx, y: f32, items: &[(&str, &str)]) {
    let widths: Vec<(f32, f32)> = items
        .iter()
        .map(|(k, l)| {
            let kf = if k.is_ascii() { F::Bold } else { F::Semi };
            let kw = g.fonts.width(kf, size::BADGE, k).max(16.0) + 18.0;
            (kw, kw + g.fonts.width(F::Semi, size::CAPTION, l) + 22.0)
        })
        .collect();
    let total: f32 = widths.iter().map(|w| w.1).sum::<f32>() + 10.0 * (items.len().saturating_sub(1)) as f32;
    let mut x = (W as f32 - total) / 2.0;
    for ((k, label), (kw, w)) in items.iter().zip(widths) {
        g.pill(x, y - 21.0, w, 42.0, 21.0, 0x99000000);
        design::key_chip(g, x + 5.0, y - 15.0, 30.0, k);
        g.text(F::Semi, size::CAPTION, label, x + kw + 13.0, y + 9.0, FG, Align::Left);
        x += w + 10.0;
    }
}

pub fn hints(g: &mut Gfx, left: &[(&str, &str)], right: &[(&str, &str)]) {
    let y = H as f32 - 44.0;
    let draw = |g: &mut Gfx, items: &[(&str, &str)], mut x: f32, rtl: bool| {
        let items: Vec<_> = if rtl { items.iter().rev().collect() } else { items.iter().collect() };
        for (k, label) in items {
            let kf = if k.is_ascii() { F::Bold } else { F::Semi };
            let kw = g.fonts.width(kf, size::BADGE, k).max(16.0) + 18.0;
            let lw = g.fonts.width(F::Semi, size::CAPTION, label);
            let w = kw + lw + 22.0;
            let bx = if rtl { x - w } else { x };
            g.pill(bx, y - 21.0, w, 42.0, 21.0, 0x66000000);
            design::key_chip(g, bx + 5.0, y - 15.0, 30.0, k);
            g.text(F::Semi, size::CAPTION, label, bx + kw + 13.0, y + 9.0, FG, Align::Left);
            x = if rtl { bx - 10.0 } else { bx + w + 10.0 };
        }
    };
    draw(g, left, EDGE, false);
    draw(g, right, W as f32 - EDGE, true);
}

pub fn toast(g: &mut Gfx, s: &str) {
    let w = g.fonts.width(F::Semi, size::CAPTION, s) + 48.0;
    g.glass(W as f32 / 2.0 - w / 2.0, 70.0, w, 52.0, 26.0);
    g.text(F::Semi, size::CAPTION, s, W as f32 / 2.0, 104.0, FG, Align::Center);
}

/// Wallpaper backdrop, or SaranPod's dark glow when there is none.
pub fn backdrop(g: &mut Gfx, img: Option<&Pixmap>, accent: u32, shade: u32) {
    // Noir: always plain black, whatever the wallpaper
    let img = img.filter(|_| !crate::gfx::noir());
    match img {
        Some(b) => g.backdrop_layer(b, shade),
        None if crate::gfx::noir() => g.fill(color::BLACK),
        None => {
            g.fill(0xff101014);
            for i in 0..12 {
                g.circle(820.0, 120.0, 520.0 - i as f32 * 36.0, (accent & 0x00ffffff) | 0x06000000);
            }
        }
    }
}

/// The wallpaper on Home's own screens (Home, App Library, Widgets), where what sits on it
/// is glass, icons and shadowed names: shown bright. Screens of text use `backdrop`.
pub fn home_backdrop(g: &mut Gfx, img: Option<&Pixmap>, accent: u32) {
    match img.filter(|_| !crate::gfx::noir()) {
        Some(b) => g.wallpaper_layer(b),
        None => backdrop(g, None, accent, 0),
    }
}

/// Word-wrap `text` to `width`, at most `max` lines (the last one ends in … if cut).
pub fn wrap(g: &mut Gfx, f: F, size: f32, text: &str, width: f32, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for para in text.lines() {
        let para = para.trim();
        if para.is_empty() {
            continue;
        }
        let mut line = String::new();
        for word in para.split_whitespace() {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if g.fonts.width(f, size, &cand) <= width {
                line = cand;
            } else {
                if !line.is_empty() {
                    out.push(std::mem::take(&mut line));
                }
                line = word.to_string();
            }
        }
        if !line.is_empty() {
            out.push(line);
        }
    }
    if out.len() > max {
        out.truncate(max);
        if let Some(l) = out.last_mut() {
            *l = g.fit(f, size, &format!("{l} …"), width);
        }
    }
    out.iter().map(|l| if g.fonts.width(f, size, l) > width { g.fit(f, size, l, width) } else { l.clone() }).collect()
}

/// A pill under the status bar saying the network is missing (Now Playing, Music lists).
pub fn no_wifi(g: &mut Gfx, msg: &str) {
    let w = g.fonts.width(F::Semi, size::CAPTION, msg) + 64.0;
    let (x, y) = ((W as f32 - w) / 2.0, 62.0);
    g.shadow(x, y, w, 40.0, 20.0, 0.35);
    g.solid(x, y, w, 40.0, 20.0, 0xf01c1c1e);
    g.wifi(x + 30.0, y + 24.0, false, color::RED);
    g.text(F::Semi, size::CAPTION, msg, x + 52.0, y + 27.0, color::WHITE, Align::Left);
}

// ---------------------------------------------------------------- the side rail

/// One button on an app's side rail.
pub struct RailItem<'a> {
    /// a glyph name, or "back" (a chevron) or "play" (a triangle)
    pub glyph: &'a str,
    /// the Brick button that does it: "B", "A", "X", "Y"
    pub key: &'a str,
    pub name: &'a str,
    /// the one coloured button: what A does
    pub tint: bool,
}

pub const RAIL_W: f32 = design::DOCK_W;
pub const RAIL_X: f32 = design::DOCK_X;
/// Apps have no dock (user, 28 Dec): their content runs to the right margin.
pub const RAIL_EDGE: f32 = design::CONTENT_R;
/// Docks inside apps are off (user, 28 Dec: "remove docks in every app"); only Home keeps its own.
pub const APP_DOCKS: bool = false;

/// An app's controls on the right edge, as on iPhone Duo: Back first, then the main action,
/// then the rest, each with its button letter, in one glass capsule centred in the height;
/// Home (MENU) alone below it. `focus` = the item focus is on, whose name shows beside it.
pub fn side_rail(g: &mut Gfx, items: &[RailItem], focus: Option<usize>) {
    side_rail_np(g, items, focus, None)
}

// ---- full-screen apps (photos, a calendar grid) fold their rail into its Home button while
// the d-pad moves, so the content gets the room; it comes back on a face button or 4 s after
// the d-pad stops. List apps keep a still rail: folding there gains nothing but motion.

static RAIL_FOLDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static RAIL_SEEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static RAIL_FOLD: std::sync::Mutex<(f32, u64)> = std::sync::Mutex::new((0.0, 0));

// Full-screen content (photos, the calendar grid) folds its dock into the Home button
// while you move down and brings it back when you move up or press a face button, as
// iOS 26's bars do. No timers. List apps keep a still dock: folding there gains nothing.
static RAIL_IMMERSIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// This frame's screen is full-screen content: its dock (drawn next) may fold away.
pub fn rail_immersive() {
    RAIL_IMMERSIVE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// A face button was pressed: the dock comes back.
pub fn rail_show() {
    RAIL_FOLDED.store(false, std::sync::atomic::Ordering::Relaxed);
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// The d-pad moved down: the dock folds away.
pub fn rail_moved() {
    RAIL_FOLDED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The d-pad moved: down folds the dock, up brings it back, sideways leaves it.
pub fn rail_moved_dir(dy: i32) {
    if dy > 0 {
        rail_moved();
    } else if dy < 0 {
        rail_show();
    }
}

/// A dock on screen is still folding or unfolding: keep drawing.
pub fn rail_busy() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    if now_ms().saturating_sub(RAIL_SEEN.load(Relaxed)) > 600 {
        return false;
    }
    let to = if RAIL_FOLDED.load(Relaxed) { 1.0 } else { 0.0 };
    let f = RAIL_FOLD.lock().map(|f| f.0).unwrap_or(0.0);
    (f - to).abs() > 0.001
}

/// How far folded the dock is now (0 open, 1 folded), stepped toward where it is going.
fn rail_fold_now() -> f32 {
    use std::sync::atomic::Ordering::Relaxed;
    let now = now_ms();
    RAIL_SEEN.store(now, Relaxed);
    let to = if RAIL_FOLDED.load(Relaxed) { 1.0 } else { 0.0 };
    let mut st = RAIL_FOLD.lock().unwrap();
    let dt = if st.1 == 0 || now.saturating_sub(st.1) > 500 { 1.0 } else { (now.saturating_sub(st.1) as f32 / 1000.0).min(0.1) };
    st.1 = now;
    let step = dt / design::DOCK_FOLD_S;
    st.0 = if st.0 < to { (st.0 + step).min(to) } else { (st.0 - step).max(to) };
    st.0
}

/// A rail that never folds (Now Playing's controls are what you move between).
pub fn side_rail_fixed(g: &mut Gfx, items: &[RailItem], focus: Option<usize>) {
    rail_plain(g, items, focus, None)
}

/// The Home button's centre and size: always the bottom corner, under the rail.
fn home_spot() -> (f32, f32, f32) {
    let d = RAIL_W;
    (RAIL_X + RAIL_W / 2.0, H as f32 - 24.0 - d / 2.0, d)
}

/// The rail capsule's top: centred in the room between the status bar and Home.
fn rail_top(cap: f32) -> f32 {
    let (_, hy, d) = home_spot();
    76.0 + ((hy - d / 2.0 - 24.0) - 76.0 - cap).max(0.0) / 2.0
}

fn home_button(g: &mut Gfx) {
    let (cx, cy, d) = home_spot();
    design::dock_home(g, cx, cy, d);
}

/// The side rail folding away into its Home button: `fold` 0 is open, 1 is folded (only Home
/// shows, in the bottom corner). The buttons slide down into Home, shrinking and fading.
pub fn side_rail_fold(g: &mut Gfx, items: &[RailItem], fold: f32) {
    if !APP_DOCKS {
        return;
    }
    let f = fold.clamp(0.0, 1.0);
    if f <= 0.001 {
        return rail_plain(g, items, None, None);
    }
    let e = f * f * (3.0 - 2.0 * f); // ease in-out
    let lerp = |a: f32, b: f32| a + (b - a) * e;
    let step = design::DOCK_STEP;
    let cx = RAIL_X + RAIL_W / 2.0;
    let cap = items.len() as f32 * step + 16.0;
    let top = rail_top(cap);
    // Home stays in its corner; the capsule shrinks down into it
    let (_, hy, hs) = home_spot();
    // the capsule shrinks down into Home
    let ch = lerp(cap, hs);
    let cy0 = lerp(top, hy - hs / 2.0);
    let vis = (1.0 - e * 1.4).max(0.0);
    if vis > 0.0 {
        g.glass(RAIL_X + (RAIL_W - lerp(RAIL_W, hs)) / 2.0, cy0, lerp(RAIL_W, hs), ch, lerp(RAIL_W, hs) / 2.0);
        let mut y = top + 8.0 + step / 2.0;
        for t in items {
            design::dock_button(g, cx, lerp(y, hy), 1.0 - e * 0.8, t.glyph, t.key, t.tint, false, vis);
            y += step;
        }
    }
    home_button(g);
}

/// The side rail with the playing song's cover at its top, a ring showing how far it is.
pub fn side_rail_np(g: &mut Gfx, items: &[RailItem], focus: Option<usize>, np: Option<(&Pixmap, f32)>) {
    // only full-screen content folds, and never a dock you are moving on
    let immersive = RAIL_IMMERSIVE.swap(false, std::sync::atomic::Ordering::Relaxed);
    if focus.is_none() && immersive {
        let f = rail_fold_now();
        if f > 0.001 {
            return side_rail_fold(g, items, f);
        }
    }
    rail_plain(g, items, focus, np)
}

/// The same buttons standing up on the right (Home, the App Library, the Widgets page and
/// Control Centre: their grids fill the height).
pub fn side_dock(g: &mut Gfx, items: &[RailItem], focus: Option<usize>) {
    rail_plain(g, items, focus, None)
}

/// Home's own dock: its buttons, and Control Centre (SELECT) in the corner where other
/// screens have Home.
pub fn home_dock(g: &mut Gfx, items: &[RailItem]) {
    if !APP_DOCKS {
        return; // Home has no dock either (user, 28 Dec)
    }
    rail_core(g, items, None, None, false);
    let (cx, cy, d) = home_spot();
    design::dock_corner(g, cx, cy, d, "sliders", "SELECT");
}

fn rail_plain(g: &mut Gfx, items: &[RailItem], focus: Option<usize>, np: Option<(&Pixmap, f32)>) {
    rail_core(g, items, focus, np, true)
}

fn rail_core(g: &mut Gfx, items: &[RailItem], focus: Option<usize>, np: Option<(&Pixmap, f32)>, home: bool) {
    if home && !APP_DOCKS {
        // no dock in apps: a message the dock used to carry ("Press X again", "40%") shows
        // as a small capsule at the bottom instead
        if let Some(t) = focus.and_then(|i| items.get(i)) {
            let w = g.fonts.width(F::Semi, size::CAPTION, t.name) + 48.0;
            let (x, y) = ((W as f32 - w) / 2.0, H as f32 - 24.0 - 52.0);
            design::glass(g, x, y, w, 52.0, 26.0, 0xb31c1c1e);
            g.text(F::Semi, size::CAPTION, t.name, x + w / 2.0, y + 35.0, color::WHITE, Align::Center);
        }
        return;
    }
    let step = design::DOCK_STEP;
    let cx = RAIL_X + RAIL_W / 2.0;
    let cap = (items.len() + np.is_some() as usize) as f32 * step + 16.0;
    let top = rail_top(cap);
    g.glass(RAIL_X, top, RAIL_W, cap, RAIL_W / 2.0);
    let mut y = top + 8.0 + step / 2.0;
    if let Some((art, f)) = np {
        g.image(art, cx - 30.0, y - 30.0, 60.0, 60.0, 30.0, 1.0);
        g.ring(cx, y, 38.0, 5.0, 0x40ffffff);
        g.arc(cx, y, 38.0, -1.5708, -1.5708 + 6.2832 * f.clamp(0.0, 1.0), 5.0, color::WHITE);
        y += step;
    }
    for (i, t) in items.iter().enumerate() {
        let on = focus == Some(i);
        design::dock_button(g, cx, y, 1.0, t.glyph, t.key, t.tint, on, 1.0);
        if on {
            // its name beside it, on glass like the dock
            let w = g.fonts.width(F::Semi, size::BODY, t.name) + 44.0;
            let tx = RAIL_X - 16.0 - w;
            design::glass(g, tx, y - 26.0, w, 52.0, 26.0, 0xb31c1c1e);
            g.text(F::Semi, size::BODY, t.name, tx + w / 2.0, y + 10.0, color::WHITE, Align::Center);
        }
        y += step;
    }
    if home {
        home_button(g);
    }
}

/// An app's backdrop: the person's wallpaper, softened and dimmed so content reads on it.
/// Bumped when the wallpaper changes, so screens that keep a copy load the new one.
pub static WALLPAPER_GEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The wallpaper was just changed: every kept copy is out of date.
pub fn wallpaper_changed() {
    WALLPAPER_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn wallpaper_gen() -> u32 {
    WALLPAPER_GEN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn app_wallpaper() -> Option<Pixmap> {
    let t = crate::conf::text(crate::conf::THEME);
    let raw = |k: &str| t.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim().to_string());
    if raw("wallpaper").as_deref() == Some("0") {
        return None;
    }
    let mut th = crate::theme::Theme::load(false);
    let mut p = std::sync::Arc::unwrap_or_clone(raw("wp").filter(|w| !w.is_empty()).and_then(|w| th.file(&w, 1024)).or_else(|| th.wallpaper(None))?);
    crate::gfx::blur(&mut p, 2);
    Some(p)
}

/// A screen's button hints as the side rail: B, A, X, Y in that order (design guide §3), a glyph
/// for each from its label; other buttons (START, L1/R1, SELECT) stay as small hints below.
pub fn rail_hints(g: &mut Gfx, left: &[(&str, &str)], right: &[(&str, &str)]) {
    rail_hints_as(g, left, right, false)
}

/// The same as a side dock (Home-family screens: see side_dock).
pub fn rail_hints_side(g: &mut Gfx, left: &[(&str, &str)], right: &[(&str, &str)]) {
    rail_hints_as(g, left, right, false)
}

/// The same buttons as a horizontal dock along the bottom (for wide screens like Calendar).
pub fn rail_hints_h(g: &mut Gfx, left: &[(&str, &str)], right: &[(&str, &str)]) {
    rail_hints_as(g, left, right, true)
}

/// A horizontal dock: the buttons in a glass capsule at the bottom right, Home at its end.
/// It folds (to the right, into Home) while you move down, and comes back when you move up.
pub fn bottom_dock(g: &mut Gfx, items: &[RailItem]) {
    bottom_dock_np(g, items, None, None)
}

/// The bottom dock, with a button `focus`ed (its name shows above it) and, for the music
/// lists, the playing song's cover first with a ring showing how far it is.
pub fn bottom_dock_np(g: &mut Gfx, items: &[RailItem], focus: Option<usize>, np: Option<(&Pixmap, f32)>) {
    let immersive = RAIL_IMMERSIVE.swap(false, std::sync::atomic::Ordering::Relaxed);
    if !APP_DOCKS {
        return rail_core(g, items, focus, None, true);
    }
    let f = if focus.is_none() && immersive { rail_fold_now() } else { 0.0 };
    let e = f * f * (3.0 - 2.0 * f);
    let (item, step, home) = (66.0f32, 80.0f32, 80.0f32);
    let cy = H as f32 - 22.0 - home / 2.0;
    let hx = W as f32 - 24.0 - home / 2.0; // Home's centre
    let n = items.len() + np.is_some() as usize;
    let capw = n as f32 * step + 12.0;
    let cap_x1 = hx - home / 2.0 - 14.0;
    let cap_x0 = cap_x1 - capw;
    let lerp = |a: f32, b: f32| a + (b - a) * e;
    let vis = (1.0 - e * 1.4).max(0.0);
    let s = (1.0 - e * 0.8) * item / design::DOCK_ITEM;
    if vis > 0.0 && n > 0 {
        let x0 = lerp(cap_x0, hx - home / 2.0);
        g.glass(x0, cy - (item + 14.0) / 2.0, lerp(capw, home), item + 14.0, (item + 14.0) / 2.0);
        let mut x = cap_x0 + 6.0 + step / 2.0;
        if let Some((art, p)) = np {
            let xx = lerp(x, hx);
            let r = 26.0 * (1.0 - e * 0.8);
            g.image(art, xx - r, cy - r, 2.0 * r, 2.0 * r, r, vis);
            g.ring(xx, cy, r + 5.0, 4.0, design::fade(0x40ffffff, vis));
            g.arc(xx, cy, r + 5.0, -1.5708, -1.5708 + 6.2832 * p.clamp(0.0, 1.0), 4.0, design::fade(color::WHITE, vis));
            x += step;
        }
        for (i, t) in items.iter().enumerate() {
            let on = focus == Some(i);
            design::dock_button(g, lerp(x, hx), cy, s, t.glyph, t.key, t.tint, on, vis);
            if on {
                // its name above it, on glass like the dock
                let w = g.fonts.width(F::Semi, size::BODY, t.name) + 44.0;
                let tx = (x - w / 2.0).min(W as f32 - 16.0 - w);
                design::glass(g, tx, cy - item / 2.0 - 70.0, w, 52.0, 26.0, 0xb31c1c1e);
                g.text(F::Semi, size::BODY, t.name, tx + w / 2.0, cy - item / 2.0 - 34.0, color::WHITE, Align::Center);
            }
            x += step;
        }
    }
    design::dock_home(g, hx, cy, home);
}

fn rail_hints_as(g: &mut Gfx, left: &[(&str, &str)], right: &[(&str, &str)], horizontal: bool) {
    let all: Vec<(&str, &str)> = left.iter().chain(right.iter()).copied().collect();
    let glyph = |k: &str, l: &str| -> String {
        let lo = l.to_lowercase();
        let g = match lo.as_str() {
            "close" | "back" | "cancel" | "done" => "back",
            "start" | "play" | "resume" => "play",
            "pause" | "stop" => "pause",
            "add" | "add city" | "new" | "new note" => "plus",
            "remove" | "delete" | "deny" | "forget" | "clear all" => "xmark",
            "reset" | "clear" | "refresh" | "test again" | "scan again" | "restart" => "restart",
            "options" | "settings" | "more" => "sliders",
            "search" => "search",
            _ if lo.starts_with("add") || lo.starts_with("pin") => "plus",
            _ if lo.starts_with("remove") || lo.starts_with("unpin") => "xmark",
            _ if lo.contains("answer") => "check",
            _ if lo.starts_with("post") || lo.starts_with("send") || lo.starts_with("share") => "txt:Post",
            _ if lo.contains("bookmark") => "heart",
            "lap" => "txt:Lap",
            "write" | "reply" => "txt:Write",
            _ if lo.starts_with("approv") => "txt:Ask",
            "=" => "txt:=",
            _ if k == "B" => "back",
            _ if k == "A" => "check",
            _ => "",
        };
        if g.is_empty() {
            // a short label as text; a long one by its first short word, else its first letter
            let w = l.split_whitespace().next().unwrap_or(l);
            if l.chars().count() <= 5 {
                format!("txt:{l}")
            } else if w.chars().count() <= 5 {
                format!("txt:{w}")
            } else {
                format!("txt:{}", w.chars().next().unwrap_or('?').to_uppercase())
            }
        } else {
            g.to_string()
        }
    };
    let mut items: Vec<RailItem> = vec![];
    let names: Vec<(String, &str, &str)> = ["B", "A", "X", "Y"].iter().filter_map(|k| all.iter().find(|h| h.0 == *k).map(|h| (glyph(k, h.1), *k, h.1))).collect();
    for (gl, k, l) in &names {
        items.push(RailItem { glyph: gl.as_str(), key: k, name: l, tint: *k == "A" });
    }
    if horizontal {
        bottom_dock(g, &items);
    } else if !items.is_empty() {
        side_rail(g, &items, None);
    }
    let rest: Vec<(&str, &str)> = all.iter().filter(|h| !["B", "A", "MENU"].contains(&h.0) && (!APP_DOCKS || !["X", "Y"].contains(&h.0))).copied().collect();
    if !rest.is_empty() {
        hints(g, &rest, &[]);
    }
}

/// "124 plays", or nothing for a song never played (or whose count isn't known).
pub fn plays_text(n: u32) -> String {
    match n {
        0 => String::new(),
        1 => "1 play".to_string(),
        n => format!("{n} plays"),
    }
}

/// The marks at the right end of a song row, in columns that line up from row to row: the
/// heart (loved) at the edge, how often you played it before that, and an arrow when the song
/// is on this Brick. Returns the room taken.
pub fn song_marks(g: &mut Gfx, loved: bool, here: bool, plays: u32, right: f32, cy: f32) -> f32 {
    if loved {
        // (on a dark page the accent is lightened, or a deep one would sink into it)
        let page_dark = crate::mode::kept() || !crate::mode::light();
        g.love(right - 13.0, cy, 26.0, if page_dark { crate::theme::accent_on_dark() } else { crate::theme::accent() });
    }
    let mut x = right - 34.0;
    let t = plays_text(plays);
    if !t.is_empty() {
        x -= g.text(F::Med, size::CAPTION, &t, x, cy + 9.0, color::TEXT2, Align::Right) + 12.0;
    }
    if here {
        g.circle(x - 13.0, cy, 13.0, color::FILL);
        g.arrow(x - 13.0, cy, 12.0, color::WHITE, "down");
        x -= 38.0;
    }
    right - x
}
