//! The full-screen player: the video fills the screen; any button shows the controls
//! (title, time, a progress bar) for a few seconds.
//!
//! A / START pause · Left / Right 10 s back / on · L1 / R1 a minute · B or MENU close.
//! The sound is the clock: frames are shown when their time comes and dropped when late.
use saranpod_ui::design::color;
use crate::Video;
use saranpod_ui::app::{K, Ui, signalled};
use saranpod_ui::gfx::{Align, F, H, W};
use saranpod_ui::widgets as wd;
use sdl2::audio::{AudioCallback, AudioDevice, AudioSpecDesired};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Shared = Arc<Mutex<Option<Arc<Video>>>>;

/// Tests run without a sound: with this file in the app's data, the clock goes on and the speaker stays silent.
const QUIET: &str = "/mnt/SDCARD/Saran/Data/quiet";

struct Sound(Shared, bool);

impl AudioCallback for Sound {
    type Channel = i16;
    fn callback(&mut self, out: &mut [i16]) {
        match self.0.lock().unwrap().as_ref() {
            Some(v) => v.audio(out),
            None => out.fill(0),
        }
        if self.1 {
            out.fill(0);
        }
    }
}

/// The speaker, for one video at a time. It is taken when sound starts and let go of when the
/// app hides, so music can play meanwhile.
#[derive(Default)]
pub(crate) struct Speaker {
    video: Shared,
    dev: Option<AudioDevice<Sound>>,
}

impl Speaker {
    pub fn set(&self, v: Option<Arc<Video>>) {
        *self.video.lock().unwrap() = v;
    }

