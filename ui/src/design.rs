//! The Saran Design System: the one place every screen takes its look from.
//!
//! Saran is drawn in Rust, so this file plays the part a CSS file plays on the web: the
//! sizes, colours and shapes live here once, and the components (glass, tiles, focus,
//! names) are functions every screen calls. Nothing outside this file should pick its own
//! corner radius, glass or focus glow.
//!
//! Sections: colour, type, shape (radius), glass, focus, grid sizes, tiles.
use crate::gfx::{self, Align, F, Gfx, W};
use std::sync::atomic::{AtomicBool, Ordering};

// ---------------------------------------------------------------- colour

/// Saran's colours (ARGB). Apple's dark system values plus Saran's own. Text has four
/// levels: WHITE (primary), TEXT2 (secondary, 60 %), TEXT3 (30 %), TEXT4 (18 %).
pub mod color {
    pub const WHITE: u32 = 0xffffffff;
    pub const TEXT2: u32 = 0x99ffffff;
    pub const TEXT3: u32 = 0x4dffffff;
    pub const TEXT4: u32 = 0x2effffff;
    pub const BLACK: u32 = 0xff000000;
    /// The colour bits without alpha (a mask).
    pub const RGB: u32 = 0x00ffffff;
    /// See-through white fills: a highlight (FILL) and a softer one (FILL2).
    pub const FILL: u32 = 0x33ffffff;
    pub const FILL2: u32 = 0x26ffffff;
    /// Surfaces, darkest to lightest.
    pub const BG: u32 = 0xff1c1c1e;
    pub const RAISED: u32 = 0xff2c2c2e;
    pub const PRESSED: u32 = 0xff3a3a3c;
    pub const SEPARATOR: u32 = 0xff48484a;
    /// System accents.
    pub const BLUE: u32 = 0xff0a84ff;
    pub const GREEN: u32 = 0xff30d158;
    pub const RED: u32 = 0xffff453a;
    pub const ORANGE: u32 = 0xffff9f0a;
    pub const YELLOW: u32 = 0xffffd60a;
    pub const PURPLE: u32 = 0xffbf5af2;
    pub const GRAY: u32 = 0xff8e8e93;
    /// Saran's own: its red (the default accent) and Panchang's saffron.
    pub const SARAN_RED: u32 = 0xffc71432;
    pub const SAFFRON: u32 = 0xffff9933;
    /// Claude's colour (the Claude app and chat).
    pub const CLAUDE: u32 = 0xffd97757;
    /// What the lowest part of a full-screen cover fades to, under its text.
    pub const COVER_FADE: u32 = 0xc0000000;
    /// A full-screen dark backdrop over the wallpaper (chat), and its solid header band.
    pub const SCRIM: u32 = 0xd0101012;
    pub const SCRIM_BAR: u32 = 0xf0101012;
    /// Second lines over a picture or colour (a widget's artist, a subtitle).
    pub const ON_ART2: u32 = 0xb3ffffff;
    /// A placeholder glyph (the note when nothing plays).
    pub const GLYPH_DIM: u32 = 0xccffffff;
    /// Music's own colour (Apple Music pink).
    pub const MUSIC: u32 = 0xffff6482;
    /// The selected tab or pill: near-white, and the ink on it.
    pub const SELECTED: u32 = 0xf0ffffff;
    pub const ON_SELECTED: u32 = 0xff111114;
    /// Text a step under white, a dim line, a faint row, behind-artwork dimming.
    pub const TEXT_SOFT: u32 = 0xe6ffffff;
    pub const TEXT_DIM: u32 = 0xa6ffffff;
    pub const GLYPH_FAINT: u32 = 0x80ffffff;
    pub const CHEVRON: u32 = 0x73ffffff;
    pub const ROW_LINE: u32 = 0x1fffffff;
    pub const DIM_ART: u32 = 0xc8000000;
    /// Over the moving album wall: dark enough for text in front.
    pub const WALL_DIM: u32 = 0xd0000000;
    /// over the album wall in light mode, on top of WALL_DIM (black here: light mode turns it white)
    pub const WALL_MILK: u32 = 0x80000000;
    /// Behind text that sits straight on the wallpaper.
    pub const SHADOW: u32 = 0x59000000;
    /// a solid card turned to glass (no mode)
    pub const GLASS_CARD: u32 = 0x30ffffff;
    /// how strong the dots of the other pages are
    pub const DOT_OFF: u32 = 0x66000000;
    /// the same round dark text on a bright picture
    pub const HALO: u32 = 0x59ffffff;
    pub const NIGHT: u32 = 0xff0b0b0d;
    /// Deep water blue, the top of the Water page.
    pub const WATER: u32 = 0xff06223a;
    /// A colour's soft background (20% of it), for status pills.
    pub const fn soft(c: u32) -> u32 {
        (c & RGB) | 0x33000000
    }
    /// A glass tint of a colour (40%), e.g. an album's colour on its card.
    pub const fn tint(c: u32) -> u32 {
        (c & RGB) | 0x66000000
    }
    pub const NO_ART: u32 = 0xff2a2440;
    /// The lock screen's wallpaper is calmer at the top and bottom, behind the words.
    pub const NOTHING: u32 = 0x00000000;
    pub const CALM_TOP: u32 = 0x66000000;
    pub const CALM_LOW: u32 = 0x80000000;
}

