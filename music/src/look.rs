//! Saran Music's library, as approved on 28 Dec: tabs at the top (L1/R1), Listen Now (a hero
//! album and a shelf of covers), Albums as a cover grid, Artists and Playlists as clean
//! full-width lists. Names are cleaned (download-site junk hidden) and sorted letters first.
use crate::api::{Entry, Kind};
use crate::{App, Row};
use saranpod_ui::design::{self, color, size};
use saranpod_ui::gfx::{self, Align, Gfx, F, H, W};
use saranpod_ui::widgets as wd;

pub const TABS: [&str; 5] = ["Listen Now", "Albums", "Artists", "Songs", "Playlists"];
/// Albums across in the grid.
pub const COLS: usize = 4;
const M: f32 = design::MARGIN;
const TOP: f32 = 96.0; // content starts under the tabs

#[derive(Clone, Copy, PartialEq)]
pub enum View {
    List,
    Grid,
    Shelf,
}

// ---------------------------------------------------------------- names

const JUNK: [&str; 8] = ["www.", ".com", ".net", ".mobi", "download", "mp3", "krazywap", "cinemelody"];

fn junk(s: &str) -> bool {
    let l = s.to_lowercase();
    JUNK.iter().any(|j| l.contains(j))
}

/// A name without download-site junk ("(www.x.com)", "- www.x.mobi") or " - Single".
pub fn clean(name: &str) -> String {
    let mut out = String::new();
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '(' || c == '[' {
            let close = if c == '(' { ')' } else { ']' };
            let inner: String = chars.clone().take_while(|x| *x != close).collect();
            if junk(&inner) {
                for _ in 0..inner.chars().count() + 1 {
                    chars.next();
                }
                continue;
            }
        }
        out.push(c);
    }
    let mut s = out.replace(" - Single", "").replace(" - EP", "");
    // a trailing "- www.site.mobi"
    if let Some(i) = s.find(" - ").filter(|i| junk(&s[*i..])) {
        s.truncate(i);
    }
    let s = s.trim_matches(|c: char| c.is_whitespace() || c == '-' || c == '"' || c == '\'').to_string();
    if s.is_empty() || junk(&s) {
        name.trim().to_string()
    } else {
        s
    }
}

/// Sort: letters first (ignoring "The" and leading marks), then numbers, then the rest;
/// download-site junk last.
pub fn sort_key(name: &str) -> (u8, String) {
    let l = name.to_lowercase();
    let l = l.strip_prefix("the ").unwrap_or(&l);
    let t: String = l.chars().skip_while(|c| !c.is_alphanumeric()).collect();
    let group = if junk(name) {
        3
    } else if t.chars().next().is_some_and(|c| c.is_alphabetic()) {
        0
    } else if t.chars().next().is_some_and(|c| c.is_numeric()) {
        1
    } else {
        2
    };
    (group, t)
}

/// Clean and sort a list of albums or artists.
pub fn tidy(es: &mut Vec<Entry>) {
    for e in es.iter_mut() {
        if matches!(e.kind, Kind::Album | Kind::Artist) {
            e.title = clean(&e.title);
        }
    }
    es.sort_by_cached_key(|e| sort_key(&e.title));
}

// ---------------------------------------------------------------- the tab bar

/// L1 [Listen Now  Albums  Artists  Songs  Playlists] R1, a glass capsule at the top left.
pub fn tabs(g: &mut Gfx, on: usize) {
    let f = size::CAPTION;
    let ws: Vec<f32> = TABS.iter().map(|t| g.fonts.width(F::Semi, f, t) + 36.0).collect();
    let chip = 52.0;
    let total: f32 = ws.iter().sum::<f32>() + 2.0 * chip + 12.0;
    let (x0, y) = (M, 20.0); // the shuffle chip has the right end
    design::glass(g, x0, y, total, 48.0, 24.0, color::FILL);
    design::key_chip(g, x0 + 10.0, y + 10.0, 28.0, "L1");
    let mut x = x0 + chip + 6.0;
    for (i, t) in TABS.iter().enumerate() {
        if i == on {
            g.pill(x, y + 5.0, ws[i], 38.0, 19.0, color::SELECTED);
        }
        g.text(F::Semi, f, t, x + 18.0, y + 33.0, if i == on { color::ON_SELECTED } else { color::TEXT_SOFT }, Align::Left);
        x += ws[i];
    }
    design::key_chip(g, x + 8.0, y + 10.0, 28.0, "R1");
}

