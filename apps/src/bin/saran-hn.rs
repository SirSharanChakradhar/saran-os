//! Hacker News for the Saran Store: Top, New, Best, Ask and Show, with each story's
//! text and top comments. Uses the open Hacker News API (no account).
use saran_apps::{Item, Para, Source, agent, ago, get_json, html_text, run};
use serde_json::Value;

const API: &str = "https://hacker-news.firebaseio.com/v0";
const PER_TAB: usize = 30;
const COMMENTS: usize = 12;

struct Hn;

/// Fetch items by id, a few at a time, keeping their order.
fn items(ids: &[u64]) -> Vec<Value> {
    let chunks: Vec<Vec<u64>> = ids.chunks(ids.len().div_ceil(6).max(1)).map(|c| c.to_vec()).collect();
    let handles: Vec<_> = chunks
        .into_iter()
        .map(|c| {
            std::thread::spawn(move || {
                let a = agent();
                c.iter().filter_map(|id| get_json(&a, &format!("{API}/item/{id}.json")).ok()).collect::<Vec<Value>>()
            })
        })
        .collect();
    handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
}

fn domain(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or("").trim_start_matches("www.").to_string()
}

impl Source for Hn {
    fn name(&self) -> &str {
        "Hacker News"
    }
    fn tabs(&self) -> Vec<String> {
        ["Top", "New", "Best", "Ask", "Show"].iter().map(|s| s.to_string()).collect()
    }
    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        let feed = ["topstories", "newstories", "beststories", "askstories", "showstories"][tab];
        let ids: Vec<u64> = get_json(&agent(), &format!("{API}/{feed}.json"))?
            .as_array()
            .ok_or("bad answer")?
            .iter()
            .filter_map(Value::as_u64)
            .take(PER_TAB)
            .collect();
        Ok(items(&ids)
            .into_iter()
            .filter(|v| v["deleted"].as_bool() != Some(true) && v["title"].is_string())
            .map(|v| {
                let score = v["score"].as_u64().unwrap_or(0);
                let n = v["descendants"].as_u64().unwrap_or(0);
                let mut sub = format!("{} comments · {} · {}", n, v["by"].as_str().unwrap_or("?"), ago(v["time"].as_i64().unwrap_or(0)));
                if let Some(u) = v["url"].as_str() {
                    sub = format!("{} · {sub}", domain(u));
                }
                Item { id: v["id"].as_u64().unwrap_or(0).to_string(), title: v["title"].as_str().unwrap_or("").to_string(), sub, badge: score.to_string() }
            })
            .collect())
    }
    fn page(&self, it: &Item) -> Result<Vec<Para>, String> {
        let v = get_json(&agent(), &format!("{API}/item/{}.json", it.id))?;
        let mut out = vec![Para::Meta(format!("{} points", v["score"].as_u64().unwrap_or(0)))];
        if let Some(u) = v["url"].as_str() {
            out.push(Para::Meta(u.to_string()));
        }
        if let Some(t) = v["text"].as_str() {
            out.push(Para::Text(html_text(t)));
        }
        let kids: Vec<u64> = v["kids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).take(COMMENTS).collect()).unwrap_or_default();
        if !kids.is_empty() {
            out.push(Para::Head("Comments".into()));
            for c in items(&kids) {
                let (Some(who), Some(t)) = (c["by"].as_str(), c["text"].as_str()) else { continue };
                out.push(Para::Note(format!("{who} · {}", ago(c["time"].as_i64().unwrap_or(0))), html_text(t)));
            }
        }
        Ok(out)
    }
}

fn main() {
    run(Hn);
}
