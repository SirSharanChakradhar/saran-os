//! Water: how full the dams are and what is in the tap water where you are. For South East
//! Queensland it reads the bulk-water supplier's public dam-levels page and its monthly
//! drinking-water report for the nearest supply area (picked from Weather's place). Elsewhere
//! it says there is no report. Fetched when the widget shows and the data is old; no loops.
use saranpod_ui::design::{color, size::CAPTION, widget_head, WPAD as pad};
use saranpod_ui::gfx::{Align, F, Gfx};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SITE: &str = "https://www.seqwater.com.au";
/// Supply areas with a monthly report: (report id, name, latitude, longitude of its centre).
const AREAS: [(u32, &str, f64, f64); 8] = [
    (796, "Brisbane", -27.47, 153.02),
    (797, "Sunshine Coast", -26.65, 153.05),
    (798, "Moreton Bay", -27.15, 152.98),
    (799, "Redland", -27.53, 153.25),
    (800, "Logan", -27.66, 153.10),
    (801, "Gold Coast", -28.02, 153.38),
    (1512, "Somerset", -26.98, 152.55),
    (1514, "Scenic Rim", -27.99, 152.90),
];

#[derive(Clone, Default)]
pub struct Param {
    pub name: String,
    pub unit: String,
    pub guide: String, // the drinking-water guideline ("<= 1.5")
    pub samples: String,
    pub avg: String,
    pub max: String,
    pub failed: Option<u32>,
}

#[derive(Clone, Default)]
pub struct Water {
    pub area: String,
    pub month: String,
    pub grid: Option<(f32, String)>, // the dams together: % full, change this week ("+2.0%")
    pub use_pp: Option<String>,      // litres a person uses a day, on average
    pub params: Vec<Param>,
    pub loading: bool,
    pub error: Option<String>,
    pub when: Option<Instant>,
}

static STATE: Mutex<Option<Water>> = Mutex::new(None);

/// What is known now; starts a fetch when there is nothing yet or it is 6 hours old.
pub fn get() -> Water {
    let mut st = STATE.lock().unwrap();
    let w = st.get_or_insert_with(from_cache);
    let stale = w.when.is_none_or(|t| t.elapsed() > Duration::from_secs(if w.error.is_some() { 300 } else { 6 * 3600 }));
    if stale && !w.loading {
        w.loading = true;
        w.when = Some(Instant::now());
        std::thread::spawn(|| {
            let r = fetch();
            let mut st = STATE.lock().unwrap();
            let w = st.get_or_insert_with(Water::default);
            match r {
                Ok(n) => *w = Water { when: Some(Instant::now()), ..n },
                Err(e) => {
                    w.error = Some(e);
                    w.loading = false;
                    w.when = Some(Instant::now());
                }
            }
        });
    }
    w.clone()
}