// ---------------------------------------------------------------- type

/// Saran's type scale (px; the Text size setting scales all of it). Apple's roles with the
/// design guide's floor: nothing below 26 px. Weight is chosen where the text is drawn
/// (Bold for titles, Semi for labels, Med for reading text). Display numerals (clocks,
/// the calendar's date) are sized to their card and are not on the scale.
pub mod size {
    /// The smallest text anywhere: names under icons, hints, badges, small labels.
    pub const CAPTION: f32 = 26.0;
    /// Reading text and list rows.
    pub const BODY: f32 = 30.0;
    /// A row's or card's main line.
    pub const HEADLINE: f32 = 32.0;
    /// Section titles.
    pub const TITLE3: f32 = 36.0;
    /// Screen titles.
    pub const TITLE2: f32 = 44.0;
    /// Big titles (an app's first screen; Apple's Large Title).
    pub const TITLE1: f32 = 52.0;
    /// A button's letter inside its badge (a symbol, not reading text).
    /// The lock screen's clocks.
    pub const CLOCK_XL: f32 = 230.0;
    pub const CLOCK_L: f32 = 190.0;
    pub const CLOCK_M: f32 = 120.0;
    pub const CLOCK_S: f32 = 96.0;
    pub const BADGE: f32 = 20.0;
    /// A tiny mark on a glyph (repeat-one's "1").
    pub const MARK: f32 = 13.0;

}

// ---------------------------------------------------------------- shape

/// The corner radius for a w × h shape. `r` only asks for round: a circle or capsule (r at
/// least half the short side) keeps it. Everything else gets the Shape setting (Display),
/// smaller for small things so corners stay in proportion (concentric with what holds them).
pub fn radius(w: f32, h: f32, r: f32) -> f32 {
    let half = w.min(h) / 2.0;
    if r >= half - 1.0 {
        return half;
    }
    let k = (w.min(h) / WIDGET).clamp(0.6, 1.0);
    (gfx::shape().radius * k).min(half * 0.98)
}

// ---------------------------------------------------------------- glass

/// No colour of its own: glass shows what is behind it (the usual case).
pub const NONE: u32 = 0;

static IN_LAYER: AtomicBool = AtomicBool::new(false);
/// The layer lies over a picture that already has its glass (`plates`): only a colour is added.
static ON_PLATES: AtomicBool = AtomicBool::new(false);

/// Draw into a see-through layer that is laid over Home's picture later. Glass drawn
/// inside cannot see what is behind it: `plates` says the picture has it already.
pub fn layer<T>(plates: bool, f: impl FnOnce() -> T) -> T {
    IN_LAYER.store(true, Ordering::Relaxed);
    ON_PLATES.store(plates, Ordering::Relaxed);
    let v = f();
    IN_LAYER.store(false, Ordering::Relaxed);
    ON_PLATES.store(false, Ordering::Relaxed);
    v
}

