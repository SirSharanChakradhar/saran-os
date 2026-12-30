//! A reader for Saran Store apps: tabs of items (L1/R1), a glass list, and a page for one item
//! (A) that scrolls. An app supplies a `Source`; network work runs on a thread so the screen
//! never waits.
pub mod filter;
pub mod html;

use saranpod_ui::design::color;
use saranpod_ui::app::{K, Ui, signalled};
use saranpod_ui::gfx::{Align, F, H, W};
use saranpod_ui::widgets::{self as wd, Icon, ListState, Row};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// One entry of a list.
#[derive(Clone, Default)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub sub: String,
    /// A short word or number drawn in the row's circle (score, stars…).
    pub badge: String,
}

/// A piece of an item's page.
pub enum Para {
    Title(String),
    Meta(String),
    Text(String),
    /// Who said it, and what (a comment).
    Note(String, String),
    Head(String),
}

/// What a list-and-pages app supplies. Each call runs on a worker thread, so it may fetch
/// from the network or read files; the screen never waits for it.
pub trait Source: Send + Sync + 'static {
    /// The app's name, the big title.
    fn name(&self) -> &str;
    /// The tabs (L1/R1). One tab is fine.
    fn tabs(&self) -> Vec<String>;
    /// The items of a tab. An Err is shown in the list ("Can't reach the internet"…).
    fn list(&self, tab: usize) -> Result<Vec<Item>, String>;
    /// The page for one item (A).
    fn page(&self, item: &Item) -> Result<Vec<Para>, String>;
    /// The word on the A hint in the list: "Read", "Details", "Open"…
    fn open_label(&self) -> &str {
        "Read"
    }
    /// A on an item, before its page opens. Return true if the app did something itself
    /// (played a video, …) and no page should open. Runs on the screen's thread with the
    /// window, so it can take over the screen until it returns.
    fn open(&self, _item: &Item, _ui: &mut Ui) -> bool {
        false
    }
    /// START in the list: the app's own action (a search, …). Return true to reload the
    /// current tab afterwards.
    fn start(&self, _tab: usize, _ui: &mut Ui) -> bool {
        false
    }
    /// The word on the START hint, when `start` does something.
    fn start_label(&self) -> Option<&str> {
        None
    }
    /// A on this item opens a list of its own (a show's episodes, a folder's files) instead
    /// of a page. B goes back.
    fn opens_list(&self, _item: &Item) -> bool {
        false
    }
    /// The items of an item's own list (runs on the worker thread). A on one of them calls
    /// `open`, else shows its `page`.
    fn sublist(&self, _item: &Item) -> Result<Vec<Item>, String> {
        Err("Nothing here".into())
    }
    /// The word on the A hint in an item's own list.
    fn sub_label(&self) -> &str {
        "Open"
    }
    /// After `open` handled this item, the lists changed (subscribed, deleted…): reload them.
    fn changes_lists(&self, _item: &Item) -> bool {
        false
    }
}

/// An item's own list, shown over the tabs.
struct Sub {
    parent: Item,
    list: Option<Result<Vec<Item>, String>>,
    st: ListState,
}

/// Where an app keeps its settings and saved data: /mnt/SDCARD/Saran/Data/<file>.
/// (Not the app's own folder: an update replaces that.)
pub fn data_path(file: &str) -> String {
    let _ = std::fs::create_dir_all(DATA_DIR);
    format!("{DATA_DIR}/{file}")
}

pub const DATA_DIR: &str = "/mnt/SDCARD/Saran/Data";

