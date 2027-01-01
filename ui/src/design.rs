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
    /// StandBy's large figures
    pub const CREAM: u32 = 0xfffffdf0;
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
    /// Noir: what is behind Control Centre fades nearly to black.
    pub const NOIR_VEIL: u32 = 0xfa000000;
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
    /// StandBy's four figures
    pub const NUMERAL: f32 = 430.0;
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

// ---------------------------------------------------------------- rounds

/// A round: a small circle with one short fact in it (design guide §18). Two of them and the
/// gap between are exactly a small widget.
pub const ROUND: f32 = (WIDGET - WGAP) / 2.0;

/// What a round says. The words must be short: a number, or three or four letters.
pub enum Round<'a> {
    /// A ring filled this far (0..1) in a colour, round a number; a small word may stand over it.
    Gauge(f32, u32, &'a str, &'a str),
    /// A small coloured word over a big one ("WED" over "30").
    Over(&'a str, u32, &'a str),
    /// A symbol in a colour over a short text.
    Mark(&'a str, u32, &'a str),
}

/// Text in a round, made smaller when it is wider than its room.
fn short(g: &mut Gfx, f: F, size: f32, s: &str, cx: f32, y: f32, room: f32, c: u32) {
    let w = g.fonts.width(f, size, s);
    g.text(f, if w > room { size * room / w } else { size }, s, cx, y, c, Align::Center);
}

/// What a round of diameter `d` holds, without the circle itself (that is glass on Home and the
/// lock screen, and the app's own card colour in an app).
pub fn round_in(g: &mut Gfx, x: f32, y: f32, d: f32, what: &Round) {
    let (cx, cy, k) = (x + d / 2.0, y + d / 2.0, d / 140.0);
    let small = d < 110.0; // (in a list, with its name under it: only the fact itself fits)
    match *what {
        Round::Gauge(part, c, over, text) => {
            let (r, top) = (d / 2.0 - 15.0 * k, -std::f32::consts::FRAC_PI_2);
            g.ring(cx, cy, r, 9.0 * k, color::FILL);
            g.arc(cx, cy, r, top, top + std::f32::consts::TAU * part.clamp(0.01, 1.0), 9.0 * k, c);
            if over.is_empty() || small {
                short(g, F::Bold, size::TITLE3, text, cx, cy + 13.0, 1.4 * r, color::WHITE);
            } else {
                short(g, F::Bold, size::CAPTION, over, cx, cy - 10.0, 1.3 * r, color::TEXT2);
                short(g, F::Bold, size::TITLE3, text, cx, cy + 27.0, 1.3 * r, color::WHITE);
            }
        }
        Round::Over(_, _, text) if small => short(g, F::Bold, size::TITLE3, text, cx, cy + 13.0, d * 0.7, color::WHITE),
        Round::Over(over, c, text) => {
            short(g, F::Bold, size::CAPTION, over, cx, cy - 18.0 * k, d * 0.72, c);
            short(g, F::Bold, size::TITLE1, text, cx, cy + 34.0 * k, d * 0.76, color::WHITE);
        }
        Round::Mark(glyph, c, text) => {
            g.glyph(glyph, cx, cy - 22.0 * k, 44.0 * k, c);
            short(g, F::Bold, size::HEADLINE, text, cx, cy + 38.0 * k, d * 0.7, color::WHITE);
        }
    }
}

/// A round on glass.
pub fn round(g: &mut Gfx, x: f32, y: f32, d: f32, what: &Round) {
    glass(g, x, y, d, d, d / 2.0, WIDGET_TINT);
    round_in(g, x, y, d, what);
}

/// Where the rounds of a widget go: as many as its box takes, in reading order.
pub fn rounds(x: f32, y: f32, w: f32, h: f32) -> Vec<(f32, f32)> {
    let n = |room: f32| ((room + WGAP) / (ROUND + WGAP)).round().max(1.0) as usize;
    let (cols, rows) = (n(w), n(h));
    (0..cols * rows).map(|i| (x + (i % cols) as f32 * (ROUND + WGAP), y + (i / cols) as f32 * (ROUND + WGAP))).collect()
}

/// The battery as a round: green, red when it is low.
pub fn battery_round(g: &mut Gfx, x: f32, y: f32, d: f32) {
    let (pct, charging) = saranpod_hw::battery();
    let c = if gfx::noir() && (charging || pct > 20) { color::WHITE } else if charging || pct > 20 { color::GREEN } else { color::RED };
    round(g, x, y, d, &Round::Gauge(pct as f32 / 100.0, c, "", &pct.to_string()));
}

