// Saran Music: an iOS 27 style Navidrome player.
// The app is a remote for the background music service (service.rs), so music keeps
// playing after you leave the app, and the SaranPod theme shows it on the home screen.
mod api;
mod hls;
mod keep;
pub use saranpod_ui::cast;
mod flow;
mod look;
use look::View;
mod player;
mod service;

use saranpod_ui::app::K;
use saranpod_ui::design::size;
use saranpod_ui::lock::Said;
use saranpod_ui::design::color;
use api::{Entry, Kind, Server, Song};
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use saranpod_ui::ipc::{self, State};
use saranpod_ui::widgets::{self as wd, Icon, ListState, ROWS};
use saranpod_ui::log;
use sdl2::event::Event;
use sdl2::joystick::HatState;
use sdl2::keyboard::Scancode;
use sdl2::pixels::PixelFormatEnum;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

// the Brick's (tg5040) joystick buttons
const B_B: u8 = 0;
const B_A: u8 = 1;
const B_Y: u8 = 2;
const B_X: u8 = 3;
const B_L1: u8 = 4;
const B_R1: u8 = 5;
const B_SELECT: u8 = 6;
const B_START: u8 = 7;
const B_MENU: u8 = 8;
const B_LED1: u8 = 9; // the two light buttons
const B_LED2: u8 = 10;
/// Both light buttons within this long count as pressed together (as on Home).
const LED_CHORD_MS: u64 = 400;

/// The person's Music choices (Music Settings), kept on the Brick.
const PREFS: &str = "music-prefs";
pub const ART_NAMES: [&str; 3] = ["Album wall: Off", "Album wall: Moving across", "Album wall: Moving up and down"];
pub const START_NAMES: [&str; 5] = ["Opens on: Listen Now", "Opens on: Albums", "Opens on: Artists", "Opens on: Songs", "Opens on: Playlists"];
pub const COUNT_NAMES: [&str; 4] = ["Counts as played: After half the song", "Counts as played: After 30 seconds", "Counts as played: Near the end", "Counts as played: Never"];
#[derive(Clone, Copy, Default)]
pub struct Prefs {
    pub count: usize,  // when a play is counted (player::counts_after)
    pub art: u8,       // album wall behind the pages: 0 off, 1 across, 2 up and down
    pub start: usize,  // the tab Music opens on
}
fn prefs() -> Prefs {
    let t = std::fs::read_to_string(saranpod_ui::conf::cache(PREFS)).unwrap_or_default();
    // ("start=" is from before there was a Songs tab: 3 was Playlists)
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).and_then(|v| v.trim().parse::<usize>().ok());
    Prefs { count: get("count=").unwrap_or(0).min(COUNT_NAMES.len() - 1), art: get("art=").unwrap_or(1).min(2) as u8, start: get("tab=").or_else(|| get("start=").map(|s| if s == 3 { 4 } else { s })).unwrap_or(0).min(look::TABS.len() - 1) }
}
fn save_prefs(p: Prefs) {
    let _ = std::fs::write(saranpod_ui::conf::cache(PREFS), format!("art={}\ntab={}\ncount={}\n", p.art, p.start, p.count));
}

/// Seconds the album wall keeps moving after the last press (then it rests: no idle work).
const WALL_IDLE: u64 = 60;

/// The Songs page's order (api::SORT_*), kept on the Brick.
const SONG_ORDER: &str = "music-song-order";
fn song_order() -> u8 {
    std::fs::read_to_string(saranpod_ui::conf::cache(SONG_ORDER)).ok().and_then(|t| t.trim().parse().ok()).filter(|&o: &u8| (o as usize) < api::SORT_NAMES.len()).unwrap_or(api::SORT_NEWEST)
}

#[derive(Clone)]
enum Row {
    Menu(&'static str, &'static str, &'static str), // title, action, glyph
    Play,
    Shuffle,
    Download,
    E(Entry),
}

#[derive(Clone)]
enum Load {
    Playlists,
    Artists,
    Albums,
    Songs,
    Recent,
    Starred,
    Downloaded,
    Artist(String),
    Album(String),
    Playlist(String),
}

impl Load {
    /// The name it is saved under (keep.rs); None: always read afresh.
    fn key(&self) -> Option<String> {
        Some(match self {
            Load::Playlists => "playlists".into(),
            Load::Artists => "artists".into(),
            Load::Albums => "albums".into(),
            Load::Songs => "songs".into(),
            Load::Recent => "newest".into(),
            Load::Starred => "starred".into(),
            Load::Downloaded => return None,
            Load::Artist(id) | Load::Album(id) | Load::Playlist(id) if id.starts_with("local-") => return None,
            Load::Artist(id) => format!("artist-{id}"),
            Load::Album(id) => format!("album-{id}"),
            Load::Playlist(id) => format!("playlist-{id}"),
        })
    }

    fn ask(&self, srv: &Server) -> Result<Vec<Entry>, String> {
        match self {
            Load::Playlists => srv.playlists(),
            Load::Artists => srv.artists(),
            Load::Albums => srv.album_list("alphabeticalByName", 500),
            Load::Songs => srv.all_songs_by(song_order()),
            Load::Recent => srv.album_list("newest", 100),
            Load::Starred => srv.starred(),
            Load::Downloaded => Ok(api::local::songs()),
            Load::Artist(id) => srv.artist_albums(id),
            Load::Album(id) => srv.album(id),
            Load::Playlist(id) => srv.playlist(id),
        }
    }

    /// The saved list, in today's order, and whether it still holds.
    fn saved(&self, srv: &Server) -> Option<(Vec<Entry>, bool)> {
        if api::offline() {
            return None; // the SD card's songs instead
        }
        let (mut es, holds) = keep::get(srv, &self.key()?)?;
        if matches!(self, Load::Songs) {
            api::sort_songs(&mut es, song_order());
        }
        Some((es, holds))
    }

    /// Ask the server and save the answer; true when it is news.
    fn renew(&self, srv: &Server) -> (Result<Vec<Entry>, String>, bool) {
        let r = self.ask(srv);
        let news = match (&r, self.key()) {
            (Ok(es), Some(k)) => keep::put(srv, &k, es),
            _ => true,
        };
        (r, news)
    }
}

/// A list for a page: saved ones at once, then the server's when it has news.
fn load(srv: &Server, tx: &Sender<Msg>, serial: u64, what: Load) {
    let saved = what.saved(srv);
    let had = saved.is_some();
    let mut holds = false;
    if let Some((es, h)) = saved {
        holds = h;
        let _ = tx.send(Msg::Loaded(serial, Ok(es)));
    }
    check(srv, tx, serial, what, had, holds);
}

/// Is the list on a page (`had`) still the server's? If not, the new one follows.
fn check(srv: &Server, tx: &Sender<Msg>, serial: u64, what: Load, had: bool, holds: bool) {
    let (srv, tx) = (srv.clone(), tx.clone());
    std::thread::spawn(move || {
        // it held by what the server said last: ask whether there was a scan since
        if had && holds {
            keep::last_scan(&srv, true);
            if what.key().and_then(|k| keep::get(&srv, &k)).is_some_and(|g| g.1) {
                return;
            }
        }
        let (r, news) = what.renew(&srv);
        let _ = match r {
            Ok(es) if had => if news { tx.send(Msg::News(serial, es)) } else { Ok(()) },
            Err(_) if had => Ok(()), // the saved one stays
            r => tx.send(Msg::Loaded(serial, r)),
        };
    });
}

/// Shortly after Music opens: every tab's list and the newest albums' songs, so the first
/// visit is quick too. One at a time, and only what is missing or out of date.
fn warm(srv: Server) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(4));
        keep::tidy(&srv);
        keep::last_scan(&srv, true);
        for l in [Load::Albums, Load::Songs, Load::Artists, Load::Playlists, Load::Starred] {
            if !api::offline() && !l.saved(&srv).is_some_and(|s| s.1) {
                let _ = l.renew(&srv);
            }
        }
        let newest = Load::Recent.saved(&srv).map(|s| s.0).unwrap_or_default();
        for e in newest.iter().take(30) {
            let l = Load::Album(e.id.clone());
            if !api::offline() && l.saved(&srv).is_none() {
                let _ = l.renew(&srv);
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });
}

struct Page {
    /// where its list came from, to look again when Music comes back
    from: Option<Load>,
    title: String,
    cover: String,
    rows: Vec<Row>,
    st: ListState,
    loading: bool,
    error: Option<String>,
    collection: bool,
    serial: u64,
    /// Album Flow: covers in 3D, and where the glide is now (follows st.sel)
    flow: bool,
    pos: f32,
    /// how it is drawn: a list, a cover grid, or Listen Now's shelf
    view: View,
    /// Listen Now: the album to go back to
    hero: Option<Entry>,
    /// albums and artists: names cleaned and sorted letters first when they arrive
    tidy: bool,
}

impl Page {
    fn songs(&self) -> Vec<Song> {
        self.rows.iter().filter_map(|r| if let Row::E(Entry { kind: Kind::Song(s), .. }) = r { Some(s.clone()) } else { None }).collect()
    }
}

enum Msg {
    Loaded(u64, Result<Vec<Entry>, String>),
    /// the page shows a saved list and the server has a newer one
    News(u64, Vec<Entry>),
    Cover(String, Option<Pixmap>),
    PlayNow(Result<Vec<Entry>, String>),
    /// Listen Now's hero album (serial of its page)
    Hero(u64, Option<Entry>),
    /// an album's songs to play (true: shuffled)
    PlayAlbum(Result<Vec<Entry>, String>, bool),
    /// a download got to song .0 of .1
    DlAt(usize, usize),
    /// a download is over, and how it went
    Dl(String),
}

/// The download going on: the page it is for, and how far it is.
struct DlNow {
    title: String,
    at: usize,
    of: usize,
}

