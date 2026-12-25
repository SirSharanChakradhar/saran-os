//! Moving album artwork, like Apple Music's motion covers.
//!
//! Where it comes from, in order:
//! 1. Apple Music: the album is found with Apple's public search, and its page names the
//!    looping cover video (an HLS stream whose square H.264 version is one small MP4 file).
//! 2. Your own, which win over Apple's: a GIF or short video in `Saran/Data/motion/own/` on the
//!    SD card, named after the album ("Starboy.gif" or "The Weeknd - Starboy.mp4").
//!
//! Each loop is fetched once, turned into 15-frames-a-second JPEG frames with ffmpeg and kept
//! on the SD card; an album with none is remembered too, so it is not looked up again. On
//! screen only the cover is redrawn, one frame at a time, and nothing runs while the cover is
//! not showing.
use crate::gfx::Gfx;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tiny_skia::{IntSize, Pixmap};

const DIR_BRICK: &str = "/mnt/SDCARD/Saran/Data/motion";

/// Where loops are kept (SARAN_MOTION_DIR overrides it, for trying it out on a computer).
fn dir() -> String {
    std::env::var("SARAN_MOTION_DIR").unwrap_or_else(|_| DIR_BRICK.to_string())
}
const FPS: f32 = 15.0;
const SIDE: u32 = 360;

struct Loop {
    data: Vec<u8>,
    frames: Vec<(usize, usize)>, // each JPEG's start and end in `data`
}

#[derive(Default)]
struct Inner {
    key: String,
    looping: Option<Arc<Loop>>,
    start: Option<Instant>,
    shown: Option<(usize, Pixmap)>, // the frame now decoded
    rect: Option<(f32, f32, f32, f32)>, // where the cover was drawn (x, y, side, radius)
    seen: bool,                         // the cover was drawn in this full frame
    busy: bool,                         // a lookup is running
}

static S: Mutex<Option<Inner>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Inner) -> R) -> R {
    let mut s = S.lock().unwrap();
    f(s.get_or_insert_with(Inner::default))
}

/// The flag file that turns moving artwork off (Settings › Music › Moving Artwork).
pub const OFF: &str = "motion-off";

/// On unless turned off in Settings (checked now and then, not every frame).
pub fn enabled() -> bool {
    static C: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut c = C.lock().unwrap();
    if c.is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(3)) {
        *c = Some((Instant::now(), !std::path::Path::new(&crate::conf::settings(OFF)).exists()));
    }
    c.unwrap().1
}

fn key_of(artist: &str, album: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in format!("{}\u{1f}{}", norm(artist), norm(album)).bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Lower case, letters and digits only, without "(Original Motion Picture Soundtrack)",
/// " - EP", " - Single" and the like.
fn norm(s: &str) -> String {
    let mut t = String::new();
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => t.push(c),
            _ => {}
        }
    }
    let t = t.to_lowercase();
    let t = t.trim_end_matches(" - single").trim_end_matches(" - ep");
    t.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Call before drawing a full frame.
pub fn begin_frame() {
    with(|s| s.seen = false);
}

/// Call after drawing a full frame: if no cover moved in it, stop.
pub fn end_frame() {
    with(|s| {
        if !s.seen {
            s.rect = None;
        }
    });
}

/// Draw the album's cover moving, if it has a loop; false = draw the still one.
/// Starts looking it up the first time an album shows.
pub fn draw(g: &mut Gfx, artist: &str, album: &str, x: f32, y: f32, side: f32, r: f32) -> bool {
    if !enabled() || album.is_empty() {
        return false;
    }
    let key = key_of(artist, album);
    let lookup = with(|s| {
        if s.key != key {
            s.key = key.clone();
            s.looping = load(&key).map(Arc::new);
            s.start = Some(Instant::now());
            s.shown = None;
        }
        if !s.busy && own_file(artist, album).is_some_and(|f| own_newer(&f, &key)) {
            s.busy = true;
            return true;
        }
        if s.looping.is_none() && !s.busy && !known_missing(&key) {
            s.busy = true;
            return true;
        }
        false
    });
    if lookup {
        let (artist, album) = (artist.to_string(), album.to_string());
        std::thread::spawn(move || {
            let found = match own_file(&artist, &album) {
                Some(f) => convert_file(&f, &key),
                None => fetch(&artist, &album, &key),
            };
            with(|s| {
                s.busy = false;
                if found && s.key == key {
                    s.looping = load(&key).map(Arc::new);
                    s.start = Some(Instant::now());
                }
            });
        });
    }
    with(|s| {
        if s.looping.is_none() {
            return false;
        }
        s.seen = true;
        s.rect = Some((x, y, side, r));
        paint(s, g);
        true
    })
}

