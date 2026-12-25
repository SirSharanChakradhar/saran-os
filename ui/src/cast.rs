//! Casting: Saran Music sends what it plays to a TV or speaker on the Wi-Fi. It finds UPnP /
//! DLNA renderers (smart TVs, network speakers, receivers, Kodi, AirScreen…) with SSDP, hands
//! them the song's address and steers them with plain SOAP calls (play, pause, seek, volume),
//! asking every second where they are. Songs on the SD card are served by a tiny web server
//! here (with byte ranges, which most TVs need). All of it runs on one worker thread, so the
//! service never waits on the network.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Renderer {
    pub id: String, // the device's UDN
    pub name: String,
    pub av: String, // AVTransport control address
    pub rc: String, // RenderingControl control address ("" if none)
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(4)).build()
}

fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}");
    let i = xml.find(&open)?;
    let rest = &xml[i + open.len()..];
    let s = rest.find('>')? + 1;
    let body = &rest[s..];
    let e = body.find(&format!("</{name}>"))?;
    Some(body[..e].trim())
}

fn unxml(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The renderers on the Wi-Fi (asks twice, listens for `wait`).
pub fn discover(wait: Duration) -> Vec<Renderer> {
    let Ok(s) = UdpSocket::bind("0.0.0.0:0") else { return vec![] };
    let _ = s.set_multicast_ttl_v4(2);
    let _ = s.set_read_timeout(Some(Duration::from_millis(300)));
    let ask = |st: &str| format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {st}\r\n\r\n");
    let mut locs: Vec<String> = vec![];
    let end = Instant::now() + wait;
    let mut sent = 0;
    while Instant::now() < end {
        if sent < 2 && (sent == 0 || Instant::now() + wait / 2 > end) {
            for st in ["urn:schemas-upnp-org:device:MediaRenderer:1", "urn:schemas-upnp-org:service:AVTransport:1"] {
                let _ = s.send_to(ask(st).as_bytes(), "239.255.255.250:1900");
            }
            sent += 1;
        }
        let mut buf = [0u8; 2048];
        if let Ok((n, _)) = s.recv_from(&mut buf) {
            let t = String::from_utf8_lossy(&buf[..n]);
            if let Some(l) = t.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case("location")).map(|(_, v)| v.trim().to_string())) {
                if !locs.contains(&l) {
                    locs.push(l);
                }
            }
        }
    }
    let mut out: Vec<Renderer> = vec![];
    for loc in locs {
        if let Some(r) = describe(&loc) {
            if !out.iter().any(|o| o.id == r.id) {
                out.push(r);
            }
        }
    }
    out
}

/// Read a device's description: its name and where to send commands.
fn describe(loc: &str) -> Option<Renderer> {
    let x = agent().get(loc).call().ok()?.into_string().ok()?;
    let base = tag(&x, "URLBase").map(|s| s.trim_end_matches('/').to_string()).unwrap_or_else(|| {
        // scheme://host:port of the description's own address
        let after = loc.find("://").map(|i| i + 3).unwrap_or(0);
        let end = loc[after..].find('/').map(|i| after + i).unwrap_or(loc.len());
        loc[..end].to_string()
    });
    let abs = |u: &str| if u.starts_with("http") { u.to_string() } else if u.starts_with('/') { format!("{base}{u}") } else { format!("{base}/{u}") };
    let (mut av, mut rc) = (String::new(), String::new());
    for part in x.split("<service>").skip(1) {
        let ty = tag(part, "serviceType").unwrap_or("");
        let ctl = tag(part, "controlURL").unwrap_or("");
        if ty.contains(":AVTransport:") {
            av = abs(ctl);
        } else if ty.contains(":RenderingControl:") {
            rc = abs(ctl);
        }
    }
    if av.is_empty() {
        return None;
    }
    let name = unxml(tag(&x, "friendlyName").unwrap_or("TV"));
    let id = tag(&x, "UDN").unwrap_or(loc).to_string();
    Some(Renderer { id, name: tidy_name(&name), av, rc })
}

