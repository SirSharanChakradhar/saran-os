//! TEMPLATE: a list-and-pages app (like Hacker News, GitHub, Wi-Fi Scanner).
//!
//! Copy this file to apps/src/bin/saran-<id>.rs, rename `MyApp`, and fill in the four
//! functions. Saran's reader draws everything: title, tabs (L1/R1), the glass list,
//! the page (A), scrolling, "Loading…", errors and the button hints.
//!
//! Try it on the Brick:  cargo zigbuild --release --target aarch64-unknown-linux-gnu.2.28 \
//!     -p saran-apps --example template_list
use saran_apps::{Item, Para, Source, agent, get_json, run, setting};

struct MyApp;

impl Source for MyApp {
    fn name(&self) -> &str {
        "My App"
    }

    fn tabs(&self) -> Vec<String> {
        vec!["First".into(), "Second".into()]
    }

    /// Runs on a worker thread: fetching from the network here is fine.
    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        // a setting the user can change in /mnt/SDCARD/Saran/Data/myapp.cfg (city=...)
        let city = setting("myapp.cfg", "city").unwrap_or_else(|| "Tirupati".into());
        // an open JSON API (no key): replace with yours
        let v = get_json(&agent(), &format!("https://geocoding-api.open-meteo.com/v1/search?name={city}&count=10"))?;
        let rows = v["results"].as_array().cloned().unwrap_or_default();
        Ok(rows
            .iter()
            .map(|r| Item {
                id: r["id"].to_string(),
                title: r["name"].as_str().unwrap_or("").to_string(),
                sub: format!("{} · {}", r["country"].as_str().unwrap_or(""), if tab == 0 { "first tab" } else { "second tab" }),
                badge: r["country_code"].as_str().unwrap_or("").to_string(), // short text in the circle
            })
            .collect())
    }

    /// The page for one item: headings, text, notes (comments) and small grey lines.
    fn page(&self, item: &Item) -> Result<Vec<Para>, String> {
        Ok(vec![
            Para::Meta(item.sub.clone()),
            Para::Head("About".into()),
            Para::Text(format!("This is the page for {}.", item.title)),
            Para::Note("A note".into(), "Notes are indented, with a name on top: good for comments.".into()),
        ])
    }

    fn open_label(&self) -> &str {
        "Details" // the A hint in the list (default "Read")
    }
}

fn main() {
    run(MyApp);
}