/// True when the cover is showing and its next frame is due (redraw just the cover).
pub fn due() -> bool {
    with(|s| s.rect.is_some() && s.looping.is_some() && s.shown.as_ref().map(|f| f.0) != Some(index(s)))
}

/// Draw the next frame over the cover; returns the area changed (x, y, w, h).
pub fn step(g: &mut Gfx) -> Option<(i32, i32, u32, u32)> {
    with(|s| {
        let (x, y, side, _) = s.rect?;
        paint(s, g);
        Some((x.floor() as i32, y.floor() as i32, side.ceil() as u32 + 1, side.ceil() as u32 + 1))
    })
}

fn index(s: &Inner) -> usize {
    let n = s.looping.as_ref().map(|l| l.frames.len()).unwrap_or(1).max(1);
    let t = s.start.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
    (t * FPS) as usize % n
}

fn paint(s: &mut Inner, g: &mut Gfx) {
    let Some(l) = s.looping.clone() else { return };
    let Some((x, y, side, r)) = s.rect else { return };
    let i = index(s);
    if s.shown.as_ref().map(|f| f.0) != Some(i) {
        let (a, b) = l.frames[i];
        if let Some(px) = decode(&l.data[a..b]) {
            s.shown = Some((i, px));
        }
    }
    if let Some((_, px)) = s.shown.as_ref() {
        g.image_live(px, x, y, side, side, r);
    }
}

fn decode(jpeg: &[u8]) -> Option<Pixmap> {
    let img = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Pixmap::from_vec(img.into_raw(), IntSize::from_wh(w, h)?)
}

/// The kept frames for an album, split into single JPEGs.
fn load(key: &str) -> Option<Loop> {
    let data = std::fs::read(format!("{}/{key}.mjpg", dir())).ok()?;
    let mut frames = Vec::new();
    let mut i = 0;
    while i + 3 < data.len() {
        if data[i] == 0xff && data[i + 1] == 0xd8 && data[i + 2] == 0xff {
            // a frame runs to its end marker (0xFF 0xD9 never appears inside: data bytes 0xFF are stuffed)
            let mut j = i + 2;
            while j + 1 < data.len() && !(data[j] == 0xff && data[j + 1] == 0xd9) {
                j += 1;
            }
            frames.push((i, (j + 2).min(data.len())));
            i = j + 2;
        } else {
            i += 1;
        }
    }
    (!frames.is_empty()).then_some(Loop { data, frames })
}

/// An album already looked up without a loop (tried again after 30 days).
fn known_missing(key: &str) -> bool {
    std::fs::metadata(format!("{}/{key}.none", dir())).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age < Duration::from_secs(30 * 86400))
}

fn get(url: &str) -> Option<String> {
    ureq::get(url).timeout(Duration::from_secs(20)).set("User-Agent", "Mozilla/5.0").call().ok()?.into_string().ok()
}

/// Look an album up now and keep its loop (or note it has none). True when one is kept.
pub fn prefetch(artist: &str, album: &str) -> bool {
    let key = key_of(artist, album);
    load(&key).is_some() || (!known_missing(&key) && fetch(artist, album, &key))
}

