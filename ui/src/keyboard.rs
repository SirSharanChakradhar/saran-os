//! Saran's on-screen keyboard: any screen that needs text opens one, moves over the keys
//! with the D-pad and types with A. The caller maps buttons to the calls below:
//! A `press`, B `backspace`, X `space`, Y `shift`, L1/R1 `left`/`right`, START `done`, MENU cancel,
//! and for a password, SELECT `reveal`.
//!
//! Sentences get help (`Help::Words`): a strip of likely words above the keys (Up from the
//! top row, or R1 at the end of the text takes the first), a capital after a full stop, and
//! X twice for ". ". Words typed here are remembered on this Brick only. Addresses get their
//! usual pieces in the strip; passwords, names and logins get nothing and are never kept.
use crate::design::{color, size};
use crate::gfx::{Align, Gfx, F, H, W};

const ROWS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm,.-"];
/// The symbols page: every printable ASCII mark, for passwords and logins (user@uni.edu).
const SYMS: [&str; 4] = ["!@#$%^&*()", "-_=+[]{}\\|", ";:'\"<>,.?/", "`~€£¥°•…¡¿"];
/// The emoji page: one code point each, so every key is a single char.
const EMOJI: [&str; 4] = ["😀😂😍😎🥳😭😡👍🙏👋", "❤🔥✨⭐🎵🎧🎶🎸🎮📚", "☀🌙☁🌧🌈🌸🌴🐶🐱🦁", "☕🍕🍔🍰🏠🚗✈🚀⚽💡"];
// the bottom row: (label, width in keys)
const BOTTOM: [(&str, usize); 7] = [("shift", 1), ("emoji", 1), ("left", 1), ("space", 3), ("right", 1), ("delete", 1), ("Done", 2)];

/// What the strip above the keys offers.
#[derive(Clone, Copy, PartialEq)]
enum Help {
    None,
    Words,
    Address,
}
/// The strip's place among the rows: under the bottom row, so Up from the top wraps to it.
const STRIP: usize = ROWS.len() + 1;
/// Common words, the most used first.
const COMMON: &str = include_str!("words.txt");
/// Words typed before: "count word" lines, kept on this Brick.
const TYPED: &str = "typed-words";
const TYPED_MAX: usize = 600;

/// Up to three words that go on from `start`: the person's own first, then the common ones.
fn go_on(start: &str, mine: &[(u32, String)]) -> Vec<String> {
    let low = start.to_lowercase();
    let mut out: Vec<String> = vec![];
    if low.is_empty() {
        return out;
    }
    let common = COMMON.split_whitespace();
    for w in mine.iter().map(|m| m.1.as_str()).chain(common) {
        let wl = w.to_lowercase();
        if wl.len() > low.len() && wl.starts_with(&low) && !out.iter().any(|o| o.to_lowercase() == wl) {
            let mut c = w.chars();
            let first = c.next().unwrap_or(' ');
            out.push(if start.starts_with(char::is_uppercase) { first.to_uppercase().chain(c).collect() } else { w.to_string() });
            if out.len() == 3 {
                break;
            }
        }
    }
    out
}

fn typed() -> Vec<(u32, String)> {
    let t = std::fs::read_to_string(crate::conf::cache(TYPED)).unwrap_or_default();
    t.lines().filter_map(|l| l.split_once(' ')).filter_map(|(n, w)| Some((n.parse().ok()?, w.to_string()))).collect()
}

/// Remember the words of a finished sentence, the most used first. Only plain words: nothing
/// with a digit or a mark in it, which could be a code or a password.
fn learn(text: &str, mine: &mut Vec<(u32, String)>) {
    for w in text.split_whitespace() {
        let w = w.trim_matches(|c: char| ".,!?;:\"()".contains(c)).to_lowercase();
        if !(3..=20).contains(&w.chars().count()) || !w.chars().all(|c| c.is_alphabetic() || c == '\'') {
            continue;
        }
        match mine.iter_mut().find(|m| m.1 == w) {
            Some(m) => m.0 += 1,
            None => mine.push((1, w)),
        }
    }
    mine.sort_by_key(|m| std::cmp::Reverse(m.0));
    mine.truncate(TYPED_MAX);
}