fn soap(url: &str, service: &str, action: &str, args: &[(&str, String)]) -> Result<String, String> {
    let st = format!("urn:schemas-upnp-org:service:{service}:1");
    let a: String = args.iter().map(|(k, v)| format!("<{k}>{}</{k}>", xml(v))).collect();
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{st}\">{a}</u:{action}></s:Body></s:Envelope>"
    );
    match agent().post(url).set("Content-Type", "text/xml; charset=\"utf-8\"").set("SOAPAction", &format!("\"{st}#{action}\"")).send_string(&body) {
        Ok(r) => r.into_string().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(c, r)) => {
            let t = r.into_string().unwrap_or_default();
            Err(format!("{action}: {c} {}", tag(&t, "errorDescription").unwrap_or("")))
        }
        Err(e) => Err(format!("{action}: {e}")),
    }
}

fn hms(t: f32) -> String {
    let t = t.max(0.0) as u32;
    format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

fn secs(s: &str) -> f32 {
    let mut t = 0.0;
    for p in s.split(':') {
        t = t * 60.0 + p.parse::<f32>().unwrap_or(0.0);
    }
    t
}

impl Renderer {
    fn av(&self, action: &str, extra: &[(&str, String)]) -> Result<String, String> {
        let mut a = vec![("InstanceID", "0".to_string())];
        a.extend(extra.iter().cloned());
        soap(&self.av, "AVTransport", action, &a)
    }
    fn load(&self, url: &str, meta: &str) -> Result<(), String> {
        let _ = self.av("Stop", &[]);
        self.av("SetAVTransportURI", &[("CurrentURI", url.to_string()), ("CurrentURIMetaData", meta.to_string())]).map(|_| ())
    }
    fn play(&self) -> Result<(), String> {
        self.av("Play", &[("Speed", "1".into())]).map(|_| ())
    }
    fn seek(&self, t: f32) -> Result<(), String> {
        self.av("Seek", &[("Unit", "REL_TIME".into()), ("Target", hms(t))]).map(|_| ())
    }
    fn volume(&self) -> Option<u32> {
        if self.rc.is_empty() {
            return None;
        }
        let r = soap(&self.rc, "RenderingControl", "GetVolume", &[("InstanceID", "0".into()), ("Channel", "Master".into())]).ok()?;
        tag(&r, "CurrentVolume")?.parse().ok()
    }
    fn set_volume(&self, v: u32) {
        if !self.rc.is_empty() {
            let _ = soap(&self.rc, "RenderingControl", "SetVolume", &[("InstanceID", "0".into()), ("Channel", "Master".into()), ("DesiredVolume", v.min(100).to_string())]);
        }
    }
    /// (state, position, duration): "PLAYING", "PAUSED_PLAYBACK", "STOPPED", "TRANSITIONING"…
    fn status(&self) -> Result<(String, f32, f32), String> {
        let t = self.av("GetTransportInfo", &[])?;
        let state = tag(&t, "CurrentTransportState").unwrap_or("").to_string();
        let p = self.av("GetPositionInfo", &[]).unwrap_or_default();
        let pos = tag(&p, "RelTime").map(secs).unwrap_or(0.0);
        let dur = tag(&p, "TrackDuration").map(secs).unwrap_or(0.0);
        Ok((state, pos, dur))
    }
}

/// DIDL-Lite: the title, artist and cover the TV shows.
pub fn didl(title: &str, artist: &str, album: &str, url: &str, mime: &str, cover: &str) -> String {
    let class = if mime.starts_with("video/") { "object.item.videoItem.movie" } else { "object.item.audioItem.musicTrack" };
    let art = if cover.is_empty() { String::new() } else { format!("<upnp:albumArtURI>{}</upnp:albumArtURI>", xml(cover)) };
    format!(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\"><item id=\"1\" parentID=\"0\" restricted=\"1\"><dc:title>{}</dc:title><dc:creator>{}</dc:creator><upnp:artist>{}</upnp:artist><upnp:album>{}</upnp:album>{art}<upnp:class>{class}</upnp:class><res protocolInfo=\"http-get:*:{mime}:*\">{}</res></item></DIDL-Lite>",
        xml(title), xml(artist), xml(artist), xml(album), xml(url)
    )
}

pub fn mime(suffix: &str) -> &'static str {
    match suffix {
        "flac" => "audio/flac",
        "m4a" | "aac" | "alac" | "mp4" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "wav" => "audio/wav",
        _ => "audio/mpeg",
    }
}

