//! A Saran app's window: the screen, buttons (with held-key repeat), the backdrop, hints and
//! title, in Saran's design. Used by saranpod-paks and by apps from the Saran Store.
use crate::design::size;
use crate::design::color;
use crate::gfx::{self, Align, F, Gfx, H, W};
use crate::sys::Sys;
use crate::theme::Theme;
use crate::widgets as wd;
use sdl2::event::Event;
use sdl2::joystick::HatState;
use sdl2::pixels::PixelFormatEnum;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;


// ---------------------------------------------------------------- signals

static SIG: AtomicI32 = AtomicI32::new(0);
static USR1: AtomicI32 = AtomicI32::new(0);

extern "C" fn on_sig(s: libc::c_int) {
    if s == libc::SIGUSR1 {
        USR1.fetch_add(1, Ordering::SeqCst);
    } else {
        SIG.store(s, Ordering::SeqCst);
    }
}

pub fn install_signals() {
    unsafe {
        libc::signal(libc::SIGTERM, on_sig as extern "C" fn(libc::c_int) as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_sig as extern "C" fn(libc::c_int) as libc::sighandler_t);
        libc::signal(libc::SIGUSR1, on_sig as extern "C" fn(libc::c_int) as libc::sighandler_t);
    }
}

/// Exit code for a pending SIGINT (130) / SIGTERM (143).
pub fn signalled() -> Option<i32> {
    match SIG.load(Ordering::SeqCst) {
        0 => None,
        s if s == libc::SIGINT => Some(130),
        _ => Some(143),
    }
}

pub fn take_usr1() -> bool {
    USR1.swap(0, Ordering::SeqCst) > 0
}

// ---------------------------------------------------------------- window, input, backdrop

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum K {
    A,
    B,
    X,
    Y,
    L1,
    R1,
    Select,
    Start,
    Menu,
    Up,
    Down,
    Left,
    Right,
    /// Not a press: the app is back on the screen after being hidden, and draws itself again
    /// (its clock, and anything that changed meanwhile).
    Shown,
}

impl K {
    pub fn from_name(s: &str) -> Option<K> {
        Some(match s {
            "A" => K::A,
            "B" => K::B,
            "X" => K::X,
            "Y" => K::Y,
            "L1" => K::L1,
            "R1" => K::R1,
            "SELECT" => K::Select,
            "START" => K::Start,
            "MENU" => K::Menu,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            K::A => "A",
            K::B => "B",
            K::X => "X",
            K::Y => "Y",
            K::L1 => "L1",
            K::R1 => "R1",
            K::Select => "SELECT",
            K::Start => "START",
            K::Menu => "MENU",
            _ => "",
        }
    }
    pub fn from_button(b: u8) -> Option<K> {
        Some(match b {
            0 => K::B,
            1 => K::A,
            2 => K::Y,
            3 => K::X,
            4 => K::L1,
            5 => K::R1,
            6 => K::Select,
            7 => K::Start,
            8 => K::Menu,
            _ => return None,
        })
    }
}

pub struct Ui {
    _sdl: sdl2::Sdl,
    canvas: sdl2::render::Canvas<sdl2::video::Window>,
    tex: sdl2::render::Texture<'static>,
    pump: sdl2::EventPump,
    _sticks: Vec<sdl2::joystick::Joystick>,
    pub g: Gfx,
    pub accent: u32,
    pub sys: Sys,
    pub wp: Option<Pixmap>,
    held: Option<(K, Instant)>,
    last_rep: Instant,
    began: Instant, // the work on this frame
    /// The app is told of Menu (and a ringing alarm) and calls `leave` itself: a player first
    /// lets go of the speaker.
    pub own_menu: bool,
}

impl Ui {
    pub fn new() -> Ui {
        install_signals();
        let cfg = crate::conf::text(crate::conf::THEME);
        let get = |k: &str, d: bool| cfg.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim() == "1").unwrap_or(d);
        crate::set_12h(get("clock12", false));
        let mut theme = Theme::load(get("follow_theme", false));
        let wp = if get("wallpaper", true) { theme.wallpaper(None).map(std::sync::Arc::unwrap_or_clone) } else { None };

