//! Your Immich photos, for Gallery: the months, the photos in each, and their pictures.
//!
//! It looks, and it can move one photo at a time to Immich's trash (`Job::Trash`, the only
//! request that isn't a GET; never "delete for good"). A key that may only read and view is
//! enough for the rest. The whole library is a list of
//! months with a count, so any photo has a number at once; a month's photos and their small
//! pictures are fetched when they come on screen, the newest wish first, and only the last few
//! screens of them are kept in memory.
use saranpod_ui::conf;
use saranpod_ui::gfx;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

/// Small pictures kept: about five screens of the grid (some 35 MB).
const KEEP: usize = 150;
const WORKERS: usize = 3;
/// Opened again after this long, the list of months is asked for again.
const FRESH: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub id: String,
    pub video: bool,
    pub when: u64, // taken, seconds since 1970
}

#[derive(Clone, Debug)]
struct Month {
    key: String, // "2026-12-01"
    count: usize,
    start: usize, // the number of its first photo
    photos: Option<Vec<Asset>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Job {
    Months,
    Month(String),
    Small(String),
    Full(String),
    /// save this photo as a wallpaper
    Keep(String, u64),
    /// move this photo to Immich's trash
    Trash(String),
}

#[derive(Default)]
struct Shared {
    months: Vec<Month>,
    loaded: Option<Instant>,
    error: Option<String>,
    base: Option<String>,
    jobs: VecDeque<Job>,
    doing: HashSet<Job>,
    small: HashMap<String, Option<Arc<Pixmap>>>,
    order: VecDeque<String>,
    full: Option<(String, Option<Arc<Pixmap>>)>,
    kept: Option<Result<String, String>>,
    trashed: Option<Result<usize, String>>,
    changed: bool,
    started: bool,
}

#[derive(Clone, Default)]
pub struct Immich {
    s: Arc<(Mutex<Shared>, Condvar)>,
}

/// Is there an address and a key (Settings › Accounts)?
pub fn set_up() -> bool {
    conf::account("immich_key").is_some() && (conf::account("immich_url").is_some() || conf::account("immich_public").is_some())
}

/// An address as typed, made whole: "10.0.0.5:2283" is http, a name on the internet https.
pub fn address(v: &str) -> String {
    let v = v.trim().trim_end_matches('/').trim_end_matches("/api").trim_end_matches('/');
    if v.is_empty() || v.contains("://") {
        return v.into();
    }
    let host = v.split([':', '/']).next().unwrap_or("");
    let home = host.parse::<std::net::Ipv4Addr>().is_ok() || !host.contains('.') || host.ends_with(".local");
    format!("{}://{v}", if home { "http" } else { "https" })
}

fn agent() -> ureq::Agent {
    // no redirects: the key must never follow one to another address
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(3)).timeout(Duration::from_secs(20)).redirects(0).build()
}

fn get(a: &ureq::Agent, base: &str, path: &str) -> Result<ureq::Response, String> {
    let key = conf::account("immich_key").ok_or("Not set up")?;
    match a.get(&format!("{base}/api{path}")).set("x-api-key", &key).call() {
        Ok(r) if r.status() < 300 => Ok(r),
        Ok(r) => Err(format!("The address answers with {} (is it https?)", r.status())),
        Err(ureq::Error::Status(401, _)) => Err("Immich says the key is wrong".into()),
        Err(ureq::Error::Status(403, _)) => Err("The key needs asset.read and asset.view".into()),
        Err(ureq::Error::Status(c, _)) => Err(format!("Immich error {c}")),
        Err(_) => Err("Can't reach Immich".into()),
    }
}

/// Move a photo to Immich's trash (`force` false: Immich keeps it there, to be restored).
fn trash(a: &ureq::Agent, base: &str, id: &str) -> Result<(), String> {
    let key = conf::account("immich_key").ok_or("Not set up")?;
    match a.delete(&format!("{base}/api/assets")).set("x-api-key", &key).send_json(serde_json::json!({ "ids": [id], "force": false })) {
        Ok(r) if r.status() < 300 => Ok(()),
        Ok(r) => Err(format!("Not deleted: the address answers with {}", r.status())),
        Err(ureq::Error::Status(401 | 403, _)) => Err("Not deleted: the key needs asset.delete".into()),
        Err(ureq::Error::Status(c, _)) => Err(format!("Not deleted: Immich error {c}")),
        Err(_) => Err("Not deleted: can't reach Immich".into()),
    }
}