pub enum Cmd {
    /// start on this renderer: the song's address, its DIDL, where to begin, a starting volume
    Start(Renderer, String, String, f32),
    Load(String, String),
    Play,
    Pause,
    Seek(f32),
    Volume(u32),
    Stop,
}

pub enum Evt {
    Status(String, f32, f32),
    Failed(String),
}

/// The worker: carries out commands and reports the renderer's state every second.
pub fn worker(rx: Receiver<Cmd>, tx: Sender<Evt>) {
    let mut cur: Option<(Renderer, Option<u32>)> = None; // and its volume before we came
    loop {
        match rx.recv_timeout(Duration::from_millis(1000)) {
            Ok(c) => {
                let r = match c {
                    Cmd::Start(r, url, meta, at) => {
                        let vol = r.volume();
                        let res = r.load(&url, &meta).and_then(|_| r.play());
                        if res.is_ok() && at > 3.0 {
                            std::thread::sleep(Duration::from_millis(1500));
                            let _ = r.seek(at);
                        }
                        cur = Some((r, vol));
                        res
                    }
                    Cmd::Load(url, meta) => cur.as_ref().map(|(r, _)| r.load(&url, &meta).and_then(|_| r.play())).unwrap_or(Ok(())),
                    Cmd::Play => cur.as_ref().map(|(r, _)| r.play()).unwrap_or(Ok(())),
                    Cmd::Pause => cur.as_ref().map(|(r, _)| r.av("Pause", &[]).map(|_| ())).unwrap_or(Ok(())),
                    Cmd::Seek(t) => cur.as_ref().map(|(r, _)| r.seek(t)).unwrap_or(Ok(())),
                    Cmd::Volume(v) => {
                        if let Some((r, _)) = &cur {
                            r.set_volume(v);
                        }
                        Ok(())
                    }
                    Cmd::Stop => {
                        if let Some((r, _)) = cur.take() {
                            let _ = r.av("Stop", &[]);
                        }
                        Ok(())
                    }
                };
                if let Err(e) = r {
                    let _ = tx.send(Evt::Failed(e));
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if let Some((r, _)) = &cur {
                    match r.status() {
                        Ok((s, p, d)) => {
                            let _ = tx.send(Evt::Status(s, p, d));
                        }
                        Err(e) => {
                            let _ = tx.send(Evt::Failed(e));
                        }
                    }
                }
            }
            Err(_) => return,
        }
    }
}

// ---- the file server, for songs on the SD card

static FILES: OnceLock<(u16, Arc<Mutex<HashMap<String, String>>>)> = OnceLock::new();

/// This Brick's address on the Wi-Fi.
pub fn local_ip() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("239.255.255.250:1900").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

/// An address the TV can fetch this SD-card file from (only files handed out here are served,
/// each under a random key).
pub fn share(path: &str) -> Option<String> {
    let (port, map) = FILES.get_or_init(|| {
        let map: Arc<Mutex<HashMap<String, String>>> = Arc::default();
        let l = TcpListener::bind("0.0.0.0:0").ok();
        let port = l.as_ref().and_then(|l| l.local_addr().ok()).map(|a| a.port()).unwrap_or(0);
        if let Some(l) = l {
            let m = map.clone();
            std::thread::spawn(move || {
                for s in l.incoming().flatten() {
                    let m = m.clone();
                    std::thread::spawn(move || {
                        let _ = serve(s, &m);
                    });
                }
            });
        }
        (port, map)
    });
    if *port == 0 {
        return None;
    }
    let key = format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() ^ 0x5a5a_1234_9876);
    let ext = path.rsplit('.').next().unwrap_or("mp3");
    let mut m = map.lock().ok()?;
    if m.len() > 200 {
        m.clear();
    }
    m.insert(key.clone(), path.to_string());
    Some(format!("http://{}:{port}/{key}.{ext}", local_ip()?))
}