/// Find, fetch and convert the album's loop. True when one was kept. Albums without one are
/// marked; network trouble is not (it is tried again next time).
fn fetch(artist: &str, album: &str, key: &str) -> bool {
    let _ = std::fs::create_dir_all(dir());
    let missing = || {
        let _ = std::fs::write(format!("{}/{key}.none", dir()), "");
        false
    };
    let term: String = format!("{artist} {album}").chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let q = term.split_whitespace().collect::<Vec<_>>().join("+");
    let Some(found) = get(&format!("https://itunes.apple.com/search?term={q}&entity=album&limit=15&country=us")) else { return false };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&found) else { return false };
    let (na, nb) = (norm(artist), norm(album));
    let first_artist = norm(artist.split([',', '&', ';']).next().unwrap_or(artist));
    let hit = v["results"].as_array().into_iter().flatten().find(|r| {
        let t = norm(r["collectionName"].as_str().unwrap_or(""));
        let a = norm(r["artistName"].as_str().unwrap_or(""));
        let title_ok = !t.is_empty() && (t == nb || (nb.len() >= 4 && (t.starts_with(&nb) || nb.starts_with(&t))));
        let artist_ok = !a.is_empty() && (a == na || a.contains(&first_artist) || na.contains(&a));
        title_ok && artist_ok
    });
    let Some(id) = hit.and_then(|r| r["collectionId"].as_u64()) else { return missing() };
    let Some(page) = get(&format!("https://music.apple.com/us/album/x/{id}")) else { return false };
    // every looping video the page names; the square one is the cover
    let mut masters: Vec<&str> = Vec::new();
    let mut rest = page.as_str();
    while let Some(p) = rest.find("https://mvod.itunes.apple.com/") {
        let tail = &rest[p..];
        let end = tail.find(['"', '\\', ' ']).unwrap_or(tail.len());
        let u = &tail[..end];
        if u.ends_with(".m3u8") && !masters.contains(&u) {
            masters.push(u);
        }
        rest = &tail[end..];
    }
    for m in masters {
        let Some(list) = get(m) else { continue };
        // the smallest square H.264 picture that is at least 300 px, else the biggest
        let mut best: Option<(u32, String)> = None;
        let lines: Vec<&str> = list.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            let Some(attrs) = l.strip_prefix("#EXT-X-STREAM-INF:") else { continue };
            if !attrs.contains("avc1") {
                continue;
            }
            let Some(res) = attrs.split(',').find_map(|a| a.strip_prefix("RESOLUTION=")) else { continue };
            let Some((w, h)) = res.split_once('x') else { continue };
            let (w, h) = (w.parse::<u32>().unwrap_or(0), h.parse::<u32>().unwrap_or(1));
            if w != h || w == 0 {
                continue;
            }
            let Some(url) = lines.get(i + 1).filter(|u| !u.starts_with('#')) else { continue };
            let better = match &best {
                None => true,
                Some((b, _)) => (w >= 300 && (*b < 300 || w < *b)) || (*b < 300 && w > *b),
            };
            if better {
                best = Some((w, url.to_string()));
            }
        }
        let Some((_, variant)) = best else { continue };
        let Some(vl) = get(&variant) else { return false };
        let Some(init) = vl.lines().find_map(|l| l.strip_prefix("#EXT-X-MAP:URI=\"")).and_then(|t| t.split('"').next()) else { continue };
        let mp4 = if init.starts_with("http") { init.to_string() } else { format!("{}/{init}", variant.rsplit_once('/').map(|p| p.0).unwrap_or("")) };
        return convert(&mp4, key);
    }
    missing()
}

/// The person's own loop for an album, if they put one in `own/`.
fn own_file(artist: &str, album: &str) -> Option<std::path::PathBuf> {
    // looked at every few seconds at most, not every frame
    static C: Mutex<Option<(Instant, Vec<(String, std::path::PathBuf)>)>> = Mutex::new(None);
    let mut c = C.lock().unwrap();
    if c.as_ref().is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(5)) {
        let list = std::fs::read_dir(format!("{}/own", dir()))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let ext = p.extension()?.to_str()?.to_lowercase();
                let stem = norm(p.file_stem()?.to_str()?);
                ["gif", "mp4", "webm", "mov", "m4v", "webp"].contains(&ext.as_str()).then_some((stem, p))
            })
            .collect();
        *c = Some((Instant::now(), list));
    }
    let (nb, both) = (norm(album), norm(&format!("{artist} {album}")));
    c.as_ref().unwrap().1.iter().find(|(n, _)| *n == both || *n == nb).map(|(_, p)| p.clone())
}

/// The own file is newer than the frames kept for it (or none are kept yet).
fn own_newer(f: &std::path::Path, key: &str) -> bool {
    let m = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    match (m(f), m(std::path::Path::new(&format!("{}/{key}.mjpg", dir())))) {
        (Some(a), Some(b)) => a > b,
        (_, None) => true,
        _ => false,
    }
}

/// Turn a loop file into frames (kept as one file of JPEGs, square, cropped to the middle).
fn convert_file(src: &std::path::Path, key: &str) -> bool {
    let out = format!("{}/{key}.mjpg", dir());
    let part = format!("{out}.part");
    std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(src)
        .args(["-t", "60", "-vf"])
        .arg(format!("fps={FPS},scale={SIDE}:{SIDE}:force_original_aspect_ratio=increase,crop={SIDE}:{SIDE}"))
        .args(["-q:v", "5", "-f", "mjpeg", &part])
        .status()
        .is_ok_and(|s| s.success())
        && std::fs::rename(&part, &out).is_ok()
}

/// Download the loop and turn it into frames (kept as one file of JPEGs).
fn convert(mp4: &str, key: &str) -> bool {
    let tmp = "/tmp/saran-motion.mp4";
    let Ok(resp) = ureq::get(mp4).timeout(Duration::from_secs(60)).call() else { return false };
    let mut buf = Vec::new();
    use std::io::Read;
    if resp.into_reader().take(30 << 20).read_to_end(&mut buf).is_err() || std::fs::write(tmp, &buf).is_err() {
        return false;
    }
    let ok = convert_file(std::path::Path::new(tmp), key);
    let _ = std::fs::remove_file(tmp);
    ok
}
