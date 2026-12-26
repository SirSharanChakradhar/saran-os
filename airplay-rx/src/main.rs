//! saran-airplay: the Brick as an AirPlay speaker. An iPhone, iPad or Mac sees "SaranPod" in
//! its AirPlay list and plays to it. Classic AirPlay (RAOP): announced over mDNS, steered over
//! RTSP, the sound arriving as ALAC in RTP over UDP, AES-encrypted with a key the sender wraps
//! with the AirPort Express key (public since 2011, the same one every open receiver uses).
//!
//! It is a Saran service: sysd keeps it running; it sleeps while Settings › Sharing › AirPlay
//! is off. One sound at a time: a stream pauses Saran Music, and starting Music (or another
//! player) stops the stream. What plays shows in a notification and in
//! /tmp/saran-airplay.json (title, artist, album, cover) for Now Playing.
use base64::Engine as _;
use rsa::pkcs1::DecodeRsaPrivateKey;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The AirPort Express key (PKCS#1 DER, base64), as published in shairport-sync.
const AIRPORT_KEY: &str = "MIIEpQIBAAKCAQEA59dE8qLieItsH1WgjrcFRKj6eUWqi+bGLOX1HL3U3GhC/j0Qg90u3sG/1CUtwC5vOYvfDmFI6oSFXi5ELabWJmT2dKHzBJKa3k9ok+8t9ucRqMd6DZHJ2YCCLlDRKSKv6kDqnw4UwPdpOMXziC/AMj3Z/lUVX1G7WSHCAWKf1zNS1eLvqr+boEjXuBOitnZ/bDzPHrTOZz0Dew0uowxf/+sG+NCK3eQJVxqcaJ/vEHKIVd2M+5qL71yJQ+87X6oV3eaYvt3zWZYD6z5vYTcrtij2VZ9Zmni/UAaHqn9JdsBWLUEpVviYnhimNVvYFZeCXg/IdTQ+x4IRdiXNv5hEewIDAQABAoIBAQDl8Axy9XfWBLmkzkEiqoSwF0PsmVrPzH9KsnwLGH+QZlvjWd8SWYGN7u1507HvhF5N3drJoVU3O14nDY4TFQAaLlJ9VM35AApXaLyY1ERrN7u9ALKd2LUwYhM7Km539O4yUFYikE2nIPscEsA5ltpxOgUGCY7b7ez5NtD6nL1ZKauw7aNXmVAvmJTcuPxWmoktF3gDJKK2wxZuNGcJE0uFQEG4Z3BrWP7yoNuSK3dii2jmlpPHr0O/KnPQtzI3eguhe0TwUem/eYSdyzMyVx/YpwkzwtYL3sR5k0o9rKQLtvLzfAqdBxBurcizaaA/L0HIgAmOit1GJA2saMxTVPNhAoGBAPfgv1oeZxgxmotiCcMXFEQEWflzhWYTsXrhUIuz5jFua39GLS99ZEErhLdrwj8rDDViRVJ5skOp9zFvlYAHs0xh92ji1E7V/ysnKBfsMrPkk5KSKPrnjndMoPdevWnVkgJ5jxFuNgxkOLMuG9i53B4yMvDTCRiIPMQ++N2iLDaRAoGBAO9v//mU8eVkQaoANf0ZoMjW8CN4xwWA2cSEIHkd9AfFkftuv8oyLDCG3ZAf0vrhrrtkrfa7ef+AUb69DNggq4mHQAYBp7L+k5DKzJrKuO0r+R0YbY9pZD1+/g9dVt91d6LQNepUE/yY2PP5CNoFmjedpLHMOPFdVgqDzDFxU8hLAoGBANDrr7xAJbqBjHVwIzQ4To9pb4BNeqDndk5Qe7fT3+/H1njGaC0/rXE0Qb7q5ySgnsCb3DvAcJyRM9SJ7OKlGt0FMSdJD5KG0XPIpAVNwgpXXH5MDJg09KHeh0kXo+QA6viFBi21y340NonnEfdf54PX4ZGS/Xac1UK+pLkBB+zRAoGAf0AY3H3qKS2lMEI4bzEFoHeK3G895pDaK3TFBVmD7fV0Zhov17fegFPMwOII8MisYm9ZfT2Z0s5Ro3s5rkt+nvLAdfC/PYPKzTLalpGSwomSNYJcB9HNMlmhkGzc1JnLYT4iyUyx6pcZBmCd8bD0iwY/FzcgNDaUmbX9+XDvRA0CgYEAkE7pIPlE71qvfJQgoA9em0gILAuE4Pu13aKiJnfft7hIjbK+5kyb3TysZvoyDnb3HOKvInK7vXbKuU4ISgxB2bB3HcYzQMGsz1qJ2gG0N5hvJpzwwhbhXqFKA4zaaSrw622wDniAK5MlIE0tIAKKP4yxNGjoD2QYjhBGuhvkWKY0";

const RATE: u32 = 44100;
const BG: &str = "/tmp/saranpod-bg";
const STATE: &str = "/tmp/saran-airplay.json";
const ART: &str = "/tmp/saran-airplay-art.jpg";

fn log(s: &str) {
    eprintln!("{} airplay: {s}", saranpod_hw::journal::stamp());
    saranpod_hw::journal::line("airplay", s);
}

fn b64(s: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD_NO_PAD.decode(s.trim().trim_end_matches('=')).unwrap_or_default()
}

fn enabled() -> bool {
    std::fs::read_to_string(saranpod_hw::conf::settings("airplay")).map(|s| s.trim() != "0").unwrap_or(true)
}

/// The name people see: the Home title (SaranPod), never anything personal.
fn name() -> String {
    std::fs::read_to_string(saranpod_hw::conf::settings("theme.cfg"))
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("title=").map(|t| t.trim().to_string()))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "SaranPod".into())
}