pub enum Kb {
    Typing,
    Done(String),
}

pub struct Keyboard {
    pub title: String,
    pub text: String,
    row: usize,
    col: usize,
    shift: bool,
    emoji: bool, // the emoji page instead of letters
    syms: bool,  // the symbols page
    no_emoji: bool,
    keeps: bool, // Menu leaves the text as it is, for later
    secret: bool, // a password: dots, unless revealed
    reveal: bool,
    cur: usize,  // the caret, in chars from the start
    max: usize,
    help: Help,
    strip: Vec<String>, // what the strip offers now
    mine: Vec<(u32, String)>,
    auto_space: bool, // the space before the caret came with a taken word
}

impl Keyboard {
    pub fn new(title: &str, text: &str, max: usize) -> Keyboard {
        let mut k = Keyboard {
            title: title.into(),
            text: text.into(),
            row: 1,
            col: 0,
            shift: text.is_empty(),
            emoji: false,
            syms: false,
            no_emoji: false,
            keeps: false,
            secret: false,
            reveal: false,
            cur: text.chars().count(),
            max,
            help: Help::Words,
            strip: vec![],
            mine: typed(),
            auto_space: false,
        };
        k.offer();
        k
    }

    /// A password: shown as dots, starts lower case, no emoji, kept exactly as typed.
    pub fn password(mut self) -> Keyboard {
        self.secret = true;
        self.plain()
    }

    /// For logins and names: no emoji page, starts lower case, typed exactly as it is.
    pub fn plain(mut self) -> Keyboard {
        self.no_emoji = true;
        self.shift = false;
        self.help = Help::None;
        self.strip.clear();
        self
    }

    /// For web and server addresses: as `plain`, with https:// .com and the like to take.
    pub fn address(self) -> Keyboard {
        let mut k = self.plain();
        k.help = Help::Address;
        k.offer();
        k
    }

    /// Menu keeps what is written, to go on with later (the hint says so).
    pub fn keeps(mut self) -> Keyboard {
        self.keeps = true;
        self
    }

    /// Sentences, but no emoji page.
    pub fn no_emoji(mut self) -> Keyboard {
        self.no_emoji = true;
        self
    }

    /// The word being typed, up to the caret.
    fn word(&self) -> &str {
        let t = &self.text[..self.at(self.cur)];
        &t[t.rfind(|c: char| !c.is_alphanumeric() && c != '\'').map(|i| i + t[i..].chars().next().map_or(1, char::len_utf8)).unwrap_or(0)..]
    }
    fn at_end(&self) -> bool {
        self.cur == self.text.chars().count()
    }

    /// Work out the strip again after the text or the caret changed.
    fn offer(&mut self) {
        let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        self.strip = match self.help {
            Help::Words if self.at_end() => go_on(self.word(), &self.mine),
            Help::Address if self.text.is_empty() => list(&["https://", "http://", "www."]),
            Help::Address => list(&[".com", ".org", ":", "/"]),
            _ => vec![],
        };
        if self.row == STRIP {
            if self.strip.is_empty() {
                (self.row, self.col) = (1, self.col * 10 / 3);
            }
            self.col = self.col.min(if self.row == STRIP { self.strip.len() - 1 } else { 9 });
        }
    }

    /// Put the strip's piece `i` in: a word replaces what was typed of it and gets a space.
    fn take(&mut self, i: usize) {
        let Some(w) = self.strip.get(i).cloned() else { return };
        let words = self.help == Help::Words;
        let typed = if words { self.word().chars().count() } else { 0 };
        if self.text.chars().count() - typed + w.chars().count() + words as usize > self.max {
            return;
        }
        for _ in 0..typed {
            self.cut();
        }
        for c in w.chars() {
            self.put(c);
        }
        if words {
            self.put(' ');
            self.auto_space = true;
        }
        self.shift = false;
        self.offer();
    }

    /// Remove the char before the caret.
    fn cut(&mut self) {
        if self.cur > 0 {
            let b = self.at(self.cur - 1);
            self.text.remove(b);
            self.cur -= 1;
        }
    }

