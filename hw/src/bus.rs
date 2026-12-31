//! Saran's services talk over Unix sockets in /tmp/saran-run, a folder of its own so that an
//! app's jail can share it: a service that starts later still shows up inside the jail.
//! The old names (/tmp/saranpod-….sock) stay as links.
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};

pub const RUN: &str = "/tmp/saran-run";
/// Store apps run as users from here up (see saran-sandbox).
pub const APP_UID: u32 = 20000;
/// The picture a hidden app leaves for the app switcher, RGBA.
pub const CARD_PIC: (u32, u32) = (600, 450);
/// A hidden app's exit code for "start me again": the look, colours or wallpaper changed
/// while it was hidden (ui/src/park.rs, saran-keeper).
pub const AGAIN: i32 = 89;
/// Select held this long, in any app or game: Control Centre.
pub const HOLD_SELECT: std::time::Duration = std::time::Duration::from_millis(600);
/// There while Home waits behind one of Saran's own apps: it runs, but the app has the screen.
/// Says which one (the command that opened it).
pub const HOME_BEHIND: &str = "/tmp/saran-home-behind";

/// Listen on `link` (/tmp/saranpod-music.sock): the socket itself lives in /tmp/saran-run.
/// Anyone may connect; what an app may ask for is the service's to check (`from_app`).
pub fn listen(link: &str) -> std::io::Result<UnixListener> {
    std::fs::create_dir_all(RUN)?;
    std::fs::set_permissions(RUN, std::fs::Permissions::from_mode(0o755))?;
    let real = format!("{RUN}/{}", link.rsplit('/').next().unwrap_or(link));
    let _ = std::fs::remove_file(&real);
    let l = UnixListener::bind(&real)?;
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o666))?;
    let _ = std::fs::remove_file(link);
    symlink(&real, link)?;
    Ok(l)
}

/// The other end is a jailed app, not part of Saran (the kernel says who it is). When it
/// can't be told, it is treated as an app.
pub fn from_app(s: &UnixStream) -> bool {
    let mut c = libc::ucred { pid: 0, uid: u32::MAX, gid: u32::MAX };
    let mut n = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut c as *mut _ as *mut libc::c_void, &mut n) };
    r != 0 || c.uid >= APP_UID
}

/// This program is running inside an app's jail.
pub fn jailed() -> bool {
    std::env::var_os("SARAN_SANDBOX").is_some()
}