fn mac() -> [u8; 6] {
    let t = std::fs::read_to_string("/sys/class/net/wlan0/address").unwrap_or_default();
    let mut m = [0u8; 6];
    for (i, p) in t.trim().split(':').take(6).enumerate() {
        m[i] = u8::from_str_radix(p, 16).unwrap_or(0);
    }
    m
}

// ---------------------------------------------------------------- the sound

/// Packets waiting in order, and the samples ready to play.
#[derive(Default)]
struct Buf {
    packets: BTreeMap<u64, Vec<i16>>,
    next: Option<u64>,
    last_ext: Option<u64>,
    ready: std::collections::VecDeque<i16>,
    started: bool,
    asked: u64, // the highest seq a resend was asked for
}

impl Buf {
    fn ext(&mut self, seq: u16) -> u64 {
        let e = match self.last_ext {
            None => 1 << 32 | seq as u64,
            Some(l) => (l as i64 + (seq.wrapping_sub(l as u16) as i16) as i64) as u64,
        };
        if self.last_ext.is_none_or(|l| e > l) {
            self.last_ext = Some(e);
        }
        e
    }
    fn flush(&mut self) {
        *self = Buf::default();
    }
}

struct Shared {
    buf: Mutex<Buf>,
    gain: AtomicU32, // f32 bits
    stop: AtomicBool,
    frames: AtomicU64, // decoded, for the log
}

struct Out(Arc<Shared>);

impl sdl2::audio::AudioCallback for Out {
    type Channel = i16;
    fn callback(&mut self, out: &mut [i16]) {
        let g = f32::from_bits(self.0.gain.load(Relaxed));
        let mut b = self.0.buf.lock().unwrap();
        // start once half a second is here, so small gaps on the Wi-Fi don't stutter
        if !b.started && b.ready.len() >= (RATE as usize) {
            b.started = true;
        }
        for s in out.iter_mut() {
            *s = if b.started { b.ready.pop_front().map(|v| (v as f32 * g) as i16).unwrap_or(0) } else { 0 };
        }
        if b.started && b.ready.is_empty() {
            b.started = false; // ran dry: wait for some again
        }
    }
}

fn current_sink() -> String {
    std::fs::read_to_string(saranpod_hw::conf::state(saranpod_hw::conf::HW_LIVE)).unwrap_or_default().lines().find_map(|l| l.strip_prefix("sink=")).unwrap_or("0").trim().to_string()
}

// ---------------------------------------------------------------- a session

struct Session {
    sh: Arc<Shared>,
    key: Option<([u8; 16], [u8; 16])>,
    codec: Codec,
    client: Option<(IpAddr, u16)>, // its control port, for resend requests
}