struct App {
    srv: Server,
    sys: saranpod_ui::sys::Sys,
    theme: saranpod_ui::theme::Theme,
    stack: Vec<Page>,
    now: bool,
    covers: HashMap<String, std::sync::Arc<Pixmap>>,
    asked: HashSet<String>,
    cover_tx: Sender<(String, u32)>,
    tx: Sender<Msg>,
    art: Option<std::sync::Arc<Pixmap>>,
    art_key: String,
    backdrop: Option<Pixmap>,
    wall: Option<Pixmap>, // the person's wallpaper, behind the lists
    prefs: Prefs,
    art_ids: Vec<String>, // the newest albums' covers, for the album wall
    art_t: Instant,       // when the album wall started moving
    last_input: Instant,  // the album wall rests a minute after the last press
    serial: u64,
    toast: Option<(String, Instant)>,
    state: State,
    quit: bool,
    led_pending: Option<(u8, Instant)>, // a light button on Now Playing, waiting for the other
    np_style: usize,
    npui: saranpod_ui::nowplaying::NpUi,
    album_bg: Option<(String, std::sync::Arc<Pixmap>)>, // the album page's blurred cover
    blank: std::sync::Arc<Pixmap>, // Album Flow's cover for albums without one
    flow_keys: HashSet<String>, // the covers Album Flow shows now
    dl: HashSet<String>,        // downloaded songs (api::local::download_name, lower case)
    y_down: Option<Instant>,    // Y held: a tap loves, a hold downloads
    dl_busy: Option<DlNow>,
    dl_stop: std::sync::Arc<std::sync::atomic::AtomicBool>, // the button (or Y held) again: the download stops
    leave: bool, // Home was asked for: hide behind it, or end
    top: bool, // focus is on the playing song's cover in the top bar (Up from the first row)
    tab: usize, // the library's tab (look::TABS), L1/R1 at the top level
}

impl Page {
    /// Focus is on the page's first row: Up goes to the top bar from here.
    fn first_row(&self) -> bool {
        let across = match self.view {
            _ if self.flow => 0,
            View::Grid => look::COLS,
            View::Shelf => 2,
            _ if self.st.pair => 2,
            _ => 1,
        };
        self.st.sel < across
    }
}

/// A page of ready rows (no loading).
fn page(title: String, rows: Vec<Row>) -> Page {
    let mut p = music_home();
    p.title = title;
    p.rows = rows;
    p
}

/// Home opened Music for Now Playing (Music may have been open behind it already).
const NOW: &str = "/tmp/saranpod_music_now";

/// Home's Now Playing asked for this song's album.
fn goto_album() -> Option<String> {
    let f = "/tmp/saranpod_goto_album";
    let t = std::fs::read_to_string(f).ok();
    let _ = std::fs::remove_file(f);
    t
}

fn music_home() -> Page {
    let m = |t, a, g| Row::Menu(t, a, g);
    Page {
        from: None,
        title: "Music".into(),
        cover: String::new(),
        rows: vec![
            m("Playlists", "playlists", "playlist"),
            m("Artists", "artists", "artist"),
            m("Album Flow", "flow", "album"),
            m("Albums", "albums", "album"),
            m("Songs", "songs", "note"),
            m("Recently Added", "recent", "recent"),
            m("Favourites", "starred", "heart"),
            m("Downloaded", "downloaded", "down"),
            m("Shuffle All", "shuffle", "shuffle"),
        ],
        st: ListState::new(),
        loading: false,
        error: None,
        collection: false,
        serial: 0,
        flow: false,
        pos: 0.0,
        view: View::List,
        hero: None,
        tidy: false,
    }
}

impl App {
    fn open(&mut self, title: String, cover: String, what: Load, collection: bool) {
        self.serial += 1;
        let serial = self.serial;
        let (view, tidy) = match what {
            Load::Albums | Load::Artist(_) => (View::Grid, true),
            Load::Artists => (View::List, true),
            _ => (View::List, false),
        };
        self.stack.push(Page { title, cover, rows: vec![], st: ListState::new(), loading: true, error: None, collection, serial, flow: false, pos: 0.0, view, hero: None, tidy, from: Some(what.clone()) });
        load(&self.srv, &self.tx, serial, what);
    }

    fn cover(&mut self, id: &str, size: u32) -> Option<std::sync::Arc<Pixmap>> {
        if id.is_empty() {
            return None;
        }
        let key = format!("{id}@{size}");
        if !self.covers.contains_key(&key) && self.asked.insert(key.clone()) {
            let _ = self.cover_tx.send((id.to_string(), size));
        }
        self.covers.get(&key).cloned()
    }

    fn play(&mut self, songs: Vec<Song>, index: usize) {
        service::ensure_running();
        let songs: Vec<_> = songs.iter().map(|s| s.to_json()).collect();
        if ipc::request(&json!({"cmd": "play", "songs": songs, "index": index})).is_none() {
            self.toast("Music service didn't start");
        }
        self.np_style = saranpod_ui::nowplaying::load().0;
        self.now = true;
    }

    /// Listen Now's big album: the one played last.
    fn hero(&self, serial: u64) {
        let (srv, tx) = (self.srv.clone(), self.tx.clone());
        let saved = if api::offline() { None } else { keep::get(&srv, "hero").and_then(|s| s.0.into_iter().next()) };
        let had = saved.is_some();
        if had {
            let _ = tx.send(Msg::Hero(serial, saved));
        }
        std::thread::spawn(move || {
            // the album played last, else the newest
            let h = srv.album_list("recent", 1).ok().and_then(|v| v.into_iter().next()).or_else(|| srv.album_list("newest", 1).ok().and_then(|v| v.into_iter().next()));
            if h.as_ref().is_some_and(|h| keep::put(&srv, "hero", std::slice::from_ref(h))) || !had {
                let _ = tx.send(Msg::Hero(serial, h));
            }
        });
    }

    /// Back on the screen after waiting behind Home: the same page, brought up to date.
    fn returned(&mut self) {
        self.dl = api::local::downloaded();
        if let Some(p) = self.stack.last() {
            if let (Some(w), false) = (p.from.clone(), p.loading) {
                let (srv, tx, serial) = (self.srv.clone(), self.tx.clone(), p.serial);
                // (a page that failed to load, or the SD card's songs: from the start)
                if p.error.is_none() && w.key().is_some() {
                    std::thread::spawn(move || {
                        let holds = w.saved(&srv).is_some_and(|s| s.1);
                        check(&srv, &tx, serial, w, true, holds);
                    });
                }
            }
            if p.view == View::Shelf {
                self.hero(p.serial);
            }
        }
    }

    /// The library's top level: one of look::TABS, replacing whatever was open.
    fn open_tab(&mut self, t: usize) {
        self.tab = t;
        self.top = false;
        self.stack.clear();
        match t {
            0 => {
                self.open("Listen Now".into(), String::new(), Load::Recent, false);
                let p = self.stack.last_mut().unwrap();
                p.view = View::Shelf;
                let serial = p.serial;
                self.hero(serial);
            }
            1 => self.open("Albums".into(), String::new(), Load::Albums, false),
            2 => self.open("Artists".into(), String::new(), Load::Artists, false),
            3 => self.open("Songs".into(), String::new(), Load::Songs, false),
            _ => {
                self.open("Playlists".into(), String::new(), Load::Playlists, false);
                let m = |t, a, g| Row::Menu(t, a, g);
                self.stack.last_mut().unwrap().rows = vec![
                    m("Favourites", "starred", "heart"),
                    m("Downloaded", "downloaded", "down"),
                    m("Album Flow", "flow", "album"),
                    m("Shuffle All", "shuffle", "shuffle"),
                    m("Music Settings", "settings", "gear"),
                ];
            }
        }
    }

    /// Now Playing, in the style chosen last.
    fn show_now(&mut self) {
        self.np_style = saranpod_ui::nowplaying::load().0;
        self.now = true;
        self.top = false;
    }

    /// Music Settings: each row shows its choice; A steps to the next one.
    fn open_settings(&mut self, sel: usize) {
        let mut p = page("Music Settings".into(), vec![
            Row::Menu(ART_NAMES[self.prefs.art as usize], "set_art", "album"),
            Row::Menu(START_NAMES[self.prefs.start], "set_start", "playlist"),
            Row::Menu(api::SORT_NAMES[song_order() as usize], "set_sort", "note"),
            Row::Menu(COUNT_NAMES[self.prefs.count], "set_count", "recent"),
            Row::Menu(if saranpod_ui::theme::love_star() { "Loved songs: Star" } else { "Loved songs: Heart" }, "set_love", "heart"),
        ]);
        p.st.sel = sel;
        self.stack.push(p);
    }

    fn activate(&mut self) {
        // Listen Now: Play / Shuffle the hero album, or open a shelf album
        if let Some(p) = self.stack.last().filter(|p| p.view == View::Shelf) {
            match p.st.sel {
                0 if look::hero_playing(self) => self.show_now(),
                0 | 1 => {
                    if let Some(h) = p.hero.clone() {
                        let shuffle = p.st.sel == 1;
                        let (srv, tx) = (self.srv.clone(), self.tx.clone());
                        std::thread::spawn(move || {
                            let _ = tx.send(Msg::PlayAlbum(srv.album(&h.id), shuffle));
                        });
                    }
                }
                i => {
                    if let Some(Row::E(e)) = p.rows.get(i - 2).cloned() {
                        self.open(e.title, e.cover, Load::Album(e.id), true);
                    }
                }
            }
            return;
        }
        let Some(p) = self.stack.last() else { return };
        let Some(row) = p.rows.get(p.st.sel).cloned() else { return };
        match row {
            Row::Menu(t, a, _) => match a {
                "playlists" => self.open(t.into(), String::new(), Load::Playlists, false),
                "artists" => self.open(t.into(), String::new(), Load::Artists, false),
                "albums" => self.open(t.into(), String::new(), Load::Albums, false),
                "flow" => {
                    self.open("Albums".into(), String::new(), Load::Albums, false);
                    if let Some(p) = self.stack.last_mut() {
                        p.flow = true;
                    }
                }
                "songs" => self.open(t.into(), String::new(), Load::Songs, false),
                "settings" => self.open_settings(0),
                "set_art" | "set_start" | "set_sort" | "set_count" | "set_love" => {
                    let sel = self.stack.last().map(|p| p.st.sel).unwrap_or(0);
                    match a {
                        "set_art" => self.prefs.art = (self.prefs.art + 1) % 3,
                        "set_start" => self.prefs.start = (self.prefs.start + 1) % START_NAMES.len(),
                        "set_love" => saranpod_ui::theme::set_love_star(!saranpod_ui::theme::love_star()),
                        "set_count" => self.prefs.count = (self.prefs.count + 1) % COUNT_NAMES.len(),
                        _ => {
                            let o = (song_order() + 1) % api::SORT_NAMES.len() as u8;
                            let _ = std::fs::write(saranpod_ui::conf::cache(SONG_ORDER), o.to_string());
                        }
                    }
                    save_prefs(self.prefs);
                    self.art_t = Instant::now();
                    self.stack.pop();
                    self.open_settings(sel);
                }
                // A on "Sorted by …": the next order, remembered
                "sort" => {
                    let o = (song_order() + 1) % api::SORT_NAMES.len() as u8;
                    let _ = std::fs::write(saranpod_ui::conf::cache(SONG_ORDER), o.to_string());
                    // the same songs, put in the new order here (no asking the server again)
                    if let Some(p) = self.stack.last_mut() {
                        let (top, songs): (Vec<Row>, Vec<Row>) = std::mem::take(&mut p.rows).into_iter().partition(|r| !matches!(r, Row::E(_)));
                        let mut es: Vec<Entry> = songs.into_iter().filter_map(|r| if let Row::E(e) = r { Some(e) } else { None }).collect();
                        api::sort_songs(&mut es, o);
                        p.rows = top.into_iter().map(|r| if matches!(r, Row::Menu(_, "sort", _)) { Row::Menu(api::SORT_NAMES[o as usize], "sort", "recent") } else { r }).chain(es.into_iter().map(Row::E)).collect();
                    }
                }
                // every song on the page, shuffled
                "shuffle_recent" => {
                    let mut songs = p.songs();
                    saranpod_ui::shuffle(&mut songs);
                    if !songs.is_empty() {
                        self.toast(&format!("Shuffling all {} songs", songs.len()));
                        self.play(songs, 0);
                    }
                }
                "recent" => self.open(t.into(), String::new(), Load::Recent, false),
                "starred" => self.open(t.into(), String::new(), Load::Starred, true),
                "downloaded" => self.open(t.into(), String::new(), Load::Downloaded, true),
                "shuffle" => {
                    self.toast("Shuffling your library…");
                    // the player shuffles the whole library, and keeps adding more as it plays
                    ipc::send("shuffle");
                    self.now = true;
                }
                _ => {}
            },
            Row::Play | Row::Shuffle => {
                let mut songs = p.songs();
                if matches!(row, Row::Shuffle) {
                    saranpod_ui::shuffle(&mut songs);
                }
                if !songs.is_empty() {
                    self.play(songs, 0);
                }
            }
            Row::Download => self.download(),
            Row::E(e) => match e.kind {
                Kind::Playlist => self.open(e.title, e.cover, Load::Playlist(e.id), true),
                Kind::Artist => self.open(e.title, e.cover, Load::Artist(e.id), false),
                Kind::Album => self.open(e.title, e.cover, Load::Album(e.id), true),
                Kind::Song(_) => {
                    let songs = p.songs();
                    let idx = p.rows[..p.st.sel].iter().filter(|r| matches!(r, Row::E(Entry { kind: Kind::Song(_), .. }))).count();
                    self.play(songs, idx);
                }
            },
        }
    }