    pub fn play(&mut self, ui: &Ui) -> Result<(), String> {
        if self.dev.is_none() {
            quiet_music();
            let audio = ui.sdl().audio()?;
            let want = AudioSpecDesired { freq: Some(crate::RATE), channels: Some(2), samples: Some(1024) };
            // the speaker can take a moment to be let go by whoever had it
            let mut tries = 0;
            self.dev = Some(loop {
                match audio.open_playback(None, &want, |_| Sound(self.video.clone(), std::path::Path::new(QUIET).exists())) {
                    Ok(d) => break d,
                    Err(e) if tries >= 5 => return Err(format!("The speaker is busy: {e}")),
                    Err(_) => {
                        tries += 1;
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            });
            // the speaker's hard mute can be left latched at volume 0
            let _ = std::fs::write("/sys/class/speaker/mute", "0");
        }
        if let Some(d) = &self.dev {
            d.resume();
        }
        Ok(())
    }

    pub fn pause(&self) {
        if let Some(d) = &self.dev {
            d.pause();
        }
    }

    /// Hide behind Home with the speaker free. False where the app can't hide.
    pub fn leave(&mut self, ui: &mut Ui) -> bool {
        self.dev = None;
        ui.leave()
    }
}

/// Before our sound starts: pause Saran's music (one sound at a time, like iPhone).
const MUSIC: &str = "/usr/saranpod/SaranPod Music.pak/saranpod-music";

/// Pause the music and wait (up to a second) until it has stopped, so the speaker is free.
fn quiet_music() {
    let _ = std::process::Command::new(MUSIC).args(["--send", r#"{"cmd":"pause"}"#]).output();
    for _ in 0..10 {
        let out = std::process::Command::new(MUSIC).args(["--send", r#"{"cmd":"status"}"#]).output();
        if out.map_or(true, |o| !String::from_utf8_lossy(&o.stdout).contains("\"playing\":true")) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn mmss(t: f64) -> String {
    let t = t.max(0.0) as u64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

/// Play a video until it ends or the user closes it. `fresh` gives its address (and a
/// separate sound address, if any); it is asked again at each seek, since stream links expire.
/// Returns an error message if it never started.
/// `tv`, when given, is the address a TV can play (one file, picture and sound): X then
/// offers Play on TV.
pub fn play(ui: &mut Ui, title: &str, fresh: &dyn Fn() -> Result<(String, Option<String>), String>, tv: Option<&dyn Fn() -> Result<String, String>>) -> Result<(), String> {
    ui.own_menu = true;
    let r = run(ui, title, fresh, tv);
    ui.own_menu = false;
    r
}

fn run(ui: &mut Ui, title: &str, fresh: &dyn Fn() -> Result<(String, Option<String>), String>, tv: Option<&dyn Fn() -> Result<String, String>>) -> Result<(), String> {
    let mut sound = Speaker::default();
    let mut start = 0.0f64;
    let mut frame = [0u8, 0, 0, 255].repeat((W * H) as usize); // the last frame, full screen, black around it
    let mut have_frame = false;
    let mut paused = false;
    let mut shown = Instant::now(); // controls shown since
    let mut first = true;
    let mut pause_at = 0.0f64; // clock when paused (or at a seek)
    'open: loop {
        // (re)open at `start`
        draw_wait(ui, title, if first { "Loading…" } else { "" }, &frame, have_frame);
        let (url, aurl) = fresh()?;
        let v = match Video::open(&url, aurl.as_deref(), W, H, start) {
            Ok(v) => Arc::new(v),
            Err(e) if first => return Err(e),
            Err(_) => return Ok(()),
        };
        first = false;
        let (vx, vy) = ((W - v.w) / 2, (H - v.h) / 2);
        sound.set(Some(v.clone()));
        if !paused {
            sound.play(ui)?;
        }
        let opened = Instant::now();
        let mut no_sound_clock = Instant::now();
        loop {
            if signalled().is_some() {
                break 'open;
            }
            let clock = if paused {
                pause_at
            } else {
                v.clock().unwrap_or_else(|| start + no_sound_clock.elapsed().as_secs_f64())
            };
            let mut dirty = false;
            for k in ui.keys(Duration::from_millis(8)) {
                shown = Instant::now();
                dirty = true;
                let jump = match k {
                    K::B => break 'open,
                    K::Menu => {
                        // back later at this moment, paused, like the phone
                        pause_at = clock;
                        paused = true;
                        if !sound.leave(ui) {
                            break 'open;
                        }
                        0.0
                    }
                    K::A | K::Start => {
                        paused = !paused;
                        if paused {
                            pause_at = clock;
                            sound.pause();
                        } else {
                            sound.play(ui)?;
                            no_sound_clock = Instant::now();
                            start = pause_at;
                        }
                        0.0
                    }
                    K::X if tv.is_some() => {
                        // Play on TV: the Brick goes quiet and becomes the remote
                        sound.pause();
                        if let Some(r) = crate::tv::pick(ui, &frame) {
                            draw_wait(ui, title, "Asking for a TV version…", &frame, have_frame);
                            match tv.unwrap()() {
                                Ok(url) => match crate::tv::remote(ui, title, r, &url, clock, &frame) {
                                    crate::tv::End::Back(at) => {
                                        start = at;
                                        pause_at = at;
                                        paused = false;
                                        sound.set(None);
                                        continue 'open;
                                    }
                                    crate::tv::End::Quit => break 'open,
                                },
                                Err(e) => {
                                    draw_wait(ui, title, &e, &frame, have_frame);
                                    std::thread::sleep(Duration::from_secs(2));
                                }
                            }
                        }
                        if !paused {
                            sound.play(ui)?;
                        }
                        0.0
                    }
                    K::Left => -10.0,
                    K::Right => 10.0,
                    K::L1 => -60.0,
                    K::R1 => 60.0,
                    _ => 0.0,
                };
                if jump != 0.0 {
                    start = (clock + jump).clamp(0.0, (v.duration - 5.0).max(0.0));
                    pause_at = start;
                    sound.pause();
                    sound.set(None);
                    continue 'open;
                }
            }
            // frames whose time has come; late ones are dropped
            while let Some(t) = v.peek() {
                if t > clock + 0.01 && have_frame {
                    break;
                }
                if t < clock - 0.15 && have_frame {
                    v.take(None);
                    continue;
                }
                let off = ((vy * W + vx) * 4) as usize;
                v.take(Some((&mut frame[off..], (W * 4) as usize)));
                have_frame = true;
                dirty = true;
                if paused {
                    break;
                }
            }
            if v.finished() && v.peek().is_none() {
                break 'open;
            }
            let controls = paused || shown.elapsed() < Duration::from_secs(3);
            if dirty || controls {
                ui.g.px.data_mut().copy_from_slice(&frame);
                if !have_frame && opened.elapsed() > Duration::from_millis(300) {
                    ui.g.text(F::Semi, 30.0, "Loading…", W as f32 / 2.0, H as f32 / 2.0, color::TEXT2, Align::Center);
                }
                if controls {
                    overlay(ui, title, clock, v.duration, paused, tv.is_some());
                }
                ui.present();
            }
        }
    }
    sound.pause();
    sound.set(None);
    Ok(())
}

fn draw_wait(ui: &mut Ui, title: &str, msg: &str, frame: &[u8], have: bool) {
    let _keep = saranpod_ui::mode::as_is(); // black in both modes
    if have {
        ui.g.px.data_mut().copy_from_slice(frame);
    } else {
        ui.g.fill(color::BLACK);
    }
    if !msg.is_empty() {
        ui.g.text(F::Semi, 30.0, msg, W as f32 / 2.0, H as f32 / 2.0, color::TEXT2, Align::Center);
        let t = ui.g.fit(F::Med, saranpod_ui::design::size::CAPTION, title, W as f32 - 120.0);
        ui.g.text(F::Med, saranpod_ui::design::size::CAPTION, &t, W as f32 / 2.0, H as f32 / 2.0 + 44.0, 0x66ffffff, Align::Center);
    }
    ui.present();
}

/// Title at the top; time and a progress bar at the bottom, on soft shades.
fn overlay(ui: &mut Ui, title: &str, t: f64, dur: f64, paused: bool, tv: bool) {
    let (w, h) = (W as f32, H as f32);
    let g = &mut ui.g;
    let _keep = saranpod_ui::mode::as_is(); // dark in both modes, like its picture
    g.vgradient(0.0, 0.0, w, 130.0, 0xb3000000, 0x00000000);
    g.vgradient(0.0, h - 170.0, w, 170.0, 0x00000000, 0xcc000000);
    let tt = g.fit(F::Semi, 28.0, title, w - 96.0);
    g.text(F::Semi, 28.0, &tt, 48.0, 62.0, color::WHITE, Align::Left);
    let frac = if dur > 0.0 { (t / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let (x, y, bw) = (48.0, h - 92.0, w - 96.0);
    g.pill(x, y, bw, 8.0, 4.0, color::TEXT3);
    g.pill(x, y, (bw * frac).max(8.0), 8.0, 4.0, 0xf2ffffff);
    g.text(F::Med, saranpod_ui::design::size::CAPTION, &mmss(t), x, y - 16.0, 0xccffffff, Align::Left);
    if dur > 0.0 {
        g.text(F::Med, saranpod_ui::design::size::CAPTION, &format!("-{}", mmss(dur - t)), x + bw, y - 16.0, 0xccffffff, Align::Right);
    }
    if paused {
        g.text(F::Bold, 40.0, "Paused", w / 2.0, h / 2.0 + 14.0, color::WHITE, Align::Center);
    }
    let _ = wd::FG;
    let mut right: Vec<(String, String)> = vec![];
    if tv {
        right.push(("X".into(), "Play on TV".into()));
    }
    right.push(("A".into(), if paused { "Play" } else { "Pause" }.into()));
    ui.hints_bar(&[("B".into(), "Close".into()), ("LEFT RIGHT".into(), "10 s".into()), ("L1 R1".into(), "1 min".into())], &right);
}
