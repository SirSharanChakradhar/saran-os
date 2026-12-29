//! Play on TV: the video moves to a smart TV on the Wi-Fi (DLNA). The TV fetches it itself
//! from your video server; the Brick becomes its remote (pause, seek, back to the Brick).
use saranpod_ui::design::color;
use saranpod_ui::app::{K, Ui};
use saranpod_ui::cast::{self, Cmd, Evt, Renderer};
use saranpod_ui::gfx::{Align, F, H, W};
use saranpod_ui::widgets as wd;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum End {
    /// back on the Brick, from here
    Back(f64),
    /// the video is over (or closed)
    Quit,
}

fn backdrop(ui: &mut Ui, frame: &[u8]) {
    ui.g.px.data_mut().copy_from_slice(frame);
    ui.g.rect(0.0, 0.0, W as f32, H as f32, 0xb3000000);
}

fn mmss(t: f64) -> String {
    let t = t.max(0.0) as u64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

/// Choose a TV (looked for now). None: stay on the Brick.
pub fn pick(ui: &mut Ui, frame: &[u8]) -> Option<Renderer> {
    let found: Arc<Mutex<Option<Vec<Renderer>>>> = Default::default();
    let f2 = found.clone();
    std::thread::spawn(move || {
        let list = cast::discover(Duration::from_millis(3500));
        *f2.lock().unwrap() = Some(list);
    });
    let mut sel = 0usize;
    loop {
        let list = found.lock().unwrap().clone();
        let n = list.as_ref().map_or(0, |l| l.len());
        for k in ui.keys(Duration::from_millis(60)) {
            match k {
                K::Up => sel = sel.saturating_sub(1),
                K::Down => sel = (sel + 1).min(n.saturating_sub(1)),
                K::A if n > 0 => return list.and_then(|l| l.get(sel).cloned()),
                K::B | K::Menu => return None,
                _ => {}
            }
        }
        backdrop(ui, frame);
        let g = &mut ui.g;
        let (w, row) = (560.0f32, 84.0f32);
        let rows = n.max(1) as f32;
        let h = 104.0 + row * rows + 18.0;
        let (x, y) = (W as f32 / 2.0 - w / 2.0, (H as f32 / 2.0 - h / 2.0).max(20.0));
        g.shadow(x, y, w, h, 36.0, 2.5);
        g.glass(x, y, w, h, 36.0);
        g.pill(x, y, w, h, 36.0, 0x40000000);
        g.text(F::Bold, 30.0, "Play on TV", x + 30.0, y + 54.0, color::WHITE, Align::Left);
        g.text(F::Med, saranpod_ui::design::size::CAPTION, "The TV plays it from your video server", x + 30.0, y + 84.0, color::TEXT2, Align::Left);
        match &list {
            None => {
                let dots = ".".repeat((std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64 / 400).unwrap_or(0) % 4) as usize);
                g.text(F::Med, saranpod_ui::design::size::CAPTION, &format!("Looking for TVs{dots}"), x + 30.0, y + 104.0 + 42.0, 0xb3ffffff, Align::Left);
            }
            Some(l) if l.is_empty() => {
                g.text(F::Semi, saranpod_ui::design::size::CAPTION, "No TVs found", x + 30.0, y + 104.0 + 32.0, 0xccffffff, Align::Left);
                g.text(F::Med, saranpod_ui::design::size::CAPTION, "Turn the TV on, on the same Wi-Fi", x + 30.0, y + 104.0 + 66.0, 0x8cffffff, Align::Left);
            }
            Some(l) => {
                for (k, r) in l.iter().enumerate() {
                    let ry = y + 104.0 + k as f32 * row;
                    if k == sel {
                        g.pill(x + 12.0, ry, w - 24.0, row - 6.0, 22.0, color::FILL);
                    }
                    g.circle(x + 54.0, ry + row / 2.0 - 3.0, 24.0, color::FILL);
                    g.glyph("tv", x + 54.0, ry + row / 2.0 - 3.0, 24.0, color::WHITE);
                    let t = g.fit(F::Semi, saranpod_ui::design::size::CAPTION, &r.name, w - 140.0);
                    g.text(F::Semi, saranpod_ui::design::size::CAPTION, &t, x + 92.0, ry + 34.0, color::WHITE, Align::Left);
                    g.text(F::Med, saranpod_ui::design::size::CAPTION, "TV · Wi-Fi", x + 92.0, ry + 66.0, color::TEXT2, Align::Left);
                }
            }
        }
        wd::hints(g, &[("A", "Choose")], &[("B", "Cancel")]);
        ui.present();
    }
}