/// Today as a round: "WED" over "30".
pub fn date_round(g: &mut Gfx, x: f32, y: f32, d: f32, c: u32) {
    let (week, day, _) = crate::date();
    let name = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"][week as usize % 7];
    round(g, x, y, d, &Round::Over(name, if gfx::noir() { color::WHITE } else { c }, &day.to_string()));
}

/// A round on the right edge of a full screen (the lock screen, StandBy).
pub const EDGE_ROUND: f32 = 140.0;
pub const EDGE_X: f32 = W as f32 - 48.0 - EDGE_ROUND;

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

/// Names turn dark on a wallpaper brighter than this (they have a shadow: white reads for long).
const NAMES_DARK_FROM: u32 = 160;

/// The name under a tile whose resting top-left is (x, y) and width `w`: white with a soft
/// shadow on a dark wallpaper, near black with a soft light on a bright one.
pub fn name(g: &mut Gfx, s: &str, x: f32, y: f32, w: f32, room: f32, on: bool) {
    let t = g.fit(F::Semi, NAME, s, room);
    let tw = g.fonts.width(F::Semi, NAME, &t);
    // a page of icons has one colour for all its names, by how bright the wallpaper is as a
    // whole; anywhere else the name goes by what is right behind it
    let dark = match crate::mode::behind(0.0, 96.0, crate::gfx::W as f32 - 1.0, crate::gfx::H as f32 - 97.0) {
        Some(lum) => lum > NAMES_DARK_FROM,
        None => g.wants_dark(x + (w - tw) / 2.0, y + w + 12.0, tw, 28.0),
    };
    let _keep = crate::mode::as_is();
    let (ink, halo) = if dark { (color::ON_SELECTED, color::HALO) } else { (if on { color::WHITE } else { color::TEXT_SOFT }, color::SHADOW) };
    for (dx, dy) in [(0.0, 2.0), (-1.5, 0.5), (1.5, 0.5)] {
        g.text(F::Semi, NAME, &t, x + w / 2.0 + dx, y + w + 34.0 + dy, halo, Align::Center);
    }
    g.text(F::Semi, NAME, &t, x + w / 2.0, y + w + 34.0, ink, Align::Center);
}

/// An app's place in a grid: the glass tile, or with the boxes off (Settings › Home Screen)
/// just its room; the glow shows where you are either way.
pub fn slot(g: &mut Gfx, x: f32, y: f32, w: f32, tint: u32, k: f32, boxed: bool) -> (f32, f32, f32) {
    if boxed {
        let (x, y, w, _) = tile(g, x, y, w, w, tint, k);
        return (x, y, w);
    }
    let (x, y, w, h) = lifted(x, y, w, w, k);
    if k > 0.5 {
        focus(g, x, y, w, h, 0.0);
    }
    (x, y, w)
}