    /// A light button's own job (Settings › System: led=<left>,<right> in theme.cfg, the
    /// indexes of Home's LED_ACTIONS). Play/pause and Now Playing happen here; the others
    /// close Music and Home opens on that screen (its "led" resume line).
    fn led(&mut self, b: u8) {
        let cfg = saranpod_ui::conf::text(saranpod_ui::conf::THEME);
        let acts: Vec<usize> = cfg.lines().find_map(|l| l.strip_prefix("led=")).unwrap_or("0,1").split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let act = acts.get((b - B_LED1) as usize).copied().unwrap_or((b - B_LED1) as usize);
        match act {
            1 if self.state.song.is_some() => self.now = true,
            1 => {}
            3 => {
                ipc::send("toggle");
            }
            5 => {}
            6 => {
                // a screenshot, right here (sysd saves it and buzzes)
                let _ = std::process::Command::new("/usr/saranpod/bin/saranpod-sysd").arg("shot").stdout(std::process::Stdio::null()).spawn();
            }
            _ => {
                let mut r = std::fs::read_to_string("/tmp/saranpod_resume").unwrap_or_default();
                r.push_str(&format!("led={act}\n"));
                let _ = std::fs::write("/tmp/saranpod_resume", r);
                self.quit = true;
            }
        }
    }

    /// Is this song on the Brick (a local file, or downloaded)?
    pub(crate) fn is_dl(&self, sg: &Song) -> bool {
        sg.id.starts_with("file:") || self.dl.contains(&api::local::download_name(&sg.artist, &sg.title).to_lowercase())
    }

    /// X in the library: shuffle what is here. On a page of songs, all of them; on a list, the
    /// chosen album, artist or playlist; anywhere else the whole library.
    fn shuffle_here(&mut self) {
        let Some(p) = self.stack.last() else { return };
        let mut songs = p.songs();
        if !songs.is_empty() {
            saranpod_ui::shuffle(&mut songs);
            self.toast(&format!("Shuffling {} song{}", songs.len(), if songs.len() == 1 { "" } else { "s" }));
            return self.play(songs, 0);
        }
        let chosen = match (p.view, p.st.sel) {
            (View::Shelf, 0 | 1) => p.hero.clone().map(Row::E),
            (View::Shelf, i) => p.rows.get(i - 2).cloned(),
            (_, i) => p.rows.get(i).cloned(),
        };
        let (srv, tx) = (self.srv.clone(), self.tx.clone());
        match chosen {
            Some(Row::E(e)) => {
                self.toast(&format!("Shuffling {}", e.title));
                std::thread::spawn(move || {
                    let r = match e.kind {
                        Kind::Artist => srv.artist_albums(&e.id).map(|al| al.iter().flat_map(|a| srv.album(&a.id).unwrap_or_default()).collect()),
                        Kind::Playlist => srv.playlist(&e.id),
                        _ => srv.album(&e.id),
                    };
                    let _ = tx.send(Msg::PlayAlbum(r, true));
                });
            }
            Some(Row::Menu(t, a @ ("starred" | "downloaded"), _)) => {
                self.toast(&format!("Shuffling {t}"));
                std::thread::spawn(move || {
                    let _ = tx.send(Msg::PlayAlbum(if a == "starred" { srv.starred() } else { Ok(api::local::songs()) }, true));
                });
            }
            _ => {
                self.toast("Shuffling your library…");
                ipc::send("shuffle");
                self.now = true;
            }
        }
    }

    /// Y tapped: love the chosen song, or else the one playing.
    fn love(&mut self) {
        let p = self.stack.last_mut().unwrap();
        let sel = p.st.sel;
        if let Some(Row::E(Entry { kind: Kind::Song(sg), .. })) = p.rows.get_mut(sel) {
            sg.starred = !sg.starred;
            let (id, on) = (sg.id.clone(), sg.starred);
            if id.starts_with("file:") {
                return self.toast("Songs on this Brick can't be loved yet");
            }
            let (srv, id2) = (self.srv.clone(), id.clone());
            std::thread::spawn(move || srv.star(&id2, on));
            if self.state.song.as_ref().is_some_and(|s| s.id == id) {
                ipc::send("star");
            }
            return self.toast(if on { "Loved" } else { "Removed from Favourites" });
        }
        if self.state.song.is_some() {
            let on = !self.state.song.as_ref().map(|s| s.starred).unwrap_or(false);
            ipc::send("star");
            self.toast(if on { "Loved the playing song" } else { "Removed from Favourites" });
        }
    }

    /// Y held: save the chosen song, album or playlist (or this page's songs) to the SD card.
    /// Asked again while one goes on, that one stops.
    fn download(&mut self) {
        let p = self.stack.last().unwrap();
        if let Some(d) = &self.dl_busy {
            // the button of another page doesn't stop this one's
            if matches!(p.rows.get(p.st.sel), Some(Row::Download)) && d.title != p.title {
                let t = format!("{} is still downloading", d.title);
                return self.toast(&t);
            }
            self.dl_stop.store(true, std::sync::atomic::Ordering::Relaxed);
            return self.toast("Stopping download…");
        }
        let mut title = p.title.clone();
        enum What {
            Songs(Vec<Song>),
            Album(String),
            Playlist(String),
        }
        let what = match p.rows.get(p.st.sel) {
            Some(Row::E(Entry { kind: Kind::Song(sg), .. })) => What::Songs(vec![sg.clone()]),
            Some(Row::E(Entry { kind: Kind::Album, id, title: t, .. })) => {
                title = t.clone();
                What::Album(id.clone())
            }
            Some(Row::E(Entry { kind: Kind::Playlist, id, title: t, .. })) => {
                title = t.clone();
                What::Playlist(id.clone())
            }
            Some(Row::Play | Row::Shuffle | Row::Download) => What::Songs(p.songs()),
            _ => return self.toast("Hold Y on a song, album or playlist to download it"),
        };
        let one = matches!(&what, What::Songs(v) if v.len() == 1);
        self.dl_busy = Some(DlNow { title: if one { String::new() } else { title }, at: 0, of: 0 });
        self.dl_stop.store(false, std::sync::atomic::Ordering::Relaxed);
        self.toast("Downloading…");
        let (srv, tx, stop) = (self.srv.clone(), self.tx.clone(), self.dl_stop.clone());
        std::thread::spawn(move || {
            let songs = match what {
                What::Songs(v) => v,
                What::Album(id) => srv.album(&id).unwrap_or_default().into_iter().filter_map(|e| if let Kind::Song(s) = e.kind { Some(s) } else { None }).collect(),
                What::Playlist(id) => srv.playlist(&id).unwrap_or_default().into_iter().filter_map(|e| if let Kind::Song(s) = e.kind { Some(s) } else { None }).collect(),
            };
            let n = songs.len();
            let (mut got, mut failed, mut full) = (0, 0, false);
            for (i, sg) in songs.iter().enumerate() {
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let _ = tx.send(Msg::DlAt(i, n));
                match srv.download(sg, &stop) {
                    Ok(true) => got += 1,
                    Ok(false) => {}
                    Err(e) if e == api::FULL => {
                        full = true;
                        break;
                    }
                    Err(_) => failed += 1,
                }
            }
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = tx.send(Msg::Dl(format!("Download stopped · {got} saved")));
                return;
            }
            let msg = match (got, failed) {
                _ if full => format!("{} · {got} of {n} saved", api::FULL),
                (0, 0) => "Already on this Brick".to_string(),
                (g, 0) => format!("Downloaded {g} song{}", if g == 1 { "" } else { "s" }),
                (g, f) => format!("Downloaded {g}, {f} failed"),
            };
            if got > 0 {
                saranpod_ui::notify::post("Music", "down", &msg, "Saved to the Downloaded list");
            }
            let _ = tx.send(Msg::Dl(msg));
        });
    }

    /// The ⋯ menu's Go to Album: the playing song's album page (asked of the server by song).
    fn go_album(&mut self, song_id: &str, album: &str) {
        let found = if song_id.starts_with("file:") || song_id.starts_with("local-") {
            None
        } else {
            self.srv.call("getSong", &format!("&id={}", api::enc(song_id))).ok().and_then(|v| {
                let s = &v["song"];
                s["albumId"].as_str().map(|id| (id.to_string(), s["coverArt"].as_str().unwrap_or("").to_string()))
            })
        };
        match found {
            Some((id, cover)) => self.open(album.to_string(), cover, Load::Album(id), true),
            None => self.toast("Album not found"),
        }
    }

    fn toast(&mut self, s: &str) {
        self.toast = Some((s.to_string(), Instant::now()));
    }
}

