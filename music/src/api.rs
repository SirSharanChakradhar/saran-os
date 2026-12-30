//! Minimal Navidrome / Subsonic client (JSON API, token auth).
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

pub use saranpod_ui::ipc::Song;

#[derive(Clone, Debug)]
pub enum Kind {
    Playlist,
    Artist,
    Album,
    Song(Song),
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub cover: String,
    pub kind: Kind,
}

#[derive(Clone)]
pub struct Server {
    base: std::sync::Arc<std::sync::Mutex<Base>>, // shared by every clone (player, app, threads)
    agent: ureq::Agent,
}

pub fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char)
        } else {
            o.push_str(&format!("%{b:02X}"))
        }
    }
    o
}

fn s(v: &Value, k: &str) -> String {
    match &v[k] {
        Value::String(x) => x.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Song from a Subsonic "child" object.
pub const SORT_AZ: u8 = 0;
pub const SORT_NEWEST: u8 = 1;
pub const SORT_ARTIST: u8 = 2;
pub const SORT_PLAYS: u8 = 3;
/// How each order reads on the Songs page.
pub const SORT_NAMES: [&str; 4] = ["Sorted A to Z", "Sorted by recently added", "Sorted by artist", "Sorted by most played"];

/// Put songs in one of the orders above (the same count or date: as they were).
pub fn sort_songs(es: &mut [Entry], order: u8) {
    let sg = |e: &Entry| if let Kind::Song(s) = &e.kind { s.clone() } else { Song::default() };
    match order {
        SORT_NEWEST => es.sort_by_cached_key(|e| std::cmp::Reverse(sg(e).added)),
        SORT_ARTIST => es.sort_by_cached_key(|e| (crate::look::sort_key(&sg(e).artist), e.title.to_lowercase())),
        SORT_PLAYS => es.sort_by_cached_key(|e| (std::cmp::Reverse(sg(e).plays), e.title.to_lowercase())),
        _ => es.sort_by_cached_key(|e| crate::look::sort_key(&e.title)),
    }
}

pub fn song(v: &Value) -> Song {
    Song {
        id: s(v, "id"),
        title: s(v, "title"),
        artist: s(v, "artist"),
        album: s(v, "album"),
        cover: s(v, "coverArt"),
        suffix: s(v, "suffix").to_lowercase(),
        duration: v["duration"].as_u64().unwrap_or(0) as u32,
        starred: !v["starred"].is_null(),
        bits: v["bitDepth"].as_u64().unwrap_or(0) as u32,
        rate: v["samplingRate"].as_u64().unwrap_or(0) as u32,
        kbps: v["bitRate"].as_u64().unwrap_or(0) as u32,
        plays: v["playCount"].as_u64().unwrap_or(0) as u32,
        added: s(v, "created"),
    }
}

fn arr(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Object(_) => vec![v.clone()],
        _ => vec![],
    }
}

/// Saran's own Navidrome settings (Settings › Music). The first time, UIPod's are copied.
/// Saran's Navidrome account (private/navidrome.cfg, hw::conf).
pub fn cfg_path() -> String {
    saranpod_ui::conf::private(saranpod_ui::conf::NAVIDROME)
}

/// Which address the server is reached on. A home address (LAN) is used on the home Wi-Fi,
/// the internet address everywhere else; it is picked again whenever the Wi-Fi changes.
#[derive(Default)]
struct Base {
    file: String,                          // where these came from (re-read when it changes)
    stamp: Option<std::time::SystemTime>,  // its modified time when read
    auth: String, // how requests sign in (conf::navidrome_auth)
    quality: String,
    local: String,
    public: String,
    home_wifi: String,
    url: String,
    route: String, // "Home · <Wi-Fi>", "Internet", or "" for the single address
    ssid: String,
    checked: Option<std::time::Instant>,
}

pub use saranpod_ui::sys::ssid;

/// The server answers on this address (TCP connect within `ms`), for a home address with no
/// home Wi-Fi named.
fn reachable(url: &str, ms: u64) -> bool {
    use std::net::ToSocketAddrs;
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split('/').next().unwrap_or("");
    let hp = if host.contains(':') { host.to_string() } else if url.starts_with("https") { format!("{host}:443") } else { format!("{host}:80") };
    hp.to_socket_addrs().ok().and_then(|mut a| a.next()).is_some_and(|a| std::net::TcpStream::connect_timeout(&a, Duration::from_millis(ms)).is_ok())
}

impl Base {
    /// (Re-)read the settings file, then pick the address.
    fn read(&mut self) {
        let txt = std::fs::read_to_string(&self.file).unwrap_or_default();
        self.stamp = std::fs::metadata(&self.file).and_then(|m| m.modified()).ok();
        let (mut url, mut local, mut public) = (String::new(), String::new(), String::new());
        self.auth = saranpod_ui::conf::navidrome_auth(&txt);
        (self.quality, self.home_wifi) = ("original".into(), String::new());
        for line in txt.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim().to_string();
            let u = || v.trim_end_matches('/').to_string();
            match k.trim() {
                "url" => url = u(),
                "url_local" => local = u(),
                "url_public" => public = u(),
                "home_wifi" => self.home_wifi = v.clone(),
                "quality" if !v.is_empty() => self.quality = v,
                _ => {}
            }
        }
        // an older config has one address: it stands in for both
        if local.is_empty() && public.is_empty() {
            local = url;
        }
        (self.local, self.public) = (local, public);
        self.pick();
    }

    fn pick(&mut self) {
        self.ssid = ssid();
        let home = !self.home_wifi.is_empty() && self.ssid == self.home_wifi;
        let (url, route) = match (self.local.is_empty(), self.public.is_empty()) {
            (false, true) => (self.local.clone(), String::new()),
            (true, false) => (self.public.clone(), String::new()),
            (false, false) if home => (self.local.clone(), format!("Home · {}", self.ssid)),
            (false, false) if self.home_wifi.is_empty() && reachable(&self.local, 800) => (self.local.clone(), "Home".into()),
            (false, false) => (self.public.clone(), "Internet".into()),
            (true, true) => (String::new(), String::new()),
        };
        if url != self.url && !self.url.is_empty() {
            saranpod_ui::log(&format!("music server: now {}", if route.is_empty() { "the only address".to_string() } else { route.clone() }));
            *OFFLINE.lock().unwrap() = None; // a new route deserves a fresh try
        }
        NO_SERVER.store(url.is_empty(), std::sync::atomic::Ordering::Relaxed);
        self.url = url;
        self.route = route;
        self.checked = Some(std::time::Instant::now());
    }
}

