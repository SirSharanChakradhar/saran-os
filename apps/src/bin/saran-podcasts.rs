//! Podcasts for the Saran Store: find shows in the free iTunes podcast directory (top charts
//! and search), subscribe, and play episodes in Saran Music's background player, so they keep
//! playing after you leave and show on Home and in Control Centre. Episodes stream straight
//! from the show's own feed: no account, nothing in between.
//!
//! Settings in /mnt/SDCARD/Saran/Data/podcasts.cfg:
//!   country=in                       (the Top tab's chart; else radio.cfg's country; else us)
//!   topics=history,science           (a tab each: shows found by that word)
//! Your shows are kept in podcasts-shows.json, the episodes you played in podcasts-played.txt.
use saranpod_ui::design::color;
use saran_apps::{Item, Para, Source, agent, data_path, get_json, html, html_text, run, setting, short_num};
use saranpod_ui::app::{K, Ui};
use saranpod_ui::gfx::{Align, F, H, W};
use saranpod_ui::keyboard::{Kb, Keyboard};
use std::io::Read;
use std::time::Duration;

const CFG: &str = "podcasts.cfg";
const SHOWS: &str = "podcasts-shows.json";
const PLAYED: &str = "podcasts-played.txt";
const MUSIC: &str = "/usr/saranpod/SaranPod Music.pak/saranpod-music";

enum Tab {
    Shows,
    Top,
    Search,
    Topic(String),
}

