//! Radio for the Saran Store: internet radio stations from the free Radio Browser directory
//! (radio-browser.info). A plays the station in Saran Music's background player, so it keeps
//! playing after you leave and shows on Home and in Control Centre.
//!
//! Settings in /mnt/SDCARD/Saran/Data/radio.cfg:
//!   country=IN                       (the Top tab: most played in this country; empty = world)
//!                                    (IN also has an Akashvani tab: All India Radio)
//!   languages=telugu,hindi           (a tab each)
//!   tags=devotional,news             (a tab each)
use saranpod_ui::design::color;
use saran_apps::{Item, Para, Source, agent, data_path, get_json, run, setting};
use saranpod_ui::app::Ui;
use std::time::Duration;

const CFG: &str = "radio.cfg";
const RECENT: &str = "radio-recent.json";
const MUSIC: &str = "/usr/saranpod/SaranPod Music.pak/saranpod-music";
// Radio Browser's servers (any one will do)
const SERVERS: [&str; 3] = ["https://de1.api.radio-browser.info", "https://fi1.api.radio-browser.info", "https://de2.api.radio-browser.info"];

enum Tab {
    Top,
    Language(String),
    Tag(String),
    /// stations with one of these in their name
    Names(&'static [&'static str]),
    Recent,
}

struct Radio {
    country: String,
    tabs: Vec<(String, Tab)>,
}

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A station as the list shows it; everything to play it is in the id (JSON).
fn item(s: &serde_json::Value) -> Option<Item> {
    let codec = s["codec"].as_str().unwrap_or("").to_uppercase();
    // Music decodes MP3 and AAC, sent as one stream or in pieces (HLS)
    if !(codec == "MP3" || codec.starts_with("AAC")) {
        return None;
    }
    if saran_apps::filter::blocked(&format!("{} {}", s["name"].as_str().unwrap_or(""), s["tags"].as_str().unwrap_or("").replace(',', " "))) {
        return None;
    }
    let url = s["url_resolved"].as_str().filter(|u| u.starts_with("http"))?;
    let name = s["name"].as_str()?.trim().to_string();
    let kbps = s["bitrate"].as_u64().unwrap_or(0);
    let lang = s["language"].as_str().unwrap_or("").split(',').next().unwrap_or("").trim().to_string();
    let place = s["state"].as_str().filter(|x| !x.is_empty()).or(s["country"].as_str()).unwrap_or("").to_string();
    let tags: Vec<&str> = s["tags"].as_str().unwrap_or("").split(',').map(str::trim).filter(|t| !t.is_empty()).take(3).collect();
    let mut sub: Vec<String> = vec![];
    if !lang.is_empty() {
        sub.push(title_case(&lang));
    }
    if !place.is_empty() {
        sub.push(place.clone());
    }
    if !tags.is_empty() {
        sub.push(tags.join(", "));
    }
    let song = serde_json::json!({
        "id": format!("radio:{url}"),
        "title": name,
        "artist": if place.is_empty() { "Radio".to_string() } else { place },
        "album": if lang.is_empty() { "Radio".to_string() } else { title_case(&lang) },
        "cover": s["favicon"].as_str().filter(|f| f.starts_with("http")).unwrap_or(""),
        "suffix": if codec == "MP3" { "mp3" } else { "aac" },
        "duration": 0,
        "kbps": kbps,
    });
    Some(Item {
        id: song.to_string(),
        title: name,
        sub: sub.join(" · "),
        badge: if kbps > 0 { kbps.to_string() } else { "FM".into() },
    })
}