// ---------------------------------------------------------------- drawing

fn rows_for(app: &mut App) -> Vec<wd::Row> {
    let current = app.state.song.as_ref().map(|s| s.id.clone()).unwrap_or_default();
    let rows = app.stack.last().unwrap().rows.clone();
    let mut out = vec![];
    for r in rows {
        out.push(match r {
            Row::Menu(t, a, g) => wd::Row::new(Icon::Glyph(g), t).chevron(!matches!(a, "shuffle")),
            Row::Play | Row::Shuffle | Row::Download => wd::Row::new(Icon::None, ""),
            Row::E(e) => {
                let artist = matches!(e.kind, Kind::Artist);
                let rad = if artist { 29.0 } else { 10.0 };
                let icon = match &e.kind {
                    Kind::Song(s) if s.id == current => Icon::Playing,
                    _ => match app.cover(&e.cover, 96) {
                        Some(img) => Icon::Image(img, rad),
                        None => Icon::Placeholder(if artist { "artist" } else { "note" }, rad),
                    },
                };
                let starred = matches!(&e.kind, Kind::Song(s) if s.starred);
                wd::Row::new(icon, e.title.clone()).sub(e.sub.clone()).chevron(!matches!(e.kind, Kind::Song(_))).heart(starred)
            }
        });
    }
    out
}

/// The side rail for the lists and Album Flow: Back, Open, Shuffle, Love, with the playing
/// song on top (SELECT opens it).
fn music_rail(g: &mut Gfx, app: &mut App) {
    use saranpod_ui::widgets::RailItem;
    let open = match app.stack.last().and_then(|p| p.rows.get(p.st.sel)) {
        Some(Row::E(Entry { kind: Kind::Song(_), .. })) | Some(Row::Play) => ("play", "Play"),
        Some(Row::Shuffle) => ("shuffle", "Shuffle"),
        Some(Row::Download) => ("down", "Download"),
        _ => ("apps", "Open"),
    };
    let depth = app.stack.len();
    let items = [
        RailItem { glyph: "back", key: "B", name: if depth > 1 { "Back" } else { "Home" }, tint: false },
        RailItem { glyph: open.0, key: "A", name: open.1, tint: true },
        RailItem { glyph: "shuffle", key: "X", name: "Shuffle Up Next", tint: false },
        RailItem { glyph: "heart", key: "Y", name: "Love", tint: false },
    ];
    let st = &app.state;
    let f = if st.duration > 0.0 { st.position / st.duration } else { 0.0 };
    let art = app.art.clone();
    saranpod_ui::widgets::side_rail_np(g, &items, None, art.as_deref().filter(|_| st.song.is_some()).map(|a| (a, f as f32)));
}

/// The wallpaper, dimmed for reading.
fn list_backdrop(g: &mut Gfx, app: &App, dim: u32) {
    match &app.wall {
        Some(p) => g.image(p, 0.0, 0.0, W as f32, H as f32, 0.0, 1.0),
        None => g.rect(0.0, 0.0, W as f32, H as f32, 0xff0b0b0d),
    }
    let dim = saranpod_ui::mode::veil(dim);
    if saranpod_ui::mode::clear() {
        if let Some(p) = &app.wall {
            return g.backdrop_layer(p, dim); // softened, not dimmed
        }
    }
    let _keep = saranpod_ui::mode::as_is();
    g.rect(0.0, 0.0, W as f32, H as f32, dim);
}

/// A row's cover id, if it has one.
fn row_cover(r: Option<&Row>) -> String {
    match r {
        Some(Row::E(e)) => e.cover.clone(),
        _ => String::new(),
    }
}

/// The lists, as on the iPod: one menu at a time on the left, the chosen item's cover filling
/// the right half. Albums and playlists open as an album page instead.
fn draw_list(g: &mut Gfx, app: &mut App) {
    use saranpod_ui::widgets::RAIL_EDGE;
    if app.stack.last().unwrap().collection {
        return draw_album(g, app);
    }
    list_backdrop(g, app, 0xa0000000);
    let depth = app.stack.len();
    let (title, sel, n, cover_id) = {
        let p = app.stack.last().unwrap();
        (p.title.clone(), p.st.sel, p.rows.len(), row_cover(p.rows.get(p.st.sel)))
    };
    // the right half: the chosen item's cover, else what is playing, fading into the list
    let ax = 446.0;
    let big = if cover_id.is_empty() { app.art.clone() } else { app.cover(&cover_id, 600) };
    if let Some(img) = big {
        g.image(&img, ax, 0.0, W as f32 - ax, H as f32, 0.0, 1.0);
        for i in 0..60 {
            let t = i as f32 / 60.0;
            let a = ((1.0 - t).powf(1.6) * 255.0) as u32;
            g.rect(ax + i as f32 * 3.0, 0.0, 3.0, H as f32, (a << 24) | 0x0a0a0c);
        }
        g.rect(ax, 0.0, W as f32 - ax, H as f32, 0x30000000);
    }
    wd::status(g, &app.sys, 44.0, W as f32 - 44.0);
    if depth > 1 {
        g.arrow(52.0, 110.0, 22.0, 0xa6ffffff, "left");
    }
    let tx = if depth > 1 { 74.0 } else { 44.0 };
    let t = g.fit(F::Bold, size::TITLE2, &title, ax - tx - 10.0);
    g.text(F::Bold, size::TITLE2, &t, tx, 126.0, color::WHITE, Align::Left);
    // status of the library under the title
    let line = if api::no_server() {
        Some("Songs on this Brick")
    } else if !app.sys.wifi() {
        Some("No Wi-Fi · songs on this Brick")
    } else if api::offline() {
        Some("Server not answering · songs on this Brick")
    } else {
        None
    };
    let y0 = if let Some(l) = line {
        g.text(F::Med, size::CAPTION, l, 44.0, 162.0, 0xa6ffffff, Align::Left);
        178.0
    } else {
        156.0
    };
    let rh = 86.0;
    let fit = ((H as f32 - y0 - 10.0) / rh) as usize;
    if n == 0 {
        let p = app.stack.last().unwrap();
        let msg = p.error.clone().unwrap_or_else(|| if p.loading { "Loading…".into() } else { "Nothing here".into() });
        g.text(F::Semi, size::BODY, &msg, 56.0, y0 + 60.0, 0xa6ffffff, Align::Left);
    }
    let first = sel.saturating_sub(fit.saturating_sub(2)).min(n.saturating_sub(fit));
    let current = app.state.song.as_ref().map(|s| s.id.clone()).unwrap_or_default();
    for (k, i) in (first..n).take(fit + 1).enumerate() {
        let y = y0 + k as f32 * rh;
        let (label, sub, more, playing, marks) = match &app.stack.last().unwrap().rows[i] {
            Row::Menu(t, a, _) => (t.to_string(), String::new(), *a != "shuffle", false, (false, false)),
            Row::Play => ("Play".to_string(), String::new(), false, false, (false, false)),
            Row::Shuffle => ("Shuffle".to_string(), String::new(), false, false, (false, false)),
            Row::Download => ("Download".to_string(), String::new(), false, false, (false, false)),
            Row::E(e) => {
                let song = matches!(e.kind, Kind::Song(_));
                let playing = matches!(&e.kind, Kind::Song(s) if s.id == current);
                let marks = match &e.kind {
                    Kind::Song(s) => (s.starred, app.is_dl(s)),
                    _ => (false, false),
                };
                (e.title.clone(), if song { e.sub.clone() } else { String::new() }, !song, playing, marks)
            }
        };
        let plays = match &app.stack.last().unwrap().rows[i] {
            Row::E(Entry { kind: Kind::Song(s), .. }) => s.plays,
            _ => 0,
        };
        if i == sel && !app.top {
            g.glass(26.0, y, ax - 26.0, rh - 8.0, (rh - 8.0) / 2.0);
        }
        let took = if more { 60.0 } else { wd::song_marks(g, marks.0, marks.1, plays, ax - 30.0, y + 39.0) + 46.0 };
        let w = ax - 56.0 - took;
        if sub.is_empty() {
            let l = g.fit(F::Semi, size::TITLE3, &label, w);
            g.text(F::Semi, size::TITLE3, &l, 56.0, y + 51.0, if playing { saranpod_ui::theme::accent() } else { color::WHITE }, Align::Left);
        } else {
            let l = g.fit(F::Semi, size::BODY, &label, w);
            g.text(F::Semi, size::BODY, &l, 56.0, y + 38.0, if playing { saranpod_ui::theme::accent() } else { color::WHITE }, Align::Left);
            let s2 = g.fit(F::Med, size::CAPTION, &sub, w);
            g.text(F::Med, size::CAPTION, &s2, 56.0, y + 66.0, 0xa6ffffff, Align::Left);
        }
        if more {
            g.arrow(ax - 34.0, y + 39.0, 18.0, 0x73ffffff, "right");
        }
    }
    let _ = RAIL_EDGE;
    music_rail(g, app);
    if !app.sys.wifi() && !api::no_server() {
        wd::no_wifi(g, "No Wi-Fi · only songs on this Brick play");
    }
}

/// Download under Play: it fills as the songs come in (A stops it), and says so once they are here.
fn download_button(g: &mut Gfx, app: &App, (x, y, w, h): (f32, f32, f32, f32), on: bool) {
    let p = app.stack.last().unwrap();
    let songs = p.songs();
    let here = songs.iter().filter(|s| app.is_dl(s)).count();
    let busy = app.dl_busy.as_ref().filter(|d| d.title == p.title);
    let r = h / 2.0;
    if on {
        saranpod_ui::design::focus(g, x, y, w, h, r);
    }
    g.pill(x, y, w, h, r, color::FILL);
    let (glyph, label) = match busy {
        Some(d) => {
            let f = if d.of > 0 { d.at as f32 / d.of as f32 } else { 0.0 };
            let (lx, lw) = (x + 36.0, w - 72.0);
            g.pill(lx, y + h - 14.0, lw, 5.0, 2.5, color::TEXT3);
            if f > 0.0 {
                g.pill(lx, y + h - 14.0, (lw * f).max(5.0), 5.0, 2.5, saranpod_ui::theme::accent());
            }
            ("", if d.of > 0 { format!("{} of {}", d.at + 1, d.of) } else { "Starting…".to_string() })
        }
        None if here == songs.len() => ("check", "Downloaded".to_string()),
        None => ("down", if here > 0 { "Get the rest" } else { "Download" }.to_string()),
    };
    let tw = g.fonts.width(F::Semi, size::BODY, &label);
    let (gx, cy) = (x + (w - tw - 36.0) / 2.0 + 10.0, y + r - if busy.is_some() { 6.0 } else { 0.0 });
    match glyph {
        "" => g.pill(gx - 9.0, cy - 9.0, 18.0, 18.0, 4.0, color::WHITE), // stop
        "down" => g.arrow(gx, cy, 24.0, color::WHITE, "down"),
        gl => g.glyph(gl, gx, cy, 24.0, color::WHITE),
    }
    g.text(F::Semi, size::BODY, &label, gx + 26.0, cy + 10.0, color::WHITE, Align::Left);
}