impl Server {
    /// Reads Saran's config, else the one UIPod uses (same INI keys, plus url_local,
    /// url_public and home_wifi for the two addresses).
    pub fn load() -> Option<Server> {
        let paths = [
            std::env::var("SARANPOD_CFG").unwrap_or_default(),
            cfg_path(),
            "/mnt/UDISK/Apps/UIPod.pak/uipod/navidrome.cfg".into(),
            "/mnt/SDCARD/Tools/tg5040/UIPod.pak/uipod/navidrome.cfg".into(),
        ];
        // with no server set up, Music plays the songs on the SD card
        let file = paths.into_iter().filter(|p| !p.is_empty()).find(|p| std::path::Path::new(p).exists()).unwrap_or_else(cfg_path);
        let mut base = Base { file, ..Base::default() };
        base.read();
        let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(5)).timeout_read(Duration::from_secs(30)).build();
        Some(Server { base: std::sync::Arc::new(std::sync::Mutex::new(base)), agent })
    }

    /// A name for this server and account: it changes when Settings › Music does.
    pub fn account(&self) -> String {
        let b = self.base.lock().unwrap();
        let t = b.stamp.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or(0);
        format!("{t:x}")
    }

    pub fn quality(&self) -> String {
        self.base.lock().unwrap().quality.clone()
    }

    /// The address in use, checked against the Wi-Fi every few seconds.
    pub fn base_url(&self) -> String {
        let mut b = self.base.lock().unwrap();
        if b.checked.is_none_or(|t| t.elapsed() > Duration::from_secs(4)) {
            let was = b.ssid.clone();
            b.checked = Some(std::time::Instant::now());
            let stamp = std::fs::metadata(&b.file).and_then(|m| m.modified()).ok();
            if stamp != b.stamp {
                b.read(); // edited in Settings › Music
            } else if ssid() != was {
                b.pick();
            }
        }
        b.url.clone()
    }

    /// "Home · MyWiFi", "Internet", or "" when there is only one address.
    pub fn route(&self) -> String {
        self.base.lock().unwrap().route.clone()
    }

    /// Signed request URL (an API key or a salted token; never the password).
    pub fn url(&self, method: &str, q: &str) -> String {
        let base = self.base_url();
        let auth = self.base.lock().unwrap().auth.clone();
        format!("{base}/rest/{method}?{auth}&v=1.16.1&c=SaranPod&f=json{q}")
    }

    pub fn call(&self, method: &str, q: &str) -> Result<Value, String> {
        if no_server() {
            let _ = self.base_url(); // picks up a server just added in Settings
        }
        if offline() {
            return Err("Offline".into());
        }
        let r = match self.agent.get(&self.url(method, q)).timeout(Duration::from_secs(20)).call() {
            Ok(r) => r,
            Err(e) => {
                if matches!(e, ureq::Error::Transport(_)) {
                    *OFFLINE.lock().unwrap() = Some(std::time::Instant::now());
                }
                return Err(short_err(&e.to_string()));
            }
        };
        *OFFLINE.lock().unwrap() = None;
        let v: Value = serde_json::from_reader(r.into_reader()).map_err(|e| e.to_string())?;
        let root = &v["subsonic-response"];
        if root["status"] != "ok" {
            return Err(root["error"]["message"].as_str().unwrap_or("server error").to_string());
        }
        Ok(root.clone())
    }

    fn playlists_net(&self) -> Result<Vec<Entry>, String> {
        let v = self.call("getPlaylists", "")?;
        Ok(arr(&v["playlists"]["playlist"])
            .iter()
            .map(|p| Entry {
                id: s(p, "id"),
                title: s(p, "name"),
                sub: format!("{} songs", p["songCount"].as_u64().unwrap_or(0)),
                cover: s(p, "coverArt"),
                kind: Kind::Playlist,
            })
            .collect())
    }

    fn artists_net(&self) -> Result<Vec<Entry>, String> {
        let v = self.call("getArtists", "")?;
        let mut out = vec![];
        for idx in arr(&v["artists"]["index"]) {
            for a in arr(&idx["artist"]) {
                let n = a["albumCount"].as_u64().unwrap_or(0);
                out.push(Entry {
                    id: s(&a, "id"),
                    title: s(&a, "name"),
                    sub: format!("{n} album{}", if n == 1 { "" } else { "s" }),
                    cover: s(&a, "coverArt"),
                    kind: Kind::Artist,
                });
            }
        }
        Ok(out)
    }

    /// Search the library (for Spotlight): songs, albums and artists as JSON. Off the home
    /// network and the internet, the SD card's songs are searched.
    pub fn search_json(&self, q: &str) -> Value {
        let ent = |e: &Entry| serde_json::json!({"id": e.id, "title": e.title, "sub": e.sub, "cover": e.cover});
        match self.call("search3", &format!("&query={}&songCount=8&albumCount=5&artistCount=3", enc(q))) {
            Ok(v) => {
                let r = &v["searchResult3"];
                serde_json::json!({
                    "songs": arr(&r["song"]).iter().map(|x| song(x).to_json()).collect::<Vec<_>>(),
                    "albums": arr(&r["album"]).iter().map(|a| ent(&Self::album_entry(a))).collect::<Vec<_>>(),
                    "artists": arr(&r["artist"]).iter().map(|a| serde_json::json!({"id": s(a, "id"), "title": s(a, "name"),
                        "sub": format!("{} albums", a["albumCount"].as_u64().unwrap_or(0))})).collect::<Vec<_>>(),
                })
            }
            Err(_) => {
                let ql = q.to_lowercase();
                let songs: Vec<Value> = local::songs()
                    .into_iter()
                    .filter_map(|e| match e.kind {
                        Kind::Song(sg) if format!("{} {} {}", sg.title, sg.artist, sg.album).to_lowercase().contains(&ql) => Some(sg.to_json()),
                        _ => None,
                    })
                    .take(8)
                    .collect();
                serde_json::json!({"songs": songs, "albums": [], "artists": []})
            }
        }
    }

    /// The songs of an album, or of an artist (their albums, up to six), as JSON.
    pub fn songs_json(&self, kind: &str, id: &str) -> Value {
        let albums: Vec<String> = if kind == "artist" {
            self.artist_albums(id).unwrap_or_default().into_iter().take(6).map(|e| e.id).collect()
        } else {
            vec![id.to_string()]
        };
        let mut out = vec![];
        for a in albums {
            for e in self.album(&a).unwrap_or_default() {
                if let Kind::Song(sg) = e.kind {
                    out.push(sg.to_json());
                }
            }
        }
        Value::Array(out)
    }

    fn album_entry(a: &Value) -> Entry {
        let yr = a["year"].as_u64().map(|y| format!(" · {y}")).unwrap_or_default();
        Entry { id: s(a, "id"), title: s(a, "name"), sub: format!("{}{}", s(a, "artist"), yr), cover: s(a, "coverArt"), kind: Kind::Album }
    }

    fn artist_albums_net(&self, id: &str) -> Result<Vec<Entry>, String> {
        let v = self.call("getArtist", &format!("&id={}", enc(id)))?;
        Ok(arr(&v["artist"]["album"]).iter().map(Self::album_entry).collect())
    }

    /// type: newest, recent, frequent, alphabeticalByName, random, starred …
    fn album_list_net(&self, kind: &str, size: u32) -> Result<Vec<Entry>, String> {
        let v = self.call("getAlbumList2", &format!("&type={kind}&size={size}"))?;
        Ok(arr(&v["albumList2"]["album"]).iter().map(Self::album_entry).collect())
    }

    fn songs(list: &Value) -> Vec<Entry> {
        arr(list)
            .iter()
            .map(|x| {
                let sg = song(x);
                Entry { id: sg.id.clone(), title: sg.title.clone(), sub: sg.artist.clone(), cover: sg.cover.clone(), kind: Kind::Song(sg) }
            })
            .collect()
    }

    fn album_net(&self, id: &str) -> Result<Vec<Entry>, String> {
        let v = self.call("getAlbum", &format!("&id={}", enc(id)))?;
        Ok(Self::songs(&v["album"]["song"]))
    }

    fn playlist_net(&self, id: &str) -> Result<Vec<Entry>, String> {
        let v = self.call("getPlaylist", &format!("&id={}", enc(id)))?;
        Ok(Self::songs(&v["playlist"]["entry"]))
    }

    /// Every song, A–Z by title (search3 with an empty query pages through the library).
    fn all_songs_net(&self, order: u8) -> Result<Vec<Entry>, String> {
        let mut out: Vec<Entry> = vec![];
        let page = 500;
        for k in 0..40 {
            let v = self.call("search3", &format!("&query=&artistCount=0&albumCount=0&songCount={page}&songOffset={}", k * page))?;
            let list = &v["searchResult3"]["song"];
            let got = Self::songs(list);
            let n = got.len();
            out.extend(got);
            if n < page {
                break;
            }
        }
        sort_songs(&mut out, order);
        for e in out.iter_mut() {
            if let Kind::Song(s) = &e.kind {
                e.sub = if s.album.is_empty() { s.artist.clone() } else { format!("{} · {}", s.artist, s.album) };
            }
        }
        Ok(out)
    }

    fn starred_net(&self) -> Result<Vec<Entry>, String> {
        let v = self.call("getStarred2", "")?;
        Ok(Self::songs(&v["starred2"]["song"]))
    }

    fn random_net(&self, n: u32) -> Result<Vec<Entry>, String> {
        let v = self.call("getRandomSongs", &format!("&size={n}"))?;
        Ok(Self::songs(&v["randomSongs"]["song"]))
    }

    /// Lyrics: {"synced": bool, "lines": [[ms, "text"], ...]}. OpenSubsonic first, then classic getLyrics.
    pub fn lyrics(&self, id: &str, artist: &str, title: &str) -> Value {
        if let Ok(v) = self.call("getLyricsBySongId", &format!("&id={}", enc(id))) {
            let list = v["lyricsList"]["structuredLyrics"].as_array().cloned().unwrap_or_default();
            let best = list.iter().find(|l| l["synced"].as_bool() == Some(true)).or(list.first());
            if let Some(l) = best {
                let lines: Vec<Value> = l["line"].as_array().map(|a| a.iter().map(|x| serde_json::json!([x["start"].as_i64().unwrap_or(-1), x["value"].as_str().unwrap_or("")])).collect()).unwrap_or_default();
                if !lines.is_empty() {
                    return serde_json::json!({"synced": l["synced"].as_bool().unwrap_or(false), "lines": lines});
                }
            }
        }
        if let Ok(v) = self.call("getLyrics", &format!("&artist={}&title={}", enc(artist), enc(title))) {
            if let Some(t) = v["lyrics"]["value"].as_str().filter(|t| !t.trim().is_empty()) {
                let lines: Vec<Value> = t.lines().map(|l| serde_json::json!([-1, l.trim()])).collect();
                return serde_json::json!({"synced": false, "lines": lines});
            }
        }
        serde_json::json!({"synced": false, "lines": []})
    }

    // ---- the library: the server's, or the SD card's when the server is out of reach

    pub fn playlists(&self) -> Result<Vec<Entry>, String> {
        or_local(self.playlists_net(), || local::folders(|| Kind::Playlist))
    }
    pub fn artists(&self) -> Result<Vec<Entry>, String> {
        or_local(self.artists_net(), local::artists)
    }
    pub fn artist_albums(&self, id: &str) -> Result<Vec<Entry>, String> {
        if id.starts_with("local-") {
            return Ok(local::artist(id));
        }
        self.artist_albums_net(id)
    }
    pub fn album_list(&self, kind: &str, size: u32) -> Result<Vec<Entry>, String> {
        let r = self.album_list_net(kind, size);
        if kind == "newest" {
            or_local(r, local::recent)
        } else {
            or_local(r, || local::folders(|| Kind::Album))
        }
    }
    pub fn album(&self, id: &str) -> Result<Vec<Entry>, String> {
        if id.starts_with("local-") {
            return Ok(local::folder(id));
        }
        self.album_net(id)
    }
    pub fn playlist(&self, id: &str) -> Result<Vec<Entry>, String> {
        if id.starts_with("local-") {
            return Ok(local::folder(id));
        }
        self.playlist_net(id)
    }
    pub fn all_songs(&self) -> Result<Vec<Entry>, String> {
        self.all_songs_by(SORT_AZ)
    }
    /// Every song in an order: SORT_AZ, SORT_NEWEST (recently added first), SORT_ARTIST or SORT_PLAYS.
    pub fn all_songs_by(&self, order: u8) -> Result<Vec<Entry>, String> {
        or_local(self.all_songs_net(order), local::songs)
    }
    pub fn starred(&self) -> Result<Vec<Entry>, String> {
        or_local(self.starred_net(), local::starred)
    }
    pub fn random(&self, n: u32) -> Result<Vec<Entry>, String> {
        or_local(self.random_net(n), || local::random(n as usize))
    }

    /// Save a server song to the SD card (Music/Downloaded/Artist - Title.ext), the original
    /// file. Ok(false) when it was already there.
    pub fn download(&self, sg: &Song, stop: &std::sync::atomic::AtomicBool) -> Result<bool, String> {
        if sg.id.starts_with("file:") || sg.id.starts_with("radio:") {
            return Ok(false);
        }
        let path = local::download_path(sg);
        if std::path::Path::new(&path).exists() {
            return Ok(false);
        }
        let _ = std::fs::create_dir_all(local::DL_DIR);
        if local::free() < KEEP_FREE {
            return Err(FULL.into());
        }
        let url = self.url("download", &format!("&id={}", enc(&sg.id)));
        let (mut rd, _, _) = self.open(&url)?;
        let tmp = format!("{path}.part");
        let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        // in pieces, so B can stop a big file part-way
        let mut buf = vec![0u8; 256 * 1024];
        let mut since = 0;
        loop {
            let t0 = std::time::Instant::now();
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                drop(f);
                let _ = std::fs::remove_file(&tmp);
                return Err("Stopped".into());
            }
            let n = match std::io::Read::read(&mut rd, &mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e.to_string());
                }
            };
            if let Err(e) = std::io::Write::write_all(&mut f, &buf[..n]) {
                let _ = std::fs::remove_file(&tmp);
                return Err(e.to_string());
            }
            // (one long mix can be bigger than all the room left)
            since += n;
            if since > 16 << 20 {
                since = 0;
                if local::free() < KEEP_FREE {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(FULL.into());
                }
            }
            // another app is on the screen: most of the Wi-Fi is for that one
            if saranpod_ui::park::hidden() {
                std::thread::sleep(room(n, t0.elapsed()));
            }
        }
        drop(f);
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        local::forget();
        Ok(true)
    }

    pub fn star(&self, id: &str, on: bool) {
        if id.starts_with("file:") || id.starts_with("radio:") {
            return;
        }
        let _ = self.call(if on { "star" } else { "unstar" }, &format!("&id={}", enc(id)));
        crate::keep::changed(self);
    }

    /// submission=false is "now playing", true counts a play.
    pub fn scrobble(&self, id: &str, submission: bool) {
        if id.starts_with("file:") || id.starts_with("radio:") {
            return;
        }
        let _ = self.call("scrobble", &format!("&id={}&submission={submission}", enc(id)));
    }

    /// Stream URL. `format=raw` stops server-side per-player transcoding;
    /// formats we can't decode (opus, wma, ape …) are sent as MP3.
    pub fn stream_url(&self, sg: &Song) -> String {
        if let Some(u) = sg.id.strip_prefix("radio:") {
            return u.to_string(); // an internet radio station
        }
        if sg.id.starts_with("file:") {
            return sg.id.clone(); // a song on the SD card
        }
        let native = PLAYS.contains(&sg.suffix.as_str());
        let quality = self.quality();
        let q = match (quality.as_str(), native) {
            ("mp3_320", _) | (_, false) => "&format=mp3&maxBitRate=320".to_string(),
            ("mp3_192", _) => "&format=mp3&maxBitRate=192".to_string(),
            _ => "&format=raw".to_string(),
        };
        self.url("stream", &format!("&id={}{q}", enc(&sg.id)))
    }

    /// Where this Brick plays a song from: the SD card when it was downloaded, else the server.
    pub fn source_url(&self, sg: &Song) -> String {
        if !sg.id.starts_with("radio:") && !sg.id.starts_with("file:") && PLAYS.contains(&sg.suffix.as_str()) {
            let path = local::download_path(sg);
            if std::path::Path::new(&path).is_file() {
                return format!("file:{path}");
            }
        }
        self.stream_url(sg)
    }

    pub fn open(&self, url: &str) -> Result<(Box<dyn Read + Send>, Option<u64>, String), String> {
        if let Some(path) = url.strip_prefix("file:") {
            let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
            let len = f.metadata().ok().map(|m| m.len());
            return Ok((Box::new(f), len, String::new()));
        }
        if crate::hls::is_hls(url) {
            // a station that sends its sound in short pieces
            let a = self.agent.clone();
            let get = move |u: &str| -> Result<(String, Vec<u8>), String> {
                let r = a.get(u).timeout(Duration::from_secs(15)).call().map_err(|e| short_err(&e.to_string()))?;
                let at = r.get_url().to_string();
                let mut b = Vec::new();
                r.into_reader().take(8 << 20).read_to_end(&mut b).map_err(|e| short_err(&e.to_string()))?;
                Ok((at, b))
            };
            return Ok((Box::new(crate::hls::Hls::open(url, Box::new(get))?), None, "audio/aac".into()));
        }
        let r = self.agent.get(url).call().map_err(|e| short_err(&e.to_string()))?;
        let len = r.header("Content-Length").and_then(|l| l.parse().ok());
        let ct = r.content_type().to_string();
        Ok((Box::new(r.into_reader()), len, ct))
    }

    pub fn cover_bytes(&self, id: &str, size: u32) -> Option<Vec<u8>> {
        if let Some(path) = id.strip_prefix("file:") {
            return local::cover(path);
        }
        if id.starts_with("https://") || id.starts_with("http://") {
            // a radio station's logo
            let r = self.agent.get(id).timeout(Duration::from_secs(10)).call().ok()?;
            let mut b = Vec::new();
            r.into_reader().take(2 << 20).read_to_end(&mut b).ok()?;
            return Some(b);
        }
        if let Some(b) = crate::keep::cover(self, id, size) {
            return Some(b);
        }
        let r = self.agent.get(&self.url("getCoverArt", &format!("&id={}&size={size}", enc(id)))).timeout(Duration::from_secs(15)).call().ok()?;
        let mut b = Vec::new();
        let picture = r.content_type().starts_with("image/");
        r.into_reader().take(4 << 20).read_to_end(&mut b).ok()?;
        if picture {
            crate::keep::put_cover(self, id, size, &b);
        }
        Some(b)
    }
}

