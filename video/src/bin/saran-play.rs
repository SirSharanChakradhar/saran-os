//! Plays one video of your own Immich library: Gallery opens it, `saran-play <id> <title>`.
//! A program of its own, so Home never needs the video libraries to start.
//!
//! The player reads from an address on the Brick itself; the bytes come from Immich through
//! `serve`, which adds the key. So the key is never in an address, a command or a log, and an
//! https server is checked as everywhere else in Saran.
use saranpod_hw::conf;
use saranpod_ui::app::Ui;
use saranpod_ui::design::{color, size};
use saranpod_ui::gfx::{Align, F, H, W};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

/// An id goes into an address: letters, digits and dashes only.
fn safe(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn agent() -> ureq::Agent {
    // no redirects: the key must never follow one to another address
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(3)).timeout_read(Duration::from_secs(20)).redirects(0).build()
}

/// Ask Immich for the video, or the part of it that is wanted.
fn ask(a: &ureq::Agent, base: &str, id: &str, range: &str) -> Result<ureq::Response, String> {
    let key = conf::account("immich_key").ok_or("Immich isn't set up")?;
    match a.get(&format!("{base}/api/assets/{id}/video/playback")).set("x-api-key", &key).set("Range", range).call() {
        Ok(r) if r.status() < 300 => Ok(r),
        Ok(r) => Err(format!("The address answers with {}", r.status())),
        Err(ureq::Error::Status(401 | 403, _)) => Err("The Immich key needs asset.view".into()),
        Err(ureq::Error::Status(404, _)) => Err("Immich has no video for this one yet".into()),
        Err(ureq::Error::Status(c, _)) => Err(format!("Immich error {c}")),
        Err(_) => Err("Can't reach Immich".into()),
    }
}

/// One question from the player, answered with Immich's bytes.
fn serve(s: TcpStream, a: &ureq::Agent, base: &str, id: &str, path: &str) -> Option<()> {
    let mut lines = BufReader::new(s.try_clone().ok()?).lines();
    let first = lines.next()?.ok()?;
    let mut range = "bytes=0-".to_string();
    for l in lines.map_while(Result::ok).take_while(|l| !l.is_empty()) {
        if let Some((k, v)) = l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("range")) {
            let _ = k;
            range = v.trim().to_string();
        }
    }
    let mut s = s;
    if first.split(' ').nth(1) != Some(path) {
        return s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").ok();
    }
    let Ok(r) = ask(a, base, id, &range) else {
        return s.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").ok();
    };
    let mut head = format!("HTTP/1.1 {} OK\r\nAccept-Ranges: bytes\r\nConnection: close\r\n", r.status());
    for k in ["Content-Type", "Content-Length", "Content-Range"] {
        if let Some(v) = r.header(k) {
            head += &format!("{k}: {v}\r\n");
        }
    }
    s.write_all(format!("{head}\r\n").as_bytes()).ok()?;
    // (ends early when the player hangs up to read from somewhere else)
    std::io::copy(&mut r.into_reader(), &mut s).ok().map(|_| ())
}

/// The address the player reads `id` from, once Immich has answered at one of its addresses.
fn open(id: &str) -> Result<String, String> {
    if !safe(id) {
        return Err("Not a video".into());
    }
    let a = agent();
    let mut said = "Immich isn't set up".to_string();
    let bases = ["immich_url", "immich_public"].iter().filter_map(|k| conf::account(k)).map(|v| conf::address(&v));
    let base = bases.into_iter().find(|b| ask(&a, b, id, "bytes=0-1").map_err(|e| said = e).is_ok()).ok_or(said)?;
    let l = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    // a name nobody else on the Brick can guess
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).map_err(|e| e.to_string())?;
    let path = format!("/{}", b.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let url = format!("http://127.0.0.1:{}{path}", l.local_addr().map_err(|e| e.to_string())?.port());
    let id = id.to_string();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let (a, base, id, path) = (a.clone(), base.clone(), id.clone(), path.clone());
            std::thread::spawn(move || serve(s, &a, &base, &id, &path));
        }
    });
    Ok(url)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (id, title) = (args.next().unwrap_or_default(), args.next().unwrap_or_default());
    saranpod_ui::init_log("saran-play");
    let mut ui = Ui::new();
    let r = open(&id).and_then(|url| saran_video::player::play(&mut ui, &title, &|| Ok((url.clone(), None)), None));
    if let Err(e) = r {
        // say why for a moment, then back to Gallery
        ui.g.fill(color::BLACK);
        let _keep = saranpod_ui::mode::as_is();
        ui.g.text(F::Semi, size::BODY, "This video can't be played", W as f32 / 2.0, H as f32 / 2.0 - 20.0, color::WHITE, Align::Center);
        ui.g.text(F::Med, size::CAPTION, &e, W as f32 / 2.0, H as f32 / 2.0 + 28.0, color::TEXT2, Align::Center);
        ui.present();
        std::thread::sleep(Duration::from_secs(3));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_ids_go_into_an_address() {
        assert!(safe("3f2a-11"));
        for bad in ["", "../albums", "a/b", "a?b", "a b"] {
            assert!(!safe(bad), "{bad}");
        }
    }
}