/// An album or playlist, as in Music on iOS 27: the big cover and its name on the left, the
/// songs beside it, Play and Shuffle above them.
fn draw_album(g: &mut Gfx, app: &mut App) {
    use saranpod_ui::widgets::RAIL_EDGE;
    let (title, cover_id, sel, n, count) = {
        let p = app.stack.last().unwrap();
        (p.title.clone(), p.cover.clone(), p.st.sel, p.rows.len(), p.songs().len())
    };
    // an album (not a playlist): its songs are on it, so it can have a moving cover
    let album_of = app.stack.last().unwrap().songs().first().filter(|sg| sg.album == title).map(|sg| (sg.artist.clone(), sg.album.clone()));
    let cover = app.cover(&cover_id, 600);
    // the room takes the cover's colours
    match &cover {
        Some(c) => {
            // blurred once per album, then kept (blurring every frame cost a lot)
            if app.album_bg.as_ref().is_none_or(|b| b.0 != cover_id) {
                let mut bg = (**c).clone();
                saranpod_ui::gfx::blur(&mut bg, 30);
                app.album_bg = Some((cover_id.clone(), std::sync::Arc::new(bg)));
            }
            let bg = app.album_bg.as_ref().unwrap().1.clone();
            g.image(&bg, 0.0, 0.0, W as f32, H as f32, 0.0, 1.0);
            g.rect(0.0, 0.0, W as f32, H as f32, 0x8c000000);
        }
        None => list_backdrop(g, app, 0x9a000000),
    }
    wd::status(g, &app.sys, 44.0, W as f32 - 44.0);
    let s = 260.0;
    g.shadow(44.0, 96.0, s, s, 22.0, 1.0);
    let moving = album_of.as_ref().is_some_and(|(ar, al)| saranpod_ui::motion::draw(g, ar, al, 44.0, 96.0, s, 22.0));
    match &cover {
        _ if moving => {}
        Some(c) => g.image(c, 44.0, 96.0, s, s, 22.0, 1.0),
        None => {
            g.pill(44.0, 96.0, s, s, 22.0, color::FILL2);
            g.glyph(if title == "Favourites" { "heart" } else { "album" }, 44.0 + s / 2.0, 96.0 + s / 2.0, 110.0, 0x80ffffff);
        }
    }
    let t = g.fit(F::Bold, size::HEADLINE, &title, s + 40.0);
    g.text(F::Bold, size::HEADLINE, &t, 44.0, 400.0, color::WHITE, Align::Left);
    let back = if app.stack.len() > 1 { app.stack[app.stack.len() - 2].title.clone() } else { String::new() };
    let b = g.fit(F::Semi, size::CAPTION, &back, s + 40.0);
    g.text(F::Semi, size::CAPTION, &b, 44.0, 438.0, saranpod_ui::theme::accent(), Align::Left);
    // how many songs, and how often you played them in all
    let total: u32 = app.stack.last().unwrap().songs().iter().map(|s| s.plays).sum();
    let mut line = format!("{count} song{}", if count == 1 { "" } else { "s" });
    if total > 0 {
        line = format!("{line} · {}", wd::plays_text(total));
    }
    let line = g.fit(F::Med, size::CAPTION, &line, s + 40.0);
    g.text(F::Med, size::CAPTION, &line, 44.0, 472.0, 0xa6ffffff, Align::Left);

    let lx = 360.0;
    let right = RAIL_EDGE;
    let has_pair = matches!(app.stack.last().unwrap().rows.first(), Some(Row::Play));
    let y = 96.0;
    if has_pair {
        // under the cover: a white Play pill and a round Shuffle, as on iPhone Duo
        let (py, ph) = (500.0, 68.0);
        let pw = s - ph - 14.0;
        let on0 = sel == 0 && !app.top;
        if on0 {
            g.shadow(44.0, py, pw, ph, ph / 2.0, 1.0);
        }
        g.pill(44.0, py, pw, ph, ph / 2.0, if on0 { color::WHITE } else { 0xe6ffffff });
        g.play(44.0 + pw / 2.0 - 40.0, py + ph / 2.0, 22.0, 0xff111114);
        g.text(F::Bold, size::BODY, "Play", 44.0 + pw / 2.0 - 16.0, py + 44.0, 0xff111114, Align::Left);
        let (scx, scy) = (44.0 + s - ph / 2.0, py + ph / 2.0);
        if sel == 1 && !app.top {
            g.circle(scx, scy, ph / 2.0 + 4.0, color::WHITE);
            g.glyph("shuffle", scx, scy, 28.0, 0xff111114);
        } else {
            g.circle(scx, scy, ph / 2.0, color::FILL);
            g.glyph("shuffle", scx, scy, 28.0, color::WHITE);
        }
        saranpod_ui::design::key_chip(g, scx + 14.0, scy + 18.0, 26.0, "X");
    }
    let first_song = app.stack.last().unwrap().rows.iter().take_while(|r| !matches!(r, Row::E(_))).count();
    if first_song == 3 {
        download_button(g, app, (44.0, 584.0, s, 68.0), sel == 2 && !app.top);
    }
    let rh = 84.0;
    let fit = ((H as f32 - y - 10.0) / rh) as usize;
    let s_sel = sel.saturating_sub(first_song);
    let first = if sel < first_song { 0 } else { s_sel.saturating_sub(fit.saturating_sub(2)) };
    let current = app.state.song.as_ref().map(|s| s.id.clone()).unwrap_or_default();
    if n <= first_song {
        let p = app.stack.last().unwrap();
        let msg = p.error.clone().unwrap_or_else(|| if p.loading { "Loading…".into() } else { "Nothing here".into() });
        g.text(F::Semi, size::BODY, &msg, lx + 20.0, y + 50.0, 0xa6ffffff, Align::Left);
    }
    for (k, i) in (first_song + first..n).take(fit + 1).enumerate() {
        let ry = y + k as f32 * rh;
        let Row::E(e) = &app.stack.last().unwrap().rows[i] else { continue };
        let (t, sub) = (e.title.clone(), e.sub.clone());
        let playing = matches!(&e.kind, Kind::Song(s) if s.id == current);
        let marks = match &e.kind {
            Kind::Song(s) => (s.starred, app.is_dl(s)),
            _ => (false, false),
        };
        if i == sel && !app.top {
            g.glass(lx - 8.0, ry, right - lx + 16.0, rh - 6.0, (rh - 6.0) / 2.0);
        } else if k > 0 {
            g.rect(lx + 52.0, ry - 3.0, right - lx - 60.0, 1.5, 0x22ffffff);
        }
        let num = format!("{}", i - first_song + 1);
        g.text(F::Med, size::CAPTION, &num, lx + 22.0, ry + 49.0, if playing { saranpod_ui::theme::accent() } else { 0x73ffffff }, Align::Center);
        let plays = if let Kind::Song(s) = &e.kind { s.plays } else { 0 };
        let took = wd::song_marks(g, marks.0, marks.1, plays, right - 10.0, ry + 39.0);
        let tw = right - lx - 70.0 - took;
        let tt = g.fit(F::Semi, size::BODY, &t, tw);
        g.text(F::Semi, size::BODY, &tt, lx + 56.0, ry + if sub.is_empty() { 50.0 } else { 38.0 }, if playing { saranpod_ui::theme::accent() } else { color::WHITE }, Align::Left);
        if !sub.is_empty() {
            let ss = g.fit(F::Med, size::CAPTION, &sub, tw);
            g.text(F::Med, size::CAPTION, &ss, lx + 56.0, ry + 65.0, 0xa6ffffff, Align::Left);
        }
    }
    music_rail(g, app);
}

/// Test presses from /tmp/saranpod_cmd (the words the home screen understands), as if
/// from the buttons.
fn test_presses() -> Vec<Event> {
    use sdl2::joystick::HatState;
    let Ok(t) = std::fs::read_to_string("/tmp/saranpod_cmd") else { return vec![] };
    let _ = std::fs::remove_file("/tmp/saranpod_cmd");
    let b = |button_idx| Event::JoyButtonDown { timestamp: 0, which: 0, button_idx };
    let h = |state| Event::JoyHatMotion { timestamp: 0, which: 0, hat_idx: 0, state };
    t.split_whitespace()
        .filter_map(|w| match w {
            "a" => Some(b(B_A)),
            "b" => Some(b(B_B)),
            "x" => Some(b(B_X)),
            "y" => Some(b(B_Y)),
            "l1" => Some(b(B_L1)),
            "r1" => Some(b(B_R1)),
            "select" => Some(b(B_SELECT)),
            "start" => Some(b(B_START)),
            "menu" => Some(b(B_MENU)),
            "up" => Some(h(HatState::Up)),
            "down" => Some(h(HatState::Down)),
            "left" => Some(h(HatState::Left)),
            "right" => Some(h(HatState::Right)),
            _ => None,
        })
        .flat_map(|e| match e {
            // a d-pad press is a press then a release
            Event::JoyHatMotion { .. } => vec![e, h(HatState::Centered)],
            e => vec![e],
        })
        .collect()
}