/// Glass, in the chosen Look (Display › Look): Noir's black cards, Liquid's bending glass,
/// or plain glass. `tint` (ARGB, alpha = how much) gives it a colour of its own; NONE for
/// none (Apple: at most one tinted control per screen).
pub fn glass(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, r: f32, tint: u32) {
    let r = radius(w, h, r);
    if gfx::noir() {
        return g.noir_card(x, y, w, h, r);
    }
    let own = tint != NONE && tint != WIDGET_TINT; // a colour of its own
    if IN_LAYER.load(Ordering::Relaxed) {
        if !ON_PLATES.load(Ordering::Relaxed) {
            return light_glass(g, x, y, w, h, r, tint);
        }
    } else {
        // one glass for widgets, app tiles and App Library folders
        g.look_glass(x, y, w, h, r);
    }
    if own {
        let _keep = crate::mode::as_is(); // worked out for this mode already
        g.pill(x, y, w, h, r, tint);
    }
}

/// Glass that needs nothing behind it: see-through colour, lighter at the top fading to a
/// darker base and a thin bright rim, over a soft shadow.
fn light_glass(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, r: f32, tint: u32) {
    g.shadow(x, y, w, h, r, 0.6);
    let body = if tint == NONE { 0x1fffffff } else { tint };
    // light mode: milk glass for a card, the same clear glass for an icon's tile
    let body = if crate::mode::clear() && tint == WIDGET_TINT {
        g.clear_body(x, y, w, h)
    } else if crate::mode::light() && !crate::mode::kept() && tint == WIDGET_TINT { (((gfx::DAY_GLASS * 255.0) as u32) << 24) | color::RGB } else { body };
    let _keep = crate::mode::as_is();
    g.pill(x, y, w, h, r, body);
    g.pill_gradient(x, y, w, h, r, color::FILL2, if body >> 24 > 0x90 { 0x0a000000 } else { 0x26000000 });
    g.ring_rrect(x, y, w, h, r, 1.5, 0x47ffffff);
}

// ---------------------------------------------------------------- widgets

/// Every widget's card, on Home and on the Widgets page: one dark glass with a thin rim
/// (the design direction: black, dark cards, bright rims). Nothing else draws a widget card.
pub const WIDGET_TINT: u32 = 0x60000000;
/// Inside a widget: the padding all round.
pub const WPAD: f32 = 26.0;

pub fn widget_card(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
    glass(g, x, y, w, h, 0.0, WIDGET_TINT);
}

/// A widget's header: the app's round coloured badge and its name, top left. Returns the
/// baseline under it where the content may start.
pub fn widget_head(g: &mut Gfx, x: f32, y: f32, w: f32, glyph: &str, name: &str, c: u32) -> f32 {
    let (cx, cy) = (x + WPAD + 18.0, y + WPAD + 18.0);
    g.circle(cx, cy, 18.0, c);
    g.glyph(glyph, cx, cy, 20.0, color::WHITE);
    let t = g.fit(F::Semi, size::CAPTION, name, w - 2.0 * WPAD - 48.0);
    g.text(F::Semi, size::CAPTION, &t, x + WPAD + 48.0, cy + 9.0, color::WHITE, Align::Left);
    y + WPAD + 36.0
}

// ---------------------------------------------------------------- focus

/// The ring round the selected round key or cell, where there is no room for a glow: white,
/// or the accent in light mode (white would not show there, and black looks like a shadow).
pub fn ring_ink() -> u32 {
    if crate::mode::light() { crate::theme::accent_glow() } else { color::WHITE }
}

/// The focus glow around a shape, with the same corners the shape has.
pub fn focus(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let r = radius(w, h, r);
    g.focus(x, y, w, h, r);
}

// ---------------------------------------------------------------- grid sizes
//
// The iPhone's proportions on the Brick's 1024×768: three small widgets across, and six
// apps a row under them (a small widget covers two icon columns; an icon is 0.387 of a
// small widget, as 60 pt is of 155 pt).