/// Error text without the signed URL (which carries the auth token), and in plain words when
/// the server simply can't be reached.
fn short_err(e: &str) -> String {
    let l = e.to_lowercase();
    if ["connect", "timeout", "timed out", "dns", "resolve", "unreachable"].iter().any(|w| l.contains(w)) {
        return "Can't reach your music server".into();
    }
    let e = match e.find("/rest/") {
        Some(i) => match e[i..].find(':') {
            Some(j) => format!("{}{}", &e[..i], &e[i + j..]),
            None => e[..i].to_string(),
        },
        None => e.to_string(),
    };
    e.chars().take(120).collect()
}

/// Room left on the SD card for games, photos and the rest: downloads stop before it.
const KEEP_FREE: u64 = 500 << 20;
pub const FULL: &str = "The SD card is nearly full";

/// The most a download takes while another app is on the screen, bytes a second.
const BEHIND: f64 = 700_000.0;

/// How long to wait after a piece of `n` bytes that took `took`, to stay under it.
fn room(n: usize, took: Duration) -> Duration {
    Duration::from_secs_f64(n as f64 / BEHIND).saturating_sub(took)
}

/// The files the player opens as they are; the server turns the rest into MP3.
const PLAYS: [&str; 9] = ["mp3", "flac", "m4a", "aac", "alac", "ogg", "oga", "wav", "mp4"];