/// A `key=value` setting from /mnt/SDCARD/Saran/Data/<file> (lines starting with # are notes).
pub fn setting(file: &str, key: &str) -> Option<String> {
    std::fs::read_to_string(format!("{DATA_DIR}/{file}"))
        .ok()?
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .find_map(|l| l.strip_prefix(&format!("{key}=")))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

enum Job {
    List(usize),
    Page(Item),
    Sub(Item),
}

enum Done {
    List(usize, Result<Vec<Item>, String>),
    Page(String, Result<Vec<Para>, String>),
    Sub(String, Result<Vec<Item>, String>),
}

struct Page {
    item: Item,
    paras: Option<Result<Vec<Para>, String>>,
    lines: Vec<(F, f32, u32, String, f32)>, // font, size, colour, text, indent
    scroll: f32,
}

const LINE_GAP: f32 = 1.45;

/// A short, friendly reason for a failed fetch.
pub fn short_err(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("dns") || l.contains("resolve") || l.contains("connect") || l.contains("network") {
        "Can't reach the internet".into()
    } else if l.contains("403") || l.contains("429") {
        "The site is busy — try again in a while".into()
    } else {
        e.chars().take(60).collect()
    }
}

/// "3h", "2d": how long ago a unix time was.
pub fn ago(t: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(t);
    let s = (now - t).max(0);
    match s {
        0..60 => "now".into(),
        60..3600 => format!("{}m", s / 60),
        3600..86400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

/// Plain text from a bit of HTML (comments, posts): tags dropped, entities decoded,
/// paragraphs kept as new lines.
pub fn html_text(s: &str) -> String {
    let s = s.replace("<p>", "\n").replace("</p>", "").replace("<br>", "\n").replace("<br/>", "\n");
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    let mut r = out
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&#x2F;", "/")
        .replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&nbsp;", " ");
    r = r.replace("&amp;", "&");
    r
}

/// "12.3k" for big numbers.
pub fn short_num(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        1000..10000 => format!("{:.1}k", n as f32 / 1000.0),
        10000..1000000 => format!("{}k", n / 1000),
        _ => format!("{:.1}M", n as f32 / 1_000_000.0),
    }
}

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout(Duration::from_secs(15))
        .user_agent("saran-os/0.1 (TrimUI Brick)")
        .build()
}

pub fn get_json(a: &ureq::Agent, url: &str) -> Result<serde_json::Value, String> {
    a.get(url).call().map_err(|e| e.to_string())?.into_json::<serde_json::Value>().map_err(|e| e.to_string())
}

pub fn run<S: Source>(src: S) {
    let src = Arc::new(src);
    let mut ui = Ui::new();
    let tabs = src.tabs();
    let (job_tx, job_rx): (Sender<Job>, Receiver<Job>) = channel();
    let (done_tx, done_rx): (Sender<Done>, Receiver<Done>) = channel();
    {
        let src = src.clone();
        std::thread::spawn(move || {
            for j in job_rx {
                let d = match j {
                    Job::List(t) => Done::List(t, src.list(t).map(filter::keep)),
                    Job::Page(it) => {
                        let id = it.id.clone();
                        Done::Page(id, src.page(&it))
                    }
                    Job::Sub(it) => {
                        let id = it.id.clone();
                        Done::Sub(id, src.sublist(&it).map(filter::keep))
                    }
                };
                if done_tx.send(d).is_err() {
                    break;
                }
            }
        });
    }
    let mut lists: Vec<Option<Result<Vec<Item>, String>>> = tabs.iter().map(|_| None).collect();
    let mut states: Vec<ListState> = tabs.iter().map(|_| ListState::new()).collect();
    let mut asked = vec![false; tabs.len()];
    let mut tab = 0usize;
    let mut page: Option<Page> = None;
    let mut sub: Option<Sub> = None;
    let mut dirty = true;
    let mut last_anim = Instant::now();
    loop {
        if signalled().is_some() {
            return;
        }
        if !asked[tab] {
            asked[tab] = true;
            let _ = job_tx.send(Job::List(tab));
            dirty = true;
        }
        for d in done_rx.try_iter() {
            match d {
                Done::List(t, r) => lists[t] = Some(r),
                Done::Sub(id, r) => {
                    if let Some(s) = sub.as_mut().filter(|s| s.parent.id == id) {
                        if let Ok(v) = &r {
                            s.st.sel = s.st.sel.min(v.len().saturating_sub(1));
                        }
                        s.list = Some(r);
                    }
                }
                Done::Page(id, r) => {
                    if let Some(p) = page.as_mut().filter(|p| p.item.id == id) {
                        p.paras = Some(r);
                        p.lines.clear();
                    }
                }
            }
            dirty = true;
        }
        let animating = (states[tab].scroll >= 0.0 || sub.is_some()) && last_anim.elapsed() < Duration::from_millis(400);
        for k in ui.keys(Duration::from_millis(if animating { 16 } else { 250 })) {
            dirty = true;
            last_anim = Instant::now();
            if let Some(p) = page.as_mut() {
                let step = 46.0;
                match k {
                    K::B => page = None,
                    K::Up => p.scroll = (p.scroll - step).max(0.0),
                    K::Down => p.scroll += step,
                    K::L1 | K::Left => p.scroll = (p.scroll - 420.0).max(0.0),
                    K::R1 | K::Right => p.scroll += 420.0,
                    K::Menu => return,
                    _ => {}
                }
                continue;
            }
            if let Some(s) = sub.as_mut() {
                let n = s.list.as_ref().and_then(|r| r.as_ref().ok()).map(|v| v.len()).unwrap_or(0);
                match k {
                    K::B => sub = None,
                    K::Menu => return,
                    K::Up if n > 0 => s.st.sel = if s.st.sel == 0 { n - 1 } else { s.st.sel - 1 },
                    K::Down if n > 0 => s.st.sel = (s.st.sel + 1) % n,
                    K::Left | K::L1 if n > 0 => s.st.sel = s.st.sel.saturating_sub(6),
                    K::Right | K::R1 if n > 0 => s.st.sel = (s.st.sel + 6).min(n - 1),
                    K::Y => {
                        s.list = None;
                        let _ = job_tx.send(Job::Sub(s.parent.clone()));
                    }
                    K::A if n > 0 => {
                        let it = s.list.as_ref().unwrap().as_ref().unwrap()[s.st.sel].clone();
                        if src.open(&it, &mut ui) {
                            if src.changes_lists(&it) {
                                // keep showing the old lists until the new ones come
                                let _ = job_tx.send(Job::Sub(s.parent.clone()));
                                asked.iter_mut().for_each(|a| *a = false);
                            }
                            continue;
                        }
                        let _ = job_tx.send(Job::Page(it.clone()));
                        page = Some(Page { item: it, paras: None, lines: vec![], scroll: 0.0 });
                    }
                    _ => {}
                }
                continue;
            }
            let n = lists[tab].as_ref().and_then(|r| r.as_ref().ok()).map(|v| v.len()).unwrap_or(0);
            let st = &mut states[tab];
            match k {
                K::B | K::Menu => return,
                K::Up if n > 0 => st.sel = if st.sel == 0 { n - 1 } else { st.sel - 1 },
                K::Down if n > 0 => st.sel = (st.sel + 1) % n,
                K::Left if n > 0 => st.sel = st.sel.saturating_sub(6),
                K::Right if n > 0 => st.sel = (st.sel + 6).min(n - 1),
                K::L1 => tab = (tab + tabs.len() - 1) % tabs.len(),
                K::R1 => tab = (tab + 1) % tabs.len(),
                K::Y => {
                    lists[tab] = None;
                    asked[tab] = false;
                }
                K::Start => {
                    if src.start(tab, &mut ui) {
                        lists[tab] = None;
                        asked[tab] = false;
                    }
                }
                K::A if n > 0 => {
                    let it = lists[tab].as_ref().unwrap().as_ref().unwrap()[st.sel].clone();
                    if src.opens_list(&it) {
                        let _ = job_tx.send(Job::Sub(it.clone()));
                        sub = Some(Sub { parent: it, list: None, st: ListState::new() });
                        continue;
                    }
                    if src.open(&it, &mut ui) {
                        if src.changes_lists(&it) {
                            asked.iter_mut().for_each(|a| *a = false);
                        }
                        continue;
                    }
                    let _ = job_tx.send(Job::Page(it.clone()));
                    page = Some(Page { item: it, paras: None, lines: vec![], scroll: 0.0 });
                }
                _ => {}
            }
        }
        if !dirty && !animating {
            continue;
        }
        dirty = false;
        ui.backdrop(true, 0x66000000);
        let accent = ui.accent;
        match page.as_mut() {
            Some(p) => draw_page(&mut ui, p, accent),
            None if sub.is_some() => {
                let s = sub.as_mut().unwrap();
                let rows = rows_of(&s.list);
                let empty = empty_of(&s.list);
                let t = ui.g.fit(F::Bold, 50.0, &s.parent.title, W as f32 - 2.0 * wd::EDGE);
                wd::header(&mut ui.g, &t, "", false, accent, None, None);
                let _ = rows;
                duo_list(&mut ui.g, accent, &s.list, &mut s.st, &empty);
                ui.hints(&[("B".into(), "Back".into())], &[("Y".into(), "Refresh".into()), ("A".into(), src.sub_label().into())]);
            }
            None => {
                let rows = rows_of(&lists[tab]);
                let empty = empty_of(&lists[tab]);
                wd::header(&mut ui.g, src.name(), "", false, accent, None, None);
                draw_tabs(&mut ui, src.name(), &tabs, tab, accent);
                let _ = rows;
                duo_list(&mut ui.g, accent, &lists[tab], &mut states[tab], &empty);
                if matches!(&lists[tab], Some(Err(e)) if short_err(e) == "Can't reach the internet") {
                    wd::no_wifi(&mut ui.g, "No connection");
                }
                let mut left = vec![("B".to_string(), "Close".to_string()), ("L1 R1".into(), "Tabs".into())];
                if let Some(l) = src.start_label() {
                    left.push(("START".into(), l.into()));
                }
                ui.hints(&left, &[("Y".into(), "Refresh".into()), ("A".into(), src.open_label().into())]);
            }
        }
        ui.present();
    }
}

/// The list as on iPhone Duo: single-line titles on the left with a glass lens on the chosen
/// one; on the right, a glass card with the chosen item whole (its badge, the full title, the
/// line under it), so long headlines read without opening. No network: only what the list has.
fn duo_list(g: &mut saranpod_ui::gfx::Gfx, accent: u32, l: &Option<Result<Vec<Item>, String>>, st: &mut ListState, empty: &str) {
    let (top, bottom) = (wd::card_rect().1, H as f32 - 24.0);
    let lx = wd::EDGE;
    let lw = ((wd::RAIL_EDGE - lx) * 0.52).floor();
    let items: &[Item] = match l {
        Some(Ok(v)) => v,
        _ => &[],
    };
    if items.is_empty() {
        g.text(F::Semi, 28.0, empty, (lx + wd::RAIL_EDGE) / 2.0, (top + bottom) / 2.0, 0xa6ffffff, Align::Center);
        return;
    }
    let n = items.len();
    st.sel = st.sel.min(n - 1);
    let rh = 64.0;
    // rows stop above the small hint line at the bottom
    let vis = ((bottom - 40.0 - top) / rh) as usize;
    let first = st.sel.saturating_sub(vis.saturating_sub(2)).min(n.saturating_sub(vis));
    for (k, i) in (first..n).take(vis).enumerate() {
        let y = top + k as f32 * rh;
        let it = &items[i];
        let on = i == st.sel;
        if on {
            g.glass(lx - 10.0, y, lw + 10.0, rh - 6.0, (rh - 6.0) / 2.0);
        }
        let mut tx = lx + 14.0;
        if !it.badge.is_empty() {
            let b = g.fit(F::Bold, saranpod_ui::design::size::CAPTION, &it.badge, 44.0);
            g.text(F::Bold, saranpod_ui::design::size::CAPTION, &b, lx + 34.0, y + 38.0, if on { color::WHITE } else { color::TEXT2 }, Align::Center);
            tx = lx + 66.0;
        }
        let t = g.fit(F::Semi, saranpod_ui::design::size::CAPTION, &it.title, lx + lw - 16.0 - tx);
        g.text(F::Semi, saranpod_ui::design::size::CAPTION, &t, tx, y + 38.0, if on { color::WHITE } else { 0xd9ffffff }, Align::Left);
    }
    // more below / above: a thin scroll mark
    if n > vis {
        let th = ((bottom - top) * vis as f32 / n as f32).max(30.0);
        let ty = top + (bottom - top - th) * first as f32 / (n - vis) as f32;
        g.pill(lx + lw + 6.0, ty, 4.0, th, 2.0, 0x66ffffff);
    }
    // the right: the chosen item whole
    let it = &items[st.sel];
    let (px, pw) = (lx + lw + 24.0, wd::RAIL_EDGE - (lx + lw + 24.0));
    let ph = bottom - top;
    g.glass(px, top, pw, ph, 32.0);
    let mut y = top + 30.0;
    if !it.badge.is_empty() {
        let bw = g.fonts.width(F::Bold, saranpod_ui::design::size::CAPTION, &it.badge) + 32.0;
        g.pill(px + 24.0, y, bw, 44.0, 22.0, accent | color::BLACK);
        g.text(F::Bold, saranpod_ui::design::size::CAPTION, &it.badge, px + 24.0 + bw / 2.0, y + 31.0, color::WHITE, Align::Center);
        y += 64.0;
    }
    let lines = wd::wrap(g, F::Bold, 34.0, &it.title, pw - 48.0, 7);
    for line in &lines {
        y += 42.0;
        g.text(F::Bold, 34.0, line, px + 24.0, y, color::WHITE, Align::Left);
    }
    y += 22.0;
    for line in wd::wrap(g, F::Med, saranpod_ui::design::size::CAPTION, &it.sub, pw - 48.0, 4) {
        y += 34.0;
        if y > top + ph - 56.0 {
            break;
        }
        g.text(F::Med, saranpod_ui::design::size::CAPTION, &line, px + 24.0, y, 0xb3ffffff, Align::Left);
    }
    let k = format!("{} of {n}", st.sel + 1);
    g.text(F::Med, saranpod_ui::design::size::CAPTION, &k, px + 24.0, top + ph - 22.0, 0x73ffffff, Align::Left);
}

fn rows_of(l: &Option<Result<Vec<Item>, String>>) -> Vec<Row> {
    match l {
        Some(Ok(v)) => v
            .iter()
            .map(|it| {
                let icon = if it.badge.is_empty() { Icon::None } else { Icon::Letter(it.badge.clone()) };
                Row::new(icon, it.title.clone()).sub(it.sub.clone())
            })
            .collect(),
        _ => vec![],
    }
}

fn empty_of(l: &Option<Result<Vec<Item>, String>>) -> String {
    match l {
        None => "Loading…".to_string(),
        Some(Err(e)) => short_err(e),
        Some(Ok(_)) => "Nothing here".to_string(),
    }
}

/// The accent made light enough to read as text on dark glass.
fn light(c: u32) -> u32 {
    let mix = |sh: u32| ((((c >> sh) & 0xff) * 55 + 255 * 45) / 100) << sh;
    color::BLACK | mix(16) | mix(8) | mix(0)
}

/// The tabs at the top right, the chosen one in the accent colour.
pub fn draw_tabs(ui: &mut Ui, title: &str, tabs: &[String], sel: usize, accent: u32) {
    let g = &mut ui.g;
    let mut x = wd::RAIL_EDGE;
    let y = 96.0;
    // the room right of the title; when the tabs don't fit, show the ones around the
    // chosen tab (L1/R1 walk through them all)
    let room = x - (wd::EDGE + g.fonts.width(F::Bold, 50.0, title) + 24.0);
    let width = |g: &saranpod_ui::gfx::Gfx, t: &str| g.fonts.width(F::Semi, saranpod_ui::design::size::CAPTION, t) + 38.0;
    let (mut first, mut last) = (sel, sel);
    let mut used = width(g, &tabs[sel]);
    loop {
        let mut grew = false;
        if last + 1 < tabs.len() && used + width(g, &tabs[last + 1]) <= room {
            last += 1;
            used += width(g, &tabs[last]);
            grew = true;
        }
        if first > 0 && used + width(g, &tabs[first - 1]) <= room {
            first -= 1;
            used += width(g, &tabs[first]);
            grew = true;
        }
        if !grew {
            break;
        }
    }
    for (i, t) in tabs.iter().enumerate().rev() {
        if i < first || i > last {
            continue;
        }
        let w = g.fonts.width(F::Semi, saranpod_ui::design::size::CAPTION, t) + 30.0;
        x -= w;
        if i == sel {
            g.pill(x, y, w, 42.0, 21.0, accent);
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, t, x + w / 2.0, y + 30.0, color::WHITE, Align::Center);
        } else {
            g.pill(x, y, w, 42.0, 21.0, color::FILL);
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, t, x + w / 2.0, y + 30.0, wd::DIM, Align::Center);
        }
        x -= 8.0;
    }
}