        let sdl = sdl2::init().expect("sdl");
        let video = sdl.video().expect("video");
        let joy = sdl.joystick().expect("joystick");
        let sticks: Vec<_> = (0..joy.num_joysticks().unwrap_or(0)).filter_map(|i| joy.open(i).ok()).collect();
        let win = video.window("Saran", W, H).fullscreen_desktop().build().expect("window");
        let canvas = win.into_canvas().accelerated().present_vsync().build().expect("canvas");
        let tc = Box::leak(Box::new(canvas.texture_creator()));
        let tex = tc.create_texture_streaming(PixelFormatEnum::ABGR8888, W, H).expect("texture");
        let pump = sdl.event_pump().expect("events");
        let font_dir = std::env::var("SARANPOD_FONTS").unwrap_or_else(|_| "/usr/saranpod/SaranPod.pak/res/fonts".into());
        let g = Gfx::new(gfx::Fonts::load(&font_dir));
        Ui { _sdl: sdl, canvas, tex, pump, _sticks: sticks, g, accent: theme.accent, sys: Sys::new(), wp, held: None, last_rep: Instant::now(), began: Instant::now(), own_menu: false }
    }

    /// SDL, for an app that also needs sound (`sdl().audio()`).
    pub fn sdl(&self) -> &sdl2::Sdl {
        &self._sdl
    }

    pub fn present(&mut self) {
        // (over the picture only for now: an app may draw on it again, or change just a part)
        let under = crate::hud::on().then(|| self.g.px.clone());
        if under.is_some() {
            crate::hud::draw(&mut self.g);
        }
        self.g.maybe_shot();
        crate::filter::through(self.g.px.data(), |px| self.tex.update(None, px, (W * 4) as usize).ok());
        self.canvas.copy(&self.tex, None, None).ok();
        self.canvas.present();
        if let Some(p) = under {
            self.g.px = p;
            crate::hud::frame(self.began.elapsed().as_secs_f32() * 1000.0);
        }
        self.began = Instant::now();
    }

    /// Key presses, waiting up to `wait` for the first one. Holding the d-pad repeats.
    pub fn keys(&mut self, wait: Duration) -> Vec<K> {
        let mut out = test_keys();
        let mut evs = vec![];
        if out.is_empty() {
            let w = match self.held {
                Some(_) => wait.min(Duration::from_millis(40)),
                None if wd::rail_busy() => wait.min(Duration::from_millis(30)), // the rail is folding
                None => wait,
            };
            crate::sys::input_wait(w.as_millis().max(1) as i32);
        }
        self.began = Instant::now();
        evs.extend(self.pump.poll_iter());
        for e in evs {
            match e {
                Event::JoyButtonDown { button_idx, .. } => {
                    wd::rail_show(); // a face button: the dock comes back
                    out.extend(K::from_button(button_idx))
                }
                Event::JoyHatMotion { state, .. } => {
                    wd::rail_moved_dir(match state {
                        HatState::Up | HatState::LeftUp | HatState::RightUp => -1,
                        HatState::Down | HatState::LeftDown | HatState::RightDown => 1,
                        _ => 0,
                    });
                    let k = match state {
                        HatState::Up => Some(K::Up),
                        HatState::Down => Some(K::Down),
                        HatState::Left => Some(K::Left),
                        HatState::Right => Some(K::Right),
                        _ => None,
                    };
                    self.held = k.map(|k| (k, Instant::now()));
                    out.extend(k);
                }
                Event::Quit { .. } => SIG.store(libc::SIGTERM, Ordering::SeqCst),
                _ => {}
            }
        }
        // an alarm rings: make way for Home, which shows it
        if crate::alarm::ringing().is_some() {
            if self.own_menu {
                return vec![K::Menu];
            }
            if self.leave() {
                return vec![K::Shown];
            }
        }
        if out.contains(&K::Menu) && !self.own_menu && self.leave() {
            return vec![K::Shown]; // Menu was "leave it open", not a press for the app
        }
        if let Some((k, t)) = self.held {
            if t.elapsed() > Duration::from_millis(380) && self.last_rep.elapsed() > Duration::from_millis(85) {
                self.last_rep = Instant::now();
                out.push(k);
            }
        }
        out
    }