/// Set when the server could not be reached; calls skip it for a while, so offline
/// screens do not each wait for a timeout.
static OFFLINE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// No server in Settings › Music (checked when its settings are read).
static NO_SERVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn no_server() -> bool {
    NO_SERVER.load(std::sync::atomic::Ordering::Relaxed)
}

/// True while the server is out of reach (or there is none) and the library comes from
/// the SD card.
pub fn offline() -> bool {
    no_server() || OFFLINE.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(30))
}

/// The server's answer, or else the songs on the SD card.
fn or_local(r: Result<Vec<Entry>, String>, f: impl FnOnce() -> Vec<Entry>) -> Result<Vec<Entry>, String> {
    match r {
        Ok(v) => Ok(v),
        Err(e) => {
            let v = f();
            if v.is_empty() { Err(e) } else { Ok(v) }
        }
    }
}

/// Songs saved on the SD card (/mnt/SDCARD/Music, files named "Artist - Title.flac"):
/// what Saran Music plays when the server is out of reach.
pub mod local {
    use super::{Entry, Kind, Song};
    use std::sync::{LazyLock, Mutex};
    use std::time::{Duration, Instant, UNIX_EPOCH};

    const DIR: &str = "/mnt/SDCARD/Music";
    pub const DL_DIR: &str = "/mnt/SDCARD/Music/Downloaded";