fn draw_page(ui: &mut Ui, p: &mut Page, accent: u32) {
    let accent = light(accent);
    let (cx, cy, cw, ch) = (wd::EDGE, 70.0, wd::RAIL_EDGE - wd::EDGE, H as f32 - 70.0 - 30.0);
    let tw = cw - 72.0;
    if p.lines.is_empty() {
        let g = &mut ui.g;
        let mut push = |g: &mut saranpod_ui::gfx::Gfx, f: F, size: f32, c: u32, text: &str, indent: f32, gap: bool| {
            for l in wd::wrap(g, f, size, text, tw - indent, usize::MAX) {
                p.lines.push((f, size, c, l, indent));
            }
            if gap {
                p.lines.push((F::Med, 12.0, 0, String::new(), 0.0));
            }
        };
        push(g, F::Bold, 34.0, wd::FG, &p.item.title, 0.0, false);
        push(g, F::Med, 21.0, wd::DIM, &p.item.sub, 0.0, true);
        match &p.paras {
            None => push(g, F::Semi, 24.0, wd::DIM, "Loading…", 0.0, false),
            Some(Err(e)) => push(g, F::Semi, 24.0, color::RED, &short_err(e), 0.0, false),
            Some(Ok(v)) => {
                for para in v {
                    match para {
                        Para::Title(t) => push(g, F::Bold, 30.0, wd::FG, t, 0.0, true),
                        Para::Meta(t) => push(g, F::Med, 21.0, wd::DIM, t, 0.0, true),
                        Para::Head(t) => push(g, F::Bold, 26.0, accent, t, 0.0, true),
                        Para::Text(t) => {
                            for l in t.split('\n').filter(|l| !l.trim().is_empty()) {
                                push(g, F::Med, 24.0, wd::FG, l, 0.0, true);
                            }
                        }
                        Para::Note(who, t) => {
                            push(g, F::Semi, 20.0, accent, who, 18.0, false);
                            for l in t.split('\n').filter(|l| !l.trim().is_empty()) {
                                push(g, F::Med, 22.0, 0xe6ffffff, l, 18.0, true);
                            }
                        }
                    }
                }
            }
        }
    }
    let total: f32 = p.lines.iter().map(|l| l.1 * LINE_GAP).sum();
    let max = (total - ch + 60.0).max(0.0);
    p.scroll = p.scroll.min(max);
    let g = &mut ui.g;
    g.glass(cx, cy, cw, ch, wd::RADIUS);
    let mut y = cy + 30.0 - p.scroll;
    for (f, size, c, t, indent) in &p.lines {
        let h = size * LINE_GAP;
        y += h;
        if y - size < cy + 6.0 || y > cy + ch - 8.0 || t.is_empty() {
            continue;
        }
        if *indent > 0.0 {
            g.rect(cx + 36.0, y - h + 4.0, 3.0, h, 0x40ffffff);
        }
        g.text(*f, *size, t, cx + 36.0 + indent, y - size * 0.3, *c, Align::Left);
    }
    // scroll bar
    if max > 0.0 {
        let bh = (ch - 40.0) * (ch / (total + 60.0)).min(1.0);
        let by = cy + 20.0 + (ch - 40.0 - bh) * (p.scroll / max);
        g.pill(cx + cw - 14.0, by, 5.0, bh, 2.5, 0x66ffffff);
    }
    ui.hints(&[("B".into(), "Back".into())], &[("L1 R1".into(), "Page".into())]);
}
