//! Videos for the Saran Store: YouTube through your own Invidious server (it fetches from YouTube;
//! the Brick only talks to it). Search, trending and your topics; A plays full screen.
//!
//! Settings in /mnt/SDCARD/Saran/Data/videos.cfg:
//!   server=http://<your server>:3030      (required: your Invidious)
//!   region=IN                             (trending country)
//!   topics=Music,Science,Cooking          (one tab each, a search)
//!   quality=480                           (480 or 360)
use saranpod_ui::design::color;
use saran_apps::{Item, Para, Source, agent, data_path, get_json, run, setting, short_num};
use saranpod_ui::app::{K, Ui};
use saranpod_ui::keyboard::{Kb, Keyboard};
use std::time::Duration;

const CFG: &str = "videos.cfg";

struct Videos {
    server: Option<String>,
    region: String,
    topics: Vec<String>,
    quality: u32,
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn dur(s: u64) -> String {
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn ago(t: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let d = (now - t).max(0);
    match d {
        _ if d < 3600 => format!("{} min ago", d / 60),
        _ if d < 86400 => format!("{} h ago", d / 3600),
        _ if d < 86400 * 30 => format!("{} days ago", d / 86400),
        _ if d < 86400 * 365 => format!("{} months ago", d / 86400 / 30),
        _ => format!("{} years ago", d / 86400 / 365),
    }
}

/// A failed connection means the server is out of reach (often: away from home), not that
/// the internet is down.
fn unreachable(e: String) -> String {
    let l = e.to_lowercase();
    if l.contains("dns") || l.contains("resolve") || l.contains("connect") || l.contains("network") || l.contains("timed out") {
        "Can't reach your video server (it may only work at home)".into()
    } else {
        e
    }
}

impl Videos {
    fn base(&self) -> Result<&str, String> {
        self.server.as_deref().ok_or_else(|| "Set your Invidious server: server=http://… in Saran/Data/videos.cfg".to_string())
    }

    fn videos(&self, path: &str) -> Result<Vec<Item>, String> {
        let v = get_json(&agent(), &format!("{}/api/v1/{path}", self.base()?)).map_err(unreachable)?;
        let list = v.as_array().ok_or_else(|| v["error"].as_str().unwrap_or("bad answer").to_string())?;
        Ok(list
            .iter()
            // live streams don't play yet (YouTube sends them differently)
            .filter(|x| x["type"].as_str().is_none_or(|t| t == "video") && !x["liveNow"].as_bool().unwrap_or(false) && x["lengthSeconds"].as_u64().unwrap_or(0) > 0)
            .map(|x| {
                let len = x["lengthSeconds"].as_u64().unwrap_or(0);
                let mut sub = vec![x["author"].as_str().unwrap_or("").to_string(), dur(len)];
                if let Some(n) = x["viewCount"].as_u64() {
                    sub.push(format!("{} views", short_num(n)));
                }
                if let Some(t) = x["published"].as_i64().filter(|t| *t > 0) {
                    sub.push(ago(t));
                }
                Item {
                    id: x["videoId"].as_str().unwrap_or("").to_string(),
                    title: x["title"].as_str().unwrap_or("").to_string(),
                    sub: sub.join(" · "),
                    badge: if len >= 3600 { format!("{}h", len / 3600) } else { format!("{}m", (len / 60).max(1)) },
                }
            })
            .collect())
    }

    /// The video's and its sound's addresses, through the server (H.264 + AAC, which the
    /// Brick decodes): one file when YouTube has one, else the two separate streams.
    fn streams(&self, id: &str) -> Result<(String, Option<String>), String> {
        let base = self.base()?;
        let v = get_json(&agent(), &format!("{base}/api/v1/videos/{id}?local=true")).map_err(unreachable)?;
        if let Some(e) = v["error"].as_str() {
            return Err(e.to_string());
        }
        let has = |key: &str, itag: &str| v[key].as_array().is_some_and(|a| a.iter().any(|f| f["itag"].as_str() == Some(itag)));
        let url = |itag: &str| format!("{base}/latest_version?id={id}&itag={itag}&local=true");
        let order: &[&str] = if self.quality >= 480 { &["135", "134"] } else { &["134", "135"] };
        if let Some(it) = order.iter().find(|i| has("adaptiveFormats", i)) {
            if has("adaptiveFormats", "140") {
                return Ok((url(it), Some(url("140"))));
            }
        }
        if has("formatStreams", "18") {
            return Ok((url("18"), None));
        }
        Err("No version of this video the Brick can play".into())
    }
}

/// Where an address really leads: the server answers with redirects, which TVs don't follow.
fn final_url(start: &str) -> String {
    let a = ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(8)).build();
    let mut u = start.to_string();
    for _ in 0..6 {
        let r = match a.get(&u).set("Range", "bytes=0-0").call() {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(_) => break,
        };
        if !(300..400).contains(&r.status()) {
            break;
        }
        let Some(loc) = r.header("location").map(String::from) else { break };
        u = match url::Url::parse(&u).and_then(|b| b.join(&loc)) {
            Ok(n) => n.to_string(),
            Err(_) => break,
        };
    }
    u
}

/// A file's size, from the answer to a one-byte request ("Content-Range: bytes 0-0/N").
fn size_of(u: &str) -> Option<u64> {
    let r = agent().get(u).set("Range", "bytes=0-0").call().ok()?;
    r.header("content-range")?.rsplit('/').next()?.trim().parse().ok()
}

impl Videos {
    /// One file with picture and sound, for a TV: 720p when YouTube still has it, else 360p.
    /// Still through your server; the Brick passes it on to the TV with its size (the
    /// server's stream doesn't say it, TVs need it: it is in the address, clen=).
    fn tv_stream(&self, id: &str) -> Result<String, String> {
        let base = self.base()?;
        let v = get_json(&agent(), &format!("{base}/api/v1/videos/{id}?local=true")).map_err(unreachable)?;
        if let Some(e) = v["error"].as_str() {
            return Err(e.to_string());
        }
        let has = |itag: &str| v["formatStreams"].as_array().is_some_and(|a| a.iter().any(|f| f["itag"].as_str() == Some(itag)));
        let url = ["22", "18"].iter().find(|i| has(i)).map(|it| format!("{base}/latest_version?id={id}&itag={it}&local=true")).ok_or_else(|| "No version of this video a TV can play".to_string())?;
        let fin = final_url(&url);
        // its size: from the address when it says (clen=), else ask for one byte of it
        let clen = url::Url::parse(&fin).ok().and_then(|u| u.query_pairs().find(|(k, _)| k == "clen").and_then(|(_, v)| v.parse::<u64>().ok())).or_else(|| size_of(&url.replace("&local=true", ""))).unwrap_or(0);
        if clen == 0 {
            return Ok(fin);
        }
        saranpod_ui::cast::share_url(&fin, clen, "video/mp4").ok_or_else(|| "Couldn't share the video on the Wi-Fi".to_string())
    }
}

impl Source for Videos {
    fn name(&self) -> &str {
        "Videos"
    }
    fn tabs(&self) -> Vec<String> {
        let mut t = vec!["Search".to_string(), "Trending".to_string()];
        t.extend(self.topics.iter().cloned());
        t
    }
    fn open_label(&self) -> &str {
        "Play"
    }
    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        match tab {
            0 => match setting(CFG, "last") {
                Some(q) => self.videos(&format!("search?q={}&type=video&region={}", enc(&q), self.region)),
                None => Err("Press START to search".into()),
            },
            1 => {
                let v = self.videos(&format!("trending?region={}", self.region))?;
                if v.is_empty() {
                    return Err("Trending today is all live streams, which don't play yet".into());
                }
                Ok(v)
            }
            t => {
                let q = &self.topics[t - 2];
                self.videos(&format!("search?q={}&type=video&region={}", enc(q), self.region))
            }
        }
    }
    fn page(&self, it: &Item) -> Result<Vec<Para>, String> {
        Ok(vec![Para::Text(it.sub.clone())])
    }
    fn open(&self, it: &Item, ui: &mut Ui) -> bool {
        let r = saran_video::player::play(ui, &it.title, &|| self.streams(&it.id), Some(&|| self.tv_stream(&it.id)));
        if let Err(e) = r {
            // say why on a plain screen for a moment
            ui.backdrop(true, 0x99000000);
            ui.title("Videos", "left");
            let msg = if e.contains("video server") { e.clone() } else { saran_apps::short_err(&e) };
            ui.g.text(saranpod_ui::gfx::F::Semi, 26.0, &msg, saranpod_ui::gfx::W as f32 / 2.0, 380.0, color::RED, saranpod_ui::gfx::Align::Center);
            ui.present();
            std::thread::sleep(Duration::from_secs(3));
        }
        true
    }
    fn start(&self, tab: usize, ui: &mut Ui) -> bool {
        if tab != 0 {
            return false;
        }
        let mut kb = Keyboard::new("Search videos", &setting(CFG, "last").unwrap_or_default(), 80);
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
                    save(&q);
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

/// Remember the last search (shown in the Search tab).
fn save(q: &str) {
    let p = data_path(CFG);
    let t = std::fs::read_to_string(&p).unwrap_or_default();
    let mut lines: Vec<String> = t.lines().filter(|l| !l.starts_with("last=")).map(String::from).collect();
    lines.push(format!("last={q}"));
    let _ = std::fs::write(&p, lines.join("\n") + "\n");
}

fn main() {
    let topics = setting(CFG, "topics").unwrap_or_else(|| "Music,Science,Cooking".into()).split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    run(Videos {
        server: setting(CFG, "server").map(|s| s.trim_end_matches('/').to_string()),
        region: setting(CFG, "region").unwrap_or_else(|| "US".into()),
        topics,
        quality: setting(CFG, "quality").and_then(|q| q.parse().ok()).unwrap_or(480),
    });
}