/// Album Flow: the albums as covers in 3D on a black stage, the chosen one facing you.
fn draw_flow(g: &mut Gfx, app: &mut App) {
    let accent = app.theme.accent;
    g.rect(0.0, 0.0, W as f32, H as f32, color::BLACK);
    // the glide: eases towards the chosen album, fast when it's far
    let (sel, n) = {
        let p = app.stack.last_mut().unwrap();
        let t = p.st.sel as f32;
        let d = t - p.pos;
        p.pos = if d.abs() < 0.002 { t } else { p.pos + d * 0.28 };
        (p.st.sel, p.rows.len())
    };
    let pos = app.stack.last().unwrap().pos;
    let t = Instant::now();
    let order = flow::order(pos, n);
    // ask for any covers not here yet (without copying the ones that are)
    let keys: Vec<String> = order
        .iter()
        .map(|&(i, _)| match &app.stack.last().unwrap().rows[i] {
            Row::E(e) if !e.cover.is_empty() => {
                let key = format!("{}@300", e.cover);
                if !app.covers.contains_key(&key) && app.asked.insert(key.clone()) {
                    let _ = app.cover_tx.send((e.cover.clone(), 300));
                }
                key
            }
            _ => String::new(),
        })
        .collect();
    app.flow_keys = keys.iter().filter(|k| !k.is_empty()).cloned().collect();
    let mut shown = vec![false; W as usize];
    for (&(_, d), key) in order.iter().zip(&keys) {
        let dim = (d.abs() * 0.22).min(0.62);
        flow::cover(g, app.covers.get(key).unwrap_or(&app.blank), d, dim, &mut shown);
    }
    if std::path::Path::new("/tmp/saranpod-prof").exists() {
        log(&format!("flow covers {:.1} ms", t.elapsed().as_secs_f32() * 1000.0));
    }
    flow::floor(g, color::BLACK);
    wd::status(g, &app.sys, 48.0, W as f32 - 48.0);
    g.text(F::Bold, size::TITLE3, "Album Flow", 48.0, 112.0, color::WHITE, Align::Left);
    let p = app.stack.last().unwrap();
    if let Some(Row::E(e)) = p.rows.get(sel) {
        let (t, sub) = (e.title.clone(), e.sub.clone());
        g.text(F::Bold, size::BODY, &t, W as f32 / 2.0, 650.0, color::WHITE, Align::Center);
        g.text(F::Med, size::CAPTION, &sub, W as f32 / 2.0, 688.0, 0xff9a9aa0, Align::Center);
        let k = format!("{} of {n}", sel + 1);
        g.text(F::Med, size::CAPTION, &k, W as f32 - 48.0, 112.0, color::GRAY, Align::Right);
    } else {
        let msg = p.error.clone().unwrap_or_else(|| if p.loading { "Loading…".into() } else { "Nothing here".into() });
        g.text(F::Semi, size::BODY, &msg, W as f32 / 2.0, 384.0, 0xff9a9aa0, Align::Center);
    }
    // the bar along the bottom: where in the library you are
    if n > 1 {
        let (x0, w) = (W as f32 / 2.0 - 200.0, 400.0);
        g.pill(x0, 724.0, w, 4.0, 2.0, color::FILL);
        let f = pos / (n - 1) as f32;
        g.pill(x0 + f * (w - 40.0), 722.0, 40.0, 8.0, 4.0, accent | color::BLACK);
    }
    music_rail(g, app);
}

/// iOS 27 Music floating capsule player.
fn draw_mini(g: &mut Gfx, app: &mut App) {
    let Some(sg) = app.state.song.clone() else {
        wd::hints(g, &[("MENU", "Home")], &[("B", "Back"), ("A", "Open")]);
        return;
    };
    let (bw, bh) = (560.0f32, 72.0f32);
    let (x, y) = (W as f32 / 2.0 - bw / 2.0, H as f32 - 32.0 - bh + 8.0);
    g.glass(x, y, bw, bh, bh / 2.0);
    let (ax, ay, asz) = (x + 12.0, y + 10.0, bh - 20.0);
    match app.art.clone() {
        Some(img) => g.image(&img, ax, ay, asz, asz, 10.0, 1.0),
        None => g.pill(ax, ay, asz, asz, 10.0, color::FILL2),
    }
    let tx = ax + asz + 14.0;
    let tw = x + bw - 170.0 - tx;
    let t = g.fit(F::Semi, size::CAPTION, &sg.title, tw);
    g.text(F::Semi, size::CAPTION, &t, tx, y + 32.0, color::WHITE, Align::Left);
    let a = g.fit(F::Med, size::CAPTION, &sg.artist, tw);
    g.text(F::Med, size::CAPTION, &a, tx, y + 56.0, color::TEXT2, Align::Left);
    let cy = y + bh / 2.0;
    g.skip(x + bw - 146.0, cy, 26.0, color::WHITE, false);
    if app.state.playing {
        g.pause(x + bw - 92.0, cy, 30.0, color::WHITE);
    } else {
        g.play(x + bw - 88.0, cy, 30.0, color::WHITE);
    }
    g.skip(x + bw - 40.0, cy, 26.0, color::WHITE, true);
}

/// Now Playing, in the style chosen in SaranPod (Select cycles it).
fn draw_now(g: &mut Gfx, app: &mut App) {
    let st = app.state.clone();
    let q = app.srv.quality();
    // what actually streams: the same rule as Server::stream_url
    let (label, detail) = st
        .song
        .as_ref()
        .map(|sg| {
            let native = matches!(sg.suffix.as_str(), "mp3" | "flac" | "m4a" | "aac" | "alac" | "ogg" | "oga" | "wav" | "mp4");
            let mp3 = match q.as_str() {
                _ if sg.id.starts_with("file:") => None,
                "mp3_192" => Some("192"),
                "mp3_320" => Some("320"),
                _ if !native => Some("320"),
                _ => None,
            };
            saranpod_ui::nowplaying::quality(sg, mp3)
        })
        .unwrap_or_default();
    let badge = match &st.song {
        _ if st.error.is_some() => g.fit(F::Semi, size::CAPTION, st.error.as_deref().unwrap_or_default(), 300.0),
        _ if st.buffering => "Buffering…".into(),
        _ => label,
    };
    let np = saranpod_ui::nowplaying::Np { st: &st, art: app.art.as_deref(), bg: app.backdrop.as_ref(), accent: app.theme.accent, badge, detail };
    app.npui.draw(g, &app.sys, app.np_style, &np);
}

// ---------------------------------------------------------------- main