// ---------------------------------------------------------------- shared bits

fn backdrop(g: &mut Gfx, app: &mut App) {
    if wall_on(app) {
        return album_wall(g, app);
    }
    match &app.wall {
        Some(p) if saranpod_ui::mode::clear() => return g.backdrop_layer(p, color::DIM_ART), // softened, not dimmed
        Some(p) => g.image(p, 0.0, 0.0, W as f32, H as f32, 0.0, 1.0),
        None => g.rect(0.0, 0.0, W as f32, H as f32, color::NIGHT),
    }
    g.rect(0.0, 0.0, W as f32, H as f32, color::DIM_ART);
}

/// The album wall shows on list pages (not the Albums grid, already all covers).
pub fn wall_on(app: &App) -> bool {
    app.prefs.art != 0 && !saranpod_ui::mode::clear() && !app.now && !app.art_ids.is_empty() && app.stack.last().is_some_and(|p| p.view != View::Grid)
}

/// The newest albums' covers in rows that drift slowly (across, or up and down), dimmed so
/// the text in front stays easy to read.
fn album_wall(g: &mut Gfx, app: &mut App) {
    const TILE: f32 = 196.0;
    const GAP: f32 = 12.0;
    const SPEED: f32 = 14.0; // points a second: slow enough to read over
    g.rect(0.0, 0.0, W as f32, H as f32, color::NIGHT);
    let step = TILE + GAP;
    // stops where it is once it rests (last press + WALL_IDLE)
    let rested = app.last_input.elapsed().saturating_sub(std::time::Duration::from_secs(crate::WALL_IDLE));
    let t = app.art_t.elapsed().saturating_sub(rested).as_secs_f32();
    let off = (t * SPEED) % step;
    let across = app.prefs.art == 1;
    let n = app.art_ids.len();
    let (cols, rows) = ((W as f32 / step) as usize + 2, (H as f32 / step) as usize + 2);
    for r in 0..rows {
        for c in 0..cols {
            // every other row (or column) goes the other way, so the wall weaves
            let dir = if (if across { r } else { c }) % 2 == 0 { 1.0 } else { -1.0 };
            let (mut x, mut y) = (c as f32 * step, r as f32 * step);
            if across {
                x += dir * off - step;
            } else {
                y += dir * off - step;
            }
            let id = app.art_ids[(r * 7 + c * 3) % n].clone();
            if let Some(img) = app.cover(&id, 200) {
                g.image(&img, x, y, TILE, TILE, 18.0, 1.0);
            } else {
                g.pill(x, y, TILE, TILE, 18.0, color::FILL2);
            }
        }
    }
    g.rect(0.0, 0.0, W as f32, H as f32, color::WALL_DIM);
    if saranpod_ui::mode::light() {
        g.rect(0.0, 0.0, W as f32, H as f32, color::WALL_MILK); // dark text needs a calmer wall than white does
    }
}

/// A cover (or its placeholder) at x, y, size s.
fn cover(g: &mut Gfx, app: &mut App, id: &str, x: f32, y: f32, s: f32, r: f32, glyph: &str) {
    let req = if s > 200.0 { 300 } else { 200 };
    match app.cover(id, req) {
        Some(img) => g.image(&img, x, y, s, s, r, 1.0),
        None => {
            g.pill(x, y, s, s, r, color::FILL2);
            g.glyph(glyph, x + s / 2.0, y + s / 2.0, s * 0.36, color::GLYPH_FAINT);
        }
    }
}

