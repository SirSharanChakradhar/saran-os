//! Browser for the Saran Store: a reading browser. Pages are shown as clean text (headings,
//! paragraphs, lists, code) with their links one press away; no scripts, no ads.
//! Search uses Wikipedia, or your own SearXNG when /mnt/SDCARD/Saran/Data/browser.cfg has
//! `searx=https://...` (its JSON output must be on).
use saranpod_ui::design::color;
use saran_apps::html::{self, Block};
use saranpod_ui::app::{K, Ui, signalled};
use saranpod_ui::gfx::{Align, F, Gfx, H, W};
use saranpod_ui::keyboard::{Kb, Keyboard};
use saranpod_ui::widgets::{self as wd, Icon, ListState, Row};
use std::io::Read as _;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

const DATA: &str = "/mnt/SDCARD/Saran/Data";
const MAX_PAGE: u64 = 4 * 1024 * 1024;
const LINE_GAP: f32 = 1.45;

const START_PAGES: [(&str, &str); 6] = [
    ("Wikipedia", "https://en.m.wikipedia.org/wiki/Main_Page"),
    ("A random Wikipedia article", "https://en.m.wikipedia.org/wiki/Special:Random"),
    ("Lobsters", "https://lobste.rs/"),
    ("LWN.net", "https://lwn.net/"),
    ("Rust Blog", "https://blog.rust-lang.org/"),
    ("Hacker News", "https://news.ycombinator.com/"),
];