#[derive(Clone)]
enum Codec {
    Alac(String), // fmtp
    Pcm,
}

fn decrypt(key: &Option<([u8; 16], [u8; 16])>, data: &mut [u8]) {
    use cbc::cipher::{BlockDecryptMut, KeyIvInit, block_padding::NoPadding};
    if let Some((k, iv)) = key {
        let n = data.len() / 16 * 16;
        if n > 0 {
            let _ = cbc::Decryptor::<aes::Aes128>::new(k.into(), iv.into()).decrypt_padded_mut::<NoPadding>(&mut data[..n]);
        }
    }
}

/// One RTP packet (12-byte header, then the sound): decrypt, decode, file it by its number.
fn take_packet(sh: &Shared, key: &Option<([u8; 16], [u8; 16])>, dec: &mut Option<alac::Decoder>, pkt: &[u8], ctl: Option<(&UdpSocket, SocketAddr)>) {
    if pkt.len() < 13 {
        return;
    }
    let seq = u16::from_be_bytes([pkt[2], pkt[3]]);
    let mut data = pkt[12..].to_vec();
    decrypt(key, &mut data);
    let samples: Vec<i16> = match dec {
        Some(d) => {
            let mut out = vec![0i16; d.stream_info().max_samples_per_packet() as usize];
            match d.decode_packet(&data, &mut out) {
                Ok(s) => s.to_vec(),
                Err(_) => return,
            }
        }
        None => data.chunks_exact(2).map(|c| i16::from_be_bytes([c[0], c[1]])).collect(),
    };
    sh.frames.fetch_add(samples.len() as u64 / 2, Relaxed);
    let mut b = sh.buf.lock().unwrap();
    let e = b.ext(seq);
    if b.next.is_none() {
        b.next = Some(e);
    }
    let next = b.next.unwrap();
    if e < next {
        return; // too late
    }
    b.packets.insert(e, samples);
    // a gap: ask the sender for what is missing, once
    if e > next && e > b.asked {
        if let Some((sock, to)) = ctl {
            let first = (b.asked + 1).max(next);
            let count = (e - first).min(64) as u16;
            if count > 0 {
                let mut req = vec![0x80u8, 0xD5, 0, 1];
                req.extend_from_slice(&(first as u16).to_be_bytes());
                req.extend_from_slice(&count.to_be_bytes());
                let _ = sock.send_to(&req, to);
            }
        }
        b.asked = e;
    }
    // move what is in order into the ready samples; skip a hole once it is clearly lost
    loop {
        let n = b.next.unwrap();
        if let Some(s) = b.packets.remove(&n) {
            b.ready.extend(s);
            b.next = Some(n + 1);
        } else if b.packets.len() > 60 {
            b.next = Some(n + 1);
        } else {
            break;
        }
    }
    // never let it run more than ~3 s behind
    let max = RATE as usize * 2 * 3;
    if b.ready.len() > max {
        let drop = b.ready.len() - max;
        b.ready.drain(..drop);
    }
}

