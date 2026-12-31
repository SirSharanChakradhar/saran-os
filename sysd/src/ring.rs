//! Ringing: an alarm or the timer came due (saranpod_hw::alarm). Home shows it; the sound, the
//! buzz and bringing Home back from a game are done here, because this is what always runs.
use crate::{buzz, hw, log, home_shown};
use hw::alarm::{self, What};
use std::fs;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

const MUSIC: &str = "/usr/saranpod/SaranPod Music.pak/saranpod-music";
const RATE: usize = 22050;
/// One round of the bell, and how loud the first, second and later rounds are.
const ROUND: f32 = 2.4;
const RISE: [f32; 4] = [0.25, 0.45, 0.7, 1.0];

static BUSY: AtomicBool = AtomicBool::new(false);

/// Each second: does anything ring now?
pub fn check(last: &mut i64) {
    let due = alarm::due(last, alarm::now());
    let Some((what, late)) = alarm::called().then_some((What::Find, false)).or(due) else { return };
    let name = match &what {
        What::Alarm(t) => format!("alarm {t}"),
        What::Timer => "timer".into(),
        What::Find => "Find my Brick".into(),
        // the sleep timer: whatever plays is paused, and nothing rings
        What::Sleep => {
            log("the timer stops the music");
            return super::media("pause");
        }
    };
    if late {
        log(&format!("{name} missed: the Brick was asleep or off"));
        return missed(&what);
    }
    log(&format!("{name} rings"));
    alarm::ring(&what);
    // (one already ringing goes on with the new name)
    if !BUSY.swap(true, Ordering::SeqCst) {
        std::thread::spawn(move || {
            sound(&what);
            BUSY.store(false, Ordering::SeqCst);
        });
    }
}

/// Menu while it rings and Home still isn't there: something that can't be paused has the
/// screen (it may have its own Menu). Then Menu is the way to stop it.
pub fn menu() {
    if alarm::ringing().is_some() {
        std::thread::spawn(|| {
            sleep(Duration::from_secs(4));
            if !home_shown() && alarm::ringing().is_some() {
                log("stopped with Menu");
                alarm::stop();
            }
        });
    }
}

fn missed(what: &What) {
    let (title, body) = match what {
        What::Alarm(t) => ("Missed alarm", format!("It was set for {t}")),
        What::Find => ("Find my Brick", "Somebody looked for it here".into()),
        _ => ("Timer done", "It ended a while ago".into()),
    };
    // (ui/src/notify.rs has the line's format; nothing in these words needs escaping)
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open("/tmp/saran-notify.jsonl") {
        let _ = writeln!(f, "{{\"app\":\"Clock\",\"glyph\":\"recent\",\"title\":\"{title}\",\"body\":\"{body}\",\"t\":{}}}", alarm::now());
    }
}

fn sound(what: &What) {
    // Home comes to the front: an app of Saran's hides by itself, a game or pak is paused
    if !home_shown() {
        let ok = Command::new("/usr/saranpod/bin/saran-keeper").arg("pause").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        log(&format!("an app has the screen: {}", if ok { "paused" } else { "not paused from here" }));
    }
    let files: Vec<String> = (0..RISE.len()).map(|i| format!("/tmp/saran-bell-{i}.wav")).collect();
    for (f, k) in files.iter().zip(RISE) {
        let _ = fs::write(f, wav(&bell(k)));
    }
    // heard whatever the volume or the side switch say; both are put back after
    let was = hw::load();
    let own = was.jack || was.sink != hw::SINK_DEVICE;
    // (a lost Brick is as loud as it gets)
    let set = if *what == What::Find { Some("high".into()) } else { hw::conf::get(hw::conf::APPS, "alarm_volume") };
    let level = level(set.as_deref(), own);
    hw::update(|s| {
        s.mute = false;
        s.set_volume(level);
    });
    let t = Instant::now();
    let mut n = 0;
    while alarm::ringing().is_some() {
        if t.elapsed() > Duration::from_secs(alarm::RING_SECS as u64) {
            log("nobody stopped it");
            alarm::stop();
            missed(what);
            break;
        }
        play(&files[n.min(files.len() - 1)]);
        n += 1;
        buzz();
        let next = t + Duration::from_secs_f32(ROUND * n as f32);
        while Instant::now() < next && alarm::ringing().is_some() {
            sleep(Duration::from_millis(50));
        }
    }
    send("{\"cmd\":\"hush\"}");
    let muted = fs::read_to_string("/sys/class/gpio/gpio243/value").map_or(was.mute, |v| v.trim() == "1");
    hw::update(|s| {
        // (headphones that came or went meanwhile: each has its own volume, both go back)
        (s.speaker, s.headphones, s.mute) = (was.speaker, was.headphones, muted);
    });
    files.iter().for_each(|f| { let _ = fs::remove_file(f); });
    log("quiet again");
}