/// The first of the two addresses that answers, and the months from it.
fn connect(a: &ureq::Agent) -> Result<(String, Vec<(String, usize)>), String> {
    let mut said = "Not set up".to_string();
    for base in ["immich_url", "immich_public"].iter().filter_map(|k| conf::account(k)).map(|v| address(&v)) {
        match get(a, &base, "/timeline/buckets?visibility=timeline&order=desc") {
            Ok(r) => return r.into_json().ok().and_then(|v| months(&v)).map(|m| (base, m)).ok_or("Immich answered something else".into()),
            Err(e) => said = e,
        }
    }
    Err(said)
}

/// "Connected · 7,094 photos", or what is wrong (Settings › Accounts › Test).
pub fn test() -> String {
    match connect(&agent()) {
        Ok((_, m)) => format!("Connected · {} photos", m.iter().map(|x| x.1).sum::<usize>()),
        Err(e) => e,
    }
}

fn months(v: &serde_json::Value) -> Option<Vec<(String, usize)>> {
    v.as_array()?.iter().map(|b| Some((b["timeBucket"].as_str()?.to_string(), b["count"].as_u64()? as usize))).collect()
}

/// A month's photos: Immich sends a list for each detail, not one for each photo.
fn photos(v: &serde_json::Value) -> Option<Vec<Asset>> {
    let ids = v["id"].as_array()?;
    let at = |k: &str, i: usize| v[k].get(i).cloned().unwrap_or_default();
    Some(
        ids.iter()
            .enumerate()
            .filter_map(|(i, id)| Some(Asset { id: id.as_str().filter(|s| safe(s))?.into(), video: at("isImage", i).as_bool() == Some(false), when: seconds(at("fileCreatedAt", i).as_str().unwrap_or("")) }))
            .collect(),
    )
}