/// The receiving side of a session: audio and control sockets, and the speaker.
fn run_audio(sess: Arc<Mutex<Session>>, audio: UdpSocket, control: UdpSocket) {
    let sh = sess.lock().unwrap().sh.clone();
    let codec = sess.lock().unwrap().codec.clone();
    let mut dec = match &codec {
        Codec::Alac(f) => alac::StreamInfo::from_sdp_format_parameters(f).ok().map(alac::Decoder::new),
        Codec::Pcm => None,
    };
    let key = sess.lock().unwrap().key;
    let client = sess.lock().unwrap().client;
    let _ = audio.set_read_timeout(Some(Duration::from_millis(50)));
    let _ = control.set_nonblocking(true);
    // the speaker: SDL in this thread, opened again when the output changes (Bluetooth…)
    sdl2::hint::set("SDL_NO_SIGNAL_HANDLERS", "1");
    let sdl = sdl2::init().ok();
    let au = sdl.as_ref().and_then(|s| s.audio().ok());
    let open = |au: &sdl2::AudioSubsystem| {
        au.open_playback(None, &sdl2::audio::AudioSpecDesired { freq: Some(RATE as i32), channels: Some(2), samples: Some(2048) }, |_| Out(sh.clone())).ok().inspect(|d| d.resume())
    };
    let mut dev = au.as_ref().and_then(open);
    if dev.is_none() {
        log("audio: could not open the speaker");
    }
    let (mut sink, mut sink_at) = (current_sink(), Instant::now());
    let mut buf = [0u8; 2048];
    let mut logged = Instant::now();
    while !sh.stop.load(Relaxed) {
        if let Ok(n) = audio.recv(&mut buf) {
            let ctl = client.map(|c| (&control, SocketAddr::new(c.0, c.1)));
            take_packet(&sh, &key, &mut dec, &buf[..n], ctl);
        }
        // resent packets come back on the control port, 4 bytes in front
        while let Ok(n) = control.recv(&mut buf) {
            if n > 4 && buf[1] & 0x7f == 0x56 {
                let pkt = buf[4..n].to_vec();
                take_packet(&sh, &key, &mut dec, &pkt, None);
            }
        }
        if sink_at.elapsed() > Duration::from_secs(1) {
            sink_at = Instant::now();
            let s = current_sink();
            if s != sink {
                sink = s;
                dev = None;
                dev = au.as_ref().and_then(open);
                log("audio: output changed, reopened");
            }
        }
        if logged.elapsed() > Duration::from_secs(10) {
            logged = Instant::now();
            log(&format!("audio: {} frames decoded", sh.frames.load(Relaxed)));
        }
    }
    drop(dev);
    log("audio: session ended");
}

// ---------------------------------------------------------------- RTSP