/// Side margin of a grid.
pub const MARGIN: f32 = 48.0;
/// Where every screen's dock sits (its left edge), and where content stops, left of it.
pub const DOCK_X: f32 = W as f32 - 18.0 - DOCK_W;
/// No docks anywhere now (user, 28 Dec): content runs to the right margin, as on the left.
pub const CONTENT_R: f32 = W as f32 - MARGIN;
/// Space between widgets.
pub const WGAP: f32 = 26.0;
/// A small widget (and an App Library folder): three across between the margin and the
/// dock, (868 − 48 − 2 × 26) / 3 = 256.
pub const WIDGET: f32 = (CONTENT_R - MARGIN - 2.0 * WGAP) / 3.0;
/// An app's tile: 280 × 0.387.
pub const ICON: f32 = 108.0;
/// Apps in a row.
pub const COLS: usize = 6;
/// One app column to the next: the six tiles span the same room as the widgets.
pub const PITCH: f32 = (CONTENT_R - MARGIN - ICON) / (COLS as f32 - 1.0);
/// One app row to the next (tile, name, gap).
pub const ROWH: f32 = 168.0;
/// Names under tiles, and a widget's second line (Saran's smallest text).
pub const NAME: f32 = size::CAPTION;
/// Room for a name under an app in the grid: a little wider than its column (long names
/// like "Smart Home" fit; two long names side by side still don't touch).
pub const NAME_ROOM: f32 = PITCH + 16.0;
/// A widget's main line.
pub const TITLE: f32 = size::BODY;
/// Inside padding of a widget or folder.
pub const PAD: f32 = 28.0;
/// How much a focused tile grows.
pub const LIFT: f32 = 1.0; // nothing grows when focused: the glow alone shows it
/// How big an app's picture is on its tile.
pub const ICON_ART: f32 = 0.69;

/// Left edge of widget column `i` (0..3).
pub fn widget_x(i: usize) -> f32 {
    MARGIN + i as f32 * (WIDGET + WGAP)
}

/// Top-left of app `k` in a grid whose first row starts at `top`.
pub fn cell(k: usize, top: f32) -> (f32, f32) {
    (MARGIN + (k % COLS) as f32 * PITCH, top + (k / COLS) as f32 * ROWH)
}

/// A rect grown about its centre by `k` (0 = resting, 1 = fully lifted).
pub fn lifted(x: f32, y: f32, w: f32, h: f32, k: f32) -> (f32, f32, f32, f32) {
    let s = 1.0 + (LIFT - 1.0) * k.clamp(0.0, 1.0);
    let (nw, nh) = (w * s, h * s);
    (x - (nw - w) / 2.0, y - (nh - h) / 2.0, nw, nh)
}

// ---------------------------------------------------------------- tiles

/// A whole tile: lifted by `k` (0..1), its glass and, when focused, the glow, with one radius. Returns where it was drawn, for what goes inside.
pub fn tile(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, tint: u32, k: f32) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = lifted(x, y, w, h, k);
    glass(g, x, y, w, h, 0.0, tint);
    if k > 0.5 {
        focus(g, x, y, w, h, 0.0);
    }
    (x, y, w, h)
}

/// The name under a tile whose resting top-left is (x, y) and width `w`: white with a soft
/// shadow on a dark wallpaper, near black with a soft light on a bright one.
pub fn name(g: &mut Gfx, s: &str, x: f32, y: f32, w: f32, room: f32, on: bool) {
    let t = g.fit(F::Semi, NAME, s, room);
    let tw = g.fonts.width(F::Semi, NAME, &t);
    let dark = g.wants_dark(x + (w - tw) / 2.0, y + w + 12.0, tw, 28.0);
    let _keep = crate::mode::as_is();
    let (ink, halo) = if dark { (color::ON_SELECTED, color::HALO) } else { (if on { color::WHITE } else { color::TEXT_SOFT }, color::SHADOW) };
    for (dx, dy) in [(0.0, 2.0), (-1.5, 0.5), (1.5, 0.5)] {
        g.text(F::Semi, NAME, &t, x + w / 2.0 + dx, y + w + 34.0 + dy, halo, Align::Center);
    }
    g.text(F::Semi, NAME, &t, x + w / 2.0, y + w + 34.0, ink, Align::Center);
}

