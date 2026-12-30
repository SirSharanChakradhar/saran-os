//! The background music service: owns the player and the audio device, and answers
//! the Music app and the theme's widget over a Unix socket (saranpod_ui::ipc).
//! The audio device is closed while paused, so games and other apps can use sound.
use crate::api::Server;
use crate::player::{Cmd, Player, RATE, Sink};
use saranpod_ui::ipc::{SOCK, Song};
use saranpod_ui::log;

/// Paks left running in the background (written by saranpod-paks).
const BG: &str = "/tmp/saranpod-bg";
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

pub fn run(srv: Server) {
    saranpod_ui::init_log("SaranPod-Music-service");
    if saranpod_ui::ipc::running() {
        log("service already running");
        return;
    }
    let listener = match saranpod_ui::bus::listen(SOCK) {
        Ok(l) => l,
        Err(e) => return log(&format!("bind: {e}")),
    };
    // SDL would turn SIGTERM into a quit event this headless service never reads, so it
    // could not be stopped (updates, Settings › System restart): let signals act normally
    sdl2::hint::set("SDL_NO_SIGNAL_HANDLERS", "1");
    let sdl = sdl2::init().expect("sdl");
    let audio = sdl.audio().expect("audio");
    let player = Player::new(srv.clone());

    let (tx, rx) = channel::<(Value, Sender<Value>)>();
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut line = String::new();
                let mut rd = BufReader::new(&conn);
                if rd.read_line(&mut line).is_err() {
                    return;
                }
                let Ok(mut req) = serde_json::from_str::<Value>(&line) else { return };
                let app = saranpod_ui::bus::from_app(&conn);
                if app && !for_apps(&mut req) {
                    let _ = (&conn).write_all(b"{\"error\":\"not for apps\"}\n");
                    return;
                }
                let (rtx, rrx) = channel();
                if tx.send((req.clone(), rtx)).is_err() {
                    return;
                }
                // a search or a list of songs waits on the server
                let wait = if matches!(req["cmd"].as_str(), Some("search" | "songs" | "cast_scan" | "cast_to" | "air_pair_start" | "air_pair_finish")) { 12 } else { 2 };
                if let Ok(mut resp) = rrx.recv_timeout(Duration::from_secs(wait)) {
                    if app {
                        for k in ["song", "next"] {
                            if !resp[k]["id"].as_str().is_some_and(|i| i.starts_with("radio:")) {
                                resp[k] = Value::Null;
                            }
                        }
                        resp["art"] = json!("");
                        resp["route"] = json!("");
                    }
                    let mut w = &conn;
                    let _ = w.write_all(format!("{resp}\n").as_bytes());
                }
            });
        }
    });

    let mut dev: Option<sdl2::audio::AudioDevice<Sink>> = None;
    let art = std::sync::Arc::new(std::sync::Mutex::new(String::new())); // path of the current cover in /tmp
    let mut art_cover = String::new();
    let mut idle_since = Instant::now();
    let mut speak_until = Instant::now(); // keeps the device open a moment after a voice ends
    let (mut sink, mut sink_check) = (current_sink(), Instant::now());
    let mut private = private_sound(); // headphones were in use at the last look
    let (mut fails, mut retry_at) = (0u32, Instant::now()); // opening the speaker: failures in a row
    // casting: one worker thread talks to the TV; this loop keeps the queue and follows it
    let (cast_tx, cast_wrx) = channel::<crate::cast::Cmd>();
    let (cast_etx, cast_rx) = channel::<crate::cast::Evt>();
    std::thread::spawn(move || crate::cast::worker(cast_wrx, cast_etx));
    let found: std::sync::Arc<std::sync::Mutex<Vec<crate::cast::Renderer>>> = Default::default();
    let mut casting: Option<Casting> = None;
    // AirPlay: the player's own sound, sent live to a TV or speaker (the Brick stays the player)
    let air_found: std::sync::Arc<std::sync::Mutex<Vec<saran_airplay2::Device>>> = Default::default();
    let mut air: Option<(String, saran_airplay2::Stream)> = None;
    let mut air_pair: Option<(saran_airplay2::Device, saran_airplay2::Conn, Vec<u8>, Vec<u8>)> = None;
    log("service ready");
    loop {
        let mut quit = false;
        if let Ok((req, rtx)) = rx.recv_timeout(Duration::from_millis(100)) {
            let cmd = req["cmd"].as_str().unwrap_or("");
            match cmd {
                // ---- casting
                "cast_scan" => {
                    let (found, air_found) = (found.clone(), air_found.clone());
                    std::thread::spawn(move || {
                        let ap = std::thread::spawn(|| saran_airplay2::discover(Duration::from_millis(3000)));
                        let list = crate::cast::discover(Duration::from_millis(3500));
                        let aps = ap.join().unwrap_or_default();
                        // AirPlay first (the Brick sends the sound), then DLNA (the TV fetches it itself)
                        let mut v: Vec<Value> = aps.iter().map(|d| json!({"id": format!("air:{}", d.id), "name": d.name, "kind": "airplay", "paired": air_keys(&d.id).is_some()})).collect();
                        v.extend(list.iter().map(|r| json!({"id": r.id, "name": r.name, "kind": "dlna", "paired": true})));
                        *found.lock().unwrap() = list;
                        *air_found.lock().unwrap() = aps;
                        let _ = rtx.send(json!({"devices": v}));
                    });
                    continue;
                }
                "air_pair_start" => {
                    // the receiver shows a code; air_pair_finish takes it
                    let id = req["id"].as_str().unwrap_or("").trim_start_matches("air:").to_string();
                    let d = air_found.lock().unwrap().iter().find(|d| d.id == id).cloned();
                    let r = match d {
                        None => json!({"error": "not found"}),
                        Some(d) => match saran_airplay2::Conn::open(d.addr).and_then(|mut c| saran_airplay2::pair_start(&mut c).map(|(salt, pk)| (c, salt, pk))) {
                            Ok((c, salt, pk)) => {
                                air_pair = Some((d, c, salt, pk));
                                json!({"ok": true})
                            }
                            Err(e) => json!({"error": e}),
                        },
                    };
                    let _ = rtx.send(r);
                    continue;
                }
                "air_pair_finish" => {
                    let pin = req["pin"].as_str().unwrap_or("").to_string();
                    let r = match air_pair.take() {
                        None => json!({"error": "start again"}),
                        Some((d, mut c, salt, pk)) => match saran_airplay2::pair_finish(&mut c, &salt, &pk, &pin) {
                            Ok(k) => {
                                save_air_keys(&d.id, &k);
                                log(&format!("airplay: paired with {}", d.name));
                                json!({"ok": true})
                            }
                            Err(e) => json!({"error": e}),
                        },
                    };
                    let _ = rtx.send(r);
                    continue;
                }
                "cast_to" if req["id"].as_str().unwrap_or("").starts_with("air:") => {
                    let id = req["id"].as_str().unwrap_or("").trim_start_matches("air:").to_string();
                    let d = air_found.lock().unwrap().iter().find(|d| d.id == id).cloned();
                    if let Some((d, k)) = d.and_then(|d| air_keys(&d.id).map(|k| (d, k))) {
                        if let Some(c) = casting.take() {
                            let _ = cast_tx.send(crate::cast::Cmd::Stop);
                            player.send(Cmd::Seek(c.pos));
                        }
                        air = None;
                        let sh = player.sh.clone();
                        match saran_airplay2::Stream::start(d.addr, &k, "SaranPod", None, move |out: &mut [i16]| crate::player::fill(&sh, out)) {
                            Ok(st) => {
                                log(&format!("airplay: to {}", d.name));
                                let title = player.current().map(|s| s.title).unwrap_or_default();
                                saranpod_ui::notify::post("Music", "tv", &format!("Playing on {}", d.name), &title);
                                air = Some((d.name, st));
                            }
                            Err(e) => {
                                log(&format!("airplay: {e}"));
                                saranpod_ui::notify::post("Music", "tv", &format!("Couldn't reach {}", d.name), &e);
                            }
                        }
                    }
                }
                "cast_to" => {
                    let id = req["id"].as_str().unwrap_or("");
                    if let Some((name, _)) = air.take() {
                        if id.is_empty() || id == "brick" {
                            saranpod_ui::notify::post("Music", "speaker", "Back on this Brick", &format!("Stopped playing on {name}"));
                        }
                    }
                    let r = found.lock().unwrap().iter().find(|r| r.id == id).cloned();
                    match (r, player.current()) {
                        (Some(r), Some(song)) => {
                            if let Some(c) = casting.take() {
                                let _ = cast_tx.send(crate::cast::Cmd::Stop);
                                log(&format!("cast: leaving {}", c.name));
                            }
                            let (url, meta) = cast_media(&srv, &song);
                            let at = player.position();
                            let was_playing = player.playing();
                            player.sh.paused.store(true, Relaxed);
                            let _ = cast_tx.send(crate::cast::Cmd::Start(r.clone(), url, meta, at));
                            if !was_playing {
                                let _ = cast_tx.send(crate::cast::Cmd::Pause);
                            }
                            log(&format!("cast: to {}", r.name));
                            saranpod_ui::notify::post("Music", "tv", &format!("Playing on {}", r.name), &song.title);
                            casting = Some(Casting { name: r.name, song: song.id, paused: !was_playing, pos: at, dur: 0.0, seen_play: false, loaded: Instant::now(), fails: 0 });
                        }
                        (None, _) if id.is_empty() || id == "brick" => {
                            if let Some(c) = casting.take() {
                                let _ = cast_tx.send(crate::cast::Cmd::Stop);
                                player.send(Cmd::Seek(c.pos));
                                saranpod_ui::notify::post("Music", "speaker", "Back on this Brick", &format!("Stopped playing on {}", c.name));
                            }
                        }
                        _ => {}
                    }
                }
                "toggle" | "pause" | "resume" if casting.is_some() => {
                    let c = casting.as_mut().unwrap();
                    c.paused = match cmd {
                        "pause" => true,
                        "resume" => false,
                        _ => !c.paused,
                    };
                    let _ = cast_tx.send(if c.paused { crate::cast::Cmd::Pause } else { crate::cast::Cmd::Play });
                }
                "seek" | "seek_by" if casting.is_some() => {
                    let c = casting.as_mut().unwrap();
                    let t = if cmd == "seek" { req["t"].as_f64().unwrap_or(0.0) as f32 } else { c.pos + req["d"].as_f64().unwrap_or(0.0) as f32 };
                    c.pos = t.max(0.0);
                    let _ = cast_tx.send(crate::cast::Cmd::Seek(c.pos));
                    player.send(Cmd::Seek(c.pos));
                }
                "play" => {
                    let songs: Vec<Song> = req["songs"].as_array().map(|a| a.iter().map(Song::from_json).collect()).unwrap_or_default();
                    let i = req["index"].as_u64().unwrap_or(0) as usize;
                    if !songs.is_empty() {
                        player.sh.endless.store(false, std::sync::atomic::Ordering::Relaxed);
                        player.send(Cmd::Play(songs, i.min(usize::MAX)));
                    }
                }
                "shuffle" => {
                    // a mix of the whole library (headphone Play with nothing open); fetched on
                    // a thread, the server can be slow
                    let (srv, ptx) = (srv.clone(), player.sender());
                    player.sh.endless.store(true, std::sync::atomic::Ordering::Relaxed);
                    std::thread::spawn(move || {
                        let songs: Vec<Song> = srv.random(100).unwrap_or_default().into_iter().filter_map(|e| if let crate::api::Kind::Song(s) = e.kind { Some(s) } else { None }).collect();
                        if !songs.is_empty() {
                            let _ = ptx.send(Cmd::Play(songs, 0));
                        }
                    });
                }
                // Home mode: speak a WAV over whatever plays (the music dips, then comes back)
                "announce" => match crate::player::load_voice(req["file"].as_str().unwrap_or("")) {
                    Ok(v) => {
                        player.sh.voice.lock().unwrap().extend(v);
                        speak_until = Instant::now() + Duration::from_secs(2);
                    }
                    Err(e) => log(&format!("announce: {e}")),
                },
                "hush" => player.sh.voice.lock().unwrap().clear(), // (an alarm that was stopped)
                "toggle" => player.toggle(),
                "pause" => player.sh.paused.store(true, Relaxed),
                "resume" => player.sh.paused.store(false, Relaxed),
                "next" => player.send(Cmd::Next),
                "prev" => player.send(Cmd::Prev),
                "seek" => player.send(Cmd::Seek(req["t"].as_f64().unwrap_or(0.0) as f32)),
                "seek_by" => player.send(Cmd::Seek(player.position() + req["d"].as_f64().unwrap_or(0.0) as f32)),
                "shuffle_rest" => {
                    let mut st = player.sh.status.lock().unwrap();
                    let i = st.index + 1;
                    if i < st.queue.len() {
                        saranpod_ui::shuffle(&mut st.queue[i..]);
                    }
                }
                "star" => {
                    let mut st = player.sh.status.lock().unwrap();
                    let i = st.index;
                    if let Some(s) = st.queue.get_mut(i) {
                        s.starred = !s.starred;
                        let (srv, id, on) = (srv.clone(), s.id.clone(), s.starred);
                        std::thread::spawn(move || srv.star(&id, on));
                    }
                }
                "repeat" => {
                    let r = (player.sh.repeat.load(Relaxed) + 1) % 3;
                    player.sh.repeat.store(r, Relaxed);
                }
                "jump" => {
                    let i = req["index"].as_u64().unwrap_or(0) as usize;
                    let q = player.sh.status.lock().unwrap().queue.clone();
                    if i < q.len() {
                        player.send(Cmd::Play(q, i));
                    }
                }
                "lyrics" => {
                    // answered from a thread: the server can be slow
                    let id = req["id"].as_str().unwrap_or("").to_string();
                    let (artist, title) = (req["artist"].as_str().unwrap_or("").to_string(), req["title"].as_str().unwrap_or("").to_string());
                    let srv = srv.clone();
                    std::thread::spawn(move || {
                        let _ = rtx.send(srv.lyrics(&id, &artist, &title));
                    });
                    continue;
                }
                // Spotlight: on a thread of their own, so playing never waits on the server
                "search" => {
                    let (srv, q) = (srv.clone(), req["q"].as_str().unwrap_or("").to_string());
                    std::thread::spawn(move || {
                        let _ = rtx.send(srv.search_json(&q));
                    });
                    continue;
                }
                "songs" => {
                    let (srv, kind, id) = (srv.clone(), req["kind"].as_str().unwrap_or("album").to_string(), req["id"].as_str().unwrap_or("").to_string());
                    std::thread::spawn(move || {
                        let _ = rtx.send(srv.songs_json(&kind, &id));
                    });
                    continue;
                }
                "queue" => {
                    let st = player.sh.status.lock().unwrap();
                    let _ = rtx.send(json!({"index": st.index, "songs": st.queue.iter().map(|s| s.to_json()).collect::<Vec<_>>()}));
                    continue;
                }
                "quit" => quit = true,
                _ => {}
            }
            let mut v = status(&player);
            v["art"] = json!(art.lock().unwrap().clone());
            if let Some((name, _)) = &air {
                v["route"] = json!(name);
                v["route_kind"] = json!("airplay");
            }
            if let Some(c) = &casting {
                v["route"] = json!(c.name);
                v["route_kind"] = json!("dlna");
                v["playing"] = json!(!c.paused);
                v["position"] = json!(c.pos);
                if c.dur > 1.0 {
                    v["duration"] = json!(c.dur);
                }
            }
            let _ = rtx.send(v);
        }
        // casting: follow the TV, keep this Brick quiet, send it each new song
        while let Ok(e) = cast_rx.try_recv() {
            let Some(c) = casting.as_mut() else { continue };
            match e {
                crate::cast::Evt::Status(state, pos, dur) => {
                    c.fails = 0;
                    if state == "PLAYING" {
                        c.seen_play = true;
                        c.pos = pos;
                        c.dur = dur;
                    } else if state.starts_with("PAUSED") {
                        c.pos = pos;
                    }
                    // the song ended on the TV: on to the next one
                    if state == "STOPPED" && c.seen_play && !c.paused && c.loaded.elapsed() > Duration::from_secs(5) {
                        c.seen_play = false;
                        player.send(Cmd::Next);
                    }
                }
                crate::cast::Evt::Failed(err) => {
                    log(&format!("cast: {err}"));
                    c.fails += 1;
                    if c.fails >= 6 {
                        saranpod_ui::notify::post("Music", "tv", &format!("Lost {}", c.name), "Stopped casting");
                        casting = None;
                    }
                }
            }
        }
        if let Some(c) = casting.as_mut() {
            player.sh.paused.store(true, Relaxed);
            if let Some(song) = player.current() {
                if song.id != c.song && !song.id.is_empty() {
                    let (url, meta) = cast_media(&srv, &song);
                    let _ = cast_tx.send(crate::cast::Cmd::Load(url, meta));
                    c.song = song.id;
                    c.pos = 0.0;
                    c.dur = 0.0;
                    c.seen_play = false;
                    c.paused = false;
                    c.loaded = Instant::now();
                }
            }
        }
        // AirPlay: the receiver went away
        if air.as_ref().is_some_and(|(_, st)| !st.alive()) {
            let (name, _) = air.take().unwrap();
            player.sh.paused.store(true, Relaxed);
            log(&format!("airplay: lost {name}"));
            saranpod_ui::notify::post("Music", "tv", &format!("Lost {name}"), "Paused");
        }
        // current cover → /tmp (RAM) for the theme's music widget
        let cover = player.current().map(|s| s.cover).unwrap_or_default();
        if cover != art_cover {
            art_cover = cover.clone();
            let (srv, art) = (srv.clone(), art.clone());
            std::thread::spawn(move || {
                // (a radio logo's cover is its web address: keep the name to safe letters)
                let name: String = cover.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(120).collect();
                let path = format!("/tmp/saranpod-art-{name}.jpg");
                if !cover.is_empty() && !std::path::Path::new(&path).exists() {
                    if let Some(b) = srv.cover_bytes(&cover, 600) {
                        let _ = std::fs::write(&path, b);
                    }
                }
                let mut a = art.lock().unwrap();
                if *a != path && a.starts_with("/tmp/saranpod-art-") {
                    let _ = std::fs::remove_file(&*a);
                }
                *a = if std::path::Path::new(&path).exists() { path } else { String::new() };
            });
        }
        // the output changed (Bluetooth earbuds came or went, USB DAC): reopen the device on
        // the new one, or the sound keeps going to the old one
        if sink_check.elapsed() > Duration::from_secs(1) {
            sink_check = Instant::now();
            // headphones pulled out or gone: pause, as iPhone does, rather than carry on aloud
            let p = private_sound();
            if private && !p && player.playing() && casting.is_none() && air.is_none() {
                player.sh.paused.store(true, Relaxed);
                log("headphones gone: paused");
            }
            private = p;
            let s = current_sink();
            if s != sink {
                if dev.is_some() {
                    dev = None;
                    log(&format!("audio output changed ({sink} -> {s}): reopening"));
                }
                sink = s;
                (fails, retry_at) = (0, Instant::now()); // a new output: try it at once
            }
        }
        // audio device follows play/pause
        let speaking = !player.sh.voice.lock().unwrap().is_empty();
        if speaking {
            speak_until = Instant::now() + Duration::from_secs(1);
        }
        // (while casting the sound is on the TV: this Brick's speaker stays shut)
        // (on AirPlay the sound, voice too, goes to the receiver: same)
        let playing = air.is_none() && ((player.playing() && casting.is_none()) || speaking || Instant::now() < speak_until);
        if air.is_some() && player.playing() {
            idle_since = Instant::now();
        }
        if playing {
            idle_since = Instant::now();
            if dev.is_none() && Instant::now() >= retry_at {
                // like iPhone: starting Music stops a pak still playing in the background (UIPod, …)
                // (an announcement alone doesn't: it only speaks over them)
                if player.playing() && std::fs::read_dir(BG).map(|mut d| d.next().is_some()).unwrap_or(false) {
                    let _ = std::process::Command::new("/usr/saranpod/bin/saranpod-paks").arg("stop-background").status();
                }
                forget_sound_settings();
                match audio.open_playback(None, &sdl2::audio::AudioSpecDesired { freq: Some(RATE as i32), channels: Some(2), samples: Some(2048) }, |_| Sink(player.sh.clone())) {
                    Ok(d) => {
                        // the speaker's hard mute can be left latched at volume 0
                        let _ = std::fs::write("/sys/class/speaker/mute", "0");
                        d.resume();
                        dev = Some(d);
                        fails = 0;
                        log("audio open");
                    }
                    Err(e) => {
                        // wait longer each time, then stop: "playing" without sound would
                        // keep the Brick awake until the battery is flat
                        fails += 1;
                        retry_at = Instant::now() + Duration::from_millis(250 << fails.min(4));
                        log(&format!("audio open failed ({fails}): {e}"));
                        if fails >= 8 {
                            fails = 0;
                            player.sh.voice.lock().unwrap().clear();
                            player.sh.paused.store(true, Relaxed);
                            saranpod_ui::notify::post("Music", "speaker", "Can't reach the speaker", "Paused. Press Play to try again");
                        }
                    }
                }
            }
        } else if dev.is_some() {
            dev = None;
            log("audio closed (paused)");
        }
        // paused for 30 minutes: free the memory
        if casting.is_some() {
            idle_since = Instant::now();
        }
        if quit || (!playing && idle_since.elapsed() > Duration::from_secs(1800)) {
            break;
        }
    }
    drop(dev);
    let _ = std::fs::remove_file(SOCK);
    log("service stopped");
}