/// Weather's place (saved in the cache when it last looked).
fn coords() -> Option<(f64, f64)> {
    let t = std::fs::read_to_string(saranpod_ui::conf::cache(saranpod_ui::conf::PLACE)).ok()?;
    let c = t.lines().find_map(|l| l.strip_prefix("coords="))?;
    let (a, b) = c.split_once(',')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

/// Your place's name, as Weather found it ("Paddington"), if it has one.
fn place_name() -> Option<String> {
    let t = std::fs::read_to_string(saranpod_ui::conf::cache(saranpod_ui::conf::PLACE)).ok()?;
    t.lines().find_map(|l| l.strip_prefix("name=")).map(str::trim).filter(|n| !n.is_empty()).map(String::from)
}

/// The nearest supply area, if the place is in South East Queensland.
fn area(lat: f64, lon: f64) -> Option<(u32, &'static str)> {
    if !(-28.4..=-26.2).contains(&lat) || !(151.9..=153.6).contains(&lon) {
        return None;
    }
    AREAS.iter().min_by(|a, b| ((a.2 - lat).powi(2) + (a.3 - lon).powi(2)).total_cmp(&((b.2 - lat).powi(2) + (b.3 - lon).powi(2)))).map(|a| (a.0, a.1))
}

fn fetch() -> Result<Water, String> {
    let (lat, lon) = coords().ok_or("Open Weather first")?;
    let (id, name) = area(lat, lon).ok_or("No tap-water report here")?;
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).user_agent("Mozilla/5.0").build();
    let mut w = Water { area: name.to_string(), ..Default::default() };
    // the dams: "Water Grid Storage … Capacity 84.1% Change +2.0%" (twice if the page is slow;
    // else the last good reading, kept on the Brick)
    for _ in 0..2 {
        if let Some((g, u)) = dams(&agent) {
            w.grid = Some(g);
            w.use_pp = u;
            if let Some((p, c)) = &w.grid {
                let _ = std::fs::write(saranpod_ui::conf::cache(DAMS_CACHE), format!("{p}\n{c}\n{}\n", w.use_pp.clone().unwrap_or_default()));
            }
            break;
        }
    }
    if w.grid.is_none() {
        if let Ok(t) = std::fs::read_to_string(saranpod_ui::conf::cache(DAMS_CACHE)) {
            let l: Vec<&str> = t.lines().collect();
            w.grid = l.first().and_then(|p| p.parse().ok()).map(|p| (p, l.get(1).unwrap_or(&"").to_string()));
            w.use_pp = l.get(2).filter(|u| !u.is_empty()).map(|u| u.to_string());
        }
    }
    // the tap water: this month's report for the area
    let r = agent.get(&format!("{SITE}/report/pdf")).query("zone", &id.to_string()).call().map_err(|_| "No connection".to_string())?;
    let mut pdf = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(r.into_reader(), 4 << 20), &mut pdf).map_err(|_| "No connection".to_string())?;
    let (month, params) = parse_report(&pdf);
    if params.is_empty() {
        return Err("Report not readable".into());
    }
    let _ = std::fs::write(saranpod_ui::conf::cache(REPORT_CACHE), format!("{name}\n").into_bytes().into_iter().chain(pdf).collect::<Vec<u8>>());
    w.month = month;
    w.params = params;
    Ok(w)
}


const DAMS_CACHE: &str = "water-dams.txt";
/// The last report: the area's name on the first line, then the PDF.
const REPORT_CACHE: &str = "water-report.bin";

/// What the Brick kept from last time (shown at once after a restart; refreshed when it is
/// over 6 hours old).
fn from_cache() -> Water {
    let Ok(b) = std::fs::read(saranpod_ui::conf::cache(REPORT_CACHE)) else { return Water::default() };
    let Some(nl) = b.iter().position(|&c| c == b'\n') else { return Water::default() };
    let (month, params) = parse_report(&b[nl + 1..]);
    let mut w = Water { area: String::from_utf8_lossy(&b[..nl]).into(), month, params, ..Default::default() };
    if let Ok(t) = std::fs::read_to_string(saranpod_ui::conf::cache(DAMS_CACHE)) {
        let l: Vec<&str> = t.lines().collect();
        w.grid = l.first().and_then(|p| p.parse().ok()).map(|p| (p, l.get(1).unwrap_or(&"").to_string()));
        w.use_pp = l.get(2).filter(|u| !u.is_empty()).map(|u| u.to_string());
    }
    // fresh enough: wait the rest of the 6 hours before fetching again
    let age = std::fs::metadata(saranpod_ui::conf::cache(REPORT_CACHE)).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if !w.params.is_empty() {
        if let Some(a) = age.filter(|a| *a < Duration::from_secs(6 * 3600)) {
            w.when = Instant::now().checked_sub(a);
        }
    }
    w
}

/// The dams together (% full, change this week) and litres a person uses a day.
fn dams(agent: &ureq::Agent) -> Option<((f32, String), Option<String>)> {
    let t = agent.get(&format!("{SITE}/dam-levels")).call().ok()?.into_string().ok()?;
    let plain = strip_tags(&t);
    let rest = &plain[plain.find("Water Grid Storage")?..];
    let pct = number_after(rest, "Capacity")?.trim_end_matches('%').parse().ok()?;
    let chg = number_after(rest, "Change").unwrap_or_default();
    let use_pp = number_after(rest, "Avg Person").map(|v| v.trim_end_matches('L').to_string());
    Some(((pct, chg), use_pp))
}