/// An id goes into an address and a file name: letters, digits and dashes only.
fn safe(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// "2026-12-28T01:09:12.345Z" → seconds since 1970 (0 when it isn't a date).
fn seconds(t: &str) -> u64 {
    let n = |a: usize, b: usize| t.get(a..b).and_then(|s| s.parse::<i64>().ok());
    let (Some(y), Some(m), Some(d)) = (n(0, 4), n(5, 7), n(8, 10)) else { return 0 };
    let (h, mi, s) = (n(11, 13).unwrap_or(0), n(14, 16).unwrap_or(0), n(17, 19).unwrap_or(0));
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    (days * 86400 + h * 3600 + mi * 60 + s).max(0) as u64
}

fn picture(a: &ureq::Agent, base: &str, id: &str, size: &str) -> Result<Vec<u8>, String> {
    let mut b = Vec::new();
    get(a, base, &format!("/assets/{id}/thumbnail?size={size}"))?.into_reader().take(12 << 20).read_to_end(&mut b).map_err(|_| "Can't reach Immich".to_string())?;
    Ok(b)
}

impl Shared {
    fn total(&self) -> usize {
        self.months.last().map_or(0, |m| m.start + m.count)
    }

    fn month_of(&self, k: usize) -> Option<&Month> {
        self.months.get(self.months.partition_point(|m| m.start + m.count <= k))
    }

    /// The months as they are now; the photos known of an unchanged one stay.
    fn set_months(&mut self, new: Vec<(String, usize)>) {
        let mut old: HashMap<String, Month> = self.months.drain(..).map(|m| (m.key.clone(), m)).collect();
        let mut start = 0;
        for (key, count) in new.into_iter().filter(|m| m.1 > 0) {
            let photos = old.remove(&key).filter(|o| o.count == count).and_then(|o| o.photos);
            self.months.push(Month { key, count, start, photos });
            start += count;
        }
    }

    fn set_photos(&mut self, key: &str, v: Vec<Asset>) {
        let Some(i) = self.months.iter().position(|m| m.key == key) else { return };
        self.months[i].count = v.len(); // (it may have changed since the months were asked for)
        self.months[i].photos = Some(v);
        let mut start = 0;
        for m in &mut self.months {
            m.start = start;
            start += m.count;
        }
    }

    /// Take a photo out of its month; its number, when it was known.
    fn remove(&mut self, id: &str) -> Option<usize> {
        let (i, j) = self.months.iter().enumerate().find_map(|(i, m)| Some((i, m.photos.as_ref()?.iter().position(|p| p.id == id)?)))?;
        let k = self.months[i].start + j;
        let key = self.months[i].key.clone();
        let mut left = self.months[i].photos.take().unwrap_or_default();
        left.remove(j);
        self.set_photos(&key, left);
        Some(k)
    }

    fn set_small(&mut self, id: String, p: Option<Arc<Pixmap>>) {
        if self.small.insert(id.clone(), p).is_none() {
            self.order.push_back(id);
        }
        while self.order.len() > KEEP {
            if let Some(o) = self.order.pop_front() {
                self.small.remove(&o);
            }
        }
    }

    fn ask(&mut self, j: Job) {
        if !self.doing.contains(&j) && !self.jobs.contains(&j) {
            self.jobs.push_back(j);
        }
    }
}

impl Immich {
    /// Gallery's Immich page is shown: start the workers, and ask for the months if they are old.
    pub fn open(&self) {
        if !set_up() {
            return;
        }
        let mut s = self.s.0.lock().unwrap();
        if !s.started {
            s.started = true;
            for _ in 0..WORKERS {
                let me = self.clone();
                std::thread::spawn(move || me.work());
            }
        }
        if s.loaded.is_none_or(|t| t.elapsed() > FRESH) {
            s.error = None;
            s.ask(Job::Months);
        }
        self.s.1.notify_all();
    }

    /// Settings changed: forget everything.
    pub fn forget(&self) {
        let mut s = self.s.0.lock().unwrap();
        let started = s.started;
        *s = Shared { started, ..Default::default() };
    }

    fn work(&self) {
        let a = agent();
        loop {
            let (job, base) = {
                let mut s = self.s.0.lock().unwrap();
                loop {
                    if let Some(j) = s.jobs.pop_front() {
                        s.doing.insert(j.clone());
                        break (j, s.base.clone());
                    }
                    s = self.s.1.wait(s).unwrap();
                }
            };
            let base = base.unwrap_or_default();
            // (the slow part, with nothing locked)
            let mut done: Box<dyn FnMut(&mut Shared)> = match job.clone() {
                Job::Months => match connect(&a) {
                    Ok((b, m)) => {
                        let mut m = Some(m);
                        Box::new(move |s| {
                            s.base = Some(b.clone());
                            s.loaded = Some(Instant::now());
                            s.error = None;
                            s.set_months(m.take().unwrap_or_default());
                        })
                    }
                    Err(e) => Box::new(move |s| s.error = Some(e.clone())),
                },
                Job::Month(key) => match get(&a, &base, &format!("/timeline/bucket?visibility=timeline&order=desc&timeBucket={key}")).and_then(|r| r.into_json().ok().and_then(|v| photos(&v)).ok_or("Immich answered something else".into())) {
                    Ok(v) => Box::new(move |s| s.set_photos(&key, v.clone())),
                    Err(e) => Box::new(move |s| s.error = Some(e.clone())),
                },
                Job::Small(id) => match picture(&a, &base, &id, "thumbnail") {
                    Ok(b) => {
                        let p = gfx::decode(&b, 240).map(Arc::new);
                        Box::new(move |s| s.set_small(id.clone(), p.clone()))
                    }
                    // one without a picture (Immich hasn't made it yet) shows as empty
                    Err(e) if e.starts_with("Immich error") => Box::new(move |s| s.set_small(id.clone(), None)),
                    Err(e) => Box::new(move |s| s.error = Some(e.clone())),
                },
                Job::Full(id) => {
                    let p = picture(&a, &base, &id, "preview").ok().and_then(|b| gfx::decode(&b, 1024)).map(Arc::new);
                    Box::new(move |s| {
                        if s.full.as_ref().is_some_and(|f| f.0 == id) {
                            s.full = Some((id.clone(), p.clone()));
                        }
                    })
                }
                Job::Trash(id) => {
                    let r = trash(&a, &base, &id);
                    Box::new(move |s| {
                        s.trashed = Some(r.clone().map(|_| s.remove(&id).unwrap_or(usize::MAX)));
                    })
                }
                Job::Keep(id, when) => {
                    let r = picture(&a, &base, &id, "preview").and_then(|b| {
                        let f = format!("{}/Immich {when} {}.jpg", crate::wallpick::DIR, &id[..id.len().min(8)]);
                        let _ = std::fs::create_dir_all(crate::wallpick::DIR);
                        std::fs::write(&f, b).map(|_| f).map_err(|_| "Can't save it: is the SD card in?".into())
                    });
                    Box::new(move |s| s.kept = Some(r.clone()))
                }
            };
            let failed = {
                let mut s = self.s.0.lock().unwrap();
                s.doing.remove(&job);
                done(&mut s);
                s.changed = true;
                s.error.is_some()
            };
            if failed {
                std::thread::sleep(Duration::from_secs(2)); // not again and again at full speed
            }
        }
    }

    pub fn count(&self) -> usize {
        self.s.0.lock().unwrap().total()
    }

    /// Something arrived since the last look.
    pub fn changed(&self) -> bool {
        std::mem::take(&mut self.s.0.lock().unwrap().changed)
    }

    pub fn error(&self) -> Option<String> {
        self.s.0.lock().unwrap().error.clone()
    }

    pub fn loading(&self) -> bool {
        let s = self.s.0.lock().unwrap();
        s.loaded.is_none() && s.error.is_none()
    }

    /// Photo number `k`, when its month is known.
    pub fn at(&self, k: usize) -> Option<Asset> {
        let s = self.s.0.lock().unwrap();
        let m = s.month_of(k)?;
        m.photos.as_ref()?.get(k - m.start).cloned()
    }

    /// The month of photo `k`, as (year, month).
    pub fn month(&self, k: usize) -> Option<(i32, usize)> {
        let s = self.s.0.lock().unwrap();
        let key = &s.month_of(k)?.key;
        Some((key.get(..4)?.parse().ok()?, key.get(5..7)?.parse().ok()?))
    }

    /// The first photo of the year before (`older`) or after the one photo `k` is from.
    pub fn year(&self, k: usize, older: bool) -> Option<usize> {
        let s = self.s.0.lock().unwrap();
        let y = |m: &Month| m.key.get(..4).map(String::from);
        let now = y(s.month_of(k)?);
        if older {
            return s.months.iter().find(|m| m.start > k && y(m) != now).map(|m| m.start);
        }
        // back to this year's first photo; from there, to the first of the year after it
        let first = s.months.iter().find(|m| y(m) == now)?.start;
        if first < k {
            return Some(first);
        }
        let prev = y(s.months.iter().rev().find(|m| m.start < first)?);
        s.months.iter().find(|m| y(m) == prev).map(|m| m.start)
    }

    /// A small picture: None while it is on its way, Some(None) when there is none.
    pub fn small(&self, id: &str) -> Option<Option<Arc<Pixmap>>> {
        self.s.0.lock().unwrap().small.get(id).cloned()
    }

    /// These photos are on screen: fetch what is missing of them, and forget older wishes.
    pub fn want(&self, on_screen: std::ops::Range<usize>) {
        let mut s = self.s.0.lock().unwrap();
        if s.base.is_none() || s.error.is_some() && s.loaded.is_none() {
            return;
        }
        s.jobs.retain(|j| !matches!(j, Job::Small(_) | Job::Month(_)));
        let mut asks = vec![];
        for k in on_screen {
            let Some(m) = s.month_of(k) else { break };
            match &m.photos {
                None => asks.push(Job::Month(m.key.clone())),
                Some(v) => {
                    if let Some(p) = v.get(k - m.start).filter(|p| !s.small.contains_key(&p.id)) {
                        asks.push(Job::Small(p.id.clone()));
                    }
                }
            }
        }
        asks.into_iter().for_each(|j| s.ask(j));
        drop(s);
        self.s.1.notify_all();
    }

    /// The photo opened: its large picture once it is here (ask with `open_full` first).
    pub fn full(&self, id: &str) -> Option<Arc<Pixmap>> {
        self.s.0.lock().unwrap().full.as_ref().filter(|f| f.0 == id).and_then(|f| f.1.clone())
    }

    pub fn open_full(&self, id: &str) {
        let mut s = self.s.0.lock().unwrap();
        if s.full.as_ref().is_some_and(|f| f.0 == id) {
            return;
        }
        s.full = Some((id.into(), None));
        s.jobs.retain(|j| !matches!(j, Job::Full(_)));
        s.jobs.push_front(Job::Full(id.into()));
        drop(s);
        self.s.1.notify_all();
    }

    pub fn close_full(&self) {
        self.s.0.lock().unwrap().full = None;
    }

    /// Save a photo on the SD card as a wallpaper; `kept` says where, or what went wrong.
    pub fn keep(&self, a: &Asset) {
        self.s.0.lock().unwrap().ask(Job::Keep(a.id.clone(), a.when));
        self.s.1.notify_all();
    }

    pub fn kept(&self) -> Option<Result<String, String>> {
        self.s.0.lock().unwrap().kept.take()
    }
}

impl Immich {
    /// Move a photo to Immich's trash; `trashed` says which number it had, or what went wrong.
    pub fn trash(&self, id: &str) {
        self.s.0.lock().unwrap().ask(Job::Trash(id.into()));
        self.s.1.notify_all();
    }

    pub fn trashed(&self) -> Option<Result<usize, String>> {
        self.s.0.lock().unwrap().trashed.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(v: &[(&str, usize)]) -> Shared {
        let mut s = Shared::default();
        s.set_months(v.iter().map(|(k, n)| (k.to_string(), *n)).collect());
        s
    }

    fn some(n: usize) -> Vec<Asset> {
        (0..n).map(|i| Asset { id: format!("a{i}"), video: false, when: 0 }).collect()
    }

    #[test]
    fn every_photo_has_a_number() {
        let mut s = shared(&[("2026-12-01", 3), ("2026-11-01", 0), ("2025-02-01", 2)]);
        assert_eq!(s.total(), 5);
        let key = |s: &Shared, k| s.month_of(k).map(|m| m.key.clone());
        assert_eq!((key(&s, 2).unwrap(), key(&s, 3).unwrap(), key(&s, 5)), ("2026-12-01".into(), "2025-02-01".into(), None));
        // a month that turned out to hold more moves the ones after it
        s.set_photos("2026-12-01", some(4));
        assert_eq!((s.total(), s.month_of(4).unwrap().start), (6, 4));
        // asked again: an unchanged month keeps its photos, a changed one is fetched anew
        s.set_months(vec![("2026-12-01".into(), 4), ("2025-02-01".into(), 9)]);
        assert!(s.months[0].photos.is_some() && s.months[1].photos.is_none());
    }

    #[test]
    fn a_deleted_photo_leaves_its_month() {
        let mut s = shared(&[("2026-12-01", 2), ("2026-11-01", 1), ("2026-10-01", 2)]);
        s.set_photos("2026-12-01", some(2));
        assert_eq!((s.remove("a1"), s.total(), s.month_of(1).unwrap().key.as_str()), (Some(1), 4, "2026-11-01"));
        assert_eq!((s.remove("a1"), s.total()), (None, 4)); // only once
        // the last one of a month: the number goes on to the next month
        assert_eq!((s.remove("a0"), s.month_of(0).unwrap().key.as_str()), (Some(0), "2026-11-01"));
    }

    #[test]
    fn years_are_steps() {
        let i = Immich::default();
        *i.s.0.lock().unwrap() = shared(&[("2026-12-01", 3), ("2026-01-01", 2), ("2025-05-01", 4), ("2023-05-01", 1)]);
        assert_eq!((i.year(0, true), i.year(4, true), i.year(5, true), i.year(9, true)), (Some(5), Some(5), Some(9), None));
        assert_eq!((i.year(9, false), i.year(7, false), i.year(5, false), i.year(0, false)), (Some(5), Some(5), Some(0), None));
    }

    #[test]
    fn memory_stays_small() {
        let mut s = Shared::default();
        (0..1000).for_each(|i| s.set_small(format!("a{i}"), None));
        assert_eq!((s.small.len(), s.order.len()), (KEEP, KEEP));
        assert!(s.small.contains_key("a999") && !s.small.contains_key("a0"));
    }

    #[test]
    fn answers_are_read_with_care() {
        let v = serde_json::json!({ "id": ["ab-1", "../x", "cd-2"], "isImage": [true, true, false], "fileCreatedAt": ["2026-12-28T01:09:12.345Z", "", "1970-01-02T00:00:00"] });
        let p = photos(&v).unwrap();
        assert_eq!(p.len(), 2); // an id that could be a path is left out
        assert_eq!((p[0].when, p[1].when, p[1].video), (1_798_420_152, 86400, true));
        assert!(months(&serde_json::json!({ "message": "no" })).is_none());
        assert_eq!(address("10.0.0.5:2283/"), "http://10.0.0.5:2283");
        assert_eq!(address("photos.example.org/api"), "https://photos.example.org");
        assert_eq!(address("http://nas"), "http://nas");
    }
}