/// Where an app's picture goes on a tile drawn at (x, y, w): (x, y, size).
pub fn art(x: f32, y: f32, w: f32) -> (f32, f32, f32) {
    let s = w * ICON_ART;
    (x + (w - s) / 2.0, y + (w - s) / 2.0, s)
}

// ---------------------------------------------------------------- badges

/// A button's letter (A, B, X, Y…) in a dark round badge of radius `r`, centred at (cx, cy).
pub fn key_badge(g: &mut Gfx, cx: f32, cy: f32, r: f32, key: &str) {
    g.circle(cx, cy, r, 0xf2141416);
    g.ring(cx, cy, r, 1.5, 0x80ffffff);
    let s = size::BADGE * r / 15.0;
    g.text(F::Bold, s, key, cx, cy + s * 0.36, color::WHITE, Align::Center);
}

/// A button's letter on a light chip, `h` tall, starting at (x, y): returns its width.
pub fn key_chip(g: &mut Gfx, x: f32, y: f32, h: f32, key: &str) -> f32 {
    let f = if key.is_ascii() { F::Bold } else { F::Semi }; // the bold face lacks arrows
    let w = g.fonts.width(f, size::BADGE, key).max(16.0) + 18.0;
    g.pill(x, y, w, h, h / 2.0, 0xe6ffffff);
    g.text(f, size::BADGE, key, x + w / 2.0, y + h / 2.0 + size::BADGE * 0.36, 0xff111114, Align::Center);
    w
}

// ---------------------------------------------------------------- live icons

/// Clock's icon: a white face on black showing the time it is now (local `h`, `m`). It
/// changes once a minute; a second hand would redraw the screen every second (battery).
pub fn clock_icon(g: &mut Gfx, x: f32, y: f32, s: f32, h: u32, m: u32) {
    let _keep = crate::mode::as_is();
    g.pill(x + s * 0.03, y + s * 0.03, s * 0.94, s * 0.94, s * 0.225, color::BLACK);
    let (cx, cy, r) = (x + s / 2.0, y + s / 2.0, s * 0.40);
    g.circle(cx, cy, r, color::WHITE);
    for i in 0..12 {
        let a = i as f32 / 12.0 * std::f32::consts::TAU;
        let (sn, cs) = a.sin_cos();
        let (r0, r1) = if i % 3 == 0 { (r * 0.76, r * 0.92) } else { (r * 0.82, r * 0.92) };
        g.line(&[(cx + sn * r0, cy - cs * r0), (cx + sn * r1, cy - cs * r1)], (s * 0.022).max(1.0), 0xff1c1c1e);
    }
    let hand = |g: &mut Gfx, turn: f32, len: f32, wid: f32, c: u32, back: f32| {
        let (sn, cs) = (turn * std::f32::consts::TAU).sin_cos();
        g.line(&[(cx - sn * back, cy + cs * back), (cx + sn * len, cy - cs * len)], wid, c);
    };
    let (hf, mf) = (((h % 12) as f32 + m as f32 / 60.0) / 12.0, m as f32 / 60.0);
    hand(g, hf, r * 0.50, (s * 0.055).max(2.0), color::BLACK, 0.0);
    hand(g, mf, r * 0.78, (s * 0.04).max(2.0), color::BLACK, 0.0);
    g.circle(cx, cy, s * 0.03, color::ORANGE);
}