fn msg_line(g: &mut Gfx, app: &App, y: f32) {
    let p = app.stack.last().unwrap();
    let msg = p.error.clone().unwrap_or_else(|| if p.loading { "Loading…".into() } else { "Nothing here".into() });
    g.text(F::Semi, size::BODY, &msg, W as f32 / 2.0, y, color::TEXT_DIM, Align::Center);
}

/// X shuffles what is here, on every library screen: said at the top right.
fn shuffle_chip(g: &mut Gfx) {
    let (w, y) = (82.0, 20.0);
    let x = W as f32 - M - w; // level with the lists below
    design::glass(g, x, y, w, 48.0, 24.0, color::FILL);
    design::key_chip(g, x + 10.0, y + 10.0, 28.0, "X");
    g.glyph("shuffle", x + w - 25.0, y + 24.0, 24.0, color::WHITE);
}

/// The album on Listen Now's card is the one playing.
pub fn hero_playing(app: &App) -> bool {
    let hero = app.stack.last().and_then(|p| p.hero.as_ref());
    hero.is_some_and(|h| app.state.song.as_ref().is_some_and(|s| s.album == h.title))
}

/// The playing song's cover, round, in the top bar of every page: Up from the first row and A
/// open Now Playing. (The way there without a shortcut button.)
pub fn np_button(g: &mut Gfx, app: &App) {
    if app.state.song.is_none() {
        return;
    }
    // between the tabs and X; left of the status icons on an album's page
    let x = if app.stack.last().is_some_and(|p| p.collection) { 800.0 } else { 824.0 };
    let (y, s) = (20.0, 48.0);
    let r = s / 2.0;
    // in focus the top bar becomes the song: what A opens, over nothing on the page
    if let Some(song) = app.state.song.as_ref().filter(|_| app.top) {
        let w = x + s - M;
        // dark in both modes, and the tabs do not show through it
        let _keep = saranpod_ui::mode::as_is();
        g.pill(M, y, w, s, r, color::BLACK);
        g.pill(M, y, w, s, r, color::RAISED);
        design::key_chip(g, M + 10.0, y + 10.0, 28.0, "A");
        let base = y + 33.0;
        let at = M + 50.0 + g.text(F::Semi, size::CAPTION, "Now Playing", M + 50.0, base, color::WHITE, Align::Left) + 16.0;
        let name = g.fit(F::Med, size::CAPTION, &format!("{} · {}", clean(&song.title), song.artist), x - 16.0 - at);
        g.text(F::Med, size::CAPTION, &name, at, base, color::TEXT2, Align::Left);
    }
    match app.art.as_ref() {
        Some(a) => g.image(a, x, y, s, s, r, 1.0),
        None => {
            g.pill(x, y, s, s, r, color::RAISED);
            g.glyph("note", x + r, y + r, 24.0, color::WHITE);
        }
    }
    if app.top {
        design::focus(g, M, y, x + s - M, s, r);
    }
}

/// The top of a library screen: the tabs at the root, else Back and the title.
fn header(g: &mut Gfx, app: &App) {
    shuffle_chip(g);
    if app.stack.len() == 1 {
        tabs(g, app.tab);
    } else {
        let back = app.stack[app.stack.len() - 2].title.clone();
        g.arrow(M + 6.0, 44.0, 20.0, saranpod_ui::theme::accent(), "left");
        let b = g.fit(F::Semi, size::CAPTION, &back, 300.0);
        g.text(F::Semi, size::CAPTION, &b, M + 26.0, 53.0, saranpod_ui::theme::accent(), Align::Left);
        let t = app.stack.last().unwrap().title.clone();
        let tf = g.fit(F::Bold, size::TITLE3, &t, W as f32 - 2.0 * M - 420.0);
        g.text(F::Bold, size::TITLE3, &tf, W as f32 / 2.0, 56.0, color::WHITE, Align::Center);
    }
}