impl Radio {
    fn stations(&self, query: &str) -> Result<Vec<Item>, String> {
        let a = agent();
        let mut last = String::new();
        for s in SERVERS {
            match get_json(&a, &format!("{s}/json/stations/search?{query}&hidebroken=true&order=clickcount&reverse=true&limit=200")) {
                Ok(v) => {
                    let mut seen = std::collections::HashSet::new();
                    return Ok(v.as_array().into_iter().flatten().filter_map(item).filter(|i| seen.insert(i.title.to_lowercase())).collect());
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

fn recent() -> Vec<Item> {
    std::fs::read_to_string(data_path(RECENT))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<serde_json::Value>>(&t).ok())
        .unwrap_or_default()
        .iter()
        .map(|v| Item {
            id: v["id"].as_str().unwrap_or("").into(),
            title: v["title"].as_str().unwrap_or("").into(),
            sub: v["sub"].as_str().unwrap_or("").into(),
            badge: v["badge"].as_str().unwrap_or("").into(),
        })
        .collect()
}

fn remember(it: &Item) {
    let mut list: Vec<Item> = recent().into_iter().filter(|r| r.title != it.title).collect();
    list.insert(0, Item { id: it.id.clone(), title: it.title.clone(), sub: it.sub.clone(), badge: it.badge.clone() });
    list.truncate(30);
    let v: Vec<_> = list.iter().map(|i| serde_json::json!({"id": i.id, "title": i.title, "sub": i.sub, "badge": i.badge})).collect();
    let _ = std::fs::write(data_path(RECENT), serde_json::to_string(&v).unwrap_or_default());
}

impl Source for Radio {
    fn name(&self) -> &str {
        "Radio"
    }
    fn tabs(&self) -> Vec<String> {
        self.tabs.iter().map(|t| t.0.clone()).collect()
    }
    fn open_label(&self) -> &str {
        "Play"
    }
    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        match &self.tabs[tab].1 {
            Tab::Top if self.country.is_empty() => self.stations("x=1"),
            Tab::Top => self.stations(&format!("countrycode={}", enc(&self.country))),
            Tab::Language(l) => self.stations(&format!("language={}", enc(l))),
            Tab::Tag(t) => self.stations(&format!("tag={}&tagExact=true", enc(t))),
            Tab::Names(names) => {
                let (mut all, mut last) = (vec![], Err("No stations found".to_string()));
                for n in *names {
                    match self.stations(&format!("countrycode={}&name={}", enc(&self.country), enc(n))) {
                        Ok(v) => all.extend(v),
                        Err(e) => last = Err(e),
                    }
                }
                let mut seen = std::collections::HashSet::new();
                all.retain(|i: &Item| seen.insert(i.title.to_lowercase()));
                if all.is_empty() { last } else { Ok(all) }
            }
            Tab::Recent => {
                let r = recent();
                if r.is_empty() { Err("Stations you play show here".into()) } else { Ok(r) }
            }
        }
    }
    fn page(&self, it: &Item) -> Result<Vec<Para>, String> {
        Ok(vec![Para::Text(it.sub.clone())])
    }
    fn open(&self, it: &Item, ui: &mut Ui) -> bool {
        // play it in Music's background player
        let song: serde_json::Value = serde_json::from_str(&it.id).unwrap_or_default();
        let cmd = serde_json::json!({"cmd": "play", "songs": [song], "index": 0});
        let ok = std::process::Command::new(MUSIC).arg("--send").arg(cmd.to_string()).output().is_ok_and(|o| o.status.success());
        if ok {
            remember(it);
        }
        let msg = if ok { format!("Playing {}", it.title) } else { "Saran Music isn't running".to_string() };
        ui.backdrop(true, 0x99000000);
        ui.title("Radio", "left");
        let (w, h) = (saranpod_ui::gfx::W as f32, saranpod_ui::gfx::H as f32);
        let t = ui.g.fit(saranpod_ui::gfx::F::Semi, 30.0, &msg, w - 120.0);
        ui.g.text(saranpod_ui::gfx::F::Semi, 30.0, &t, w / 2.0, h / 2.0, if ok { color::WHITE } else { color::RED }, saranpod_ui::gfx::Align::Center);
        if ok {
            ui.g.text(saranpod_ui::gfx::F::Med, saranpod_ui::design::size::CAPTION, "Keeps playing when you leave. Home and Control Centre control it.", w / 2.0, h / 2.0 + 44.0, color::TEXT2, saranpod_ui::gfx::Align::Center);
        }
        ui.present();
        std::thread::sleep(Duration::from_millis(1500));
        true
    }
}

fn main() {
    let list = |k: &str, d: &str| -> Vec<String> {
        setting(CFG, k).unwrap_or_else(|| d.into()).split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect()
    };
    let mut tabs = vec![("Top".to_string(), Tab::Top)];
    let country = setting(CFG, "country").unwrap_or_default().trim().to_uppercase();
    if country == "IN" {
        // All India Radio: hundreds of stations, a few of them popular enough for Top
        tabs.push(("Akashvani".to_string(), Tab::Names(&["akashvani", "aakashvani", "all india radio", "vividh bharati"])));
    }
    for l in list("languages", "") {
        tabs.push((title_case(&l), Tab::Language(l)));
    }
    for t in list("tags", "news,classical,jazz") {
        tabs.push((title_case(&t), Tab::Tag(t)));
    }
    tabs.push(("Recent".to_string(), Tab::Recent));
    run(Radio { country, tabs });
}
