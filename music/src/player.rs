//! Playback: HTTP → RAM buffer → symphonia → 44.1 kHz stereo ring → SDL audio callback.
//! Tracks are buffered in memory only; nothing is written to the (slow) SD card.
use crate::api::{Server, Song};
use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

pub const RATE: u32 = 44100;

/// What the UI reads.
#[derive(Default, Clone)]
pub struct Status {
    pub queue: Vec<Song>,
    pub index: usize,
    pub buffering: bool,
    pub error: Option<String>,
    pub duration: f32,
    pub loaded: f32, // 0..1 of the track in RAM
    pub track_serial: u64,
}

pub struct Shared {
    pub ring: Mutex<VecDeque<i16>>,
    pub paused: AtomicBool,
    pub played: AtomicU64, // stereo frames played of the current track
    pub status: Mutex<Status>,
    pub vu: AtomicU64,     // recent peak level, for a little meter
    pub repeat: std::sync::atomic::AtomicU8, // 0 off, 1 all, 2 one
    pub voice: Mutex<VecDeque<i16>>, // an announcement (Home mode) spoken over the music, which dips
    /// Shuffle All: the queue never ends (more of the library is added near its end)
    pub endless: AtomicBool,
}

/// The position moves at most this far between two looks while playing; more is a jump.
const HEARD_STEP: f32 = 5.0;

/// How long a song must be heard to count as played (Music Settings, COUNT_NAMES), in seconds.
/// None: not counted.
fn counts_after(choice: usize, dur: f32) -> Option<f32> {
    if dur <= 0.0 {
        return None;
    }
    match choice {
        0 => Some(dur * 0.5),
        1 => Some((dur * 0.5).min(30.0)), // (a very short song: half of it)
        2 => Some(dur * 0.9),
        _ => None,
    }
}

#[cfg(test)]
mod count_tests {
    use super::counts_after;

    #[test]
    fn when_a_play_counts() {
        assert_eq!(counts_after(0, 200.0), Some(100.0));
        assert_eq!(counts_after(1, 200.0), Some(30.0));
        assert_eq!(counts_after(1, 40.0), Some(20.0));
        assert_eq!(counts_after(2, 200.0), Some(180.0));
        assert_eq!((counts_after(3, 200.0), counts_after(0, 0.0)), (None, None));
    }
}

/// A spoken announcement: a WAV file (16-bit PCM, as Piper writes it) as stereo samples at
/// the player's rate.
pub fn load_voice(path: &str) -> Result<Vec<i16>, String> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let (mut rate, mut ch, mut i) = (22050u32, 1usize, 12usize);
    let mut data: &[u8] = &[];
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let n = u32::from_le_bytes([b[i + 4], b[i + 5], b[i + 6], b[i + 7]]) as usize;
        let body = &b[i + 8..(i + 8 + n).min(b.len())];
        if id == b"fmt " && body.len() >= 16 {
            ch = u16::from_le_bytes([body[2], body[3]]).max(1) as usize;
            rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
        } else if id == b"data" {
            data = body;
        }
        i += 8 + n + (n & 1);
    }
    let mono: Vec<f32> = data.chunks_exact(2 * ch).map(|f| i16::from_le_bytes([f[0], f[1]]) as f32).collect();
    if mono.is_empty() || rate == 0 {
        return Err("no sound in it".into());
    }
    // to the player's rate, both ears
    let step = rate as f64 / RATE as f64;
    let n = (mono.len() as f64 / step) as usize;
    let mut out = Vec::with_capacity(n * 2);
    for k in 0..n {
        let p = k as f64 * step;
        let (j, f) = (p as usize, (p - p.floor()) as f32);
        let s = mono[j] + (mono.get(j + 1).copied().unwrap_or(mono[j]) - mono[j]) * f;
        out.push(s as i16);
        out.push(s as i16);
    }
    Ok(out)
}

pub enum Cmd {
    Play(Vec<Song>, usize),
    Next,
    Prev,
    Seek(f32),
}

pub struct Player {
    pub sh: Arc<Shared>,
    tx: Sender<Cmd>,
}