/// An address the TV can fetch a web file from, through this Brick: plain http, with its
/// size and byte ranges (which TVs need, and some servers' streams don't give).
pub fn share_url(url: &str, total: u64, mime: &str) -> Option<String> {
    // (share() starts the server; the entry is then pointed at the web file)
    let local = share("/dev/null.mp4")?;
    let key = local.rsplit('/').next()?.split('.').next()?.to_string();
    let (_, map) = FILES.get()?;
    map.lock().ok()?.insert(key, format!("proxy\t{total}\t{mime}\t{url}"));
    Some(local)
}

fn serve(mut s: TcpStream, map: &Mutex<HashMap<String, String>>) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut rd = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    rd.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or("/"));
    let mut range: Option<(u64, Option<u64>)> = None;
    loop {
        let mut h = String::new();
        if rd.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.trim().eq_ignore_ascii_case("range") {
                if let Some(r) = v.trim().strip_prefix("bytes=") {
                    let (a, b) = r.split_once('-').unwrap_or((r, ""));
                    range = Some((a.trim().parse().unwrap_or(0), b.trim().parse().ok()));
                }
            }
        }
    }
    let key = path.trim_start_matches('/').split('.').next().unwrap_or("");
    let file = map.lock().ok().and_then(|m| m.get(key).cloned());
    let Some(file) = file else {
        return s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };
    if let Some(rest) = file.strip_prefix("proxy\t") {
        let mut it = rest.splitn(3, '\t');
        let (len, mt, url) = (it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0), it.next().unwrap_or("video/mp4"), it.next().unwrap_or(""));
        if len == 0 {
            return s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        let (start, end) = match range {
            Some((a, b)) => (a.min(len - 1), b.unwrap_or(len - 1).min(len - 1)),
            None => (0, len - 1),
        };
        let n = end + 1 - start;
        let head = if range.is_some() { format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{len}\r\n") } else { "HTTP/1.1 200 OK\r\n".to_string() };
        s.write_all(format!("{head}Content-Type: {mt}\r\nContent-Length: {n}\r\nAccept-Ranges: bytes\r\ntransferMode.dlna.org: Streaming\r\nConnection: close\r\n\r\n").as_bytes())?;
        if method == "HEAD" {
            return Ok(());
        }
        let up = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(8)).timeout_read(Duration::from_secs(30)).build();
        let r = up.get(url).set("Range", &format!("bytes={start}-{end}")).call().map_err(|e| std::io::Error::other(e.to_string()))?;
        let mut body = r.into_reader().take(n);
        std::io::copy(&mut body, &mut s)?;
        return Ok(());
    }
    let mut f = std::fs::File::open(&file)?;
    let len = f.metadata()?.len();
    let ext = file.rsplit('.').next().unwrap_or("");
    let (start, end) = match range {
        Some((a, b)) => (a.min(len.saturating_sub(1)), b.unwrap_or(len - 1).min(len - 1)),
        None => (0, len.saturating_sub(1)),
    };
    let n = end + 1 - start;
    let head = if range.is_some() {
        format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{len}\r\n")
    } else {
        "HTTP/1.1 200 OK\r\n".to_string()
    };
    s.write_all(format!("{head}Content-Type: {}\r\nContent-Length: {n}\r\nAccept-Ranges: bytes\r\ntransferMode.dlna.org: Streaming\r\nConnection: close\r\n\r\n", mime(ext)).as_bytes())?;
    if method == "HEAD" {
        return Ok(());
    }
    f.seek(SeekFrom::Start(start))?;
    let mut left = n;
    let mut buf = vec![0u8; 64 * 1024];
    while left > 0 {
        let want = left.min(buf.len() as u64) as usize;
        let k = f.read(&mut buf[..want])?;
        if k == 0 {
            break;
        }
        s.write_all(&buf[..k])?;
        left -= k as u64;
    }
    Ok(())
}

/// A TV's name as people say it: Samsung sends "[TV] Dad^s TV" (its "^" is an apostrophe).
pub fn tidy_name(n: &str) -> String {
    n.trim().trim_start_matches("[TV]").trim().replace('^', "'")
}