fn cfg(key: &str) -> Option<String> {
    std::fs::read_to_string(format!("{DATA}/browser.cfg")).ok()?.lines().find_map(|l| l.strip_prefix(&format!("{key}="))).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn bookmarks() -> Vec<(String, String)> {
    std::fs::read_to_string(format!("{DATA}/bookmarks.txt"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t').map(|(t, u)| (t.to_string(), u.to_string())))
        .collect()
}

fn add_bookmark(title: &str, url: &str) -> bool {
    let mut b = bookmarks();
    if b.iter().any(|x| x.1 == url) {
        return false;
    }
    b.insert(0, (title.replace(['\t', '\n'], " "), url.to_string()));
    let _ = std::fs::create_dir_all(DATA);
    std::fs::write(format!("{DATA}/bookmarks.txt"), b.iter().map(|(t, u)| format!("{t}\t{u}\n")).collect::<String>()).is_ok()
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(8)).timeout(Duration::from_secs(25)).user_agent("SaranBrowser/1.0 (Saran OS; reader)").redirects(8).build()
}

fn enc(q: &str) -> String {
    url::form_urlencoded::byte_serialize(q.as_bytes()).collect()
}

/// What the address bar means: an address, or words to search for.
fn target(input: &str) -> Job {
    let t = input.trim();
    if t.starts_with("http://") || t.starts_with("https://") {
        Job::Open(t.to_string())
    } else if !t.contains(' ') && t.contains('.') {
        Job::Open(format!("https://{t}"))
    } else {
        Job::Search(t.to_string())
    }
}

enum Job {
    Open(String),
    Search(String),
}

struct Loaded {
    url: String,
    page: html::Page,
}

fn fetch(url: &str) -> Result<Loaded, String> {
    let r = agent().get(url).call().map_err(|e| match e {
        ureq::Error::Status(c, _) => format!("The site answered {c}"),
        ureq::Error::Transport(t) => {
            let s = t.to_string().to_lowercase();
            if s.contains("dns") || s.contains("resolve") || s.contains("connect") { "Can't reach the site".into() } else { t.to_string() }
        }
    })?;
    let final_url = r.get_url().to_string();
    let ct = r.content_type().to_string();
    if !(ct.contains("html") || ct.contains("text/plain") || ct.is_empty()) {
        return Err(format!("This browser shows web pages, not {ct}"));
    }
    let mut b = vec![];
    r.into_reader().take(MAX_PAGE).read_to_end(&mut b).map_err(|_| "The page stopped loading".to_string())?;
    let text = String::from_utf8_lossy(&b).to_string();
    let page = if ct.contains("text/plain") {
        html::Page { title: final_url.clone(), blocks: text.split("\n\n").map(|p| Block::Text(p.trim().to_string())).filter(|b| b != &Block::Text(String::new())).collect(), links: vec![] }
    } else {
        html::parse(&text, &final_url)
    };
    Ok(Loaded { url: final_url, page })
}

fn search(q: &str) -> Result<Loaded, String> {
    let mut blocks = vec![Block::Title(format!("“{q}”"))];
    let mut links = vec![];
    let results: Vec<(String, String, String)> = match cfg("searx") {
        Some(sx) => {
            let v: serde_json::Value = agent()
                .get(&format!("{}/search?q={}&format=json", sx.trim_end_matches('/'), enc(q)))
                .call()
                .map_err(|e| e.to_string())?
                .into_json()
                .map_err(|e| e.to_string())?;
            blocks.push(Block::Text("Results from your SearXNG".into()));
            v["results"].as_array().map(|a| a.iter().take(25).map(|r| (r["title"].as_str().unwrap_or("").to_string(), r["url"].as_str().unwrap_or("").to_string(), r["content"].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default()
        }
        None => {
            let v: serde_json::Value = agent()
                .get(&format!("https://en.wikipedia.org/w/api.php?action=query&list=search&srsearch={}&format=json&srlimit=20", enc(q)))
                .call()
                .map_err(|_| "Can't reach Wikipedia".to_string())?
                .into_json()
                .map_err(|e| e.to_string())?;
            blocks.push(Block::Text("Results from Wikipedia".into()));
            v["query"]["search"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|r| {
                            let t = r["title"].as_str().unwrap_or("").to_string();
                            let url = format!("https://en.m.wikipedia.org/wiki/{}", enc(&t.replace(' ', "_")).replace("%2F", "/"));
                            let snip = html::entities(&r["snippet"].as_str().unwrap_or("").replace("<span class=\"searchmatch\">", "").replace("</span>", ""));
                            (t, url, snip)
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
    };
    if results.is_empty() {
        blocks.push(Block::Text("Nothing found".into()));
    }
    for (t, u, s) in results {
        blocks.push(Block::Link(t.clone(), links.len()));
        links.push((t, u));
        if !s.is_empty() {
            blocks.push(Block::Quote(s));
        }
    }
    Ok(Loaded { url: format!("search:{q}"), page: html::Page { title: format!("Search: {q}"), blocks, links } })
}

/// A page laid out for the screen.
struct View {
    url: String,
    page: html::Page,
    lines: Vec<(F, f32, u32, String, f32, Option<usize>)>, // font, size, colour, text, indent, link
    scroll: f32,
}

enum Screen {
    Start(ListState),
    Page,
    Links(ListState),
}

fn light(c: u32) -> u32 {
    let mix = |sh: u32| ((((c >> sh) & 0xff) * 55 + 255 * 45) / 100) << sh;
    color::BLACK | mix(16) | mix(8) | mix(0)
}

fn layout(g: &mut Gfx, v: &mut View, width: f32, accent: u32) {
    v.lines.clear();
    let link_c = light(accent);
    let push = |g: &mut Gfx, f: F, size: f32, c: u32, text: &str, indent: f32, link: Option<usize>, gap: bool, lines: &mut Vec<(F, f32, u32, String, f32, Option<usize>)>| {
        for l in wd::wrap(g, f, size, text, width - indent, usize::MAX) {
            lines.push((f, size, c, l, indent, link));
        }
        if gap {
            lines.push((F::Med, 10.0, 0, String::new(), 0.0, None));
        }
    };
    let blocks = v.page.blocks.clone();
    for b in &blocks {
        let l = &mut v.lines;
        match b {
            Block::Title(t) => push(g, F::Bold, 34.0, wd::FG, t, 0.0, None, true, l),
            Block::Head(t) => push(g, F::Bold, 30.0, wd::FG, t, 0.0, None, true, l),
            Block::Text(t) => push(g, F::Med, saranpod_ui::design::size::CAPTION, 0xf0ffffff, t, 0.0, None, true, l),
            Block::Item(t) => push(g, F::Med, saranpod_ui::design::size::CAPTION, 0xf0ffffff, &format!("•  {t}"), 8.0, None, true, l),
            Block::Quote(t) => push(g, F::Med, saranpod_ui::design::size::CAPTION, wd::DIM, t, 18.0, None, true, l),
            Block::Code(t) => {
                for line in t.lines() {
                    let s = g.fit(F::Med, saranpod_ui::design::size::CAPTION, line, width - 16.0);
                    l.push((F::Med, saranpod_ui::design::size::CAPTION, 0xffb4f5c8, s, 16.0, None));
                }
                l.push((F::Med, 10.0, 0, String::new(), 0.0, None));
            }
            Block::Link(t, i) => push(g, F::Semi, saranpod_ui::design::size::CAPTION, link_c, &format!("{t}  ›"), 0.0, Some(*i), true, l),
        }
    }
}

fn main() {
    let mut ui = Ui::new();
    let (job_tx, job_rx): (Sender<Job>, Receiver<Job>) = channel();
    let (done_tx, done_rx): (Sender<Result<Loaded, String>>, Receiver<Result<Loaded, String>>) = channel();
    std::thread::spawn(move || {
        for j in job_rx {
            let r = match j {
                Job::Open(u) => fetch(&u),
                Job::Search(q) => search(&q),
            };
            if done_tx.send(r).is_err() {
                break;
            }
        }
    });
    let mut screen = Screen::Start(ListState::new());
    let mut view: Option<View> = None;
    let mut back: Vec<String> = vec![]; // pages before this one
    let mut loading: Option<String> = None;
    let mut msg: Option<(String, std::time::Instant)> = None;
    let mut kb: Option<Keyboard> = None;
    let mut dirty = true;
    let (cx, cy, cw) = (wd::EDGE, 70.0, wd::RAIL_EDGE - wd::EDGE); // beside the side rail
    let ch = H as f32 - 70.0 - 78.0;
    let go = |job: Job, loading: &mut Option<String>, job_tx: &Sender<Job>| {
        *loading = Some(match &job {
            Job::Open(u) => u.split("://").nth(1).unwrap_or(u).split('/').next().unwrap_or("").to_string(),
            Job::Search(q) => format!("Searching for {q}"),
        });
        let _ = job_tx.send(job);
    };
    loop {
        if signalled().is_some() {
            return;
        }
        for r in done_rx.try_iter() {
            dirty = true;
            loading = None;
            match r {
                Ok(l) => {
                    if let Some(v) = view.take() {
                        if matches!(screen, Screen::Page | Screen::Links(_)) && !v.url.is_empty() && v.url != l.url {
                            back.push(v.url);
                        }
                    }
                    let mut v = View { url: l.url, page: l.page, lines: vec![], scroll: 0.0 };
                    let acc = ui.accent;
                    layout(&mut ui.g, &mut v, cw - 72.0, acc);
                    view = Some(v);
                    screen = Screen::Page;
                }
                Err(e) => msg = Some((e, std::time::Instant::now())),
            }
        }
        let keys = ui.keys(Duration::from_millis(if loading.is_some() || msg.is_some() { 120 } else { 400 }));
        for k in keys {
            dirty = true;
            // typing an address or a search
            if let Some(k2) = kb.as_mut() {
                match k {
                    K::A => {
                        if let Kb::Done(t) = k2.press() {
                            kb = None;
                            if !t.trim().is_empty() {
                                go(target(&t), &mut loading, &job_tx);
                            }
                        }
                    }
                    K::B => k2.backspace(),
                    K::X => k2.space(),
                    K::Y => k2.shift(),
                    K::L1 => k2.left(),
                    K::R1 => k2.right(),
                    K::Up => k2.hat(0, -1),
                    K::Down => k2.hat(0, 1),
                    K::Left => k2.hat(-1, 0),
                    K::Right => k2.hat(1, 0),
                    K::Start => {
                        if let Kb::Done(t) = k2.done() {
                            kb = None;
                            if !t.trim().is_empty() {
                                go(target(&t), &mut loading, &job_tx);
                            }
                        }
                    }
                    K::Menu => kb = None,
                    _ => {}
                }
                continue;
            }
            match &mut screen {
                Screen::Start(st) => {
                    let marks = bookmarks();
                    let n = 2 + START_PAGES.len() + marks.len();
                    match k {
                        K::B | K::Menu => return,
                        K::Up => st.sel = (st.sel + n - 1) % n,
                        K::Down => st.sel = (st.sel + 1) % n,
                        K::Start => kb = Some(Keyboard::new("Address or search", "", 300).address()),
                        K::A => match st.sel {
                            0 => kb = Some(Keyboard::new("Search", "", 200)),
                            1 => kb = Some(Keyboard::new("Address", "", 300).address()),
                            i if i < 2 + marks.len() => go(Job::Open(marks[i - 2].1.clone()), &mut loading, &job_tx),
                            i => go(Job::Open(START_PAGES[i - 2 - marks.len()].1.to_string()), &mut loading, &job_tx),
                        },
                        K::Select if view.is_some() => screen = Screen::Page,
                        _ => {}
                    }
                }
                Screen::Page => {
                    let Some(v) = view.as_mut() else {
                        screen = Screen::Start(ListState::new());
                        continue;
                    };
                    match k {
                        K::B => match back.pop() {
                            Some(u) if u.starts_with("search:") => go(Job::Search(u[7..].to_string()), &mut loading, &job_tx),
                            Some(u) => {
                                go(Job::Open(u), &mut loading, &job_tx);
                                view.as_mut().unwrap().url = String::new(); // don't push this page again
                            }
                            None => screen = Screen::Start(ListState::new()),
                        },
                        K::Up => v.scroll = (v.scroll - 46.0).max(0.0),
                        K::Down => v.scroll += 46.0,
                        K::L1 | K::Left => v.scroll = (v.scroll - (ch - 80.0)).max(0.0),
                        K::R1 | K::Right => v.scroll += ch - 80.0,
                        K::X | K::A if !v.page.links.is_empty() => {
                            // the list starts at the first link on screen
                            let mut y = 0.0;
                            let mut first = 0;
                            for l in &v.lines {
                                y += l.1 * LINE_GAP;
                                if y >= v.scroll {
                                    if let Some(i) = l.5 {
                                        first = i;
                                        break;
                                    }
                                }
                            }
                            let mut st = ListState::new();
                            st.sel = if v.scroll < 40.0 { 0 } else { first };
                            screen = Screen::Links(st);
                        }
                        K::Y => {
                            let ok = add_bookmark(&v.page.title, &v.url);
                            msg = Some((if ok { "Bookmarked".into() } else { "Already bookmarked".into() }, std::time::Instant::now()));
                        }
                        K::Start => kb = Some(Keyboard::new("Address or search", if v.url.starts_with("search:") { "" } else { &v.url }, 300).address()),
                        K::Select => screen = Screen::Start(ListState::new()),
                        K::Menu => return,
                        _ => {}
                    }
                }
                Screen::Links(st) => {
                    let n = view.as_ref().map(|v| v.page.links.len()).unwrap_or(0);
                    match k {
                        K::B => screen = Screen::Page,
                        K::Up if n > 0 => st.sel = (st.sel + n - 1) % n,
                        K::Down if n > 0 => st.sel = (st.sel + 1) % n,
                        K::Left => st.sel = st.sel.saturating_sub(6),
                        K::Right if n > 0 => st.sel = (st.sel + 6).min(n - 1),
                        K::A if n > 0 => {
                            let u = view.as_ref().unwrap().page.links[st.sel].1.clone();
                            go(Job::Open(u), &mut loading, &job_tx);
                        }
                        K::Menu => return,
                        _ => {}
                    }
                }
            }
        }
        if msg.as_ref().is_some_and(|m| m.1.elapsed() > Duration::from_secs(3)) {
            msg = None;
            dirty = true;
        }
        if !dirty && loading.is_none() {
            continue;
        }
        dirty = false;
        ui.backdrop(true, 0x66000000);
        let accent = ui.accent;
        if let Some(k2) = &kb {
            k2.draw(&mut ui.g, accent);
            ui.present();
            continue;
        }
        match &mut screen {
            Screen::Start(st) => {
                let marks = bookmarks();
                let mut rows = vec![Row::new(Icon::Glyph("search"), "Search").sub(if cfg("searx").is_some() { "the web, with your SearXNG" } else { "Wikipedia" }), Row::new(Icon::Glyph("sparkle"), "Go to an address").sub("type a web address")];
                rows.extend(marks.iter().map(|(t, u)| Row::new(Icon::Glyph("heart"), t.clone()).sub(u.clone())));
                rows.extend(START_PAGES.iter().map(|(t, u)| Row::new(Icon::Glyph("book"), *t).sub(*u)));
                wd::header(&mut ui.g, "Browser", "", false, accent, None, None);
                wd::list(&mut ui.g, accent, &rows, st, wd::card_rect(), "");
                let back_hint = if view.is_some() { vec![("SELECT".into(), "Page".into())] } else { vec![] };
                ui.hints(&[vec![("B".to_string(), "Close".to_string())], back_hint].concat(), &[("A".into(), "Open".into())]);
            }
            Screen::Links(st) => {
                let v = view.as_ref().unwrap();
                let rows: Vec<Row> = v.page.links.iter().map(|(t, u)| Row::new(Icon::None, t.clone()).sub(u.split("://").nth(1).unwrap_or(u).to_string())).collect();
                wd::header(&mut ui.g, "Links", "", false, accent, None, Some(rows.len()));
                wd::list(&mut ui.g, accent, &rows, st, wd::card_rect(), "No links");
                ui.hints(&[("B".into(), "Page".into())], &[("A".into(), "Open".into())]);
            }
            Screen::Page => {
                if let Some(v) = view.as_mut() {
                    let total: f32 = v.lines.iter().map(|l| l.1 * LINE_GAP).sum();
                    let max = (total - ch + 60.0).max(0.0);
                    v.scroll = v.scroll.min(max);
                    let g = &mut ui.g;
                    g.glass(cx, cy, cw, ch, wd::RADIUS);
                    let mut y = cy + 30.0 - v.scroll;
                    for (f, size, c, t, indent, _) in &v.lines {
                        let h = size * LINE_GAP;
                        y += h;
                        if y - size < cy + 6.0 || y > cy + ch - 8.0 || t.is_empty() {
                            continue;
                        }
                        g.text(*f, *size, t, cx + 36.0 + indent, y - size * 0.3, *c, Align::Left);
                    }
                    if max > 0.0 {
                        let bh = (ch - 40.0) * (ch / (total + 60.0)).min(1.0);
                        let by = cy + 20.0 + (ch - 40.0 - bh) * (v.scroll / max);
                        g.pill(cx + cw - 14.0, by, 5.0, bh, 2.5, 0x66ffffff);
                    }
                }
                ui.hints(&[("B".into(), "Back".into()), ("Y".into(), "Bookmark".into())], &[("START".into(), "Address".into()), ("A".into(), "Links".into())]);
            }
        }
        if let Some(l) = &loading {
            wd::toast(&mut ui.g, &format!("Loading {l}…"));
        } else if let Some((m, _)) = &msg {
            wd::toast(&mut ui.g, m);
        }
        ui.present();
    }
}
