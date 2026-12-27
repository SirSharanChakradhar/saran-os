//! One place for Saran's grid sizes and the glass tile every grid draws.
//!
//! The sizes keep the iPhone's proportions on the Brick's 1024×768: three small widgets
//! across, and six apps a row under them (a small widget covers two icon columns; an icon is
//! 0.387 of a small widget, as 60 pt is of 155 pt). Home, the App Library and its folders all
//! take their sizes from here and draw their tiles with `tile`, so a tile's glass, shadow and
//! focus glow always share one corner radius.
use crate::gfx::{self, Align, F, Gfx, W};

/// Side margin of a grid.
pub const MARGIN: f32 = 64.0;
/// A small widget (and an App Library folder): (1024 − 2 × 64 − 2 × 28) / 3.
pub const WIDGET: f32 = 280.0;
/// Space between widgets.
pub const WGAP: f32 = 28.0;
/// An app's tile: 280 × 0.387.
pub const ICON: f32 = 108.0;
/// Apps in a row.
pub const COLS: usize = 6;
/// One app column to the next: (896 − 108) / 5.
pub const PITCH: f32 = (W as f32 - 2.0 * MARGIN - ICON) / (COLS as f32 - 1.0);
/// One app row to the next (tile, name, gap).
pub const ROWH: f32 = 168.0;
/// Names under tiles, and a widget's second line (Saran's smallest text).
pub const NAME: f32 = 26.0;
/// A widget's main line.
pub const TITLE: f32 = 30.0;
/// Inside padding of a widget or folder.
pub const PAD: f32 = 28.0;
/// How much a focused tile grows.
pub const LIFT: f32 = 1.06;
/// Clear glass's own colour (white, faint).
pub const CLEAR: u32 = 0x1fffffff;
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

/// A tile's corner radius: from the Shape setting (Display), smaller for app tiles.
pub fn radius(w: f32, h: f32) -> f32 {
    let base = gfx::shape().radius;
    let r = if w.min(h) < WIDGET * 0.7 { base * 0.6 } else { base };
    r.min(w.min(h) / 2.0 * 0.98)
}

/// A rect grown about its centre by `k` (0 = resting, 1 = fully lifted).
pub fn lifted(x: f32, y: f32, w: f32, h: f32, k: f32) -> (f32, f32, f32, f32) {
    let s = 1.0 + (LIFT - 1.0) * k.clamp(0.0, 1.0);
    let (nw, nh) = (w * s, h * s);
    (x - (nw - w) / 2.0, y - (nh - h) / 2.0, nw, nh)
}

/// The glass itself: see-through (what is behind shows), its own colour `tint` (alpha = how
/// much), lighter at the top fading to a darker base, a thin bright rim and a lit top edge.
pub fn glass(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, r: f32, tint: u32) {
    g.pill(x, y, w, h, r, tint);
    g.pill_gradient(x, y, w, h, r, 0x26ffffff, 0x26000000); // lighter at the top, darker at the base
    g.ring_rrect(x, y, w, h, r, 1.5, 0x47ffffff);
    g.pill_gradient(x + r * 0.7, y + 0.5, w - r * 1.4, 2.0, 1.0, 0xb3ffffff, 0x00ffffff);
}

/// A whole tile: lifted by `k` (0..1), its shadow, glass and, when `k` > 0, the focus glow, all
/// with one radius. Returns where it was drawn, for what goes inside.
pub fn tile(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, tint: u32, k: f32) -> (f32, f32, f32, f32) {
    let r = radius(w, h);
    let (x, y, w, h) = lifted(x, y, w, h, k);
    g.shadow(x, y, w, h, r, 0.5 + 0.5 * k);
    glass(g, x, y, w, h, r, tint);
    if k > 0.5 {
        g.focus(x, y, w, h, r);
    }
    (x, y, w, h)
}

/// The name under a tile whose resting top-left is (x, y) and width `w`.
pub fn name(g: &mut Gfx, s: &str, x: f32, y: f32, w: f32, room: f32, on: bool) {
    let t = g.fit(F::Semi, NAME, s, room);
    g.text(F::Semi, NAME, &t, x + w / 2.0, y + w + 34.0, if on { 0xffffffff } else { 0xe6ffffff }, Align::Center);
}

/// Where an app's picture goes on a tile drawn at (x, y, w): (x, y, size).
pub fn art(x: f32, y: f32, w: f32) -> (f32, f32, f32) {
    let s = w * ICON_ART;
    (x + (w - s) / 2.0, y + (w - s) / 2.0, s)
}