/// The first number (like "84.3%", "+2.1%", "159L") within a few words after `key`.
fn number_after(s: &str, key: &str) -> Option<String> {
    let i = s.find(key)? + key.len();
    s[i..].split_whitespace().take(4).find(|w| w.trim_start_matches(['+', '-']).starts_with(|c: char| c.is_ascii_digit())).map(str::to_string)
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 4);
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' => {
                tag = false;
                out.push(' ');
            }
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The report's text pieces: (page, x, y, text). Its pages are compressed streams of text
/// drawn with Td (where) and TJ/Tj (what).
fn pdf_text(pdf: &[u8]) -> Vec<(usize, f32, f32, String)> {
    let mut out = vec![];
    let (mut i, mut page) = (0, 0);
    while let Some(s) = find(pdf, b"stream", i) {
        let mut start = s + 6;
        if pdf.get(start) == Some(&b'\r') {
            start += 1;
        }
        if pdf.get(start) == Some(&b'\n') {
            start += 1;
        }
        let Some(e) = find(pdf, b"endstream", start) else { break };
        i = e + 9;
        let Ok(t) = miniz_oxide::inflate::decompress_to_vec_zlib(&pdf[start..e]) else { continue };
        page += 1;
        let t: String = t.iter().map(|&b| b as char).collect(); // Latin-1: µ and ° stay
        for bt in t.split("BT").skip(1) {
            let bt = bt.split("ET").next().unwrap_or("");
            let td: Vec<f32> = bt.split(" Td").next().map(|p| p.split_whitespace().rev().take(2).filter_map(|v| v.parse().ok()).collect()).unwrap_or_default();
            let (x, y) = match td[..] {
                [y, x] => (x, y),
                _ => continue,
            };
            let mut text = String::new();
            let mut chars = bt.chars();
            while let Some(c) = chars.next() {
                if c == '(' {
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => {
                                if let Some(n) = chars.next() {
                                    text.push(n);
                                }
                            }
                            ')' => break,
                            _ => text.push(c),
                        }
                    }
                }
            }
            if !text.is_empty() {
                out.push((page, x, y, text));
            }
        }
    }
    out
}

fn find(h: &[u8], n: &[u8], from: usize) -> Option<usize> {
    h.get(from..)?.windows(n.len()).position(|w| w == n).map(|p| p + from)
}

/// This month's table (the report's first part; the 12-month part after it is skipped).
/// A row is the numbers on one line; its name is the name text nearest that line.
fn parse_report(pdf: &[u8]) -> (String, Vec<Param>) {
    let items = pdf_text(pdf);
    let end = items.iter().position(|i| i.3.starts_with("Long-term")).unwrap_or(items.len());
    let items = &items[..end];
    let month = items.iter().position(|i| i.3.starts_with("Monthly Performance")).and_then(|k| items.get(k + 1)).map(|i| i.3.trim().to_string()).unwrap_or_default();
    // the rows: (page, y) → its numbers by column
    let mut rows: Vec<(usize, f32, Param)> = vec![];
    for (page, x, y, t) in items {
        if *x < 330.0 {
            continue;
        }
        let t = t.trim();
        let r = match rows.iter().position(|r| r.0 == *page && (r.1 - y).abs() < 3.0) {
            Some(r) => r,
            None => {
                rows.push((*page, *y, Param::default()));
                rows.len() - 1
            }
        };
        let p = &mut rows[r].2;
        match x.round() as i32 {
            330..=430 => p.unit = t.to_string(),
            431..=530 => p.guide = t.to_string(),
            531..=650 => p.samples = t.to_string(),
            740..=820 => p.avg = t.to_string(),
            821..=900 => p.max = t.to_string(),
            1040.. => p.failed = t.parse().ok(),
            _ => {}
        }
    }
    rows.retain(|r| !r.2.unit.is_empty() && !matches!(r.2.unit.as_str(), "Unit Of" | "Measure"));
    // names: each piece joins the row nearest its line (a two-line name straddles it)
    let mut pieces: Vec<(usize, f32, String)> = vec![];
    for (page, x, y, t) in items {
        let t = t.trim();
        if !(170.0..330.0).contains(x) || t.starts_with('[') || t.is_empty() || !t.is_ascii() || t == "Parameter" {
            continue;
        }
        if let Some(r) = rows.iter().enumerate().filter(|(_, r)| r.0 == *page).min_by(|a, b| (a.1 .1 - y).abs().total_cmp(&(b.1 .1 - y).abs())).filter(|(_, r)| (r.1 - y).abs() < 16.0).map(|(k, _)| k) {
            pieces.push((r, -y, t.to_string()));
        }
    }
    pieces.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    for (r, _, t) in pieces {
        let n = &mut rows[r].2.name;
        *n = if n.is_empty() { t } else { format!("{} {}", n.trim_end_matches(" -"), t) };
    }
    let out: Vec<Param> = rows.into_iter().map(|r| r.2).filter(|p| !p.name.is_empty()).collect();
    (month, out)
}