/// The Brick as the TV's remote until the video ends or comes back.
pub fn remote(ui: &mut Ui, title: &str, r: Renderer, url: &str, start: f64, frame: &[u8]) -> End {
    let (tx, wrx) = std::sync::mpsc::channel();
    let (etx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || cast::worker(wrx, etx));
    let meta = cast::didl(title, "", "", url, "video/mp4", "");
    let _ = tx.send(Cmd::Start(r.clone(), url.to_string(), meta, start as f32));
    let (mut pos, mut dur) = (start, 0.0f64);
    let (mut seen_play, mut paused, mut fails) = (false, false, 0);
    let mut err: Option<String> = None;
    let mut tv_state = String::new();
    let t0 = Instant::now();
    loop {
        for k in ui.keys(Duration::from_millis(100)) {
            let jump = match k {
                K::A | K::Start => {
                    paused = !paused;
                    let _ = tx.send(if paused { Cmd::Pause } else { Cmd::Play });
                    0.0
                }
                K::Left => -10.0,
                K::Right => 10.0,
                K::L1 => -60.0,
                K::R1 => 60.0,
                K::B => {
                    let _ = tx.send(Cmd::Stop);
                    return End::Back(pos);
                }
                K::Menu => {
                    let _ = tx.send(Cmd::Stop);
                    return End::Quit;
                }
                _ => 0.0,
            };
            if jump != 0.0 {
                pos = (pos + jump).max(0.0);
                if dur > 5.0 {
                    pos = pos.min(dur - 5.0);
                }
                let _ = tx.send(Cmd::Seek(pos as f32));
            }
        }
        while let Ok(e) = rx.try_recv() {
            match e {
                Evt::Status(s, p, d) => {
                    fails = 0;
                    err = None;
                    tv_state = s.clone();
                    if d > 1.0 {
                        dur = d as f64;
                    }
                    if s == "PLAYING" {
                        seen_play = true;
                        pos = p as f64;
                    } else if s.starts_with("PAUSED") {
                        pos = p as f64;
                    } else if s == "STOPPED" && seen_play && !paused && t0.elapsed() > Duration::from_secs(8) {
                        return End::Quit; // it played to the end
                    }
                }
                Evt::Failed(e) => {
                    fails += 1;
                    err = Some(e);
                    if fails >= 6 {
                        return End::Back(pos);
                    }
                }
            }
        }
        // draw: the TV has it
        backdrop(ui, frame);
        let (w, h) = (W as f32, H as f32);
        let g = &mut ui.g;
        g.circle(w / 2.0, h / 2.0 - 90.0, 56.0, color::FILL);
        g.glyph("tv", w / 2.0, h / 2.0 - 90.0, 56.0, color::WHITE);
        let on = g.fit(F::Bold, 30.0, &format!("Playing on {}", r.name), w - 120.0);
        g.text(F::Bold, 30.0, &on, w / 2.0, h / 2.0 + 10.0, color::WHITE, Align::Center);
        let t = g.fit(F::Med, saranpod_ui::design::size::CAPTION, title, w - 160.0);
        g.text(F::Med, saranpod_ui::design::size::CAPTION, &t, w / 2.0, h / 2.0 + 46.0, color::TEXT2, Align::Center);
        let note = if let Some(e) = &err {
            format!("The TV isn't answering ({})", e.chars().take(40).collect::<String>())
        } else if !seen_play {
            if tv_state.is_empty() || tv_state == "TRANSITIONING" { "Starting on the TV…".into() } else { format!("Starting on the TV… ({})", tv_state.to_lowercase().replace('_', " ")) }
        } else if paused {
            "Paused".into()
        } else {
            String::new()
        };
        if !note.is_empty() {
            g.text(F::Semi, saranpod_ui::design::size::CAPTION, &note, w / 2.0, h / 2.0 + 84.0, 0xccffffff, Align::Center);
        }
        let frac = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let (x, y, bw) = (48.0, h - 92.0, w - 96.0);
        g.pill(x, y, bw, 8.0, 4.0, color::TEXT3);
        g.pill(x, y, (bw * frac).max(8.0), 8.0, 4.0, 0xf2ffffff);
        g.text(F::Med, saranpod_ui::design::size::CAPTION, &mmss(pos), x, y - 16.0, 0xccffffff, Align::Left);
        if dur > 0.0 {
            g.text(F::Med, saranpod_ui::design::size::CAPTION, &format!("-{}", mmss(dur - pos)), x + bw, y - 16.0, 0xccffffff, Align::Right);
        }
        wd::hints(g, &[("B", "Back to Brick"), ("MENU", "Close")], &[("A", if paused { "Play" } else { "Pause" })]);
        ui.present();
    }
}