/// An app's picture without a box: bigger, as nothing frames it.
pub fn art_bare(x: f32, y: f32, w: f32) -> (f32, f32, f32) {
    let s = w * 0.94;
    (x + (w - s) / 2.0, y + (w - s) / 2.0, s)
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

/// The body of an app's own icon: one shape for all of them (whatever corners the glass has),
/// a little lighter at the top.
pub fn icon_body(g: &mut Gfx, x: f32, y: f32, s: f32, base: u32) {
    let (x, y, s) = (x + s * 0.03, y + s * 0.03, s * 0.94);
    let up = |shift: u32| { let v = base >> shift & 255; (v + (255 - v) * 24 / 100) << shift };
    g.polygon_gradient(&squircle(x, y, s), y, y + s, color::BLACK | up(16) | up(8) | up(0), base);
}

/// The top of an icon in another colour, down to `part` of its height.
pub fn icon_top(g: &mut Gfx, x: f32, y: f32, s: f32, part: f32, c: u32) {
    let (x, y, s) = (x + s * 0.03, y + s * 0.03, s * 0.94);
    let pts: Vec<(f32, f32)> = squircle(x, y, s).into_iter().map(|(px, py)| (px, py.min(y + s * part))).collect();
    g.polygon(&pts, c);
}

/// Clock's icon: a white face on black showing the time it is now (local `h`, `m`). It
/// changes once a minute; a second hand would redraw the screen every second (battery).
pub fn clock_icon(g: &mut Gfx, x: f32, y: f32, s: f32, h: u32, m: u32) {
    let _keep = crate::mode::as_is();
    g.polygon(&squircle(x + s * 0.03, y + s * 0.03, s * 0.94), color::BLACK);
    let (cx, cy, r) = (x + s / 2.0, y + s / 2.0, s * 0.415);
    g.circle(cx, cy, r, color::WHITE);
    let num = s * 0.115;
    for i in 1..=12 {
        let (sn, cs) = (i as f32 / 12.0 * std::f32::consts::TAU).sin_cos();
        g.text(F::Semi, num, &i.to_string(), cx + sn * r * 0.80, cy - cs * r * 0.80 + num * 0.36, color::BLACK, Align::Center);
    }
    // a thin neck at the middle, then the hand itself
    let hand = |g: &mut Gfx, turn: f32, len: f32| {
        let (sn, cs) = (turn * std::f32::consts::TAU).sin_cos();
        let at = |d: f32| (cx + sn * d, cy - cs * d);
        g.line(&[at(0.0), at(r * 0.2)], (s * 0.02).max(1.0), color::BLACK);
        g.line(&[at(r * 0.2), at(len)], (s * 0.042).max(2.0), color::BLACK);
    };
    hand(g, ((h % 12) as f32 + m as f32 / 60.0) / 12.0, r * 0.52);
    hand(g, m as f32 / 60.0, r * 0.86);
    // the second hand rests: moving it would redraw Home every second, all day
    let (sn, cs) = (0.6 * std::f32::consts::TAU).sin_cos();
    g.circle(cx, cy, s * 0.028, color::BLACK);
    g.line(&[(cx - sn * r * 0.2, cy + cs * r * 0.2), (cx + sn * r * 0.9, cy - cs * r * 0.9)], (s * 0.012).max(1.0), color::ORANGE);
    g.circle(cx, cy, s * 0.018, color::ORANGE);
}

/// Settings' icon: a grey gear, turned by `angle` (radians; it turns while focused).
pub fn settings_icon(g: &mut Gfx, x: f32, y: f32, s: f32, angle: f32) {
    const DARK: u32 = 0xff3a3a3e;
    const PLATE: u32 = 0xffc4c4c9;
    let _keep = crate::mode::as_is();
    let sq = squircle(x + s * 0.03, y + s * 0.03, s * 0.94);
    g.polygon(&sq, PLATE);
    let (cx, cy) = (x + s / 2.0, y + s / 2.0);
    let round = std::f32::consts::TAU;
    // a wheel of fine teeth, its rim, three spokes and the hub
    const TEETH: usize = 36;
    let pts: Vec<(f32, f32)> = (0..TEETH).flat_map(|i| [(0.0, 0.352), (0.2, 0.392), (0.5, 0.392), (0.7, 0.352)].map(|(f, r)| {
        let a = angle + (i as f32 + f) / TEETH as f32 * round;
        (cx + a.cos() * r * s, cy + a.sin() * r * s)
    })).collect();
    g.polygon(&pts, DARK);
    g.ring(cx, cy, s * 0.325, s * 0.014, PLATE);
    g.circle(cx, cy, s * 0.272, PLATE);
    for i in 0..3 {
        let a = angle + i as f32 / 3.0 * round - round / 4.0;
        g.line(&[(cx, cy), (cx + a.cos() * s * 0.29, cy + a.sin() * s * 0.29)], s * 0.05, DARK);
    }
    g.circle(cx, cy, s * 0.095, DARK);
    g.circle(cx, cy, s * 0.05, PLATE);
}

/// The rounded square of a phone's app icon: its sides run into the corners without a seam.
/// The same whatever the Shape setting, as an icon is a picture, not a card.
fn squircle(x: f32, y: f32, s: f32) -> Vec<(f32, f32)> {
    let h = s / 2.0;
    (0..96).map(|i| {
        let (sn, cs) = (i as f32 / 96.0 * std::f32::consts::TAU).sin_cos();
        let p = |v: f32| v.signum() * v.abs().powf(2.0 / 5.0) * h;
        (x + h + p(cs), y + h + p(sn))
    }).collect()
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

/// Text colour on an accent fill: dark on light colours (like lime), white otherwise.
pub fn on_accent(c: u32) -> u32 {
    let (r, g, b) = (((c >> 16) & 255) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32);
    if 0.299 * r + 0.587 * g + 0.114 * b > 170.0 {
        color::BG
    } else {
        color::WHITE
    }
}
