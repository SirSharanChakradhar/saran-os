//! Reddit for the Saran Store: hot posts from a few tech communities, each with its text and
//! top comments. Read-only, through Reddit's official API as an "installed app": Reddit gives
//! each device a token without a password, but it needs the app's ID, made once at
//! reddit.com/prefs/apps and kept in /mnt/SDCARD/Saran/Data/reddit.cfg as `client_id=...`.
//! The list of communities can be changed there too: `subs=linux,rust,programming`.
use saran_apps::{Item, Para, Source, ago, html_text, run, short_num};
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const CFG: &str = "/mnt/SDCARD/Saran/Data/reddit.cfg";
const UA: &str = "linux:saran-os-reddit:1.0 (Saran OS for TrimUI Brick)";
const SUBS: &str = "popular,linux,programming,rust,technology,SBCGaming,selfhosted";

struct Reddit {
    id: Option<String>,
    subs: Vec<String>,
    token: Mutex<Option<(String, Instant)>>,
}

fn cfg(key: &str) -> Option<String> {
    std::fs::read_to_string(CFG).ok()?.lines().find_map(|l| l.strip_prefix(&format!("{key}="))).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// This device's own id for Reddit (made once, kept with the settings).
fn device_id() -> String {
    if let Some(d) = cfg("device_id") {
        return d;
    }
    let mut b = [0u8; 12];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = std::io::Read::read_exact(&mut f, &mut b);
    }
    let d: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let _ = std::fs::create_dir_all("/mnt/SDCARD/Saran/Data");
    let old = std::fs::read_to_string(CFG).unwrap_or_default();
    let _ = std::fs::write(CFG, format!("{old}{}device_id={d}\n", if old.is_empty() || old.ends_with('\n') { "" } else { "\n" }));
    d
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(6)).timeout(Duration::from_secs(15)).user_agent(UA).build()
}

/// "Basic <base64(id:)>" for the token request.
fn basic(id: &str) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let s = format!("{id}:");
    let b = s.as_bytes();
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    format!("Basic {out}")
}

impl Reddit {
    fn token(&self) -> Result<String, String> {
        let id = self.id.as_ref().ok_or("Add your Reddit app ID: see Saran/Data/reddit.cfg")?;
        let mut t = self.token.lock().unwrap();
        if let Some((tok, until)) = t.as_ref() {
            if Instant::now() < *until {
                return Ok(tok.clone());
            }
        }
        let r = agent()
            .post("https://www.reddit.com/api/v1/access_token")
            .set("Authorization", &basic(id))
            .send_form(&[("grant_type", "https://oauth.reddit.com/grants/installed_client"), ("device_id", &device_id())])
            .map_err(|e| match e {
                ureq::Error::Status(401, _) => "Reddit didn't accept the app ID".to_string(),
                e => e.to_string(),
            })?
            .into_json::<Value>()
            .map_err(|e| e.to_string())?;
        let tok = r["access_token"].as_str().ok_or("Reddit gave no token")?.to_string();
        let secs = r["expires_in"].as_u64().unwrap_or(3600).saturating_sub(120);
        *t = Some((tok.clone(), Instant::now() + Duration::from_secs(secs)));
        Ok(tok)
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        let tok = self.token()?;
        agent()
            .get(&format!("https://oauth.reddit.com{path}"))
            .set("Authorization", &format!("Bearer {tok}"))
            .call()
            .map_err(|e| e.to_string())?
            .into_json::<Value>()
            .map_err(|e| e.to_string())
    }
}

fn text(v: &Value) -> String {
    html_text(v.as_str().unwrap_or(""))
}

impl Source for Reddit {
    fn name(&self) -> &str {
        "Reddit"
    }
    fn tabs(&self) -> Vec<String> {
        self.subs.iter().map(|s| if s == "popular" { "Popular".into() } else { format!("r/{s}") }).collect()
    }
    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        let v = self.get(&format!("/r/{}/hot?limit=40&raw_json=1", self.subs[tab]))?;
        Ok(v["data"]["children"]
            .as_array()
            .ok_or("bad answer")?
            .iter()
            .map(|c| &c["data"])
            // nothing marked adult, and no pinned rules posts
            .filter(|d| d["over_18"].as_bool() != Some(true) && d["stickied"].as_bool() != Some(true))
            .map(|d| {
                let sub = format!(
                    "r/{} · {} comments · {} · {}",
                    d["subreddit"].as_str().unwrap_or(""),
                    short_num(d["num_comments"].as_u64().unwrap_or(0)),
                    d["author"].as_str().unwrap_or(""),
                    ago(d["created_utc"].as_f64().unwrap_or(0.0) as i64)
                );
                Item {
                    id: d["id"].as_str().unwrap_or("").to_string(),
                    title: text(&d["title"]),
                    sub,
                    badge: short_num(d["score"].as_i64().unwrap_or(0).max(0) as u64),
                }
            })
            .collect())
    }
    fn page(&self, it: &Item) -> Result<Vec<Para>, String> {
        let v = self.get(&format!("/comments/{}?limit=25&depth=1&sort=top&raw_json=1", it.id))?;
        let post = &v[0]["data"]["children"][0]["data"];
        let mut out = vec![Para::Meta(format!("{} points", short_num(post["score"].as_i64().unwrap_or(0).max(0) as u64)))];
        let body = text(&post["selftext"]);
        if !body.trim().is_empty() {
            out.push(Para::Text(body));
        } else if let Some(u) = post["url"].as_str().filter(|u| !u.contains("reddit.com/r/")) {
            out.push(Para::Meta(u.to_string()));
        }
        let comments: Vec<&Value> = v[1]["data"]["children"].as_array().map(|a| a.iter().filter(|c| c["kind"] == "t1").map(|c| &c["data"]).collect()).unwrap_or_default();
        if !comments.is_empty() {
            out.push(Para::Head("Top comments".into()));
            for c in comments {
                out.push(Para::Note(
                    format!("{} · {} points · {}", c["author"].as_str().unwrap_or(""), c["score"].as_i64().unwrap_or(0), ago(c["created_utc"].as_f64().unwrap_or(0.0) as i64)),
                    text(&c["body"]),
                ));
            }
        }
        Ok(out)
    }
}

fn main() {
    // make the settings file with notes on first start, so it's easy to fill in
    if std::fs::metadata(CFG).is_err() {
        let _ = std::fs::create_dir_all("/mnt/SDCARD/Saran/Data");
        let _ = std::fs::write(
            CFG,
            format!("# Reddit for Saran. Make an \"installed app\" at reddit.com/prefs/apps\n# (redirect URI http://localhost) and put its ID after client_id=\nclient_id=\nsubs={SUBS}\n"),
        );
    }
    let subs = cfg("subs").unwrap_or_else(|| SUBS.into()).split(',').map(|s| s.trim().trim_start_matches("r/").to_string()).filter(|s| !s.is_empty()).collect();
    run(Reddit { id: cfg("client_id"), subs, token: Mutex::new(None) });
}