// ---------------------------------------------------------------- Listen Now

/// Where the shelf's covers sit: size, gap, how many show.
const SHELF_S: f32 = 176.0;
/// Play and Shuffle on the album card.
const HERO_D: f32 = 118.0;
const SHELF_GAP: f32 = 22.0;

pub fn draw_shelf(g: &mut Gfx, app: &mut App) {
    backdrop(g, app);
    header(g, app);
    let (sel, hero, rows) = {
        let p = app.stack.last().unwrap();
        (p.st.sel, p.hero.clone(), p.rows.clone())
    };
    // the hero: the album to go back to, in its own colour
    let (hx, hy, hw, hh) = (M, TOP, W as f32 - 2.0 * M, 262.0);
    if let Some(h) = hero.as_ref() {
        let img = app.cover(&h.cover, 300);
        let base = img.as_deref().map(gfx::avg_color).unwrap_or(color::NO_ART);
        // the card follows the Look (Liquid / Glass / Noir), tinted with the album's colour
        // (light mode: a pale one, for its dark text)
        let tint = color::tint(if saranpod_ui::mode::light() { gfx::lighten(base, 205) } else { gfx::shade(base, 0.55) });
        g.shadow(hx, hy, hw, hh, 28.0, 0.8);
        design::glass(g, hx, hy, hw, hh, 28.0, tint);
        let cs = hh - 44.0;
        g.shadow(hx + 22.0, hy + 22.0, cs, cs, 18.0, 1.0);
        cover(g, app, &h.cover, hx + 22.0, hy + 22.0, cs, 18.0, "album");
        let tx = hx + 22.0 + cs + 34.0;
        let tw = hx + hw - 30.0 - 2.0 * HERO_D - 24.0 - 28.0 - tx;
        let playing = hero_playing(app);
        g.text(F::Bold, size::CAPTION, if playing { "PLAYING" } else { "JUMP BACK IN" }, tx, hy + 60.0, color::ON_ART2, Align::Left);
        let t = clean(&h.title);
        // (a long name takes two lines)
        let lines = wd::wrap(g, F::Bold, size::TITLE2, &t, tw, 2);
        for (i, l) in lines.iter().enumerate() {
            let l = g.fit(F::Bold, size::TITLE2, l, tw);
            g.text(F::Bold, size::TITLE2, &l, tx, hy + 112.0 + i as f32 * 46.0, color::WHITE, Align::Left);
        }
        let sf = g.fit(F::Med, size::CAPTION, &h.sub, tw);
        g.text(F::Med, size::CAPTION, &sf, tx, hy + 112.0 + (lines.len() - 1) as f32 * 46.0 + 42.0, color::GLYPH_DIM, Align::Left);
        // Play and Shuffle: rounds at the card's right edge, their names under them
        // (it plays already: the button goes to it, instead of starting it over)
        for (i, (glyph, word)) in [(if playing { "note" } else { "play" }, if playing { "Playing" } else { "Play" }), ("shuffle", "Shuffle")].into_iter().enumerate() {
            let (x, y) = (hx + hw - 30.0 - (2 - i) as f32 * HERO_D - (1 - i) as f32 * 24.0, hy + 52.0);
            let (cx, cy) = (x + HERO_D / 2.0, y + HERO_D / 2.0);
            g.circle(cx, cy, HERO_D / 2.0, if i == 0 { color::SELECTED } else { color::FILL2 });
            let ink = if i == 0 { color::ON_SELECTED } else { color::WHITE };
            if glyph == "play" {
                g.play(cx + 3.0, cy, 42.0, ink);
            } else {
                g.glyph(glyph, cx, cy, 48.0, ink);
            }
            g.text(F::Semi, size::CAPTION, word, cx, y + HERO_D + 38.0, color::WHITE, Align::Center);
            if sel == i && !app.top {
                design::focus(g, x, y, HERO_D, HERO_D, HERO_D / 2.0);
            }
        }
    } else {
        design::glass(g, hx, hy, hw, hh, 28.0, design::NONE);
        msg_line(g, app, hy + hh / 2.0 + 10.0);
    }
    // the shelf: Recently Added, running off the right edge when there is more
    let sy = hy + hh + 34.0;
    g.text(F::Bold, size::TITLE3, "Recently Added", M, sy + 30.0, color::WHITE, Align::Left);
    let n = rows.len();
    let fit = ((W as f32 - 2.0 * M + SHELF_GAP) / (SHELF_S + SHELF_GAP)) as usize; // fully shown
    let cur = sel.saturating_sub(2);
    let first = if sel >= 2 { cur.saturating_sub(fit.saturating_sub(2)) } else { 0 }.min(n.saturating_sub(fit));
    for (k, i) in (first..n).take(fit + 1).enumerate() {
        let Row::E(e) = &rows[i] else { continue };
        let x = M + k as f32 * (SHELF_S + SHELF_GAP);
        let y = sy + 54.0;
        cover(g, app, &e.cover, x, y, SHELF_S, 14.0, "album");
        let t = g.fit(F::Semi, size::CAPTION, &clean(&e.title), SHELF_S);
        g.text(F::Semi, size::CAPTION, &t, x, y + SHELF_S + 34.0, color::WHITE, Align::Left);
        let s = g.fit(F::Med, size::CAPTION, &e.sub, SHELF_S);
        g.text(F::Med, size::CAPTION, &s, x, y + SHELF_S + 66.0, color::TEXT2, Align::Left);
        if sel >= 2 && i == cur && !app.top {
            design::focus(g, x, y, SHELF_S, SHELF_S, 14.0);
        }
    }
}