impl Player {
    pub fn new(srv: Server) -> Player {
        let sh = Arc::new(Shared {
            ring: Mutex::new(VecDeque::with_capacity(RATE as usize * 4)),
            paused: AtomicBool::new(false),
            played: AtomicU64::new(0),
            status: Mutex::new(Status::default()),
            vu: AtomicU64::new(0),
            repeat: std::sync::atomic::AtomicU8::new(0),
            endless: AtomicBool::new(false),
            voice: Mutex::new(VecDeque::new()),
        });
        let (tx, rx) = channel();
        let s2 = sh.clone();
        std::thread::Builder::new().name("player".into()).spawn(move || run(srv, s2, rx)).unwrap();
        Player { sh, tx }
    }
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
    /// For threads that send the player commands later.
    pub fn sender(&self) -> Sender<Cmd> {
        self.tx.clone()
    }
    pub fn toggle(&self) {
        let p = self.sh.paused.load(Relaxed);
        self.sh.paused.store(!p, Relaxed);
    }
    pub fn playing(&self) -> bool {
        !self.sh.paused.load(Relaxed) && !self.sh.status.lock().unwrap().queue.is_empty()
    }
    pub fn position(&self) -> f32 {
        self.sh.played.load(Relaxed) as f32 / RATE as f32
    }
    pub fn current(&self) -> Option<Song> {
        let s = self.sh.status.lock().unwrap();
        s.queue.get(s.index).cloned()
    }
}

/// SDL audio callback side.
pub struct Sink(pub Arc<Shared>);
impl sdl2::audio::AudioCallback for Sink {
    type Channel = i16;
    fn callback(&mut self, out: &mut [i16]) {
        fill(&self.0, out);
    }
}

/// The next stretch of sound (stereo, interleaved) for whatever plays it: this Brick's
/// speaker, or a TV over AirPlay.
pub fn fill(me: &Shared, out: &mut [i16]) {
    let mut voice = me.voice.lock().unwrap();
    if me.paused.load(Relaxed) {
        out.fill(0);
        let k = out.len().min(voice.len());
        for (o, s) in out.iter_mut().zip(voice.drain(..k)) {
            *o = s;
        }
        return;
    }
    let speaking = !voice.is_empty();
    let mut r = me.ring.lock().unwrap();
    let n = out.len().min(r.len());
    let mut peak = 0i32;
    for (o, s) in out.iter_mut().zip(r.drain(..n)) {
        *o = s;
        peak = peak.max((s as i32).abs());
    }
    out[n..].fill(0);
    drop(r);
    if speaking {
        // the music dips to a quarter while the voice speaks
        let k = out.len().min(voice.len());
        for (o, s) in out.iter_mut().zip(voice.drain(..k)) {
            *o = (*o as i32 / 4 + s as i32).clamp(-32768, 32767) as i16;
        }
    }
    me.played.fetch_add((n / 2) as u64, Relaxed);
    me.vu.store(peak as u64, Relaxed);
}

// ---- growing in-memory buffer, readable while the download continues

/// Bytes kept of an endless stream (radio): older ones are let go.
const LIVE_KEEP: usize = 4 << 20;

struct Buf {
    data: Mutex<(Vec<u8>, bool, bool, u64)>, // bytes, finished, cancelled, offset of bytes[0] (radio drops old ones)
    cv: Condvar,
    len: Option<u64>,
}

struct BufReader {
    b: Arc<Buf>,
    pos: u64,
}

impl Read for BufReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let mut g = self.b.data.lock().unwrap();
        loop {
            if g.2 {
                return Err(std::io::Error::other("cancelled"));
            }
            let base = g.3;
            self.pos = self.pos.max(base); // fell behind a radio stream's window: skip ahead
            let have = base + g.0.len() as u64;
            if self.pos < have {
                let at = (self.pos - base) as usize;
                let n = ((have - self.pos) as usize).min(out.len());
                out[..n].copy_from_slice(&g.0[at..at + n]);
                self.pos += n as u64;
                return Ok(n);
            }
            if g.1 {
                return Ok(0);
            }
            g = self.b.cv.wait_timeout(g, Duration::from_millis(200)).unwrap().0;
        }
    }
}

impl Seek for BufReader {
    fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
        let end = self.b.len.unwrap_or_else(|| { let g = self.b.data.lock().unwrap(); g.3 + g.0.len() as u64 }) as i64;
        let np = match p {
            SeekFrom::Start(x) => x as i64,
            SeekFrom::Current(d) => self.pos as i64 + d,
            SeekFrom::End(d) => end + d,
        };
        self.pos = np.max(0) as u64;
        Ok(self.pos)
    }
}

impl symphonia::core::io::MediaSource for BufReader {
    fn is_seekable(&self) -> bool {
        self.b.len.is_some()
    }
    fn byte_len(&self) -> Option<u64> {
        self.b.len
    }
}