    /// After a space in a sentence: a lone i becomes I, and a new sentence starts big.
    fn tidy(&mut self) {
        let b = self.at(self.cur);
        let t = &self.text[..b];
        if t.ends_with(" i ") || t == "i " {
            self.text.replace_range(b - 2..b - 1, "I");
        }
        self.shift = self.text[..b].trim_end().ends_with(['.', '!', '?']);
    }

    /// SELECT on a password: show or hide it.
    pub fn reveal(&mut self) {
        self.reveal = !self.reveal;
    }

    pub fn hat(&mut self, dx: i32, dy: i32) {
        // (the strip only when it has something)
        let rows = ROWS.len() + 1 + !self.strip.is_empty() as usize;
        if dy != 0 {
            // keep roughly the same place across the wide keys
            let x = self.x_of();
            self.row = (self.row as i32 + dy).rem_euclid(rows as i32) as usize;
            self.col = self.col_at(x);
        }
        if dx != 0 {
            let n = match self.row {
                STRIP => self.strip.len(),
                r if r < ROWS.len() => 10,
                _ => BOTTOM.len(),
            };
            self.col = (self.col as i32 + dx).rem_euclid(n as i32) as usize;
        }
    }

    fn rows(&self) -> [&'static str; 4] {
        if self.emoji { EMOJI } else if self.syms { SYMS } else { ROWS }
    }