/// Listen Now's d-pad: 0 Play, 1 Shuffle, 2.. the shelf.
pub fn shelf_move(sel: usize, n_shelf: usize, dx: i32, dy: i32) -> usize {
    if sel < 2 {
        if dy > 0 && n_shelf > 0 {
            return 2;
        }
        if dx != 0 {
            return if dx > 0 { 1 } else { 0 };
        }
        return sel;
    }
    if dy < 0 {
        return 0;
    }
    let i = (sel - 2) as i32 + dx;
    2 + i.clamp(0, n_shelf.saturating_sub(1) as i32) as usize
}

// ---------------------------------------------------------------- the grid

const GRID_S: f32 = 208.0;
const GRID_ROWH: f32 = GRID_S + 92.0;

pub fn draw_grid(g: &mut Gfx, app: &mut App) {
    backdrop(g, app);
    header(g, app);
    let (sel, rows) = {
        let p = app.stack.last().unwrap();
        (p.st.sel, p.rows.clone())
    };
    let n = rows.len();
    if n == 0 {
        return msg_line(g, app, H as f32 / 2.0);
    }
    let gap = (W as f32 - 2.0 * M - COLS as f32 * GRID_S) / (COLS as f32 - 1.0);
    // two rows show; the grid moves a row at a time to keep the focus in view
    let row = sel / COLS;
    let first_row = row.saturating_sub(1);
    for i in (first_row * COLS..n).take(COLS * 3) {
        let Row::E(e) = &rows[i] else { continue };
        let (c, r) = (i % COLS, i / COLS - first_row);
        let (x, y) = (M + c as f32 * (GRID_S + gap), TOP + 4.0 + r as f32 * GRID_ROWH);
        if y > H as f32 {
            break;
        }
        let glyph = if matches!(e.kind, Kind::Playlist) { "playlist" } else { "album" };
        cover(g, app, &e.cover, x, y, GRID_S, 16.0, glyph);
        let t = g.fit(F::Semi, size::CAPTION, &e.title, GRID_S);
        g.text(F::Semi, size::CAPTION, &t, x, y + GRID_S + 34.0, color::WHITE, Align::Left);
        let s = g.fit(F::Med, size::CAPTION, &e.sub, GRID_S);
        g.text(F::Med, size::CAPTION, &s, x, y + GRID_S + 66.0, color::TEXT2, Align::Left);
        if i == sel && !app.top {
            design::focus(g, x, y, GRID_S, GRID_S, 16.0);
        }
    }
}