struct Podcasts {
    country: String,
    tabs: Vec<(String, Tab)>,
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------- shows

/// A show as a list row; what's needed to open it is in the id (JSON).
fn show_item(v: &serde_json::Value) -> Item {
    let n = v["count"].as_u64().unwrap_or(0);
    Item {
        id: v.to_string(),
        title: v["title"].as_str().unwrap_or("").into(),
        sub: v["author"].as_str().unwrap_or("").into(),
        badge: if n > 0 { short_num(n) } else { String::new() },
    }
}

/// A show from a directory answer (search or lookup).
fn show_json(r: &serde_json::Value) -> Option<serde_json::Value> {
    let feed = r["feedUrl"].as_str().filter(|u| u.starts_with("http"))?;
    let genres: Vec<&str> = r["genres"].as_array().into_iter().flatten().filter_map(|g| g.as_str()).collect();
    if saran_apps::filter::blocked(&format!("{} {}", genres.join(" "), r["collectionName"].as_str().unwrap_or(""))) {
        return None;
    }
    Some(serde_json::json!({
        "feed": feed,
        "title": r["collectionName"].as_str()?.trim(),
        "author": r["artistName"].as_str().unwrap_or("").trim(),
        "art": r["artworkUrl600"].as_str().or(r["artworkUrl100"].as_str()).unwrap_or(""),
        "count": r["trackCount"].as_u64().unwrap_or(0),
    }))
}

fn subscribed() -> Vec<serde_json::Value> {
    std::fs::read_to_string(data_path(SHOWS)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn is_subscribed(feed: &str) -> bool {
    subscribed().iter().any(|s| s["feed"].as_str() == Some(feed))
}

/// Subscribe or unsubscribe; true if now subscribed.
fn toggle_show(show: &serde_json::Value) -> bool {
    let feed = show["feed"].as_str().unwrap_or("");
    let mut list = subscribed();
    let was = list.iter().any(|s| s["feed"].as_str() == Some(feed));
    list.retain(|s| s["feed"].as_str() != Some(feed));
    if !was {
        list.insert(0, show.clone());
    }
    let _ = std::fs::write(data_path(SHOWS), serde_json::to_string(&list).unwrap_or_default());
    !was
}

fn played() -> Vec<String> {
    std::fs::read_to_string(data_path(PLAYED)).unwrap_or_default().lines().map(String::from).collect()
}

fn mark_played(url: &str) {
    let mut p = played();
    if !p.iter().any(|x| x == url) {
        p.push(url.to_string());
        let keep = p.len().saturating_sub(2000);
        let _ = std::fs::write(data_path(PLAYED), p[keep..].join("\n") + "\n");
    }
}

impl Podcasts {
    fn search(&self, term: &str) -> Result<Vec<Item>, String> {
        let url = format!("https://itunes.apple.com/search?media=podcast&limit=50&country={}&term={}", enc(&self.country), enc(term));
        let v = get_json(&agent(), &url)?;
        let mut shows: Vec<Item> = v["results"].as_array().into_iter().flatten().filter_map(show_json).map(|s| show_item(&s)).collect();
        // the directory puts popular shows first even when they barely match: shows with
        // every word of the search in their name or maker go to the top
        let words: Vec<String> = term.to_lowercase().split_whitespace().map(String::from).collect();
        shows.sort_by_key(|it| {
            let t = format!("{} {}", it.title, it.sub).to_lowercase();
            !words.iter().all(|w| t.contains(w.as_str()))
        });
        Ok(shows)
    }

    /// The country's podcast chart; the chart has no feed addresses, so they're looked up.
    fn top(&self) -> Result<Vec<Item>, String> {
        let a = agent();
        let chart = get_json(&a, &format!("https://itunes.apple.com/{}/rss/toppodcasts/limit=50/json", enc(&self.country)))?;
        let ids: Vec<String> = chart["feed"]["entry"].as_array().into_iter().flatten().filter_map(|e| e["id"]["attributes"]["im:id"].as_str().map(String::from)).collect();
        if ids.is_empty() {
            return Err("No chart for this country".into());
        }
        let v = get_json(&a, &format!("https://itunes.apple.com/lookup?id={}", ids.join(",")))?;
        let found: Vec<serde_json::Value> = v["results"].as_array().into_iter().flatten().cloned().collect();
        // keep the chart's order
        Ok(ids
            .iter()
            .filter_map(|id| found.iter().find(|r| r["collectionId"].as_u64().map(|c| c.to_string()).as_deref() == Some(id.as_str())))
            .filter_map(show_json)
            .map(|s| show_item(&s))
            .collect())
    }
}

// ---------------------------------------------------------------- the feed

/// The text inside <tag>…</tag> (CDATA unwrapped).
fn tag(x: &str, t: &str) -> Option<String> {
    let mut from = 0;
    // "<title" must not match "<title:" or "<titleFoo"
    let s = loop {
        let i = from + x[from..].find(&format!("<{t}"))?;
        let next = x[i + 1 + t.len()..].chars().next()?;
        if next == '>' || next == ' ' || next == '/' {
            break i;
        }
        from = i + 1;
    };
    let open_end = s + x[s..].find('>')?;
    if x[..open_end].ends_with('/') {
        return None;
    }
    let s = open_end + 1;
    let e = s + x[s..].find(&format!("</{t}>"))?;
    let v = x[s..e].trim();
    let v = v.strip_prefix("<![CDATA[").and_then(|v| v.strip_suffix("]]>")).unwrap_or(v);
    Some(v.trim().to_string())
}

/// An attribute of the first <tag …>.
fn attr(x: &str, t: &str, name: &str) -> Option<String> {
    let s = x.find(&format!("<{t} "))?;
    let e = s + x[s..].find('>')?;
    let el = &x[s..e];
    for q in ['"', '\''] {
        let key = format!(" {name}={q}");
        if let Some(i) = el.find(&key) {
            let v = &el[i + key.len()..];
            return v.find(q).map(|j| html::entities(&v[..j]));
        }
    }
    None
}

/// "1:02:03", "62:03" or "3723" → seconds.
fn seconds(s: &str) -> u64 {
    s.trim().split(':').fold(0, |a, p| a * 60 + p.trim().split('.').next().unwrap_or("0").parse::<u64>().unwrap_or(0))
}

fn length(secs: u64) -> String {
    match secs {
        0 => String::new(),
        s if s < 3600 => format!("{} min", (s + 30) / 60),
        s => format!("{} h {} min", s / 3600, (s % 3600 + 30) / 60),
    }
}

/// "Thu, 18 Dec 2026 05:00:00 GMT" → "18 Dec 2026".
fn day(s: &str) -> String {
    let s = s.split_once(", ").map(|x| x.1).unwrap_or(s);
    s.split_whitespace().take(3).collect::<Vec<_>>().join(" ")
}

fn fetch(url: &str) -> Result<String, String> {
    let r = agent().get(url).call().map_err(|e| e.to_string())?;
    let mut b = vec![];
    r.into_reader().take(12 * 1024 * 1024).read_to_end(&mut b).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&b).to_string())
}

fn episodes(show: &serde_json::Value) -> Result<Vec<Item>, String> {
    let feed = show["feed"].as_str().unwrap_or("");
    let x = fetch(feed)?;
    let name = show["title"].as_str().unwrap_or("Podcast").to_string();
    let art = show["art"].as_str().unwrap_or("").to_string();
    let done = played();
    let mut out = vec![];
    for it in x.split("<item").skip(1).take(150) {
        let Some(url) = attr(it, "enclosure", "url").filter(|u| u.starts_with("http")) else { continue };
        let ty = attr(it, "enclosure", "type").unwrap_or_default().to_lowercase();
        let lower = url.to_lowercase();
        let suffix = if ty.contains("mpeg") || lower.contains(".mp3") {
            "mp3"
        } else if ty.contains("m4a") || ty.contains("mp4") || ty.contains("aac") || lower.contains(".m4a") {
            "m4a"
        } else {
            continue; // video and formats Music can't play
        };
        if ty.starts_with("video") {
            continue;
        }
        let title = html::entities(&html_text(&tag(it, "title").unwrap_or_default()));
        let secs = tag(it, "itunes:duration").map(|d| seconds(&d)).unwrap_or(0);
        let when = tag(it, "pubDate").map(|d| day(&d)).unwrap_or_default();
        let cover = attr(it, "itunes:image", "href").filter(|u| u.starts_with("http")).unwrap_or_else(|| art.clone());
        let song = serde_json::json!({
            "id": format!("radio:{url}"),
            "title": title,
            "artist": name,
            "album": name,
            "cover": cover,
            "suffix": suffix,
            "duration": secs,
            "kbps": 0,
        });
        let mut sub = vec![];
        if done.iter().any(|d| *d == url) {
            sub.push("Played".to_string());
        }
        sub.extend([when, length(secs)].into_iter().filter(|s| !s.is_empty()));
        out.push(Item { id: song.to_string(), title, sub: sub.join(" · "), badge: String::new() });
    }
    if out.is_empty() {
        return Err("This show has no episodes Music can play".into());
    }
    let sub = if is_subscribed(feed) { "Unsubscribe" } else { "Subscribe" };
    let note = if sub == "Subscribe" { "Keep this show in Shows" } else { "Take it out of Shows" };
    out.insert(0, Item { id: format!("sub:{show}"), title: sub.into(), sub: note.into(), badge: String::new() });
    Ok(out)
}

/// A short message over the app, then back to the list.
fn flash(ui: &mut Ui, msg: &str, note: &str, ok: bool) {
    ui.backdrop(true, 0x99000000);
    ui.title("Podcasts", "left");
    let (w, h) = (W as f32, H as f32);
    let t = ui.g.fit(F::Semi, 30.0, msg, w - 120.0);
    ui.g.text(F::Semi, 30.0, &t, w / 2.0, h / 2.0, if ok { color::WHITE } else { color::RED }, Align::Center);
    if !note.is_empty() {
        ui.g.text(F::Med, saranpod_ui::design::size::CAPTION, note, w / 2.0, h / 2.0 + 46.0, color::TEXT2, Align::Center);
    }
    ui.present();
    std::thread::sleep(Duration::from_millis(1400));
}

impl Source for Podcasts {
    fn name(&self) -> &str {
        "Podcasts"
    }
    fn tabs(&self) -> Vec<String> {
        self.tabs.iter().map(|t| t.0.clone()).collect()
    }
    fn open_label(&self) -> &str {
        "Episodes"
    }
    fn sub_label(&self) -> &str {
        "Play"
    }
    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        match &self.tabs[tab].1 {
            Tab::Shows => {
                let s: Vec<Item> = subscribed().iter().map(show_item).collect();
                if s.is_empty() { Err("Shows you subscribe to show here".into()) } else { Ok(s) }
            }
            Tab::Top => self.top(),
            Tab::Search => match setting(CFG, "last") {
                Some(q) => self.search(&q),
                None => Err("Press START to search for a show".into()),
            },
            Tab::Topic(t) => self.search(t),
        }
    }
    fn opens_list(&self, it: &Item) -> bool {
        !it.id.starts_with("sub:")
    }
    fn sublist(&self, it: &Item) -> Result<Vec<Item>, String> {
        let show: serde_json::Value = serde_json::from_str(&it.id).map_err(|e| e.to_string())?;
        episodes(&show)
    }
    fn page(&self, it: &Item) -> Result<Vec<Para>, String> {
        Ok(vec![Para::Text(it.sub.clone())])
    }
    fn changes_lists(&self, it: &Item) -> bool {
        it.id.starts_with("sub:")
    }
    fn open(&self, it: &Item, ui: &mut Ui) -> bool {
        if let Some(show) = it.id.strip_prefix("sub:") {
            let show: serde_json::Value = serde_json::from_str(show).unwrap_or_default();
            let on = toggle_show(&show);
            let name = show["title"].as_str().unwrap_or("");
            flash(ui, &if on { format!("Subscribed to {name}") } else { format!("Unsubscribed from {name}") }, "", true);
            return true;
        }
        let song: serde_json::Value = serde_json::from_str(&it.id).unwrap_or_default();
        let cmd = serde_json::json!({"cmd": "play", "songs": [song], "index": 0});
        let ok = std::process::Command::new(MUSIC).arg("--send").arg(cmd.to_string()).output().is_ok_and(|o| o.status.success());
        if ok {
            mark_played(song["id"].as_str().unwrap_or("").trim_start_matches("radio:"));
            flash(ui, &format!("Playing {}", it.title), "Keeps playing when you leave. Home and Control Centre control it.", true);
        } else {
            flash(ui, "Saran Music isn't running", "", false);
        }
        true
    }
    fn start(&self, tab: usize, ui: &mut Ui) -> bool {
        if !matches!(self.tabs[tab].1, Tab::Search) {
            return false;
        }
        let mut kb = Keyboard::new("Search podcasts", &setting(CFG, "last").unwrap_or_default(), 80);
        loop {
            if saranpod_ui::app::signalled().is_some() {
                return false;
            }
            for k in ui.keys(Duration::from_millis(250)) {
                // the same keys as typing in the Browser
                let done = match k {
                    K::A => kb.press(),
                    K::Start => kb.done(),
                    K::B => {
                        kb.backspace();
                        Kb::Typing
                    }
                    K::X => {
                        kb.space();
                        Kb::Typing
                    }
                    K::Y => {
                        kb.shift();
                        Kb::Typing
                    }
                    K::L1 => {
                        kb.left();
                        Kb::Typing
                    }
                    K::R1 => {
                        kb.right();
                        Kb::Typing
                    }
                    K::Up | K::Down | K::Left | K::Right => {
                        let (dx, dy) = match k {
                            K::Up => (0, -1),
                            K::Down => (0, 1),
                            K::Left => (-1, 0),
                            _ => (1, 0),
                        };
                        kb.hat(dx, dy);
                        Kb::Typing
                    }
                    K::Menu => return false,
                    _ => Kb::Typing,
                };
                if let Kb::Done(q) = done {
                    let q = q.trim().to_string();
                    if q.is_empty() {
                        return false;
                    }
                    save_last(&q);
                    return true;
                }
            }
            ui.backdrop(true, 0x66000000);
            kb.draw(&mut ui.g, ui.accent);
            ui.present();
        }
    }
    fn start_label(&self) -> Option<&str> {
        Some("Search")
    }
}

/// Remember the last search (the Search tab shows it).
fn save_last(q: &str) {
    let p = data_path(CFG);
    let t = std::fs::read_to_string(&p).unwrap_or_default();
    let mut lines: Vec<String> = t.lines().filter(|l| !l.starts_with("last=")).map(String::from).collect();
    lines.push(format!("last={q}"));
    let _ = std::fs::write(&p, lines.join("\n") + "\n");
}

fn main() {
    let country = setting(CFG, "country")
        .or_else(|| setting("radio.cfg", "country"))
        .unwrap_or_else(|| "us".into())
        .trim()
        .to_lowercase();
    let mut tabs = vec![("Shows".to_string(), Tab::Shows), ("Top".to_string(), Tab::Top), ("Search".to_string(), Tab::Search)];
    for t in setting(CFG, "topics").unwrap_or_else(|| "history,science".into()).split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()) {
        tabs.push((title_case(&t), Tab::Topic(t)));
    }
    run(Podcasts { country, tabs });
}
