//! Hidden words: a list of words, phrases and web sites the user doesn't want to see. Every
//! list an app shows passes through it. The list is the user's own, kept on their SD card in
//! /mnt/SDCARD/Saran/Data/hidden.txt, one entry a line (lines starting with # are notes):
//!   some word          hides items with this whole word (any case)
//!   two words          the same, for a phrase
//!   example.com        an entry with a dot is found anywhere, links included
//! Words in scripts whose vowel signs aren't letters (Telugu, Hindi…) are found anywhere too.
//! With no file, nothing is hidden.
use crate::{DATA_DIR, Item};

struct Hidden {
    words: Vec<String>,    // whole words and phrases
    anywhere: Vec<String>, // sites and non-Latin words
}

fn hidden() -> &'static Hidden {
    static H: std::sync::OnceLock<Hidden> = std::sync::OnceLock::new();
    H.get_or_init(|| {
        let t = std::fs::read_to_string(format!("{DATA_DIR}/hidden.txt")).unwrap_or_default();
        let mut h = Hidden { words: vec![], anywhere: vec![] };
        for l in t.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            if l.contains('.') || !l.is_ascii() {
                h.anywhere.push(l);
            } else {
                h.words.push(l);
            }
        }
        h
    })
}

/// The text has something on the hidden list.
pub fn blocked(text: &str) -> bool {
    let h = hidden();
    if h.words.is_empty() && h.anywhere.is_empty() {
        return false;
    }
    let t = text.to_lowercase();
    if h.anywhere.iter().any(|s| t.contains(s.as_str())) {
        return true;
    }
    let w: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    h.words.iter().any(|x| {
        let p: Vec<&str> = x.split_whitespace().collect();
        w.windows(p.len()).any(|win| win == p.as_slice())
    })
}

/// The items not on the hidden list (their title, details and id are checked).
pub fn keep(items: Vec<Item>) -> Vec<Item> {
    items.into_iter().filter(|it| !blocked(&format!("{}\n{}\n{}", it.title, it.sub, it.id))).collect()
}