/// Settings' icon: a grey gear, turned by `angle` (radians; it turns while focused).
pub fn settings_icon(g: &mut Gfx, x: f32, y: f32, s: f32, angle: f32) {
    let _keep = crate::mode::as_is();
    let r = s * 0.225;
    g.pill_gradient(x + s * 0.03, y + s * 0.03, s * 0.94, s * 0.94, r, 0xffa5a5ab, 0xff6c6c72);
    let (cx, cy) = (x + s / 2.0, y + s / 2.0);
    let (outer, inner, teeth) = (s * 0.36, s * 0.29, 12);
    let mut pts = Vec::with_capacity(teeth * 4);
    for i in 0..teeth {
        let a0 = angle + i as f32 / teeth as f32 * std::f32::consts::TAU;
        let step = std::f32::consts::TAU / teeth as f32;
        for (f, rr) in [(0.0, inner), (0.18, outer), (0.50, outer), (0.68, inner)] {
            let a = a0 + step * f;
            pts.push((cx + a.cos() * rr, cy + a.sin() * rr));
        }
    }
    g.polygon(&pts, 0xff3a3a3e);
    g.circle(cx, cy, s * 0.21, 0xff8e8e93);
    g.circle(cx, cy, s * 0.13, 0xff3a3a3e);
    g.circle(cx, cy, s * 0.07, 0xffa5a5ab);
}

// ---------------------------------------------------------------- docks

/// The side dock's width; its buttons and Home share it.
pub const DOCK_W: f32 = 112.0;
/// One dock button's circle, and the distance between buttons.
pub const DOCK_ITEM: f32 = 80.0;
pub const DOCK_STEP: f32 = 92.0;
/// How long a dock takes to fold away or come back (guide: motion 100–150 ms).
pub const DOCK_FOLD_S: f32 = 0.15;

/// `c` with its alpha multiplied by `k` (0..1).
pub fn fade(c: u32, k: f32) -> u32 {
    ((((c >> 24) as f32) * k.clamp(0.0, 1.0)) as u32) << 24 | (c & 0xffffff)
}

/// One dock button, the only drawing of one: every dock (side, bottom, folding) calls it.
/// Its glyph sits on the dock's glass (no circle of its own); A, the main action, is a
/// blue circle. The Brick key that does it is written small under the glyph, like the
/// letter on a key. Focus (moving on the dock): the button grows and gets a rim.
/// `s` scales it (folding docks shrink), `k` fades it.
pub fn dock_button(g: &mut Gfx, cx: f32, cy: f32, s: f32, glyph: &str, key: &str, tint: bool, focused: bool, k: f32) {
    let s = if focused { s * LIFT } else { s };
    let r = DOCK_ITEM / 2.0 * s;
    if tint {
        g.circle(cx, cy, r, fade(color::BLUE, k));
    } else if focused {
        g.circle(cx, cy, r, fade(color::FILL, k));
    }
    if focused {
        g.ring(cx, cy, r + 3.0, 3.0, fade(color::WHITE, k));
    }
    let c = fade(color::WHITE, k);
    // with a letter under it, the glyph moves up to make room
    let gy = if key.is_empty() { cy } else { cy - 8.0 * s };
    match glyph {
        "play" => g.play(cx + 2.0 * s, gy, 28.0 * s, c),
        "back" => g.arrow(cx - 3.0 * s, gy, 28.0 * s, c, "left"),
        "pause" => g.pause(cx, gy, 26.0 * s, c),
        gl if gl.starts_with("txt:") => {
            let t = &gl[4..];
            let n = t.chars().count();
            let size = (if n <= 1 { 34.0 } else if n <= 3 { 22.0 } else { 17.0 }) * s;
            g.text(F::Bold, size, t, cx, gy + size * 0.36, c, Align::Center);
        }
        gl => g.glyph(gl, cx, gy, 34.0 * s, c),
    }
    if !key.is_empty() && s > 0.5 {
        let kc = if tint { 0xd9ffffff } else { color::TEXT2 };
        g.text(F::Bold, size::BADGE * s, key, cx, cy + 27.0 * s, fade(kc, k), Align::Center);
    }
}

/// The dock's Home button (MENU): a glass circle as wide as the dock, at (cx, cy).
pub fn dock_home(g: &mut Gfx, cx: f32, cy: f32, d: f32) {
    dock_corner(g, cx, cy, d, "house", "");
}