/// Where the keys from pairing with one AirPlay receiver live (this Brick only).
fn air_keys_file(id: &str) -> String {
    let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    saranpod_ui::conf::private(&format!("airplay-{id}.keys"))
}

fn air_keys(id: &str) -> Option<saran_airplay2::Keys> {
    saran_airplay2::Keys::from_text(&std::fs::read_to_string(air_keys_file(id)).ok()?)
}

fn save_air_keys(id: &str, k: &saran_airplay2::Keys) {
    let _ = saranpod_ui::conf::write_private(&air_keys_file(id), &k.to_text());
}

/// What a Store app may ask: play a web address (radio, a podcast) and work the play buttons.
/// The library, searches, files on the card, casting and voices are Saran's own.
fn for_apps(req: &mut Value) -> bool {
    match req["cmd"].as_str().unwrap_or("") {
        "status" | "toggle" | "pause" | "resume" | "next" | "prev" | "seek" | "seek_by" => true,
        "play" => {
            let Some(songs) = req["songs"].as_array_mut() else { return false };
            for s in songs.iter_mut() {
                let web = |v: &Value, p: &str| v.as_str().is_some_and(|u| u.starts_with(&format!("{p}http://")) || u.starts_with(&format!("{p}https://")));
                if !web(&s["id"], "radio:") {
                    return false;
                }
                if !web(&s["cover"], "") {
                    s["cover"] = json!("");
                }
            }
            true
        }
        _ => false,
    }
}