struct Req {
    method: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Req {
    fn h(&self, k: &str) -> Option<&str> {
        self.headers.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }
}

fn read_req(rd: &mut BufReader<TcpStream>) -> Option<Req> {
    let mut line = String::new();
    if rd.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let method = line.split_whitespace().next()?.to_string();
    let mut headers = vec![];
    loop {
        let mut h = String::new();
        if rd.read_line(&mut h).ok()? == 0 {
            return None;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let len: usize = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    let mut body = vec![0u8; len.min(4 << 20)];
    rd.read_exact(&mut body).ok()?;
    Some(Req { method, headers, body })
}

/// DMAP (iTunes' tagged format): the text fields we show.
fn dmap(mut d: &[u8], out: &mut serde_json::Map<String, serde_json::Value>) {
    while d.len() >= 8 {
        let tag = String::from_utf8_lossy(&d[..4]).to_string();
        let n = u32::from_be_bytes([d[4], d[5], d[6], d[7]]) as usize;
        if d.len() < 8 + n {
            break;
        }
        let v = &d[8..8 + n];
        match tag.as_str() {
            "mlit" | "mcon" => dmap(v, out),
            "minm" => drop(out.insert("title".into(), String::from_utf8_lossy(v).into())),
            "asar" => drop(out.insert("artist".into(), String::from_utf8_lossy(v).into())),
            "asal" => drop(out.insert("album".into(), String::from_utf8_lossy(v).into())),
            _ => {}
        }
        d = &d[8 + n..];
    }
}

fn save_state(meta: &serde_json::Map<String, serde_json::Value>, playing: bool) {
    let mut m = meta.clone();
    m.insert("playing".into(), playing.into());
    if std::path::Path::new(ART).exists() {
        m.insert("art".into(), ART.into());
    }
    let _ = std::fs::write(STATE, serde_json::Value::Object(m).to_string());
}

/// The music service, if it is running: pause it (one sound at a time).
fn pause_music() {
    if let Ok(mut s) = std::os::unix::net::UnixStream::connect("/tmp/saranpod-music.sock") {
        let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
        let _ = s.write_all(b"{\"cmd\":\"pause\"}\n");
    }
}

fn mark_background(on: bool) {
    let p = format!("{BG}/AirPlay");
    if on {
        let _ = std::fs::create_dir_all(BG);
        let _ = std::fs::write(&p, std::process::id().to_string());
    } else {
        let _ = std::fs::remove_file(&p);
    }
}

/// The one session playing now (a new sender takes over).
static ACTIVE: Mutex<Option<Arc<Shared>>> = Mutex::new(None);

fn end_active() {
    if let Some(sh) = ACTIVE.lock().unwrap().take() {
        sh.stop.store(true, Relaxed);
    }
}

/// NTP time now: seconds since 1900 and the fraction, as AirPlay's timing packets carry it.
fn ntp_now() -> [u8; 8] {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let secs = (d.as_secs() + 2_208_988_800) as u32;
    let frac = ((d.subsec_nanos() as u64) << 32) / 1_000_000_000;
    let mut o = [0u8; 8];
    o[..4].copy_from_slice(&secs.to_be_bytes());
    o[4..].copy_from_slice(&(frac as u32).to_be_bytes());
    o
}

/// The sender keeps asking what time it is here (to keep the sound in step) and hangs up if no
/// one answers: answer each request (type 0x52) with a reply (0x53), and ask it now and then too.
fn timing(sock: UdpSocket, peer: Option<IpAddr>, port: Option<u16>, sh: Arc<Shared>) {
    let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
    let mut buf = [0u8; 128];
    let mut asked = Instant::now() - Duration::from_secs(10);
    while !sh.stop.load(Relaxed) {
        if let (Some(ip), Some(p)) = (peer, port) {
            if asked.elapsed() > Duration::from_secs(3) {
                asked = Instant::now();
                let mut q = [0u8; 32];
                q[..4].copy_from_slice(&[0x80, 0xd2, 0x00, 0x07]);
                q[24..].copy_from_slice(&ntp_now());
                let _ = sock.send_to(&q, SocketAddr::new(ip, p));
            }
        }
        let Ok((n, from)) = sock.recv_from(&mut buf) else { continue };
        if n >= 32 && buf[1] & 0x7f == 0x52 {
            let got = ntp_now();
            let mut a = [0u8; 32];
            a[..4].copy_from_slice(&[0x80, 0xd3, 0x00, 0x07]);
            a[8..16].copy_from_slice(&buf[24..32]); // their send time
            a[16..24].copy_from_slice(&got);
            a[24..32].copy_from_slice(&ntp_now());
            let _ = sock.send_to(&a, from);
        }
    }
}

fn handle(conn: TcpStream, key: Arc<rsa::RsaPrivateKey>) {
    let local_ip = conn.local_addr().map(|a| a.ip()).ok();
    let peer = conn.peer_addr().ok();
    let Ok(rd) = conn.try_clone() else { return };
    let mut rd = BufReader::new(rd);
    let mut w = conn;
    let mut sess: Option<Arc<Mutex<Session>>> = None;
    let mut meta = serde_json::Map::new();
    let mut told = String::new();
    while let Some(req) = read_req(&mut rd) {
        let cseq = req.h("CSeq").unwrap_or("0").to_string();
        if req.method != "OPTIONS" && req.method != "GET_PARAMETER" && req.method != "SET_PARAMETER" {
            log(&format!("{} {}", req.method, if req.method == "SETUP" { req.h("Transport").unwrap_or("") } else { "" }));
        }
        let mut extra = String::new();
        let mut body = String::new();
        match req.method.as_str() {
            "OPTIONS" => {
                extra.push_str("Public: ANNOUNCE, SETUP, RECORD, PAUSE, FLUSH, TEARDOWN, OPTIONS, GET_PARAMETER, SET_PARAMETER\r\n");
            }
            "ANNOUNCE" => {
                let sdp = String::from_utf8_lossy(&req.body).to_string();
                let attr = |k: &str| sdp.lines().find_map(|l| l.trim().strip_prefix(&format!("a={k}:")).map(|v| v.trim().to_string()));
                let aes = attr("rsaaeskey").and_then(|k| key.decrypt(rsa::Oaep::new::<sha1::Sha1>(), &b64(&k)).ok());
                let iv = attr("aesiv").map(|v| b64(&v));
                let keyiv = match (aes, iv) {
                    (Some(k), Some(i)) if k.len() == 16 && i.len() == 16 => Some((k.try_into().unwrap(), i.try_into().unwrap())),
                    _ => None,
                };
                let codec = match attr("fmtp") {
                    Some(f) if sdp.contains("AppleLossless") => Codec::Alac(f.split_once(' ').map(|x| x.1.to_string()).unwrap_or(f)),
                    _ => Codec::Pcm,
                };
                end_active();
                let sh = Arc::new(Shared { buf: Mutex::new(Buf::default()), gain: AtomicU32::new(0.5f32.to_bits()), stop: AtomicBool::new(false), frames: AtomicU64::new(0) });
                *ACTIVE.lock().unwrap() = Some(sh.clone());
                sess = Some(Arc::new(Mutex::new(Session { sh, key: keyiv, codec, client: None })));
                log(&format!("announce from {:?} (encrypted: {})", peer.map(|p| p.ip()), keyiv.is_some()));
            }
            "SETUP" => {
                let Some(s) = sess.clone() else { break };
                let tr = req.h("Transport").unwrap_or("").to_string();
                let port = |k: &str| tr.split(';').find_map(|p| p.trim().strip_prefix(&format!("{k}=")).and_then(|v| v.parse::<u16>().ok()));
                let (Ok(a), Ok(c), Ok(t)) = (UdpSocket::bind("0.0.0.0:0"), UdpSocket::bind("0.0.0.0:0"), UdpSocket::bind("0.0.0.0:0")) else { break };
                let (pa, pc, pt) = (a.local_addr().unwrap().port(), c.local_addr().unwrap().port(), t.local_addr().unwrap().port());
                if let (Some(ip), Some(cp)) = (peer.map(|p| p.ip()), port("control_port")) {
                    s.lock().unwrap().client = Some((ip, cp));
                }
                extra.push_str(&format!("Transport: RTP/AVP/UDP;unicast;mode=record;server_port={pa};control_port={pc};timing_port={pt}\r\nSession: 1\r\nAudio-Jack-Status: connected\r\n"));
                let tport = port("timing_port");
                let stop_t = s.lock().unwrap().sh.clone();
                std::thread::spawn(move || run_audio(s, a, c));
                std::thread::spawn(move || timing(t, peer.map(|p| p.ip()), tport, stop_t));
            }
            "RECORD" => {
                pause_music();
                let _ = std::process::Command::new("/usr/saranpod/bin/saranpod-paks").arg("stop-background").status();
                mark_background(true);
                extra.push_str("Audio-Latency: 11025\r\n");
                save_state(&meta, true);
            }
            "FLUSH" => {
                if let Some(s) = &sess {
                    s.lock().unwrap().sh.buf.lock().unwrap().flush();
                }
            }
            "SET_PARAMETER" => {
                let ct = req.h("Content-Type").unwrap_or("");
                if ct.starts_with("text/parameters") {
                    let t = String::from_utf8_lossy(&req.body).to_string();
                    if let Some(v) = t.lines().find_map(|l| l.strip_prefix("volume:")).and_then(|v| v.trim().parse::<f32>().ok()) {
                        // -144 = muted; otherwise -30..0 dB
                        let g = if v <= -100.0 { 0.0 } else { 10f32.powf(v.max(-30.0) / 20.0) };
                        if let Some(s) = &sess {
                            s.lock().unwrap().sh.gain.store(g.to_bits(), Relaxed);
                        }
                    }
                } else if ct.starts_with("application/x-dmap-tagged") {
                    dmap(&req.body, &mut meta);
                    save_state(&meta, true);
                    let title = meta.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    if !title.is_empty() && title != told {
                        told = title.clone();
                        let artist = meta.get("artist").and_then(|v| v.as_str()).unwrap_or("");
                        saranpod_ui::notify::post("AirPlay", "now", &title, &if artist.is_empty() { "Playing on this Brick".to_string() } else { format!("{artist} · on this Brick") });
                    }
                } else if ct.starts_with("image/") && !req.body.is_empty() {
                    let _ = std::fs::write(ART, &req.body);
                    save_state(&meta, true);
                }
            }
            "GET_PARAMETER" => {
                // the sender asks what the volume is ("volume"): answer in dB, -30..0
                let asked = String::from_utf8_lossy(&req.body).to_string();
                if asked.contains("volume") {
                    let g = sess.as_ref().map(|s| f32::from_bits(s.lock().unwrap().sh.gain.load(Relaxed))).unwrap_or(0.5);
                    let db = if g <= 0.0 { -144.0 } else { (20.0 * g.log10()).max(-30.0) };
                    body = format!("volume: {db:.6}\r\n");
                    extra.push_str("Content-Type: text/parameters\r\n");
                }
            }
            "TEARDOWN" => {
                if let Some(s) = sess.take() {
                    s.lock().unwrap().sh.stop.store(true, Relaxed);
                }
                mark_background(false);
                save_state(&meta, false);
                let _ = write!(w, "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nServer: AirTunes/105.1\r\nConnection: close\r\n\r\n");
                break;
            }
            _ => {}
        }
        // the challenge from the sender: sign it with the AirPort key to prove we are a speaker
        if let Some(ch) = req.h("Apple-Challenge") {
            let mut data = b64(ch);
            match local_ip {
                Some(IpAddr::V4(v)) => data.extend_from_slice(&v.octets()),
                Some(IpAddr::V6(v)) => match v.to_ipv4_mapped() {
                    Some(v4) => data.extend_from_slice(&v4.octets()),
                    None => data.extend_from_slice(&v.octets()),
                },
                None => {}
            }
            data.extend_from_slice(&mac());
            data.resize(data.len().max(32), 0);
            if let Ok(sig) = key.sign(rsa::Pkcs1v15Sign::new_unprefixed(), &data) {
                extra.push_str(&format!("Apple-Response: {}\r\n", base64::engine::general_purpose::STANDARD_NO_PAD.encode(sig)));
            }
        }
        if !body.is_empty() {
            extra.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        if write!(w, "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nServer: AirTunes/105.1\r\n{extra}\r\n{body}").is_err() {
            break;
        }
    }
    log("connection closed");
    // the sender went away: stop this session if it is still the one playing
    if let Some(s) = sess {
        let sh = s.lock().unwrap().sh.clone();
        sh.stop.store(true, Relaxed);
        let mut a = ACTIVE.lock().unwrap();
        if a.as_ref().is_some_and(|x| Arc::ptr_eq(x, &sh)) {
            *a = None;
            mark_background(false);
            save_state(&meta, false);
        }
    }
}

fn main() {
    saranpod_hw::journal::catch_crashes("airplay");
    // the published text carries one byte past the key's own length: cut to what it declares
    let der = base64::engine::general_purpose::STANDARD.decode(AIRPORT_KEY).expect("key");
    let n = (((der[2] as usize) << 8) | der[3] as usize) + 4;
    let key = rsa::RsaPrivateKey::from_pkcs1_der(&der[..n.min(der.len())]).expect("key");
    key.validate().expect("key");
    let key = Arc::new(key);
    // a stop from Music (stop-background) ends the stream, not the service: it is started again
    let mut mdns: Option<mdns_sd::ServiceDaemon> = None;
    let listener = TcpListener::bind("0.0.0.0:5000").or_else(|_| TcpListener::bind("0.0.0.0:0")).expect("listen");
    let port = listener.local_addr().unwrap().port();
    let _ = listener.set_nonblocking(true);
    log(&format!("saran-airplay on port {port}"));
    let mut shown = String::new();
    loop {
        let want = enabled();
        let nm = name();
        if want && (mdns.is_none() || nm != shown) {
            if let Some(d) = mdns.take() {
                let _ = d.shutdown();
            }
            let m = mac();
            let id: String = m.iter().map(|b| format!("{b:02X}")).collect();
            let props = [("txtvers", "1"), ("ch", "2"), ("cn", "0,1"), ("et", "0,1"), ("sv", "false"), ("da", "true"), ("sr", "44100"), ("ss", "16"), ("pw", "false"), ("vn", "3"), ("tp", "UDP"), ("md", "0,1,2"), ("vs", "130.14"), ("am", "AirPort4,107"), ("sf", "0x4")];
            if let Ok(d) = mdns_sd::ServiceDaemon::new() {
                let host = format!("{}.local.", nm.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase());
                if let Ok(info) = mdns_sd::ServiceInfo::new("_raop._tcp.local.", &format!("{id}@{nm}"), &host, "", port, &props[..]) {
                    let _ = d.register(info.enable_addr_auto());
                    log(&format!("announced as {nm}"));
                }
                mdns = Some(d);
                shown = nm;
            }
        } else if !want && mdns.is_some() {
            if let Some(d) = mdns.take() {
                let _ = d.shutdown();
            }
            end_active();
            log("AirPlay off");
        }
        match listener.accept() {
            Ok((c, _)) if want => {
                let _ = c.set_nonblocking(false);
                let k = key.clone();
                std::thread::spawn(move || handle(c, k));
            }
            _ => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}