/// The dock's corner circle with any glyph, and its key written under it (Home's own
/// screen puts Control Centre there: a Home button on Home would do nothing).
pub fn dock_corner(g: &mut Gfx, cx: f32, cy: f32, d: f32, glyph: &str, key: &str) {
    glass(g, cx - d / 2.0, cy - d / 2.0, d, d, d / 2.0, NONE);
    let gy = if key.is_empty() { cy } else { cy - 10.0 };
    g.glyph(glyph, cx, gy, d * 0.34, color::WHITE);
    if !key.is_empty() {
        g.text(F::Bold, size::BADGE, key, cx, cy + 32.0, color::TEXT2, Align::Center);
    }
}

/// The "−" mark on an app in Home's edit mode (iPhone's), centred at (cx, cy).
pub fn remove_mark(g: &mut Gfx, cx: f32, cy: f32) {
    let _keep = crate::mode::as_is();
    g.circle(cx, cy, 17.0, 0xf23a3a3e);
    g.ring(cx, cy, 16.0, 1.5, color::FILL);
    g.pill(cx - 8.0, cy - 1.75, 16.0, 3.5, 1.75, color::WHITE);
}

// ---------------------------------------------------------------- status

/// The status icon (iPhone Duo style): the battery as a ring with its percentage inside,
/// and Wi-Fi beside it (drawn to the left of `cx`; returns where it starts). The ring is
/// Apple's capacity gauge: the fill runs clockwise from the top to the charge left over a
/// faint track; red at 20% or less, green while charging.
pub fn status_orb(g: &mut Gfx, cx: f32, cy: f32, wifi: bool, pct: u32, charging: bool, ink: u32) -> f32 {
    use std::f32::consts::FRAC_PI_2;
    let r = 19.0;
    let stroke = 2.4;
    let p = (pct.min(100) as f32 / 100.0).max(0.03);
    let ring = if charging { color::GREEN } else if pct <= 20 { color::RED } else { ink };
    // Apple's capacity gauge: a faint full-circle track, and the fill from the top,
    // clockwise, stopping at the value. (The iPhone Duo's bottom dots are cellular
    // signal; the Brick has no cellular, so no dots.)
    g.arc(cx, cy, r, 0.0, std::f32::consts::TAU, stroke, fade(ink, 0.25));
    g.arc(cx, cy, r, -FRAC_PI_2, -FRAC_PI_2 + std::f32::consts::TAU * p, stroke, ring);
    // the percentage inside the ring, in its colour; Wi-Fi sits beside it (dim when off)
    let t = format!("{}", pct.min(100));
    g.text(F::Bold, size::BADGE, &t, cx, cy + 7.0, ring, Align::Center);
    let wx = cx - r - 20.0;
    wifi_mark(g, wx, cy + 9.0, 14.5, if wifi { ink } else { fade(ink, 0.35) });
    wx - 16.0
}

/// Wi-Fi at any size: a dot and two bands above it, fanning out from (cx, apex_y), `s` the
/// outer band's radius (the status icon's middle).
pub fn wifi_mark(g: &mut Gfx, cx: f32, apex_y: f32, s: f32, c: u32) {
    use std::f32::consts::FRAC_PI_2;
    let spread = 0.78; // half the fan's angle, about 45°
    let (a0, a1) = (-FRAC_PI_2 - spread, -FRAC_PI_2 + spread);
    let w = s * 0.23;
    g.arc(cx, apex_y, s - w / 2.0, a0, a1, w, c);
    g.arc(cx, apex_y, s * 0.6 - w / 2.0, a0, a1, w, c);
    g.circle(cx, apex_y - s * 0.12, s * 0.14, c);
}

/// Text colour on an accent fill: dark on light colours (like lime), white otherwise.
pub fn on_accent(c: u32) -> u32 {
    let (r, g, b) = (((c >> 16) & 255) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32);
    if 0.299 * r + 0.587 * g + 0.114 * b > 170.0 {
        color::BG
    } else {
        color::WHITE
    }
}
