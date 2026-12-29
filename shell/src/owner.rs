//! What the passcode guards on Home: the lock screen, opening an app that is new here, and
//! changing the code itself. (The code and its screen: ui/src/lock.rs. Off until one is chosen.)
use crate::App;
use saranpod_ui::app::K;
use saranpod_ui::conf;
use saranpod_ui::gfx::Gfx;
use saranpod_ui::lock::{self, Ask, Pad, Said};
use sdl2::event::Event;
use sdl2::joystick::HatState;
use std::path::Path;

/// What happens once the code was right.
#[derive(Clone, PartialEq)]
pub enum Then {
    Unlock,
    Open(String), // this app, from now on without asking
    Change,       // choose another code
    Chosen,       // a new code is kept
    TurnOff,
}

/// The apps (their launch.sh, one a line) that were here when the code was chosen, and the
/// ones allowed since.
const KNOWN: &str = "known-apps";

fn known() -> Option<String> {
    std::fs::read_to_string(conf::private(KNOWN)).ok()
}

fn all_apps() -> Vec<String> {
    let dirs = [crate::CARD_APPS, crate::APPS_DIR, crate::STORE_APPS, crate::FIRMWARE_APPS];
    dirs.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path().join("launch.sh")).filter(|p| p.exists()).map(|p| p.to_string_lossy().into_owned()).collect()
}

/// An app nobody allowed: copied onto the card since the code was chosen. The Store's own
/// installs are known to it, and Saran's and the firmware's belong here.
pub fn is_new(launch: &str) -> bool {
    if !lock::is_set() || launch.starts_with(crate::MUSIC_PAK) || launch.starts_with(crate::FIRMWARE_APPS) {
        return false;
    }
    let listed = known().is_none_or(|t| t.lines().any(|l| l == launch));
    let store = Path::new(launch).parent().filter(|_| launch.starts_with(crate::STORE_APPS)).and_then(saran_sandbox::check).is_some();
    !listed && !store
}

fn allow(launch: &str) {
    let _ = conf::write_private(&conf::private(KNOWN), &format!("{}{launch}\n", known().unwrap_or_default()));
}

/// Settings › Passcode.
pub fn choose(app: &mut App) {
    if lock::is_set() {
        app.ask_owner("To change it, the one you have now", Then::Change);
    } else {
        app.pad = Some((Pad::new(Ask::New), Then::Chosen));
    }
}

pub fn turn_off(app: &mut App) {
    app.ask_owner("To turn it off", Then::TurnOff);
}

/// Locked, and nothing asks for the code yet: the lock screen, over whatever was open.
pub fn ask_if_locked(app: &mut App) -> bool {
    if !lock::locked() || matches!(app.pad, Some((_, Then::Unlock))) {
        return false;
    }
    app.pad = Some((Pad::new(Ask::Unlock), Then::Unlock));
    (app.cc, app.a_down, app.home_edit, app.wmove) = (None, None, false, false);
    true
}

/// A press while the code is asked for: true if it was one (then it is for nobody else).
pub fn event(app: &mut App, e: &Event) -> bool {
    let k = match e {
        Event::JoyButtonDown { button_idx, .. } => K::from_button(*button_idx),
        Event::JoyHatMotion { state, .. } => match state {
            HatState::Up => Some(K::Up),
            HatState::Down => Some(K::Down),
            HatState::Left => Some(K::Left),
            HatState::Right => Some(K::Right),
            _ => None,
        },
        Event::JoyButtonUp { .. } => None,
        _ => return false,
    };
    if let (Some(k), Some((pad, _))) = (k, app.pad.as_mut()) {
        if pad.press(k) == Said::Cancel {
            app.pad = None;
        }
    }
    true
}

/// Every pass: true when the screen changed.
pub fn tick(app: &mut App) -> bool {
    let Some((pad, _)) = app.pad.as_mut() else { return false };
    match pad.tick() {
        Said::Nothing => return false,
        Said::Right => {}
        _ => return true,
    }
    let Some((_, then)) = app.pad.take() else { return true };
    match then {
        Then::Unlock => {}
        Then::Open(launch) => {
            allow(&launch);
            app.launch_pak(&launch);
        }
        Then::Change => app.pad = Some((Pad::new(Ask::New), Then::Chosen)),
        Then::Chosen => {
            if known().is_none() {
                let _ = conf::write_private(&conf::private(KNOWN), &all_apps().iter().map(|a| format!("{a}\n")).collect::<String>());
            }
            app.toast("Passcode is on");
        }
        Then::TurnOff => {
            lock::turn_off();
            let _ = std::fs::remove_file(conf::private(KNOWN));
            app.toast("Passcode is off");
        }
    }
    true
}

pub fn draw(g: &mut Gfx, app: &mut App) {
    let wall = crate::wallpaper(app, None);
    let Some((pad, _)) = &app.pad else { return };
    pad.draw(g, wall.as_deref(), app.theme.accent, &app.music);
}
