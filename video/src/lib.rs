//! Video for Saran apps: `Video` opens a file or http URL and decodes it on a thread
//! (csrc/vplay.c, on the Brick's FFmpeg); frames come out as RGBA, scaled to fit a box.
use std::ffi::{CString, c_char, c_double, c_int, c_void};

#[allow(non_camel_case_types)]
type VP = c_void;

extern "C" {
    fn vp_open(url: *const c_char, aurl: *const c_char, box_w: c_int, box_h: c_int, start: c_double, err: *mut c_char) -> *mut VP;
    fn vp_size(v: *mut VP, w: *mut c_int, h: *mut c_int, dur: *mut c_double);
    fn vp_has_audio(v: *mut VP) -> c_int;
    fn vp_state(v: *mut VP) -> c_int;
    fn vp_clock(v: *mut VP) -> c_double;
    fn vp_audio(v: *mut VP, out: *mut i16, n: c_int);
    fn vp_peek(v: *mut VP) -> c_double;
    fn vp_take(v: *mut VP, dst: *mut u8, stride: c_int);
    fn vp_close(v: *mut VP);
}

pub const RATE: i32 = 44100;

pub mod immich;
pub mod invidious;
pub mod player;
pub mod relay;
pub mod shorts;
pub mod tv;

pub struct Video {
    p: *mut VP,
    pub w: u32,
    pub h: u32,
    pub duration: f64,
}

// the C side guards its state with a mutex
unsafe impl Send for Video {}
unsafe impl Sync for Video {}

impl Video {
    /// Open and start decoding at `start` seconds; frames fit inside box_w×box_h. `audio` is
    /// a separate address for the sound, when it doesn't come in the same file.
    pub fn open(url: &str, audio: Option<&str>, box_w: u32, box_h: u32, start: f64) -> Result<Video, String> {
        let u = CString::new(url).map_err(|e| e.to_string())?;
        let a = audio.map(CString::new).transpose().map_err(|e| e.to_string())?;
        let mut err = [0 as c_char; 160];
        let ap = a.as_ref().map_or(std::ptr::null(), |a| a.as_ptr());
        let p = unsafe { vp_open(u.as_ptr(), ap, box_w as c_int, box_h as c_int, start, err.as_mut_ptr()) };
        if p.is_null() {
            let msg = unsafe { std::ffi::CStr::from_ptr(err.as_ptr()) }.to_string_lossy().into_owned();
            return Err(msg);
        }
        let (mut w, mut h, mut d) = (0, 0, 0.0);
        unsafe { vp_size(p, &mut w, &mut h, &mut d) };
        Ok(Video { p, w: w as u32, h: h as u32, duration: d })
    }
    pub fn has_audio(&self) -> bool {
        unsafe { vp_has_audio(self.p) != 0 }
    }
    /// Finished playing everything (true) or failed (Err).
    pub fn finished(&self) -> bool {
        unsafe { vp_state(self.p) != 0 }
    }
    /// Seconds of sound played so far (the clock frames follow), None without sound.
    pub fn clock(&self) -> Option<f64> {
        let t = unsafe { vp_clock(self.p) };
        (t >= 0.0).then_some(t)
    }
    /// Fill interleaved stereo samples (silence when nothing is ready).
    pub fn audio(&self, out: &mut [i16]) {
        unsafe { vp_audio(self.p, out.as_mut_ptr(), (out.len() / 2) as c_int) }
    }
    /// Time of the next ready frame.
    pub fn peek(&self) -> Option<f64> {
        let t = unsafe { vp_peek(self.p) };
        (t >= 0.0).then_some(t)
    }
    /// Take the next frame into `dst` (RGBA, `stride` bytes a row), or drop it with None.
    pub fn take(&self, dst: Option<(&mut [u8], usize)>) {
        match dst {
            Some((buf, stride)) => {
                assert!(buf.len() >= stride * (self.h as usize - 1) + self.w as usize * 4);
                unsafe { vp_take(self.p, buf.as_mut_ptr(), stride as c_int) }
            }
            None => unsafe { vp_take(self.p, std::ptr::null_mut(), 0) },
        }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe { vp_close(self.p) }
    }
}