/// The alarm's own volume (Settings › Apps › Clock); in headphones, half of it.
fn level(set: Option<&str>, own: bool) -> i32 {
    let v = match set {
        Some("low") => 8,
        Some("high") => 19,
        _ => 14,
    };
    if own { v / 2 } else { v }
}

fn send(json: &str) -> bool {
    Command::new(MUSIC).arg("--send").arg(json).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Over whatever plays, through Saran Music's player; straight to the speaker without it
/// (nobody signed in to a music server).
fn play(file: &str) {
    if !send(&format!("{{\"cmd\":\"announce\",\"file\":\"{file}\"}}")) {
        if let Ok(mut c) = Command::new("aplay").args(["-q", file]).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            std::thread::spawn(move || c.wait());
        }
    }
}

/// A small temple bell, three times: a few partials, each fading at its own pace.
fn bell(loud: f32) -> Vec<i16> {
    const NOTES: [(f32, f32); 3] = [(0.0, 784.0), (0.42, 988.0), (0.84, 1175.0)]; // G5 B5 D6
    const PARTIALS: [(f32, f32, f32); 5] = [(0.5, 0.35, 1.6), (1.0, 1.0, 2.6), (2.0, 0.55, 3.8), (2.76, 0.35, 5.5), (5.4, 0.18, 9.0)];
    let n = (RATE as f32 * ROUND) as usize;
    let mut v = vec![0f32; n];
    for (at, hz) in NOTES {
        let s0 = (at * RATE as f32) as usize;
        for (i, x) in v.iter_mut().enumerate().skip(s0) {
            let t = (i - s0) as f32 / RATE as f32;
            let hit = (t / 0.004).min(1.0); // no click
            *x += hit * PARTIALS.iter().map(|(r, a, d)| a * (-t * d).exp() * (std::f32::consts::TAU * hz * r * t).sin()).sum::<f32>();
        }
    }
    let top = v.iter().fold(0f32, |m, x| m.max(x.abs())).max(0.001);
    let tail = (RATE as f32 * 0.15) as usize;
    v.iter().enumerate().map(|(i, x)| (x / top * loud * ((n - i) as f32 / tail as f32).min(1.0) * 30000.0) as i16).collect()
}

/// 16-bit mono WAV, as the music player reads it.
fn wav(s: &[i16]) -> Vec<u8> {
    let n = s.len() as u32 * 2;
    let mut b = Vec::with_capacity(44 + n as usize);
    b.extend(b"RIFF");
    b.extend((36 + n).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend([1, 0, 1, 0]); // PCM, one channel
    b.extend((RATE as u32).to_le_bytes());
    b.extend((RATE as u32 * 2).to_le_bytes());
    b.extend([2, 0, 16, 0]);
    b.extend(b"data");
    b.extend(n.to_le_bytes());
    b.extend(s.iter().flat_map(|x| x.to_le_bytes()));
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bell() {
        let (soft, full) = (bell(RISE[0]), bell(1.0));
        let top = |v: &[i16]| v.iter().map(|x| x.unsigned_abs()).max().unwrap();
        assert_eq!(full.len(), (RATE as f32 * ROUND) as usize);
        assert!((29000..=30000).contains(&top(&full)) && top(&soft) < 7600);
        assert!(full[0] == 0 && full.last().unwrap().abs() < 60, "it would click");
        let w = wav(&full);
        assert_eq!((w.len(), &w[..4], &w[36..40]), (44 + full.len() * 2, &b"RIFF"[..], &b"data"[..]));
        if let Ok(f) = std::env::var("BELL") {
            fs::write(f, w).unwrap();
        }
    }

    #[test]
    fn loudness() {
        assert_eq!([level(None, false), level(Some("low"), false), level(Some("high"), true)], [14, 8, 9]);
    }
}