    /// Menu: hide behind Home until picked again. False where hiding isn't possible (Menu is
    /// then the app's own, and closes it).
    pub fn leave(&mut self) -> bool {
        use crate::park::{hide, Back};
        match hide(self.g.px.data(), W, H) {
            Back::Cannot => return false,
            Back::Closed => SIG.store(libc::SIGTERM, Ordering::SeqCst),
            Back::Shown => {
                // presses made in the meantime were for Home, not for us
                for _ in self.pump.poll_iter() {}
                self.held = None;
                // the same picture again, on both of the screen's pages
                for _ in 0..2 {
                    self.canvas.copy(&self.tex, None, None).ok();
                    self.canvas.present();
                }
            }
        }
        true
    }

    /// The d-pad press being handled is a new press, not a held repeat.
    pub fn fresh(&self) -> bool {
        self.held.map(|(_, t)| t.elapsed() < Duration::from_millis(380)).unwrap_or(true)
    }

    /// Wallpaper (dimmed) or Saran's glow, and the status bar.
    pub fn backdrop(&mut self, status: bool, shade: u32) {
        wd::backdrop(&mut self.g, self.wp.as_ref(), self.accent, shade);
        if status {
            wd::status(&mut self.g, &self.sys, 48.0, W as f32 - 48.0);
        }
    }

    pub fn hints(&mut self, left: &[(String, String)], right: &[(String, String)]) {
        let l: Vec<(&str, &str)> = left.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let r: Vec<(&str, &str)> = right.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        wd::rail_hints(&mut self.g, &l, &r);
    }

    /// The old bottom hint bar, for screens the rail would cover (a playing video).
    pub fn hints_bar(&mut self, left: &[(String, String)], right: &[(String, String)]) {
        let l: Vec<(&str, &str)> = left.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let r: Vec<(&str, &str)> = right.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        wd::hints(&mut self.g, &l, &r);
    }

    /// Big glass title, like the rest of Saran.
    pub fn title(&mut self, t: &str, align: &str) {
        if t.is_empty() {
            return;
        }
        let t = self.g.fit(F::Bold, size::TITLE2, t, W as f32 - 96.0);
        match align {
            "center" => {
                self.g.glass_text(F::Bold, size::TITLE1, &t, W as f32 / 2.0, 126.0, color::WHITE, Align::Center);
            }
            "right" => {
                self.g.glass_text(F::Bold, size::TITLE1, &t, W as f32 - 48.0, 126.0, color::WHITE, Align::Right);
            }
            _ => {
                self.g.glass_text(F::Bold, size::TITLE1, &t, 48.0, 126.0, color::WHITE, Align::Left);
            }
        }
    }
}

/// Test presses from /tmp/saranpod_cmd (the same words the home screen understands).
fn test_keys() -> Vec<K> {
    let Ok(t) = std::fs::read_to_string("/tmp/saranpod_cmd") else { return vec![] };
    let _ = std::fs::remove_file("/tmp/saranpod_cmd");
    t.split_whitespace()
        .filter_map(|w| match w {
            "up" => Some(K::Up),
            "down" => Some(K::Down),
            "left" => Some(K::Left),
            "right" => Some(K::Right),
            w => K::from_name(&w.to_ascii_uppercase()),
        })
        .collect()
}