fn download(srv: &Server, sg: &Song, sh: &Arc<Shared>) -> Result<Arc<Buf>, String> {
    let (mut rd, len, _ct) = srv.open(&srv.source_url(sg))?;
    let b = Arc::new(Buf { data: Mutex::new((Vec::with_capacity(len.unwrap_or(1 << 20).min(64 << 20) as usize), false, false, 0)), cv: Condvar::new(), len });
    let b2 = b.clone();
    let sh = sh.clone();
    std::thread::Builder::new()
        .name("download".into())
        .spawn(move || {
            let mut chunk = vec![0u8; 64 * 1024];
            loop {
                let n = match rd.read(&mut chunk) {
                    Ok(0) | Err(_) => 0,
                    Ok(n) => n,
                };
                let mut g = b2.data.lock().unwrap();
                if g.2 {
                    return;
                }
                if n == 0 {
                    g.1 = true;
                    b2.cv.notify_all();
                    sh.status.lock().unwrap().loaded = 1.0;
                    return;
                }
                g.0.extend_from_slice(&chunk[..n]);
                if b2.len.is_none() && g.0.len() > LIVE_KEEP + (1 << 20) {
                    // an endless stream: keep only the last few minutes
                    let drop = g.0.len() - LIVE_KEEP;
                    g.0.drain(..drop);
                    g.3 += drop as u64;
                }
                if let Some(l) = b2.len {
                    sh.status.lock().unwrap().loaded = g.0.len() as f32 / l as f32;
                }
                b2.cv.notify_all();
            }
        })
        .unwrap();
    Ok(b)
}

enum Flow {
    Ended,
    Jump(usize),
    NewQueue(Vec<Song>, usize),
    Quit,
}

fn run(srv: Server, sh: Arc<Shared>, rx: Receiver<Cmd>) {
    let mut pending: Option<Cmd> = None;
    loop {
        let cmd = match pending.take() {
            Some(c) => c,
            None => match rx.recv() {
                Ok(c) => c,
                Err(_) => return,
            },
        };
        let (queue, mut idx) = match cmd {
            Cmd::Play(q, i) => (q, i),
            _ => continue,
        };
        {
            let mut st = sh.status.lock().unwrap();
            st.queue = queue;
        }
        loop {
            let len = sh.status.lock().unwrap().queue.len();
            if idx >= len && sh.repeat.load(Relaxed) == 1 && len > 0 {
                idx = 0; // repeat all: back to the top
            }
            if idx >= len {
                break;
            }
            // Shuffle All: two songs before the end, another 100 from the library
            if sh.endless.load(Relaxed) && idx + 2 >= len {
                more_shuffle(&srv, &sh);
            }
            match play_one(&srv, &sh, &rx, idx) {
                Flow::Ended => {
                    if sh.repeat.load(Relaxed) != 2 {
                        idx += 1;
                    }
                }
                Flow::Jump(i) => idx = i,
                Flow::NewQueue(q, i) => {
                    pending = Some(Cmd::Play(q, i));
                    break;
                }
                Flow::Quit => return,
            }
        }
        if pending.is_none() {
            // queue finished: show the last song as paused
            sh.paused.store(true, Relaxed);
        }
    }
}

/// Adds up to 100 random songs not already in the queue (on a thread: the server can be slow).
fn more_shuffle(srv: &Server, sh: &Arc<Shared>) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Relaxed) {
        return;
    }
    let (srv, sh) = (srv.clone(), sh.clone());
    std::thread::spawn(move || {
        let more: Vec<Song> = srv.random(100).unwrap_or_default().into_iter().filter_map(|e| if let crate::api::Kind::Song(s) = e.kind { Some(s) } else { None }).collect();
        if sh.endless.load(Relaxed) {
            let mut st = sh.status.lock().unwrap();
            let have: std::collections::HashSet<String> = st.queue.iter().map(|s| s.id.clone()).collect();
            let n0 = st.queue.len();
            st.queue.extend(more.into_iter().filter(|s| !have.contains(&s.id)));
            saranpod_ui::log(&format!("shuffle all: {} more songs", st.queue.len() - n0));
        }
        BUSY.store(false, Relaxed);
    });
}

