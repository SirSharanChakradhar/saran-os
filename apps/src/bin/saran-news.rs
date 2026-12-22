//! News for the Saran Store: headlines from RSS feeds, and the full article as clean text.
//! The feeds can be changed in /mnt/SDCARD/Saran/Data/news.cfg:
//!   feeds=World|https://feeds.bbci.co.uk/news/world/rss.xml,India|https://...
use saran_apps::html::{self, Block};
use saran_apps::{Item, Para, Source, agent, html_text, run, setting};
use std::io::Read as _;

const FEEDS: &str = "World|https://feeds.bbci.co.uk/news/world/rss.xml,\
India|https://www.thehindu.com/news/national/feeder/default.rss,\
Tech|https://feeds.arstechnica.com/arstechnica/index,\
Science|https://feeds.bbci.co.uk/news/science_and_environment/rss.xml,\
Space|https://www.nasa.gov/feed/";

struct News {
    feeds: Vec<(String, String)>,
}

/// The text inside <tag>…</tag> (CDATA unwrapped).
fn tag(x: &str, t: &str) -> Option<String> {
    let s = x.find(&format!("<{t}"))?;
    let s = s + x[s..].find('>')? + 1;
    let e = s + x[s..].find(&format!("</{t}>"))?;
    let v = x[s..e].trim();
    let v = v.strip_prefix("<![CDATA[").and_then(|v| v.strip_suffix("]]>")).unwrap_or(v);
    Some(v.trim().to_string())
}

fn fetch(url: &str) -> Result<String, String> {
    let r = agent().get(url).call().map_err(|e| e.to_string())?;
    let mut b = vec![];
    r.into_reader().take(4 * 1024 * 1024).read_to_end(&mut b).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&b).to_string())
}

impl Source for News {
    fn name(&self) -> &str {
        "News"
    }
    fn tabs(&self) -> Vec<String> {
        self.feeds.iter().map(|f| f.0.clone()).collect()
    }
    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        let x = fetch(&self.feeds[tab].1)?;
        // RSS <item> or Atom <entry>
        let sep = if x.contains("<item") { "<item" } else { "<entry" };
        Ok(x.split(sep)
            .skip(1)
            .take(40)
            .filter_map(|it| {
                let title = html::entities(&html_text(&tag(it, "title")?));
                let link = tag(it, "link").filter(|l| l.starts_with("http")).or_else(|| it.split("href=\"").nth(1).and_then(|h| h.split('"').next()).map(String::from))?;
                let when = tag(it, "pubDate").or_else(|| tag(it, "updated")).unwrap_or_default();
                let when = when.split(" +").next().unwrap_or(&when).split(" GMT").next().unwrap_or(&when).to_string();
                Some(Item { id: link, title, sub: when, badge: String::new() })
            })
            .collect())
    }
    fn page(&self, it: &Item) -> Result<Vec<Para>, String> {
        let mut out = vec![Para::Meta(it.id.clone())];
        let page = html::parse(&fetch(&it.id)?, &it.id);
        for b in page.blocks.into_iter().skip(1).take(300) {
            out.push(match b {
                Block::Head(t) => Para::Head(t),
                Block::Text(t) | Block::Code(t) => Para::Text(t),
                Block::Item(t) => Para::Text(format!("•  {t}")),
                Block::Quote(t) => Para::Note(String::new(), t),
                Block::Title(_) | Block::Link(..) => continue,
            });
        }
        if out.len() == 1 {
            out.push(Para::Text("This site doesn't share its article text: open it on a computer.".into()));
        }
        Ok(out)
    }
}

fn main() {
    let feeds = setting("news.cfg", "feeds")
        .unwrap_or_else(|| FEEDS.into())
        .split(',')
        .filter_map(|f| f.split_once('|').map(|(n, u)| (n.trim().to_string(), u.trim().to_string())))
        .collect();
    run(News { feeds });
}