/// Forget the sound library's settings, so the next open reads them again. ALSA reads
/// ~/.asoundrc (which sysd rewrites when headphones come and go) only once per program:
/// without this, Music kept looking for headphones that had gone.
fn forget_sound_settings() {
    unsafe {
        let lib = libc::dlopen(c"libasound.so.2".as_ptr(), libc::RTLD_NOW);
        if !lib.is_null() {
            let f = libc::dlsym(lib, c"snd_config_update_free_global".as_ptr());
            if !f.is_null() {
                let f: extern "C" fn() -> libc::c_int = std::mem::transmute(f);
                f();
            }
            libc::dlclose(lib);
        }
    }
}

/// Sound is going to headphones or a speaker of the person's own: Bluetooth, USB or the jack.
fn private_sound() -> bool {
    let t = std::fs::read_to_string(saranpod_ui::conf::state(saranpod_ui::conf::HW_LIVE)).unwrap_or_default();
    current_sink() != "0" || t.lines().any(|l| l.trim() == "jack=1")
}

/// The audio output sysd picked (state/hw-live.cfg "sink=": device, Bluetooth, USB).
fn current_sink() -> String {
    std::fs::read_to_string(saranpod_ui::conf::state(saranpod_ui::conf::HW_LIVE)).unwrap_or_default().lines().find_map(|l| l.strip_prefix("sink=")).unwrap_or("0").trim().to_string()
}