    /// The page key: letters -> symbols -> emoji (if allowed) -> letters.
    fn next_page(&mut self) {
        (self.syms, self.emoji) = match (self.syms, self.emoji) {
            (false, false) => (true, false),
            (true, _) if !self.no_emoji => (false, true),
            _ => (false, false),
        };
    }
    fn page_label(&self) -> &'static str {
        match (self.syms, self.emoji) {
            (false, false) => "#+=",
            (true, _) if !self.no_emoji => "😀",
            _ => "ABC",
        }
    }

    /// The key's left edge, in key units.
    fn x_of(&self) -> usize {
        if self.row == STRIP {
            return (self.col * 10 + 5) / self.strip.len().max(1);
        }
        if self.row < ROWS.len() { self.col } else { BOTTOM[..self.col].iter().map(|b| b.1).sum() }
    }
    fn col_at(&self, x: usize) -> usize {
        if self.row == STRIP {
            return x * self.strip.len() / 10;
        }
        if self.row < ROWS.len() {
            return x.min(9);
        }
        let mut at = 0;
        for (i, b) in BOTTOM.iter().enumerate() {
            if x < at + b.1 {
                return i;
            }
            at += b.1;
        }
        BOTTOM.len() - 1
    }

    /// Byte offset of char `i`.
    fn at(&self, i: usize) -> usize {
        self.text.char_indices().nth(i).map(|(b, _)| b).unwrap_or(self.text.len())
    }

    fn put(&mut self, c: char) {
        if self.text.chars().count() < self.max {
            let b = self.at(self.cur);
            self.text.insert(b, c);
            self.cur += 1;
        }
    }

    /// Move the caret one place; right at the end of a sentence takes the first word offered.
    pub fn left(&mut self) {
        self.cur = self.cur.saturating_sub(1);
        self.offer();
    }
    pub fn right(&mut self) {
        if self.at_end() && self.help == Help::Words {
            return self.take(0);
        }
        self.cur = (self.cur + 1).min(self.text.chars().count());
        self.offer();
    }

    /// A: type the focused key.
    pub fn press(&mut self) -> Kb {
        if self.row == STRIP {
            self.take(self.col);
            return Kb::Typing;
        }
        if self.row < ROWS.len() {
            let c = self.rows()[self.row].chars().nth(self.col).unwrap_or(' ');
            // a mark goes straight after a word taken from the strip
            if self.auto_space && ".,!?;:".contains(c) {
                self.cut();
            }
            self.auto_space = false;
            self.put(if self.shift && !self.emoji { c.to_ascii_uppercase() } else { c });
            self.shift = false;
            self.offer();
            return Kb::Typing;
        }
        match BOTTOM[self.col].0 {
            "shift" => self.shift = !self.shift,
            "emoji" => self.next_page(),
            "space" => self.space(),
            "delete" => self.backspace(),
            "left" => self.left(),
            "right" => self.right(),
            _ => return self.done(),
        }
        Kb::Typing
    }
    /// Delete the char before the caret.
    pub fn backspace(&mut self) {
        self.cut();
        self.auto_space = false;
        self.offer();
    }
    pub fn space(&mut self) {
        // the word taken from the strip brought its space already
        if std::mem::take(&mut self.auto_space) {
            return;
        }
        if self.help == Help::Words {
            let t = &self.text[..self.at(self.cur)];
            if t.ends_with(' ') && t.trim_end().ends_with(char::is_alphanumeric) && t.len() - t.trim_end().len() == 1 {
                self.cut();
                self.put('.');
            }
        }
        self.put(' ');
        if self.help == Help::Words {
            self.tidy();
        }
        self.offer();
    }
    pub fn shift(&mut self) {
        self.shift = !self.shift;
    }
    pub fn done(&self) -> Kb {
        if self.help == Help::Words && !self.text.trim().is_empty() {
            let mut mine = typed();
            learn(&self.text, &mut mine);
            let lines: String = mine.iter().map(|(n, w)| format!("{n} {w}\n")).collect();
            let _ = std::fs::write(crate::conf::cache(TYPED), lines);
        }
        // a password keeps its spaces; a name loses stray ones
        Kb::Done(if self.secret { self.text.clone() } else { self.text.trim().to_string() })
    }

    /// What the text box shows: dots for a hidden password, with the last letter visible.
    fn shown(&self) -> String {
        if !self.secret || self.reveal {
            return self.text.clone();
        }
        let n = self.text.chars().count();
        let mut s: String = "•".repeat(n.saturating_sub(1));
        if let Some(c) = self.text.chars().last() {
            s.push(if self.cur == n { c } else { '•' });
        }
        s
    }

    /// The keyboard's panel.
    fn panel(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, r: f32) {
        g.solid(x, y, w, h, r, 0xf21c1c1f);
        g.pill(x + 1.0, y + 1.0, w - 2.0, 1.5, 1.0, 0x1fffffff);
    }

    /// The text in lines `room` wide, broken at spaces: each line's first char, and its text.
    fn lines(g: &mut Gfx, t: &str, room: f32) -> Vec<(usize, String)> {
        let mut out = vec![(0, String::new())];
        let (mut w, mut space) = (0.0, None);
        for (i, c) in t.chars().enumerate() {
            let cw = g.fonts.width(F::Semi, size::BODY, c.encode_utf8(&mut [0; 4]));
            if w + cw > room && c != ' ' {
                let (first, line) = out.last_mut().unwrap();
                // the unfinished word moves down with the new line
                let keep = space.map(|s: usize| s + 1 - *first).unwrap_or(line.chars().count());
                let rest: String = line.chars().skip(keep).collect();
                let at = *first + keep;
                *line = line.chars().take(keep).collect();
                w = rest.chars().map(|c| g.fonts.width(F::Semi, size::BODY, c.encode_utf8(&mut [0; 4]))).sum();
                out.push((at, rest));
                space = None;
            }
            if c == ' ' {
                space = Some(i);
            }
            out.last_mut().unwrap().1.push(c);
            w += cw;
        }
        out
    }

    pub fn draw(&self, g: &mut Gfx, accent: u32) {
        g.rect(0.0, 0.0, W as f32, H as f32, 0xb3000000);
        let (kw, kh, gap) = (84.0f32, 60.0f32, 8.0f32);
        // room for a few lines where a sentence goes, one for a name or a password
        let rows = if self.max > 100 { 3 } else { 1 };
        let lh = 40.0;
        let boxh = rows as f32 * lh + 24.0;
        let strip = if self.help == Help::None { 0.0 } else { kh + gap };
        let pw = 10.0 * kw + 9.0 * gap + 48.0;
        let ph = 5.0 * kh + 4.0 * gap + strip + boxh + 122.0;
        let (px, py) = (W as f32 / 2.0 - pw / 2.0, H as f32 - ph - 12.0);
        Self::panel(g, px, py, pw, ph, 36.0);
        let title = g.fit(F::Semi, size::CAPTION, &self.title, pw - if self.secret { 250.0 } else { 60.0 });
        g.text(F::Semi, size::CAPTION, &title, px + 30.0, py + 38.0, color::TEXT2, Align::Left);
        if self.secret {
            g.text(F::Med, size::CAPTION, if self.reveal { "SELECT hide" } else { "SELECT show" }, px + pw - 30.0, py + 38.0, color::TEXT2, Align::Right);
        }
        // the text, with a caret: the lines round it
        g.pill(px + 24.0, py + 54.0, pw - 48.0, boxh, 18.0, color::FILL2);
        let lines = Self::lines(g, &self.shown(), pw - 100.0);
        let on = lines.iter().rposition(|l| l.0 <= self.cur).unwrap_or(0);
        for (r, (first, line)) in lines.iter().enumerate().skip((on + 1).saturating_sub(rows)).take(rows) {
            let y = py + 54.0 + 12.0 + (r - (on + 1).saturating_sub(rows)) as f32 * lh;
            g.text(F::Semi, size::BODY, line, px + 46.0, y + 30.0, color::WHITE, Align::Left);
            if r == on {
                let before: String = line.chars().take(self.cur - first).collect();
                let cx = g.fonts.width(F::Semi, size::BODY, &before);
                g.rect(px + 47.0 + cx, y + 2.0, 3.0, 36.0, accent);
            }
        }
        let ky = py + 54.0 + boxh + 12.0;
        self.strip_at(g, px + 24.0, ky, pw - 48.0, kh, gap);
        self.keys_at(g, accent, px + 24.0, ky + strip, kw, kh, gap);
        let hint = match self.help {
            Help::Words if self.keeps => "B delete   X space   R1 take word   START done   MENU later",
            Help::Words => "B delete   X space   R1 take word   START done   MENU cancel",
            _ => "B delete   X space   Y capital   L1 R1 move   START done   MENU cancel",
        };
        g.text(F::Med, size::CAPTION, hint, W as f32 / 2.0, py + ph - 18.0, color::TEXT2, Align::Center);
    }

    /// The strip: likely words, or an address's usual pieces.
    fn strip_at(&self, g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, gap: f32) {
        let n = self.strip.len() as f32;
        let cw = (w - gap * (n - 1.0)) / n;
        for (i, t) in self.strip.iter().enumerate() {
            let x = x + i as f32 * (cw + gap);
            let on = self.row == STRIP && self.col == i;
            // (the one R1 takes is the bright one)
            let first = i == 0 && self.help == Help::Words;
            g.pill(x, y, cw, h, 14.0, if on { color::WHITE } else { color::FILL2 });
            let ink = if on { color::BLACK } else if first || self.help == Help::Address { color::WHITE } else { color::TEXT2 };
            let t = g.fit(F::Semi, size::BODY, t, cw - 24.0);
            g.text(F::Semi, size::BODY, &t, x + cw / 2.0, y + h / 2.0 + 10.0, ink, Align::Center);
        }
    }

    /// Only the keys, with their top-left corner at (kx, ky): for screens that show the text
    /// themselves (Spotlight).
    pub fn keys_at(&self, g: &mut Gfx, accent: u32, kx: f32, ky: f32, kw: f32, kh: f32, gap: f32) {
        for (r, keys) in self.rows().iter().enumerate() {
            for (c, ch) in keys.chars().enumerate() {
                let (x, y) = (kx + c as f32 * (kw + gap), ky + r as f32 * (kh + gap));
                let on = self.row == r && self.col == c;
                g.pill(x, y, kw, kh, 14.0, if on { color::WHITE } else { color::TEXT4 });
                let s = if self.shift { ch.to_ascii_uppercase() } else { ch }.to_string();
                g.text(F::Semi, 30.0, &s, x + kw / 2.0, y + kh / 2.0 + 11.0, if on { color::BLACK } else { color::WHITE }, Align::Center);
            }
        }
        let y = ky + 4.0 * (kh + gap);
        let mut x = kx;
        for (i, (label, n)) in BOTTOM.iter().enumerate() {
            let w = *n as f32 * kw + (*n as f32 - 1.0) * gap;
            let on = self.row == ROWS.len() && self.col == i;
            let fill = match (on, *label) {
                (true, _) => color::WHITE,
                (false, "Done") => accent,
                (false, "shift") if self.shift => 0x80ffffff,
                _ => color::TEXT4,
            };
            g.pill(x, y, w, kh, 14.0, fill);
            let fg = if on { color::BLACK } else { color::WHITE };
            match *label {
                "shift" => g.glyph("up", x + w / 2.0, y + kh / 2.0, 28.0, fg),
                "left" => { g.text(F::Semi, 26.0, "◀", x + w / 2.0, y + kh / 2.0 + 9.0, fg, Align::Center); }
                "right" => { g.text(F::Semi, 26.0, "▶", x + w / 2.0, y + kh / 2.0 + 9.0, fg, Align::Center); }
                "delete" => {
                    g.glyph("xmark", x + w / 2.0, y + kh / 2.0, 24.0, fg);
                }
                l => {
                    let l = if l == "emoji" { self.page_label() } else { l };
                    // on the accent colour the label keeps its own ink in every mode
                    let done = l == "Done" && !on;
                    let fg = if done { crate::design::on_accent(accent) } else { fg };
                    let _keep = done.then(crate::mode::as_is);
                    g.text(F::Semi, size::CAPTION, l, x + w / 2.0, y + kh / 2.0 + 9.0, fg, Align::Center);
                }
            }
            x += w + gap;
        }
    }

    /// A compact keyboard along the bottom of the screen, under content the screen draws
    /// itself; returns the top of its panel.
    pub fn draw_compact(&self, g: &mut Gfx, accent: u32) -> f32 {
        let (kw, kh, gap) = (84.0f32, 50.0f32, 6.0f32);
        let pw = 10.0 * kw + 9.0 * gap + 40.0;
        let ph = 5.0 * kh + 4.0 * gap + 40.0;
        let (px, py) = (W as f32 / 2.0 - pw / 2.0, H as f32 - ph - 10.0);
        Self::panel(g, px, py, pw, ph, 30.0);
        self.keys_at(g, accent, px + 20.0, py + 20.0, kw, kh, gap);
        py
    }

    /// The text being typed, and where the caret is (in chars).
    pub fn caret(&self) -> usize {
        self.cur
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    fn kb(text: &str) -> Keyboard {
        let mut k = Keyboard::new("t", text, 200);
        k.mine = vec![(3, "namaste".into())];
        k.offer();
        k
    }

    #[test]
    fn takes_words() {
        let mut k = kb("Send the mes");
        assert_eq!(k.strip[0], "message");
        k.right();
        assert_eq!(k.text, "Send the message ");
        k.space(); // brought its own space already
        assert_eq!(k.text, "Send the message ");
        k.space();
        assert_eq!(k.text, "Send the message. ");
        assert!(k.shift);
        assert_eq!(kb("Nam").strip[0], "Namaste");
        assert_eq!(kb("so i").tap_space(), "so I ");
    }

    #[test]
    fn strip_is_above_the_top_row() {
        let mut k = kb("th");
        k.hat(0, -1); // digits
        k.hat(0, -1);
        assert_eq!(k.row, STRIP);
        k.press();
        assert!(k.text.ends_with(' ') && k.row < STRIP);
        let mut k = kb("");
        k.hat(0, -1);
        k.hat(0, -1);
        assert_eq!(k.row, ROWS.len()); // nothing offered: round to the bottom row
    }

    #[test]
    fn addresses_and_passwords() {
        let mut k = Keyboard::new("t", "", 200).address();
        k.take(0);
        assert_eq!(k.text, "https://");
        k.space();
        k.space();
        assert_eq!(k.text, "https://  ");
        let mut p = Keyboard::new("t", "th", 60).plain().password();
        assert!(p.strip.is_empty());
        p.right();
        assert_eq!(p.text, "th");
    }

    #[test]
    fn learns_only_plain_words() {
        let mut m = vec![];
        learn("Vanakkam, vanakkam abc123 it p@ss.word", &mut m);
        assert_eq!(m, vec![(2, "vanakkam".to_string())]);
    }

    impl Keyboard {
        fn tap_space(mut self) -> String {
            self.space();
            self.text
        }
    }
}