pub fn grid_move(sel: usize, n: usize, dx: i32, dy: i32) -> usize {
    if n == 0 {
        return 0;
    }
    let s = sel as i32 + dx + dy * COLS as i32;
    s.clamp(0, n as i32 - 1) as usize
}

// ---------------------------------------------------------------- lists

const ROWH: f32 = 90.0;

/// Artists, Playlists, songs: full width, a round face or cover on each row.
pub fn draw_rows(g: &mut Gfx, app: &mut App) {
    backdrop(g, app);
    header(g, app);
    // Songs: its first two rows are buttons side by side, so there is one row less than items
    let (sel, n, pair) = {
        let p = app.stack.last().unwrap();
        let pair = p.st.pair && p.rows.len() > 1;
        (if pair { p.st.sel.saturating_sub(1) } else { p.st.sel }, p.rows.len() - pair as usize, pair)
    };
    let y0 = TOP;
    if n == 0 {
        return msg_line(g, app, H as f32 / 2.0);
    }
    let fit = ((H as f32 - y0 - 8.0) / ROWH) as usize;
    let first = sel.saturating_sub(fit.saturating_sub(2)).min(n.saturating_sub(fit));
    // only the rows on screen (Songs has thousands)
    let rows: Vec<Row> = app.stack.last().unwrap().rows.iter().skip(first + (pair && first > 0) as usize).take(fit + 2).cloned().collect();
    let current = app.state.song.as_ref().map(|s| s.id.clone()).unwrap_or_default();
    let right = W as f32 - M;
    // the letter you are in, big and faint, on the right (artists)
    if let Some(Row::E(e @ Entry { kind: Kind::Artist, .. })) = rows.get(sel - first) {
        let k = sort_key(&e.title);
        let l = if k.0 == 0 { k.1.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default() } else { "#".into() };
        g.text(F::Bold, size::TITLE1 * 2.3, &l, right - 50.0, y0 + 110.0, color::TEXT4, Align::Right);
    }
    let rw = right - M;
    for (k, i) in (first..n).take(fit + 1).enumerate() {
        let y = y0 + k as f32 * ROWH;
        let on = i == sel && !app.top;
        if pair && i == 0 {
            let at = app.stack.last().unwrap().st.sel;
            let bw = (rw - 16.0) / 2.0;
            for (b, r) in rows.iter().take(2).enumerate() {
                let Row::Menu(t, _, gl) = r else { continue };
                let x = M + b as f32 * (bw + 16.0);
                design::glass(g, x, y, bw, 68.0, 34.0, color::FILL);
                let l = g.fit(F::Semi, size::CAPTION, t, bw - 84.0);
                let lw = g.fonts.width(F::Semi, size::CAPTION, &l);
                let tx = x + (bw - lw) / 2.0 + 18.0;
                g.glyph(gl, tx - 26.0, y + 34.0, 28.0, color::WHITE);
                g.text(F::Semi, size::CAPTION, &l, tx, y + 43.0, color::WHITE, Align::Left);
                if at == b && !app.top {
                    design::focus(g, x, y, bw, 68.0, 34.0);
                }
            }
            continue;
        }
        let item = &rows[k + (pair && first == 0) as usize];
        if on {
            design::glass(g, M - 12.0, y - 4.0, rw + 24.0, ROWH - 6.0, 22.0, design::NONE);
        }
        let (cx, cy) = (M + 32.0, y + 38.0);
        let (title, sub, more, playing) = match item {
            Row::Menu(t, a, gl) => {
                g.circle(cx, cy, 32.0, saranpod_ui::theme::accent());
                g.glyph(gl, cx, cy, 30.0, color::WHITE);
                (t.to_string(), String::new(), *a != "shuffle", false)
            }
            Row::Play | Row::Shuffle | Row::Download => {
                let play = matches!(item, Row::Play);
                g.circle(cx, cy, 32.0, color::FILL);
                g.glyph(if play { "play" } else { "shuffle" }, cx, cy, 28.0, color::WHITE);
                ((if play { "Play" } else { "Shuffle" }).to_string(), String::new(), false, false)
            }
            Row::E(e) => {
                let round = matches!(e.kind, Kind::Artist);
                match app.cover(&e.cover, 200) {
                    Some(img) if !(round && e.cover.is_empty()) => g.image(&img, cx - 32.0, cy - 32.0, 64.0, 64.0, if round { 32.0 } else { 10.0 }, 1.0),
                    _ if round => {
                        // a face: the initials on the name's own colour
                        let hue = e.title.bytes().map(|b| b as u32).sum::<u32>() % 360;
                        g.circle(cx, cy, 32.0, hsv(hue as f32, 0.45, 0.55));
                        let ini: String = e.title.split_whitespace().take(2).filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).collect::<String>().to_uppercase();
                        g.text(F::Bold, size::CAPTION, &ini, cx, cy + 10.0, color::WHITE, Align::Center);
                    }
                    _ => {
                        g.pill(cx - 32.0, cy - 32.0, 64.0, 64.0, 10.0, color::FILL2);
                        g.glyph(if matches!(e.kind, Kind::Playlist) { "playlist" } else { "note" }, cx, cy, 30.0, color::GLYPH_FAINT);
                    }
                }
                let playing = matches!(&e.kind, Kind::Song(s) if s.id == current);
                let sub = if matches!(e.kind, Kind::Artist) && e.sub.is_empty() { String::new() } else { e.sub.clone() };
                (e.title.clone(), sub, !matches!(e.kind, Kind::Song(_)), playing)
            }
        };
        let tx = M + 88.0;
        let took = match item {
            Row::E(Entry { kind: Kind::Song(s), .. }) => wd::song_marks(g, s.starred, app.is_dl(s), s.plays, M + rw - 10.0, y + 39.0),
            _ => 40.0,
        };
        let tw = rw - 88.0 - took - 14.0;
        let ink = if playing { saranpod_ui::theme::accent() } else { color::WHITE };
        if sub.is_empty() {
            let t = g.fit(F::Semi, size::BODY, &title, tw);
            g.text(F::Semi, size::BODY, &t, tx, y + 48.0, ink, Align::Left);
        } else {
            let t = g.fit(F::Semi, size::BODY, &title, tw);
            g.text(F::Semi, size::BODY, &t, tx, y + 36.0, ink, Align::Left);
            let s = g.fit(F::Med, size::CAPTION, &sub, tw);
            g.text(F::Med, size::CAPTION, &s, tx, y + 68.0, color::TEXT2, Align::Left);
        }
        if more {
            g.arrow(M + rw - 22.0, y + 40.0, 16.0, color::CHEVRON, "right");
        }
        if on {
            design::focus(g, M - 12.0, y - 4.0, rw + 24.0, ROWH - 6.0, 22.0);
        } else if k + 1 < fit && i + 1 < n && i + 1 != sel {
            g.rect(tx, y + ROWH - 5.0, rw - 88.0, 1.0, color::ROW_LINE);
        }
    }
    if !app.sys.wifi() && !crate::api::no_server() {
        wd::no_wifi(g, "No Wi-Fi · only songs on this Brick play");
    }
}

fn hsv(h: f32, s: f32, v: f32) -> u32 {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to = |v: f32| (((v + m) * 255.0) as u32).min(255);
    color::BLACK | (to(r) << 16) | (to(g) << 8) | to(b)
}