struct Casting {
    name: String,
    song: String, // the song the TV has
    paused: bool,
    pos: f32,
    dur: f32,
    seen_play: bool, // the TV has played this song (so STOPPED means it ended)
    loaded: Instant,
    fails: u32,
}

/// The song's address and description for the TV.
fn cast_media(srv: &Server, song: &crate::api::Song) -> (String, String) {
    let url = match song.id.strip_prefix("file:") {
        Some(path) => crate::cast::share(path).unwrap_or_default(),
        None => srv.stream_url(song),
    };
    let mime = if crate::hls::is_hls(&url) { "application/x-mpegurl" } else if url.contains("format=mp3") || song.id.starts_with("radio:") { "audio/mpeg" } else { crate::cast::mime(&song.suffix) };
    let cover = if song.cover.starts_with("http") {
        song.cover.clone()
    } else if song.cover.is_empty() || song.cover.starts_with("file:") {
        String::new()
    } else {
        srv.url("getCoverArt", &format!("&id={}&size=600", crate::api::enc(&song.cover)))
    };
    let meta = crate::cast::didl(&song.title, &song.artist, &song.album, &url, mime, &cover);
    (url, meta)
}

fn status(p: &Player) -> Value {
    let st = p.sh.status.lock().unwrap();
    let song = st.queue.get(st.index).map(|s| s.to_json());
    let next = st.queue.get(st.index + 1).map(|s| s.to_json());
    json!({
        "song": song, "next": next, "index": st.index, "count": st.queue.len(),
        "playing": !p.sh.paused.load(Relaxed) && !st.queue.is_empty(),
        "position": p.sh.played.load(Relaxed) as f64 / RATE as f64,
        "duration": st.duration, "loaded": st.loaded, "buffering": st.buffering,
        "error": st.error, "serial": st.track_serial,
        "level": p.sh.vu.load(Relaxed) as f64 / 32768.0,
        "repeat": p.sh.repeat.load(Relaxed),
    })
}

/// Start the service in the background if it isn't running (used by the app and the theme).
pub fn ensure_running() {
    if saranpod_ui::ipc::running() {
        return;
    }
    if saranpod_ui::bus::jailed() {
        // an app's own user can't run the player: the media service starts it
        saranpod_ui::media::ensure_music();
        return;
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| "saranpod-music".into());
    use std::os::unix::process::CommandExt;
    let mut cmd = std::process::Command::new(exe);
    // own session: keeps playing after the app (or the theme) exits
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let _ = cmd
        .arg("--service")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    for _ in 0..40 {
        if saranpod_ui::ipc::running() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