    /// Free space on the SD card, in bytes.
    pub fn free() -> u64 {
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: a path ending in 0 and a struct of the right kind
        if unsafe { libc::statvfs(c"/mnt/SDCARD".as_ptr(), &mut st) } != 0 {
            return u64::MAX;
        }
        st.f_bavail as u64 * st.f_frsize as u64
    }

    /// Where a server song is saved: "Artist - Title.ext", which the scan reads back.
    pub fn download_path(sg: &Song) -> String {
        format!("{DL_DIR}/{}.{}", download_name(&sg.artist, &sg.title), if sg.suffix.is_empty() { "mp3" } else { &sg.suffix })
    }

    pub fn download_name(artist: &str, title: &str) -> String {
        let clean = |s: &str| s.chars().map(|c| if "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect::<String>().trim().to_string();
        let a = clean(artist);
        if a.is_empty() { clean(title) } else { format!("{a} - {}", clean(title)) }
    }

    /// The names (without extension, lower case) of every downloaded song.
    pub fn downloaded() -> std::collections::HashSet<String> {
        std::fs::read_dir(DL_DIR)
            .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_string_lossy().rsplit_once('.').map(|(s, _)| s.to_lowercase())).collect())
            .unwrap_or_default()
    }

    /// The songs saved on the Brick (everything in Music, downloads included).
    pub fn forget() {
        *CACHE.lock().unwrap() = None;
    }
    const EXTS: [&str; 8] = ["flac", "mp3", "m4a", "aac", "ogg", "oga", "wav", "alac"];

    struct Track {
        song: Song,
        folder: String,
        added: u64,
    }

    static CACHE: LazyLock<Mutex<Option<(Instant, std::sync::Arc<Vec<Track>>)>>> = LazyLock::new(|| Mutex::new(None));

    fn walk(dir: &std::path::Path, folder: &str, out: &mut Vec<Track>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if p.is_dir() {
                walk(&p, if folder.is_empty() { &name } else { folder }, out);
                continue;
            }
            let Some((stem, ext)) = name.rsplit_once('.') else { continue };
            let ext = ext.to_lowercase();
            if !EXTS.contains(&ext.as_str()) {
                continue;
            }
            let (artist, title) = stem.split_once(" - ").map(|(a, t)| (a.trim().to_string(), t.trim().to_string())).unwrap_or_else(|| (String::new(), stem.to_string()));
            let id = format!("file:{}", p.display());
            let added = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            let song = Song { id: id.clone(), title, artist, album: folder.to_string(), cover: id, suffix: ext, duration: 0, starred: folder == "Starred", ..Default::default() };
            out.push(Track { song, folder: folder.to_string(), added });
        }
    }

    fn tracks() -> std::sync::Arc<Vec<Track>> {
        let mut c = CACHE.lock().unwrap();
        if let Some((t, v)) = c.as_ref() {
            if t.elapsed() < Duration::from_secs(60) {
                return v.clone();
            }
        }
        let mut v = vec![];
        walk(std::path::Path::new(DIR), "", &mut v);
        v.sort_by_cached_key(|t| t.song.title.to_lowercase());
        let v = std::sync::Arc::new(v);
        *c = Some((Instant::now(), v.clone()));
        v
    }

    fn entry(t: &Track) -> Entry {
        let sg = t.song.clone();
        Entry { id: sg.id.clone(), title: sg.title.clone(), sub: sg.artist.clone(), cover: sg.cover.clone(), kind: Kind::Song(sg) }
    }

    /// The first name of "A, B & C feat. D".
    fn main_artist(a: &str) -> &str {
        let mut end = a.len();
        for sep in [", ", " & ", " feat", " ft.", " x "] {
            if let Some(i) = a.find(sep) {
                end = end.min(i);
            }
        }
        a[..end].trim()
    }

    pub fn songs() -> Vec<Entry> {
        tracks().iter().map(entry).collect()
    }

    pub fn recent() -> Vec<Entry> {
        let t = tracks();
        let mut v: Vec<&Track> = t.iter().collect();
        v.sort_by_key(|t| std::cmp::Reverse(t.added));
        v.into_iter().map(entry).collect()
    }

    pub fn starred() -> Vec<Entry> {
        let t = tracks();
        let s: Vec<Entry> = t.iter().filter(|t| t.song.starred).map(entry).collect();
        if s.is_empty() { t.iter().map(entry).collect() } else { s }
    }

    pub fn random(n: usize) -> Vec<Entry> {
        let mut v = songs();
        let mut seed = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7) | 1;
        for i in (1..v.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            v.swap(i, (seed % (i as u64 + 1)) as usize);
        }
        v.truncate(n);
        v
    }

    pub fn artists() -> Vec<Entry> {
        let t = tracks();
        let mut names: Vec<(String, usize)> = vec![];
        for tr in t.iter() {
            let a = main_artist(&tr.song.artist).to_string();
            if a.is_empty() {
                continue;
            }
            match names.iter_mut().find(|n| n.0 == a) {
                Some(n) => n.1 += 1,
                None => names.push((a, 1)),
            }
        }
        names.sort_by_cached_key(|n| n.0.to_lowercase());
        names
            .into_iter()
            .map(|(a, n)| Entry { id: format!("local-artist:{a}"), title: a, sub: format!("{n} song{}", if n == 1 { "" } else { "s" }), cover: String::new(), kind: Kind::Artist })
            .collect()
    }

    pub fn artist(id: &str) -> Vec<Entry> {
        let a = id.trim_start_matches("local-artist:");
        tracks().iter().filter(|t| main_artist(&t.song.artist) == a).map(entry).collect()
    }

    /// Each folder (Starred, YouTube …) is a playlist.
    pub fn folders(kind: fn() -> Kind) -> Vec<Entry> {
        let t = tracks();
        let mut f: Vec<(String, usize, String)> = vec![];
        for tr in t.iter() {
            match f.iter_mut().find(|x| x.0 == tr.folder) {
                Some(x) => x.1 += 1,
                None => f.push((tr.folder.clone(), 1, tr.song.cover.clone())),
            }
        }
        f.into_iter()
            .map(|(name, n, cover)| Entry { id: format!("local-dir:{name}"), title: if name.is_empty() { "Music".into() } else { name }, sub: format!("{n} songs"), cover, kind: kind() })
            .collect()
    }

    pub fn folder(id: &str) -> Vec<Entry> {
        let name = id.trim_start_matches("local-dir:");
        let name = if name == "Music" { "" } else { name };
        tracks().iter().filter(|t| t.folder == name).map(entry).collect()
    }

    /// The picture inside a song file.
    pub fn cover(path: &str) -> Option<Vec<u8>> {
        use symphonia::core::formats::FormatOptions;
        use symphonia::core::io::MediaSourceStream;
        use symphonia::core::meta::MetadataOptions;
        use symphonia::core::probe::Hint;
        let f = std::fs::File::open(path).ok()?;
        let mss = MediaSourceStream::new(Box::new(f), Default::default());
        let mut hint = Hint::new();
        if let Some((_, ext)) = path.rsplit_once('.') {
            hint.with_extension(ext);
        }
        let mut p = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()).ok()?;
        if let Some(m) = p.metadata.get() {
            if let Some(v) = m.current().and_then(|r| r.visuals().first().map(|v| v.data.to_vec())) {
                return Some(v);
            }
        }
        let m = p.format.metadata();
        m.current().and_then(|r| r.visuals().first().map(|v| v.data.to_vec()))
    }
}

#[cfg(test)]
mod pace {
    use super::*;

    #[test]
    fn a_download_behind_another_app_leaves_the_wifi_alone() {
        let ms = Duration::from_millis;
        assert_eq!(room(700_000, ms(0)), ms(1000));
        assert_eq!(room(70_000, ms(40)), ms(60));
        assert_eq!(room(70_000, ms(400)), ms(0)); // slow anyway: no wait on top
    }
}