impl Water {
    fn find(&self, name: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.name.starts_with(name))
    }

    /// Every test that has a guideline, and how many failed.
    pub fn failed(&self) -> u32 {
        self.params.iter().filter_map(|p| p.failed).sum()
    }
}

/// Hardness as people say it (mg/L as calcium carbonate).
fn hardness_word(v: f32) -> &'static str {
    match v as i32 {
        ..=60 => "Soft",
        61..=120 => "Moderate",
        121..=180 => "Hard",
        _ => "Very hard",
    }
}

/// The widget: small shows the dams and whether the water passed every test; big adds the
/// numbers you'd ask about (hardness, pH, fluoride, chlorine, sodium).
pub fn draw(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
    let wt = get();
    // the title is where the water report is for (the drop says it's Water)
    let title = place_name().or_else(|| (!wt.area.is_empty()).then(|| wt.area.clone())).unwrap_or_else(|| "Water".into());
    let top = widget_head(g, x, y, w, "drop", &title, color::BLUE);
    if wt.params.is_empty() {
        let msg = wt.error.clone().unwrap_or_else(|| "Loading…".into());
        let m = g.fit(F::Semi, CAPTION, &msg, w - 2.0 * pad);
        g.text(F::Semi, CAPTION, &m, x + pad, y + h - pad, color::TEXT2, Align::Left);
        return;
    }
    let wide = w > h * 1.5;
    let lw = if wide { w * 0.4 } else { w };
    // the dams: a level gauge and the number
    if let Some((p, chg)) = &wt.grid {
        let ny = top + 76.0;
        g.text(F::Bold, saranpod_ui::design::size::TITLE1 * 1.25, &format!("{p:.0}%"), x + pad - 2.0, ny, color::WHITE, Align::Left);
        g.text(F::Semi, CAPTION, "dams full", x + pad, ny + 36.0, color::TEXT2, Align::Left);
        if !chg.is_empty() && h > 250.0 {
            let c = g.fit(F::Semi, CAPTION, &format!("{chg} a week"), lw - 2.0 * pad);
            g.text(F::Semi, CAPTION, &c, x + pad, ny + 68.0, color::TEXT2, Align::Left);
        }
    }
    // the verdict
    let bad = wt.failed();
    let (v, col) = if bad == 0 { ("Safe to drink", color::GREEN) } else { ("Check the report", color::ORANGE) };
    let vy = y + h - pad;
    g.circle(x + pad + 8.0, vy - 9.0, 8.0, col);
    let vf = g.fit(F::Semi, CAPTION, v, lw - 2.0 * pad - 24.0);
    g.text(F::Semi, CAPTION, &vf, x + pad + 24.0, vy, color::WHITE, Align::Left);
    if !wide {
        return;
    }
    // big: the details, label left and value right, in the right column
    let rx = x + lw;
    g.rect(rx, y + pad, 1.0, h - 2.0 * pad, color::TEXT4);
    let num = |p: Option<&Param>| p.and_then(|p| p.avg.trim_start_matches('<').parse::<f32>().ok());
    let mut rows: Vec<(String, String)> = vec![];
    if let Some(v) = num(wt.find("Hardness")) {
        rows.push(("Hardness".into(), format!("{} {v:.0}", hardness_word(v))));
    }
    if let Some(v) = num(wt.find("pH")) {
        rows.push(("pH".into(), format!("{v:.1}")));
    }
    if let Some(v) = num(wt.find("Fluoride")) {
        rows.push(("Fluoride".into(), format!("{v:.2} mg/L")));
    }
    if let Some(v) = num(wt.find("Total Chlorine")) {
        rows.push(("Chlorine".into(), format!("{v:.1} mg/L")));
    }
    if let Some(v) = num(wt.find("Sodium")) {
        rows.push(("Sodium".into(), format!("{v:.0} mg/L")));
    }
    if let Some(u) = &wt.use_pp {
        rows.push(("Use a day".into(), format!("{u} L each")));
    }
    let n = (((h - 2.0 * pad) / 44.0) as usize).min(rows.len());
    let rw = w - lw - 2.0 * pad;
    for (i, (k, v)) in rows.iter().take(n).enumerate() {
        let ry = y + pad + 30.0 + i as f32 * ((h - 2.0 * pad - 30.0) / (n.max(2) - 1) as f32).min(48.0);
        g.text(F::Semi, CAPTION, k, rx + pad, ry, color::TEXT2, Align::Left);
        let vf = g.fit(F::Semi, CAPTION, v, rw - g.fonts.width(F::Semi, CAPTION, k) - 16.0);
        g.text(F::Semi, CAPTION, &vf, x + w - pad, ry, color::WHITE, Align::Right);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn areas() {
        assert_eq!(super::area(-27.43, 153.04).map(|a| a.1), Some("Brisbane"));
        assert_eq!(super::area(-28.0, 153.43).map(|a| a.1), Some("Gold Coast"));
        assert_eq!(super::area(-13.6, 79.4), None);
    }
}

// ---------------------------------------------------------------- the Water page (A)

/// What a test is about, in plain words, and its group.
fn about(name: &str) -> (&'static str, &'static str) {
    let n = name.to_lowercase();
    let g = |k: &str| n.starts_with(k);
    match () {
        _ if g("e.coli") => ("Safety", "Germs from sewage: none should be found"),
        _ if g("fluoride") => ("Safety", "Added to protect teeth"),
        _ if g("total chlorine") || g("monochloramine") || g("free chlorine") => ("Safety", "Keeps germs out on the way to your tap"),
        _ if g("chlorate") || g("ndma") || g("trihalomethanes") || n.contains("acetic") => ("Safety", "Left over from cleaning the water"),
        _ if g("lead") || g("copper") || g("nickel") => ("Safety", "Metals, mostly from old pipes"),
        _ if g("arsenic") || g("cadmium") || g("chromium") || g("selenium") || g("boron") => ("Safety", "Metals from rocks and soil"),
        _ if g("nitrate") || g("nitrite") => ("Safety", "From farms and fertiliser"),
        _ if g("manganese") || g("iron") => ("Taste and look", "Can stain and taste metallic"),
        _ if g("hardness") => ("Taste and look", "Calcium and magnesium: scale in kettles"),
        _ if g("ph") => ("Taste and look", "7 is neutral; a little above is normal"),
        _ if g("sodium") || g("chloride") || g("sulphate") => ("Taste and look", "Salts: too much tastes salty"),
        _ if g("total dissolved") => ("Taste and look", "All the minerals in it together"),
        _ if g("turbidity") || g("true colour") => ("Taste and look", "How clear it looks"),
        _ if g("aluminium") || g("zinc") => ("Taste and look", "Metals that change taste"),
        _ if g("geosmin") || g("2-methyl") => ("Taste and look", "Earthy smell from algae"),
        _ if g("calcium") || g("magnesium") || g("potassium") => ("Minerals", "Good minerals your body uses"),
        _ if g("alkalinity") => ("Minerals", "How well it resists turning acidic"),
        _ if g("conductivity") => ("Minerals", "How much is dissolved in it"),
        _ if g("temperature") => ("Minerals", "At the tap"),
        _ => ("Other", ""),
    }
}

/// A name people read (the report's "pH - Field" → "pH").
fn nice(name: &str) -> String {
    let n = name.replace(" - Field", "").replace(" Field", "").replace("E.coli MF", "E. coli").replace("Total Chlorine", "Chlorine");
    n.trim().to_string()
}

/// The page's rows: (group, name, value, limit, fraction of the limit, meaning).
pub fn rows() -> Vec<(&'static str, String, String, String, Option<f32>, &'static str)> {
    let wt = get();
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for grp in ["Safety", "Taste and look", "Minerals"] {
        for p in &wt.params {
            let (g, what) = about(&p.name);
            let name = nice(&p.name);
            if g != grp || p.avg.is_empty() || name.starts_with("Alkalinity -") || name == "Conductivity" || !seen.insert(name.clone()) {
                continue;
            }
            let unit = p.unit.replace('\u{b5}', "µ");
            let unit = if unit == "pH Unit" { String::new() } else { format!(" {unit}") };
            let value = if p.avg.starts_with('<') { "None found".to_string() } else { format!("{}{unit}", p.avg) };
            let lim: Option<f32> = p.guide.trim_start_matches("<=").trim_start_matches('<').trim().parse().ok();
            let v: Option<f32> = p.avg.parse().ok();
            let frac = match (v, lim) {
                (Some(v), Some(l)) if l > 0.0 => Some((v / l).clamp(0.0, 1.0)),
                _ => None,
            };
            let limit = if p.guide == "N/A" || p.guide.is_empty() { String::new() } else { format!("limit {}", p.guide.trim_start_matches("<=").trim()) };
            out.push((grp, name, value, limit, frac, what));
        }
    }
    out
}

/// The whole page: the area and month, four headline numbers, then every test (↑ ↓ scroll).
pub fn draw_page(g: &mut Gfx, sel: usize) {
    use saranpod_ui::design::{size, MARGIN as m};
    use saranpod_ui::gfx::{H, W};
    let wt = get();
    let (w, h) = (W as f32, H as f32);
    let _keep = saranpod_ui::mode::as_is(); // dark in both modes, like its picture
    g.vgradient(0.0, 0.0, w, h, color::WATER, color::BLACK);
    g.text(F::Bold, size::TITLE1, "Water", m, 96.0, color::WHITE, Align::Left);
    let sub = if wt.area.is_empty() { "Loading…".to_string() } else { match place_name().filter(|p| *p != wt.area) {
        // the supplier reports a whole city at a time: say whose report it is
        Some(p) => format!("{p} · from the {} report, {}", wt.area, wt.month),
        None => format!("{} · {} report", wt.area, wt.month),
    } };
    g.text(F::Semi, size::CAPTION, &sub, m, 132.0, color::TEXT2, Align::Left);
    let bad = wt.failed();
    let (v, col) = if wt.params.is_empty() { ("", color::GRAY) } else if bad == 0 { ("Safe to drink · every test passed", color::GREEN) } else { ("Some tests failed", color::ORANGE) };
    if !v.is_empty() {
        let vw = g.fonts.width(F::Semi, size::CAPTION, v) + 56.0;
        g.pill(w - m - vw, 64.0, vw, 48.0, 24.0, color::soft(col));
        g.circle(w - m - vw + 26.0, 88.0, 8.0, col);
        g.text(F::Semi, size::CAPTION, v, w - m - vw + 44.0, 97.0, color::WHITE, Align::Left);
    }
    // the headline numbers
    let num = |n: &str| wt.find(n).and_then(|p| p.avg.parse::<f32>().ok());
    let cards: Vec<(String, String, String)> = vec![
        ("Dams".into(), wt.grid.as_ref().map(|g| format!("{:.0}%", g.0)).unwrap_or("—".into()), wt.grid.as_ref().map(|g| format!("{} a week", g.1)).unwrap_or_default()),
        ("Hardness".into(), num("Hardness").map(|v| format!("{v:.0}")).unwrap_or("—".into()), num("Hardness").map(|v| hardness_word(v).to_string()).unwrap_or_default()),
        ("pH".into(), num("pH").map(|v| format!("{v:.1}")).unwrap_or("—".into()), "a little alkaline".into()),
        ("Each person".into(), wt.use_pp.clone().map(|u| format!("{u} L")).unwrap_or("—".into()), "used a day".into()),
    ];
    let cw = (w - 2.0 * m - 3.0 * 20.0) / 4.0;
    for (i, (k, v, s)) in cards.iter().enumerate() {
        let x = m + i as f32 * (cw + 20.0);
        g.pill(x, 160.0, cw, 132.0, 24.0, color::FILL2);
        g.text(F::Semi, size::CAPTION, k, x + 20.0, 196.0, color::TEXT2, Align::Left);
        g.text(F::Bold, size::TITLE2, v, x + 20.0, 248.0, color::WHITE, Align::Left);
        let sf = g.fit(F::Med, size::CAPTION, s, cw - 40.0);
        g.text(F::Med, size::CAPTION, &sf, x + 20.0, 278.0, color::TEXT2, Align::Left);
    }
    // every test, grouped; the chosen row stays in view
    let rows = rows();
    let (top, rh) = (316.0, 84.0);
    let fit = ((h - top - 16.0) / rh) as usize;
    let first = sel.saturating_sub(fit.saturating_sub(2)).min(rows.len().saturating_sub(fit));
    let mut last_group = if first > 0 { rows.get(first - 1).map(|r| r.0) } else { None };
    let mut y = top;
    for (i, (grp, name, value, limit, frac, what)) in rows.iter().enumerate().skip(first) {
        if y + rh > h {
            break;
        }
        if last_group != Some(*grp) {
            g.text(F::Bold, size::CAPTION, &grp.to_uppercase(), m, y + 30.0, color::BLUE, Align::Left);
            y += 44.0;
            last_group = Some(grp);
            if y + rh > h {
                break;
            }
        }
        if i == sel {
            g.pill(m - 14.0, y, w - 2.0 * m + 28.0, rh - 8.0, 22.0, color::FILL);
            saranpod_ui::design::focus(g, m - 14.0, y, w - 2.0 * m + 28.0, rh - 8.0, 22.0);
        }
        g.text(F::Semi, size::BODY, name, m, y + 34.0, color::WHITE, Align::Left);
        let wf = g.fit(F::Med, size::CAPTION, what, w * 0.5);
        g.text(F::Med, size::CAPTION, &wf, m, y + 66.0, color::TEXT2, Align::Left);
        g.text(F::Bold, size::BODY, value, w - m, y + 34.0, color::WHITE, Align::Right);
        // how close to the safe limit: a short bar, green unless near it
        if let Some(f) = frac {
            let (bw, bx) = (160.0, w - m - 160.0);
            g.pill(bx, y + 50.0, bw, 8.0, 4.0, color::FILL2);
            let c = if *f > 0.8 { color::ORANGE } else { color::GREEN };
            g.pill(bx, y + 50.0, (bw * f).max(8.0), 8.0, 4.0, c);
            g.text(F::Med, size::CAPTION, limit, bx - 16.0, y + 66.0, color::TEXT3, Align::Right);
        } else if !limit.is_empty() {
            g.text(F::Med, size::CAPTION, limit, w - m, y + 66.0, color::TEXT3, Align::Right);
        }
        y += rh;
    }
}