fn play_one(srv: &Server, sh: &Arc<Shared>, rx: &Receiver<Cmd>, idx: usize) -> Flow {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;
    use symphonia::core::units::Time;

    let sg = {
        let mut st = sh.status.lock().unwrap();
        st.index = idx;
        st.buffering = true;
        st.error = None;
        st.loaded = 0.0;
        st.duration = st.queue[idx].duration as f32;
        st.track_serial += 1;
        st.queue[idx].clone()
    };
    sh.ring.lock().unwrap().clear();
    sh.played.store(0, Relaxed);
    sh.paused.store(false, Relaxed);
    let s2 = srv.clone();
    let id = sg.id.clone();
    std::thread::spawn(move || s2.scrobble(&id, false));

    let fail = |e: String| -> Flow {
        saranpod_ui::log(&format!("play error: {e}"));
        let mut st = sh.status.lock().unwrap();
        st.error = Some(e);
        st.buffering = false;
        drop(st);
        // wait for the user instead of racing through a broken queue
        match rx.recv() {
            Ok(Cmd::Next) => Flow::Jump(idx + 1),
            Ok(Cmd::Prev) => Flow::Jump(idx.saturating_sub(1)),
            Ok(Cmd::Play(q, i)) => Flow::NewQueue(q, i),
            Ok(Cmd::Seek(_)) => Flow::Jump(idx),
            Err(_) => Flow::Quit,
        }
    };

    let buf = match download(srv, &sg, sh) {
        Ok(b) => b,
        Err(e) => return fail(e),
    };
    let cancel = |b: &Arc<Buf>| {
        b.data.lock().unwrap().2 = true;
        b.cv.notify_all();
    };
    let mss = MediaSourceStream::new(Box::new(BufReader { b: buf.clone(), pos: 0 }), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(if srv.source_url(&sg).contains("&format=mp3") { "mp3" } else { &sg.suffix });
    let probed = match symphonia::default::get_probe().format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default()) {
        Ok(p) => p,
        Err(e) => {
            cancel(&buf);
            return fail(format!("can't open {}: {e}", sg.suffix));
        }
    };
    let mut fmt = probed.format;
    let Some(track) = fmt.default_track().cloned() else {
        cancel(&buf);
        return fail("no audio track".into());
    };
    let mut dec = match symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()) {
        Ok(d) => d,
        Err(e) => {
            cancel(&buf);
            return fail(format!("no decoder: {e}"));
        }
    };
    let src_rate = track.codec_params.sample_rate.unwrap_or(RATE);
    if let (Some(n), Some(tb)) = (track.codec_params.n_frames, track.codec_params.time_base) {
        let t = tb.calc_time(n);
        sh.status.lock().unwrap().duration = t.seconds as f32 + t.frac as f32;
    }
    saranpod_ui::log(&format!("play {} [{} {} Hz]", sg.title, sg.suffix, src_rate));

    let mut rs = Resampler::new(src_rate);
    let mut sbuf: Option<SampleBuffer<f32>> = None;
    let need = counts_after(crate::prefs().count, sh.status.lock().unwrap().duration.max(sg.duration as f32));
    let (mut counted, mut heard, mut last_pos) = (false, 0f32, 0f32);
    let mut first = true;
    loop {
        // commands
        match rx.try_recv() {
            Ok(Cmd::Next) => {
                cancel(&buf);
                return Flow::Jump(idx + 1);
            }
            Ok(Cmd::Prev) => {
                cancel(&buf);
                // like iPod: restart the song unless we're at its start
                let pos = sh.played.load(Relaxed) as f32 / RATE as f32;
                return Flow::Jump(if pos > 3.0 { idx } else { idx.saturating_sub(1) });
            }
            Ok(Cmd::Play(q, i)) => {
                cancel(&buf);
                return Flow::NewQueue(q, i);
            }
            Ok(Cmd::Seek(t)) => {
                let t = t.max(0.0);
                if fmt.seek(SeekMode::Coarse, SeekTo::Time { time: Time::from(t as f64), track_id: Some(track.id) }).is_ok() {
                    dec.reset();
                    sh.ring.lock().unwrap().clear();
                    sh.played.store((t * RATE as f32) as u64, Relaxed);
                }
            }
            Err(TryRecvError::Disconnected) => {
                cancel(&buf);
                return Flow::Quit;
            }
            Err(TryRecvError::Empty) => {}
        }
        let pkt = match fmt.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if pkt.track_id() != track.id {
            continue;
        }
        let Ok(audio) = dec.decode(&pkt) else { continue };
        let spec = *audio.spec();
        let b = sbuf.get_or_insert_with(|| SampleBuffer::new(audio.capacity() as u64, spec));
        if b.capacity() < audio.capacity() * spec.channels.count() {
            *b = SampleBuffer::new(audio.capacity() as u64, spec);
        }
        b.copy_interleaved_ref(audio);
        let out = rs.push(b.samples(), spec.channels.count());
        // keep ~2 s queued
        loop {
            let full = sh.ring.lock().unwrap().len() > RATE as usize * 4;
            if !full {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
            // stay responsive while waiting
            if let Ok(c) = rx.try_recv() {
                match c {
                    Cmd::Seek(t) => {
                        if fmt.seek(SeekMode::Coarse, SeekTo::Time { time: Time::from(t.max(0.0) as f64), track_id: Some(track.id) }).is_ok() {
                            dec.reset();
                            sh.ring.lock().unwrap().clear();
                            sh.played.store((t.max(0.0) * RATE as f32) as u64, Relaxed);
                        }
                        break;
                    }
                    Cmd::Next => {
                        cancel(&buf);
                        return Flow::Jump(idx + 1);
                    }
                    Cmd::Prev => {
                        cancel(&buf);
                        let pos = sh.played.load(Relaxed) as f32 / RATE as f32;
                        return Flow::Jump(if pos > 3.0 { idx } else { idx.saturating_sub(1) });
                    }
                    Cmd::Play(q, i) => {
                        cancel(&buf);
                        return Flow::NewQueue(q, i);
                    }
                }
            }
        }
        sh.ring.lock().unwrap().extend(out);
        if first {
            first = false;
            sh.status.lock().unwrap().buffering = false;
        }
        let pos = sh.played.load(Relaxed) as f32 / RATE as f32;
        // a play is counted by the time really heard: skipping ahead adds nothing
        let step = pos - last_pos;
        last_pos = pos;
        if (0.0..HEARD_STEP).contains(&step) {
            heard += step;
        }
        if !counted && need.is_some_and(|n| heard >= n) {
            counted = true;
            let s2 = srv.clone();
            let id = sg.id.clone();
            // the count on the screen goes up at once
            if let Some(s) = sh.status.lock().unwrap().queue.get_mut(idx).filter(|s| s.id == id) {
                s.plays += 1;
            }
            std::thread::spawn(move || s2.scrobble(&id, true));
        }
    }
    // let the ring drain before moving on
    while !sh.ring.lock().unwrap().is_empty() {
        if let Ok(c) = rx.try_recv() {
            cancel(&buf);
            return match c {
                Cmd::Next => Flow::Jump(idx + 1),
                Cmd::Prev => Flow::Jump(idx),
                Cmd::Play(q, i) => Flow::NewQueue(q, i),
                Cmd::Seek(_) => Flow::Jump(idx),
            };
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    cancel(&buf);
    Flow::Ended
}

/// Linear resampler to 44.1 kHz stereo i16 (handles mono and multichannel).
struct Resampler {
    step: f64,
    t: f64,
    last: [f32; 2],
}

impl Resampler {
    fn new(src: u32) -> Self {
        Resampler { step: src as f64 / RATE as f64, t: 0.0, last: [0.0; 2] }
    }
    fn push(&mut self, s: &[f32], ch: usize) -> Vec<i16> {
        let ch = ch.max(1);
        let frames = s.len() / ch;
        let fr = |i: usize| -> [f32; 2] {
            let l = s[i * ch];
            let r = if ch > 1 { s[i * ch + 1] } else { l };
            [l, r]
        };
        let q = |x: f32| (x.clamp(-1.0, 1.0) * 32767.0) as i16;
        if (self.step - 1.0).abs() < 1e-9 {
            let mut o = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let f = fr(i);
                o.push(q(f[0]));
                o.push(q(f[1]));
            }
            return o;
        }
        let mut o = Vec::with_capacity((frames as f64 / self.step) as usize * 2 + 4);
        // t is the position relative to `last` (index -1)
        while self.t < frames as f64 {
            let i = self.t.floor();
            let a = if i < 1.0 { self.last } else { fr(i as usize - 1) };
            let b = if (i as usize) < frames { fr(i as usize) } else { a };
            let k = (self.t - i) as f32;
            o.push(q(a[0] + (b[0] - a[0]) * k));
            o.push(q(a[1] + (b[1] - a[1]) * k));
            self.t += self.step;
        }
        self.t -= frames as f64;
        if frames > 0 {
            self.last = fr(frames - 1);
        }
        o
    }
}