fn main() {
    // `saranpod-music --send '<json>'` (or the JSON on stdin): one request to the music
    // service, its answer printed. For scripts: `{"cmd":"toggle"}`, `{"cmd":"play","songs":[…]}`.
    if let Some(i) = std::env::args().position(|a| a == "--send") {
        let arg = std::env::args().nth(i + 1).unwrap_or_else(|| std::io::read_to_string(std::io::stdin()).unwrap_or_default());
        let Ok(req) = serde_json::from_str::<serde_json::Value>(arg.trim()) else {
            eprintln!("not JSON");
            std::process::exit(2);
        };
        if req["cmd"] == "play" || req["cmd"] == "announce" {
            service::ensure_running(); // something to play: start the player if it's off
        }
        match saranpod_ui::ipc::request_wait(&req, 3000) {
            Some(v) => println!("{v}"),
            None => std::process::exit(1),
        }
        return;
    }
    let srv_opt = Server::load();
    if std::env::args().any(|a| a == "--service") {
        // started by the app: short of memory, the app goes first, not the music
        let _ = std::fs::write("/proc/self/oom_score_adj", "0");
        match srv_opt {
            Some(srv) => service::run(srv),
            None => eprintln!("no navidrome.cfg"),
        }
        return;
    }
    saranpod_ui::init_log("SaranPod-Music");
    let Some(srv) = srv_opt else {
        log("no navidrome.cfg found");
        return;
    };
    service::ensure_running();
    let sys = saranpod_ui::sys::Sys::new();
    let theme = saranpod_ui::theme::Theme::load(false);
    // the clock follows Settings › Display › 12-hour time, like Home
    let tcfg = saranpod_ui::conf::text(saranpod_ui::conf::THEME);
    saranpod_ui::set_12h(tcfg.lines().any(|l| l.trim() == "clock12=1"));

    let sdl = sdl2::init().expect("sdl");
    let video = sdl.video().expect("video");
    let joy = sdl.joystick().expect("joystick");
    let _sticks: Vec<_> = (0..joy.num_joysticks().unwrap_or(0)).filter_map(|i| joy.open(i).ok()).collect();
    let win = video.window("SaranPod Music", W, H).fullscreen_desktop().build().expect("window");
    let mut canvas = win.into_canvas().accelerated().present_vsync().build().expect("canvas");
    let tc = canvas.texture_creator();
    let mut tex = tc.create_texture_streaming(PixelFormatEnum::ABGR8888, W, H).expect("texture");
    let font_dir = std::env::var("SARANPOD_FONTS").unwrap_or_else(|_| "res/fonts".into());
    let mut g = Gfx::new(gfx::Fonts::load(&font_dir));

    let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
    let (cover_tx, cover_rx) = channel::<(String, u32)>();
    let cover_rx = std::sync::Arc::new(std::sync::Mutex::new(cover_rx));
    for _ in 0..2 {
        let (srv, rx2, tx2) = (srv.clone(), cover_rx.clone(), tx.clone());
        std::thread::spawn(move || {
            loop {
                let job = rx2.lock().unwrap().recv();
                let Ok((id, size)) = job else { return };
                let px = srv.cover_bytes(&id, size).and_then(|b| gfx::decode(&b, size));
                if tx2.send(Msg::Cover(format!("{id}@{size}"), px)).is_err() {
                    return;
                }
            }
        });
    }

    let start_now = std::env::args().any(|a| a == "--now");
    // Home's Now Playing asked for the playing song's album ("<song id>\t<album>")
    let album = goto_album();
    let _ = std::fs::remove_file(NOW);
    saranpod_ui::park::ready();
    let mut app = App {
        srv,
        sys,
        theme,
        stack: vec![music_home()],
        now: start_now,
        covers: HashMap::new(),
        asked: HashSet::new(),
        cover_tx,
        tx,
        art: None,
        art_key: String::new(),
        backdrop: None,
        wall: saranpod_ui::widgets::app_wallpaper(),
        prefs: prefs(),
        art_ids: vec![],
        art_t: Instant::now(),
        last_input: Instant::now(),
        serial: 0,
        toast: None,
        state: State::default(),
        quit: false,
        led_pending: None,
        np_style: saranpod_ui::nowplaying::load().0,
        npui: saranpod_ui::nowplaying::NpUi::new(),
        blank: std::sync::Arc::new(flow::blank()),
        album_bg: None,
        flow_keys: HashSet::new(),
        dl: api::local::downloaded(),
        y_down: None,
        dl_busy: None,
        dl_stop: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        leave: false,
        top: false,
        tab: 0,
    };
    app.open_tab(app.prefs.start);
    warm(app.srv.clone());
    if let Some((id, album)) = album.as_deref().and_then(|g| g.trim_end().split_once('\t')) {
        app.go_album(id, album);
    }

    // tests and links: open an album page at start ("--album <id> <title> <cover>")
    if let Some(i) = std::env::args().position(|a| a == "--album") {
        let a: Vec<String> = std::env::args().skip(i + 1).take(3).collect();
        if a.len() == 3 {
            app.open(a[1].clone(), a[2].clone(), Load::Album(a[0].clone()), true);
        }
    }

    let mut events = sdl.event_pump().unwrap();
    let mut select_down: Option<Instant> = None;
    let mut screen_on = true;
    let mut held: Option<(i32, Instant, Instant)> = None;
    let mut pad: Option<saranpod_ui::lock::Pad> = None; // the lock screen
    let mut last_draw = Instant::now() - Duration::from_secs(10);
    let mut last_poll = Instant::now() - Duration::from_secs(10);
    let mut dirty = true;
    // Claude Code questions pop up here too
    let mut claude = saranpod_ui::claude::Watcher::start();
    let mut pass_start = std::time::Instant::now(); // when the last pass began handling
    let mut fast = true; // something was moving last time round
    'run: loop {
        let busy = pass_start.elapsed(); // that pass's handling and drawing, no waiting
        let mut moves: Vec<i32> = vec![];
        // 60 a second only while something moves; a press wakes it at once
        saranpod_ui::sys::input_wait(if !screen_on { 400 } else if fast || held.is_some() { 16 } else { 100 });
        // Select counts when it is let go: held, it is Control Centre (Home shows that)
        let evs: Vec<Event> = events.poll_iter().filter_map(|e| match e {
            Event::JoyButtonDown { button_idx: B_SELECT, .. } => {
                select_down = Some(Instant::now());
                None
            }
            Event::JoyButtonUp { button_idx: B_SELECT, timestamp, which } => {
                let tap = select_down.take().is_some_and(|t| t.elapsed() < saranpod_ui::bus::HOLD_SELECT);
                tap.then_some(Event::JoyButtonDown { button_idx: B_SELECT, timestamp, which })
            }
            e => Some(e),
        }).collect();
        let mut evs = saranpod_ui::fresh_input(evs, busy);
        evs.extend(test_presses());
        pass_start = std::time::Instant::now();
        // the lock screen, when the screen was off (Home has the same: ui/src/lock.rs)
        if saranpod_ui::lock::locked() != pad.is_some() {
            pad = if pad.is_none() { Some(saranpod_ui::lock::Pad::new(saranpod_ui::lock::Ask::Unlock)) } else { None };
            held = None;
            dirty = true;
        }
        match pad.as_mut().map(|p| p.tick()) {
            None | Some(Said::Nothing) => {}
            Some(Said::Right) => (pad, dirty) = (None, true),
            Some(_) => dirty = true,
        }
        for e in evs {
            dirty = true;
            app.last_input = Instant::now();
            if let Some(p) = pad.as_mut() {
                let k = match e {
                    Event::JoyButtonDown { button_idx, .. } => K::from_button(button_idx),
                    Event::JoyHatMotion { state: HatState::Up, .. } => Some(K::Up),
                    Event::JoyHatMotion { state: HatState::Down, .. } => Some(K::Down),
                    Event::JoyHatMotion { state: HatState::Left, .. } => Some(K::Left),
                    Event::JoyHatMotion { state: HatState::Right, .. } => Some(K::Right),
                    _ => None,
                };
                if let Some(k) = k.filter(|_| screen_on) {
                    p.press(k);
                }
                if !matches!(e, Event::Quit { .. } | Event::KeyDown { .. }) {
                    continue;
                }
            }
            // a face button: the dock comes back
            if let Event::JoyButtonDown { .. } = e {
                saranpod_ui::widgets::rail_show();
            }
            match e {
                Event::Quit { .. } => break 'run,
                Event::KeyDown { scancode: Some(Scancode::Power), repeat: false, .. } => {
                    screen_on = !screen_on;
                    app.sys.backlight(screen_on);
                }
                Event::JoyButtonDown { button_idx, .. } if screen_on && claude.as_mut().map(|w| w.button(button_idx)).unwrap_or(false) => {}
                Event::JoyHatMotion { .. } if screen_on && claude.as_ref().and_then(|w| w.alert()).is_some() => {}
                // the light buttons: both together on Now Playing switch its style; one alone
                // does what Settings › System gives it (on Now Playing after a short wait)
                Event::JoyButtonDown { button_idx, .. } if screen_on && (button_idx == B_LED1 || button_idx == B_LED2) => {
                    if !app.now {
                        app.led(button_idx);
                    } else {
                        match app.led_pending {
                            Some((o, t)) if o != button_idx && t.elapsed() < Duration::from_millis(LED_CHORD_MS) => {
                                app.led_pending = None;
                                let (np, w) = saranpod_ui::nowplaying::load();
                                app.np_style = (np + 1) % saranpod_ui::nowplaying::STYLES.len();
                                saranpod_ui::nowplaying::save(app.np_style, w);
                                let name = saranpod_ui::nowplaying::STYLES[app.np_style];
                                app.toast(&format!("Style: {name}"));
                            }
                            _ => app.led_pending = Some((button_idx, Instant::now())),
                        }
                    }
                }
                Event::JoyButtonDown { button_idx, .. } if screen_on && app.now => {
                    use saranpod_ui::nowplaying::Out;
                    let st = app.state.clone();
                    match app.npui.button(button_idx, &app.sys, &st) {
                        Out::Back => {
                            app.npui.reset();
                            app.now = false;
                        }
                        Out::Route => {
                            let (_, n) = app.sys.audio_out();
                            app.toast(&format!("Playing on {n} · volume {}", app.sys.volume()));
                        }
                        Out::NextStyle => {
                            let (np, w) = saranpod_ui::nowplaying::load();
                            app.np_style = (np + 1) % saranpod_ui::nowplaying::STYLES.len();
                            saranpod_ui::nowplaying::save(app.np_style, w);
                            let name = saranpod_ui::nowplaying::STYLES[app.np_style];
                            app.toast(&format!("Style: {name}"));
                        }
                        Out::Album => {
                            app.npui.reset();
                            app.now = false;
                            if let Some(sg) = st.song.clone() {
                                app.go_album(&sg.id, &sg.album);
                            }
                        }
                        Out::Used => {}
                    }
                }
                Event::JoyButtonDown { button_idx, .. } if screen_on => match button_idx {
                    B_A => {
                        if app.top {
                            app.show_now();
                        } else {
                            app.activate();
                        }
                    }
                    B_B => {
                        app.top = false;
                        if app.now {
                            app.now = false;
                        } else if app.stack.len() > 1 {
                            app.stack.pop();
                        } else {
                            app.leave = true; // back to the home screen; music keeps playing
                        }
                    }
                    B_START => {
                        ipc::send("toggle");
                    }
                    B_SELECT => {
                        if app.now {
                            // next Now Playing style (shared with the SaranPod theme)
                            let (np, w) = saranpod_ui::nowplaying::load();
                            app.np_style = (np + 1) % saranpod_ui::nowplaying::STYLES.len();
                            saranpod_ui::nowplaying::save(app.np_style, w);
                            let name = saranpod_ui::nowplaying::STYLES[app.np_style];
                            app.toast(&format!("Style: {name}"));
                        } else if app.state.song.is_some() {
                            app.show_now();
                        }
                    }
                    // the top level: L1/R1 change tab; deeper, they skip songs
                    B_L1 | B_R1 if app.stack.len() == 1 && !app.now => {
                        let n = look::TABS.len();
                        let t = if button_idx == B_L1 { (app.tab + n - 1) % n } else { (app.tab + 1) % n };
                        app.open_tab(t);
                    }
                    B_L1 => {
                        ipc::send("prev");
                    }
                    B_R1 => {
                        ipc::send("next");
                    }
                    B_Y => app.y_down = Some(Instant::now()),
                    B_X if !app.now => app.shuffle_here(),
                    B_X => {
                        ipc::send("shuffle_rest");
                        app.toast("Up Next shuffled");
                    }
                    B_MENU => app.leave = true,
                    _ => {}
                },
                Event::JoyButtonUp { button_idx: B_Y, .. } if app.y_down.take().is_some() => {
                    if app.top {
                        ipc::send("star"); // the playing song
                    } else {
                        app.love();
                    }
                }
                Event::JoyHatMotion { state, .. } if screen_on => {
                    use sdl2::joystick::HatState::*;
                    saranpod_ui::widgets::rail_moved_dir(match state { Up | LeftUp | RightUp => -1, Down | LeftDown | RightDown => 1, _ => 0 });
                    let dy = match state {
                        Up => -1,
                        Down => 1,
                        _ => 0,
                    };
                    let dx = match state {
                        Left => -1,
                        Right => 1,
                        _ => 0,
                    };
                    if app.now {
                        if dx != 0 || dy != 0 {
                            let st = app.state.clone();
                            app.npui.hat(dx, dy, &app.sys, &st);
                        }
                        held = None;
                    } else if app.top && dy >= 0 {
                        // back down to the page; ← → stay
                        app.top &= dy == 0;
                        held = None;
                    } else if dy < 0 && !app.top && app.state.song.is_some() && app.stack.last().is_some_and(|p| p.first_row()) {
                        app.top = true;
                        held = None;
                    } else if app.stack.last().is_some_and(|p| matches!(p.view, View::Grid | View::Shelf) && !p.flow) {
                        let p = app.stack.last_mut().unwrap();
                        let n = p.rows.len();
                        p.st.sel = if p.view == View::Grid { look::grid_move(p.st.sel, n, dx, dy) } else { look::shelf_move(p.st.sel, n, dx, dy) };
                        held = None;
                    } else if app.stack.last().is_some_and(|p| p.flow) {
                        held = if dx != 0 { Some((dx, Instant::now(), Instant::now())) } else { None };
                        if dx != 0 {
                            moves.push(dx);
                        }
                    } else {
                        app.top = false; // (Up again: round to the end of the list)
                        held = if dy != 0 { Some((dy, Instant::now(), Instant::now())) } else { None };
                        if dy != 0 {
                            moves.push(dy);
                        }
                        if dx != 0 {
                            let p = app.stack.last_mut().unwrap();
                            if dx > 0 && matches!(p.rows.get(p.st.sel), Some(Row::Download)) {
                                moves.push(1); // the songs are to its right
                            } else if !p.st.side(dx) {
                                moves.push(dx * ROWS as i32);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if app.y_down.is_some_and(|t| t.elapsed() > Duration::from_millis(700)) {
            app.y_down = None;
            app.download();
            dirty = true;
        }
        if let Some((dy, since, lastr)) = held {
            if since.elapsed() > Duration::from_millis(350) && lastr.elapsed() > Duration::from_millis(70) {
                moves.push(dy);
                held = Some((dy, since, Instant::now()));
                dirty = true;
            }
        }
        if let Some(p) = app.stack.last_mut() {
            let n = p.rows.len();
            for d in moves {
                if p.flow {
                    // no wrapping: the row of covers has two ends
                    p.st.sel = (p.st.sel as i64 + d.signum() as i64).clamp(0, n.saturating_sub(1) as i64) as usize;
                } else {
                    p.st.step(n, d);
                }
            }
        }

        while let Ok(m) = rx.try_recv() {
            dirty = true;
            match m {
                Msg::Loaded(serial, r) => {
                    if let Some(p) = app.stack.iter_mut().find(|p| p.serial == serial) {
                        p.loading = false;
                        match r {
                            Ok(es) => {
                                // Listen Now's albums give the album wall its covers
                                if p.view == View::Shelf && app.art_ids.is_empty() {
                                    {
                                    // spread over the list, so one artist doesn't fill the wall
                                    let covers: Vec<String> = es.iter().map(|e| e.cover.clone()).filter(|c| !c.is_empty()).collect();
                                    let step = (covers.len() / 40).max(1);
                                    app.art_ids = covers.into_iter().step_by(step).take(40).collect();
                                }
                                }
                                if p.title == "Songs" && !p.collection {
                                    // side by side at the top
                                    p.rows.push(Row::Menu("Shuffle all", "shuffle_recent", "shuffle"));
                                    p.rows.push(Row::Menu(api::SORT_NAMES[song_order() as usize], "sort", "recent"));
                                    p.st.pair = true;
                                }
                                if p.collection && es.iter().any(|e| matches!(e.kind, Kind::Song(_))) {
                                    p.rows.push(Row::Play);
                                    p.rows.push(Row::Shuffle);
                                    p.st.pair = true; // side by side, Down goes past both
                                    if es.iter().any(|e| matches!(&e.kind, Kind::Song(s) if !s.id.contains(':'))) {
                                        p.rows.push(Row::Download); // (not for songs that are on the Brick already, or radio)
                                    }
                                }
                                let mut es = es;
                                if p.tidy {
                                    look::tidy(&mut es);
                                }
                                p.rows.extend(es.into_iter().map(Row::E));
                            }
                            Err(e) => p.error = Some(e),
                        }
                    }
                }
                Msg::News(serial, mut es) => {
                    if let Some(p) = app.stack.iter_mut().find(|p| p.serial == serial) {
                        if p.tidy {
                            look::tidy(&mut es);
                        }
                        // the same rows above, the new list, and focus on what it was on
                        let on = match p.rows.get(p.st.sel) {
                            Some(Row::E(e)) => Some(e.id.clone()),
                            _ => None,
                        };
                        let old = p.st.sel;
                        p.rows.retain(|r| !matches!(r, Row::E(_)));
                        p.rows.extend(es.into_iter().map(Row::E));
                        if let Some(id) = on {
                            let same = |r: &Row| matches!(r, Row::E(e) if e.id == id);
                            // (a playlist can hold a song twice: the nearest one)
                            p.st.sel = (0..p.rows.len()).filter(|&i| same(&p.rows[i])).min_by_key(|i| i.abs_diff(old)).unwrap_or(old.min(p.rows.len().saturating_sub(1)));
                        }
                    }
                }
                Msg::Cover(key, px) => {
                    if let Some(px) = px {
                        app.covers.insert(key, std::sync::Arc::new(px));
                    }
                    if app.covers.len() > 400 {
                        // big covers stay, and so do the ones Album Flow is showing
                        let keep = &app.flow_keys;
                        app.covers.retain(|k, _| k.ends_with("@600") || keep.contains(k));
                        app.asked.retain(|k| k.ends_with("@600") || keep.contains(k));
                    }
                }
                Msg::DlAt(at, of) => {
                    if let Some(d) = app.dl_busy.as_mut() {
                        (d.at, d.of) = (at, of);
                    }
                    app.dl = api::local::downloaded(); // each song gets its mark as it lands
                }
                Msg::Dl(t) => {
                    app.toast(&t);
                    app.dl_busy = None;
                    app.dl = api::local::downloaded();
                }
                Msg::Hero(serial, h) => {
                    if let Some(p) = app.stack.iter_mut().find(|p| p.serial == serial) {
                        p.hero = h;
                    }
                }
                Msg::PlayAlbum(r, shuffle) => match r {
                    Ok(es) => {
                        let mut songs: Vec<Song> = es.into_iter().filter_map(|e| if let Kind::Song(s) = e.kind { Some(s) } else { None }).collect();
                        if shuffle {
                            saranpod_ui::shuffle(&mut songs);
                        }
                        if !songs.is_empty() {
                            app.play(songs, 0);
                        }
                    }
                    Err(e) => app.toast(&e),
                },
                Msg::PlayNow(r) => match r {
                    Ok(es) => {
                        let songs: Vec<Song> = es.into_iter().filter_map(|e| if let Kind::Song(s) = e.kind { Some(s) } else { None }).collect();
                        if !songs.is_empty() {
                            app.play(songs, 0);
                        }
                    }
                    Err(e) => app.toast(&e),
                },
            }
        }
        // a light button on Now Playing whose partner never came: it does its own job
        if app.led_pending.is_some_and(|(_, t)| t.elapsed() >= Duration::from_millis(LED_CHORD_MS)) {
            if let Some((b, _)) = app.led_pending.take() {
                app.led(b);
                dirty = true;
            }
        }
        // (an alarm rings: make way for Home, which shows it)
        if app.quit || app.leave || saranpod_ui::alarm::ringing().is_some() {
            use saranpod_ui::park::{hide, Back};
            (app.quit, app.leave, app.y_down, app.led_pending, held) = (false, false, None, None, None);
            if hide(g.px.data(), W, H) != Back::Shown {
                break;
            }
            for _ in events.poll_iter() {} // presses made in the meantime were for Home
            app.now = std::fs::remove_file(NOW).is_ok() || app.now;
            if let Some((id, album)) = goto_album().as_deref().and_then(|g| g.trim_end().split_once('\t')) {
                (app.now, app.top) = (false, false);
                app.go_album(id, album);
            }
            app.toast = None;
            app.returned();
            app.last_input = Instant::now();
            last_poll = Instant::now() - Duration::from_secs(10);
            dirty = true;
        }

        // poll the music service
        if last_poll.elapsed() > Duration::from_millis(250) {
            last_poll = Instant::now();
            let ns = ipc::state().unwrap_or_default();
            if ns.serial != app.state.serial || ns.playing != app.state.playing || ns.song != app.state.song {
                dirty = true;
            }
            app.state = ns;
        }
        if let Some(sg) = app.state.song.clone() {
            if !sg.cover.is_empty() && app.art_key != sg.cover {
                if let Some(px) = app.cover(&sg.cover, 600) {
                    app.backdrop = {
                        let _keep = saranpod_ui::mode::as_is(); // Now Playing is dark in both modes
                        Some(gfx::backdrop(&px))
                    };
                    app.art = Some(px);
                    app.art_key = sg.cover.clone();
                    dirty = true;
                }
            }
        }

        if let Some(w) = claude.as_mut() {
            if w.poll() {
                dirty = true;
            }
            if std::mem::take(&mut w.wake) && !screen_on {
                screen_on = true;
                app.sys.backlight(true);
            }
        }
        if !screen_on {
            saranpod_ui::lock::away();
            continue;
        }
        saranpod_ui::lock::back();
        let animating = !app.now && app.stack.last().map(|p| if p.flow { (p.pos - p.st.sel as f32).abs() > 0.002 } else { p.st.animating(p.rows.len()) }).unwrap_or(false);
        let toast_live = (app.now && app.npui.busy()) || app.toast.as_ref().map(|t| t.1.elapsed() < Duration::from_millis(1800)).unwrap_or(false);
        if !toast_live {
            app.toast = None;
        }
        let period = if app.state.song.is_some() { 500 } else if saranpod_ui::hud::on() { 1000 } else { 5000 };
        if Gfx::shot_pending() {
            dirty = true;
        }
        // a scrolling title: about 30 frames a second
        let marquee = (Gfx::marquee_live() || (look::wall_on(&app) && app.last_input.elapsed() < Duration::from_secs(WALL_IDLE))) && last_draw.elapsed() > Duration::from_millis(66);
        let full = dirty || animating || toast_live || marquee || saranpod_ui::widgets::rail_busy() || last_draw.elapsed() > Duration::from_millis(period);
        fast = dirty || animating || toast_live || Gfx::marquee_live() || saranpod_ui::widgets::rail_busy() || saranpod_ui::motion::due();
        // a moving album cover, and nothing else to draw: only the cover changes
        if !full && pad.is_none() && saranpod_ui::motion::due() {
            if let Some((x, y, w, h)) = saranpod_ui::motion::step(&mut g) {
                let (x0, y0) = (x.clamp(0, W as i32 - 1), y.clamp(0, H as i32 - 1));
                let (w, h) = (w.min(W - x0 as u32), h.min(H - y0 as u32));
                let off = (y0 as usize * W as usize + x0 as usize) * 4;
                tex.update(Some(sdl2::rect::Rect::new(x0, y0, w, h)), &g.px.data()[off..], (W * 4) as usize).ok();
                canvas.copy(&tex, None, None).ok();
                canvas.present();
            }
            continue;
        }
        if !full {
            continue;
        }
        Gfx::marquee_reset();
        dirty = false;
        last_draw = Instant::now();
        saranpod_ui::motion::begin_frame();
        if app.now {
            draw_now(&mut g, &mut app);
        } else if app.stack.last().is_some_and(|p| p.flow) {
            let t = Instant::now();
            draw_flow(&mut g, &mut app);
            // for tuning: touch /tmp/saranpod-prof to log how long a frame took
            if std::path::Path::new("/tmp/saranpod-prof").exists() {
                log(&format!("flow frame {:.1} ms", t.elapsed().as_secs_f32() * 1000.0));
            }
        } else {
            match app.stack.last().map(|p| (p.view, p.collection)) {
                Some((View::Shelf, _)) => look::draw_shelf(&mut g, &mut app),
                Some((View::Grid, _)) => look::draw_grid(&mut g, &mut app),
                Some((_, true)) => draw_list(&mut g, &mut app), // an album page
                _ => look::draw_rows(&mut g, &mut app),
            }
            look::np_button(&mut g, &app);
        }
        if let Some((s, _)) = app.toast.clone() {
            wd::toast(&mut g, &s);
        }
        if let Some(w) = claude.as_ref() {
            w.draw_alert(&mut g);
        }
        // over everything
        if let Some(p) = pad.as_ref() {
            p.draw(&mut g, app.wall.as_ref(), saranpod_ui::theme::accent(), &app.state);
        }
        saranpod_ui::hud::draw(&mut g);
        g.maybe_shot();
        saranpod_ui::motion::end_frame();
        saranpod_ui::filter::through(g.px.data(), |px| tex.update(None, px, (W * 4) as usize).ok());
        canvas.copy(&tex, None, None).ok();
        canvas.present();
        saranpod_ui::hud::frame(last_draw.elapsed().as_secs_f32() * 1000.0);
    }
    app.sys.backlight(true);
    log("SaranPod Music exit");
}
