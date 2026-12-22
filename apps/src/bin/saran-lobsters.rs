//! Lobsters for the Saran Store: a computing community, by tags, with each story's
//! comments. Uses lobste.rs's open JSON (no account).
use saran_apps::{Item, Para, Source, agent, get_json, html_text, run};

const TABS: [(&str, &str); 6] = [("Hottest", "hottest"), ("Newest", "newest"), ("Rust", "t/rust"), ("Linux", "t/linux"), ("Programming", "t/programming"), ("Security", "t/security")];

struct Lobsters;

fn user(v: &serde_json::Value) -> String {
    v.as_str().map(String::from).or_else(|| v["username"].as_str().map(String::from)).unwrap_or_default()
}

impl Source for Lobsters {
    fn name(&self) -> &str {
        "Lobsters"
    }
    fn tabs(&self) -> Vec<String> {
        TABS.iter().map(|t| t.0.to_string()).collect()
    }
    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        let v = get_json(&agent(), &format!("https://lobste.rs/{}.json", TABS[tab].1))?;
        Ok(v.as_array()
            .ok_or("bad answer")?
            .iter()
            .map(|s| {
                let tags: Vec<&str> = s["tags"].as_array().map(|t| t.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
                Item {
                    id: s["short_id"].as_str().unwrap_or("").to_string(),
                    title: s["title"].as_str().unwrap_or("").to_string(),
                    sub: format!("{} comments · {} · {}", s["comment_count"].as_u64().unwrap_or(0), user(&s["submitter_user"]), tags.join(", ")),
                    badge: s["score"].as_i64().unwrap_or(0).to_string(),
                }
            })
            .collect())
    }
    fn page(&self, it: &Item) -> Result<Vec<Para>, String> {
        let v = get_json(&agent(), &format!("https://lobste.rs/s/{}.json", it.id))?;
        let mut out = vec![];
        if let Some(u) = v["url"].as_str().filter(|u| !u.is_empty()) {
            out.push(Para::Meta(u.to_string()));
        }
        let d = html_text(v["description"].as_str().unwrap_or(""));
        if !d.trim().is_empty() {
            out.push(Para::Text(d));
        }
        let cs = v["comments"].as_array().cloned().unwrap_or_default();
        if !cs.is_empty() {
            out.push(Para::Head("Comments".into()));
        }
        // top-level comments and their first replies
        for c in cs.iter().filter(|c| c["depth"].as_u64().unwrap_or(0) <= 1).take(30) {
            let who = format!("{}{} · {} points", if c["depth"].as_u64().unwrap_or(0) == 1 { "reply · " } else { "" }, user(&c["commenting_user"]), c["score"].as_i64().unwrap_or(0));
            out.push(Para::Note(who, html_text(c["comment"].as_str().unwrap_or(""))));
        }
        Ok(out)
    }
}

fn main() {
    run(Lobsters);
}
