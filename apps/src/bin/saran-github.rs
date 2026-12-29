//! GitHub for the Saran Store: new repositories rising this week (all, Rust, Python,
//! TypeScript, Go) and the all-time greats, with each one's README. No account: GitHub
//! allows a few searches a minute, so lists are kept for 30 minutes in the app's folder.
use saran_apps::{Item, Para, Source, agent, get_json, short_num, run};
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const API: &str = "https://api.github.com";
const KEEP: Duration = Duration::from_secs(30 * 60);
const README_MAX: usize = 7000;

struct Gh;

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// YYYY-MM-DD of a unix time (UTC).
fn ymd(t: i64) -> String {
    let z = t.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

const TABS: [(&str, &str); 6] = [
    ("This week", ""),
    ("Rust", "language:rust"),
    ("Python", "language:python"),
    ("TypeScript", "language:typescript"),
    ("Go", "language:go"),
    ("All-time", "stars:>100000"),
];

/// A list from GitHub, or the copy kept from the last 30 minutes (or any copy, when offline).
fn cached(name: &str, fetch: impl Fn() -> Result<Value, String>) -> Result<Value, String> {
    let dir = saran_apps::data_path("github-cache");
    let _ = std::fs::create_dir_all(&dir);
    let p = format!("{dir}/{name}.json");
    let fresh = std::fs::metadata(&p).and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or(KEEP) < KEEP).unwrap_or(false);
    let saved = || std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok());
    if fresh {
        if let Some(v) = saved() {
            return Ok(v);
        }
    }
    match fetch() {
        Ok(v) => {
            let _ = std::fs::write(&p, v.to_string());
            Ok(v)
        }
        Err(e) => saved().ok_or(e),
    }
}

/// README text with the markdown that reads badly on a small screen taken out.
fn plain(md: &str) -> String {
    let mut out = vec![];
    let mut code = false;
    for l in md.lines() {
        let t = l.trim();
        if t.starts_with("```") {
            code = !code;
            continue;
        }
        if t.starts_with('<') || t.starts_with("![") || t.starts_with("[![") || t.starts_with("|--") || t.starts_with("---") {
            continue;
        }
        let mut s = t.trim_start_matches('#').trim().to_string();
        // [text](link) → text
        while let (Some(a), Some(b)) = (s.find("]("), s.find("](").and_then(|i| s[i..].find(')').map(|j| i + j))) {
            let start = s[..a].rfind('[').unwrap_or(a);
            s = format!("{}{}{}", &s[..start], &s[start + 1..a], &s[b + 1..]);
        }
        s = s.replace("**", "").replace('`', "");
        if code {
            s = format!("  {s}");
        }
        out.push(s);
    }
    let mut r = out.join("\n");
    if r.len() > README_MAX {
        let cut = (0..=README_MAX).rev().find(|&i| r.is_char_boundary(i)).unwrap_or(0);
        r.truncate(cut);
        r.push_str("\n…");
    }
    r
}

impl Source for Gh {
    fn name(&self) -> &str {
        "GitHub"
    }
    fn tabs(&self) -> Vec<String> {
        TABS.iter().map(|t| t.0.to_string()).collect()
    }
    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        let (_, filter) = TABS[tab];
        let q = if filter.starts_with("stars:") { filter.to_string() } else { format!("created:>{} {filter}", ymd(now() - 7 * 86400)) };
        let url = format!("{API}/search/repositories?q={}&sort=stars&order=desc&per_page=40", q.trim().replace(' ', "+").replace('>', "%3E").replace(':', "%3A"));
        let v = cached(&format!("tab{tab}"), || get_json(&agent(), &url))?;
        Ok(v["items"]
            .as_array()
            .ok_or("bad answer")?
            .iter()
            .map(|r| {
                let lang = r["language"].as_str().unwrap_or("");
                let desc = r["description"].as_str().unwrap_or("");
                let sub = [lang, desc].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                Item {
                    id: r["full_name"].as_str().unwrap_or("").to_string(),
                    title: r["full_name"].as_str().unwrap_or("").to_string(),
                    sub,
                    badge: short_num(r["stargazers_count"].as_u64().unwrap_or(0)),
                }
            })
            .collect())
    }
    fn page(&self, it: &Item) -> Result<Vec<Para>, String> {
        let a = agent();
        let safe = it.id.replace('/', "__");
        let r = cached(&format!("repo-{safe}"), || get_json(&a, &format!("{API}/repos/{}", it.id)))?;
        let mut out = vec![];
        let mut meta = vec![
            format!("{} stars", short_num(r["stargazers_count"].as_u64().unwrap_or(0))),
            format!("{} forks", short_num(r["forks_count"].as_u64().unwrap_or(0))),
        ];
        if let Some(l) = r["language"].as_str() {
            meta.push(l.to_string());
        }
        if let Some(l) = r["license"]["spdx_id"].as_str().filter(|l| *l != "NOASSERTION") {
            meta.push(l.to_string());
        }
        out.push(Para::Meta(meta.join("  ·  ")));
        let topics: Vec<&str> = r["topics"].as_array().map(|t| t.iter().filter_map(Value::as_str).take(8).collect()).unwrap_or_default();
        if !topics.is_empty() {
            out.push(Para::Meta(topics.join("  ·  ")));
        }
        if let Some(h) = r["homepage"].as_str().filter(|h| !h.is_empty()) {
            out.push(Para::Meta(h.to_string()));
        }
        let readme = cached(&format!("readme-{safe}"), || {
            a.get(&format!("{API}/repos/{}/readme", it.id))
                .set("Accept", "application/vnd.github.raw")
                .call()
                .map_err(|e| e.to_string())?
                .into_string()
                .map(Value::String)
                .map_err(|e| e.to_string())
        });
        if let Ok(Value::String(md)) = readme {
            out.push(Para::Head("README".into()));
            out.push(Para::Text(plain(&md)));
        }
        Ok(out)
    }
}

fn main() {
    run(Gh);
}
