//! Your own Invidious server finds a video's address; the Brick then streams it straight from
//! YouTube, like a phone. Only when YouTube refuses that does it come through the server.
use saran_apps::{agent, get_json};
use serde_json::Value;
use std::time::Duration;

/// What a video app needs to play one video.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    pub title: String,
    pub by: String,
    pub url: String,
    /// The sound's own address, when it doesn't come with the picture.
    pub sound: Option<String>,
}

#[derive(Clone)]
pub struct Invidious {
    base: String,
    quality: u32,
}

/// A failed connection means the server is out of reach (often: away from home), not that
/// the internet is down.
pub fn unreachable(e: String) -> String {
    let l = e.to_lowercase();
    if ["dns", "resolve", "connect", "network", "timed out"].iter().any(|w| l.contains(w)) {
        "Can't reach your video server (it may only work at home)".into()
    } else {
        e
    }
}

fn has(v: &Value, list: &str, itag: &str) -> bool {
    v[list].as_array().is_some_and(|a| a.iter().any(|f| f["itag"].as_str() == Some(itag)))
}

impl Invidious {
    /// `quality`: 480 or 360.
    pub fn new(base: &str, quality: u32) -> Invidious {
        Invidious { base: base.trim_end_matches('/').to_string(), quality }
    }

    pub fn api(&self, path: &str) -> Result<Value, String> {
        let v = get_json(&agent(), &format!("{}/api/v1/{path}", self.base)).map_err(unreachable)?;
        match v["error"].as_str() {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }

    /// A video's picture (`name` as YouTube calls it: hq720, mqdefault, oar2).
    pub fn thumb(&self, id: &str, name: &str) -> String {
        format!("{}/vi/{id}/{name}.jpg", self.base)
    }

    fn url(&self, id: &str, itag: &str) -> String {
        format!("{}/latest_version?id={id}&itag={itag}&local=true", self.base)
    }

    /// The video's and its sound's addresses (H.264 + AAC, which the Brick decodes): the two
    /// separate streams, or one file where YouTube has only that. Straight from YouTube; a
    /// piece YouTube refuses comes through the server.
    pub fn clip(&self, id: &str) -> Result<Clip, String> {
        let v = self.api(&format!("videos/{id}?local=true"))?;
        let c = self.pick(id, &v).ok_or("No version of this video the Brick can play")?;
        let sound = c.sound.clone().map(|s| std::thread::spawn(move || straight(&s)));
        let url = straight(&c.url);
        Ok(Clip { url, sound: sound.map(|t| t.join().unwrap_or_else(|_| c.sound.clone().unwrap_or_default())), ..c })
    }

    fn pick(&self, id: &str, v: &Value) -> Option<Clip> {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let order = if self.quality >= 480 { ["135", "134"] } else { ["134", "135"] };
        let two = order.iter().find(|i| has(v, "adaptiveFormats", i)).filter(|_| has(v, "adaptiveFormats", "140"));
        let (url, sound) = match two {
            Some(i) => (self.url(id, i), Some(self.url(id, "140"))),
            None if has(v, "formatStreams", "18") => (self.url(id, "18"), None),
            None => return None,
        };
        Some(Clip { title: text("title"), by: text("author"), url, sound })
    }

    /// One file with picture and sound, for a TV: 720p when YouTube still has it, else 360p.
    /// Still through your server; the Brick passes it on to the TV with its size (the
    /// server's stream doesn't say it, TVs need it: it is in the address, clen=).
    pub fn tv_stream(&self, id: &str) -> Result<String, String> {
        let v = self.api(&format!("videos/{id}?local=true"))?;
        let url = ["22", "18"].iter().find(|i| has(&v, "formatStreams", i)).map(|i| self.url(id, i)).ok_or("No version of this video a TV can play")?;
        let fin = final_url(&url);
        // its size: from the address when it says (clen=), else ask for one byte of it
        let clen = url::Url::parse(&fin).ok().and_then(|u| u.query_pairs().find(|(k, _)| k == "clen").and_then(|(_, v)| v.parse::<u64>().ok())).or_else(|| size_of(&url.replace("&local=true", ""))).unwrap_or(0);
        if clen == 0 {
            return Ok(fin);
        }
        saranpod_ui::cast::share_url(&fin, clen, "video/mp4").ok_or_else(|| "Couldn't share the video on the Wi-Fi".to_string())
    }
}

/// The address on the Brick for a stream of the server's (`url`, with local=true): its bytes
/// come straight from YouTube, or through the server when that fails.
fn straight(url: &str) -> String {
    let a = ureq::AgentBuilder::new().redirects(0).timeout_connect(Duration::from_secs(4)).timeout_read(Duration::from_secs(10)).build();
    let google = find(&a, &url.replace("&local=true", ""));
    if google.is_none() {
        return url.to_string();
    }
    let (home, google) = (url.to_string(), std::sync::Mutex::new(google));
    let ask = move |from: u64, to: u64| {
        let range = format!("bytes={from}-{to}");
        let now = google.lock().unwrap().clone();
        if let Some(u) = now {
            match a.get(&u).set("Range", &range).call() {
                Ok(r) if r.status() == 206 => return Ok(r),
                _ => *google.lock().unwrap() = None, // refused, or its time is up
            }
        }
        agent().get(&home).set("Range", &range).call().map_err(|e| e.to_string())
    };
    crate::relay::address(std::sync::Arc::new(ask)).unwrap_or_else(|_| url.to_string())
}

/// YouTube's own address of a stream, once it has answered. Never anybody else's.
fn find(a: &ureq::Agent, start: &str) -> Option<String> {
    let mut u = url::Url::parse(start).ok()?;
    for _ in 0..6 {
        let r = a.get(u.as_str()).set("Range", "bytes=0-1").call().ok()?;
        match r.status() {
            206 => return (u.scheme() == "https" && u.host_str()?.ends_with(".googlevideo.com")).then(|| u.to_string()),
            300..=399 => u = u.join(r.header("location")?).ok()?,
            _ => return None,
        }
    }
    None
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_what_the_brick_can_play() {
        let s = Invidious::new("http://srv:3030/", 480);
        let both = json!({"title": "T", "author": "C", "adaptiveFormats": [{"itag": "134"}, {"itag": "135"}, {"itag": "140"}]});
        let c = s.pick("x", &both).unwrap();
        assert!(c.url.starts_with("http://srv:3030/latest_version?id=x&itag=135") && c.sound.unwrap().contains("itag=140"));
        assert_eq!((c.title.as_str(), c.by.as_str()), ("T", "C"));
        assert!(Invidious::new("http://srv", 360).pick("x", &both).unwrap().url.contains("itag=134"));
        let one = s.pick("x", &json!({"adaptiveFormats": [{"itag": "135"}], "formatStreams": [{"itag": "18"}]})).unwrap();
        assert!(one.url.contains("itag=18") && one.sound.is_none());
        assert!(s.pick("x", &json!({"adaptiveFormats": []})).is_none());
    }
}
