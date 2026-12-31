//! The coach's voice and beeps. The spoken phrases are made ahead of time on a computer
//! with Piper (the same voices Saran uses) and kept in a voice pack on the SD card:
//! running Piper on the Brick during a workout, with the screen animating and the
//! processor at full speed, was too much for it. Missing phrases fall back to a beep.
//! Everything plays through Saran Music's player ("announce"), the one place sound comes
//! from: music keeps playing underneath, quieter, while the coach talks.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const MUSIC: &str = "/usr/saranpod/SaranPod Music.pak/saranpod-music";
pub const DATA: &str = "/mnt/SDCARD/Saran/Data/fitness";
/// Where phrases are looked for: a pack of your own first, then the one from the Store.
const PACKS: [&str; 2] = ["/mnt/SDCARD/Saran/Data/fitness/voice", "/mnt/SDCARD/Apps/coach-voice/voice"];
const BEEPS: &str = "/tmp/saran-fit";

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lang {
    En,
    Te,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Te => "te",
        }
    }
}

pub struct Coach {
    tx: Sender<PathBuf>,
    pub voice: bool,
    pub beeps: bool,
    busy_until: Instant,
    ready: HashMap<String, PathBuf>, // phrases in the voice packs, by key
}

/// The phrase's file name: FNV-1a of language and text (stable, so the pack made on a
/// computer matches).
pub fn key(text: &str, lang: Lang) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in lang.code().bytes().chain([b'|']).chain(text.bytes()) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Seconds of sound in a 16-bit WAV.
fn wav_secs(p: &Path) -> f32 {
    let Ok(b) = std::fs::read(p) else { return 1.0 };
    if b.len() < 44 {
        return 0.0;
    }
    let rate = u32::from_le_bytes([b[24], b[25], b[26], b[27]]).max(1);
    let ch = u16::from_le_bytes([b[22], b[23]]).max(1) as u32;
    (b.len() as f32 - 44.0) / (rate * ch * 2) as f32
}

fn announce(p: &Path) {
    let req = serde_json::json!({"cmd": "announce", "file": p.to_string_lossy()});
    if saranpod_ui::ipc::running() && saranpod_ui::ipc::request(&req).is_some() {
        return;
    }
    // the player isn't running yet: this starts it
    let _ = Command::new(MUSIC).arg("--send").arg(req.to_string()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

fn worker(rx: Receiver<PathBuf>) {
    while let Ok(p) = rx.recv() {
        announce(&p);
    }
}

/// Short beeps, made once in /tmp: (name, notes as (Hz, ms)).
const SOUNDS: [(&str, &[(f32, u32)]); 5] = [
    ("tick", &[(1240.0, 45)]),
    ("count", &[(880.0, 70)]),
    ("go", &[(660.0, 110), (990.0, 220)]),
    ("rest", &[(784.0, 120), (523.0, 240)]),
    ("done", &[(523.0, 130), (659.0, 130), (784.0, 130), (1046.0, 380)]),
];

fn write_beeps() {
    let _ = std::fs::create_dir_all(BEEPS);
    let rate = 22050u32;
    for (name, notes) in SOUNDS {
        let p = Path::new(BEEPS).join(format!("{name}.wav"));
        if p.exists() {
            continue;
        }
        let mut pcm: Vec<i16> = vec![];
        for (hz, ms) in notes.iter() {
            let n = rate * ms / 1000;
            for i in 0..n {
                let t = i as f32 / rate as f32;
                let env = (1.0 - i as f32 / n as f32).powf(1.6) * (i as f32 / 60.0).min(1.0);
                let s = (t * hz * std::f32::consts::TAU).sin() * 0.7 + (t * hz * 2.0 * std::f32::consts::TAU).sin() * 0.15;
                pcm.push((s * env * 11000.0) as i16);
            }
        }
        let mut b = Vec::with_capacity(44 + pcm.len() * 2);
        let data = (pcm.len() * 2) as u32;
        b.extend(b"RIFF");
        b.extend((36 + data).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(rate.to_le_bytes());
        b.extend((rate * 2).to_le_bytes());
        b.extend(2u16.to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend(data.to_le_bytes());
        for s in pcm {
            b.extend(s.to_le_bytes());
        }
        let _ = std::fs::write(&p, b);
    }
}

const TE_NUM: [&str; 30] = [
    "ఒకటి", "రెండు", "మూడు", "నాలుగు", "ఐదు", "ఆరు", "ఏడు", "ఎనిమిది", "తొమ్మిది", "పది", "పదకొండు", "పన్నెండు", "పదమూడు", "పద్నాలుగు", "పదిహేను", "పదహారు", "పదిహేడు", "పద్దెనిమిది", "పందొమ్మిది", "ఇరవై", "ఇరవై ఒకటి",
    "ఇరవై రెండు", "ఇరవై మూడు", "ఇరవై నాలుగు", "ఇరవై ఐదు", "ఇరవై ఆరు", "ఇరవై ఏడు", "ఇరవై ఎనిమిది", "ఇరవై తొమ్మిది", "ముప్పై",
];

impl Coach {
    pub fn new(voice: bool, beeps: bool) -> Coach {
        write_beeps();
        let (tx, rx) = channel();
        std::thread::spawn(move || worker(rx));
        let mut ready = HashMap::new();
        for e in PACKS.iter().filter_map(|p| std::fs::read_dir(p).ok()).flatten().flatten() {
            if let Some(s) = e.file_name().to_str().and_then(|s| s.strip_suffix(".wav")) {
                ready.entry(s.to_string()).or_insert_with(|| e.path());
            }
        }
        Coach { tx, voice, beeps, busy_until: Instant::now(), ready }
    }

    pub fn has_voice(&self) -> bool {
        !self.ready.is_empty()
    }

    pub fn busy(&self) -> bool {
        Instant::now() < self.busy_until
    }

    /// Say it, if the voice pack has it.
    pub fn say(&mut self, text: &str, lang: Lang) -> bool {
        if !self.voice || text.is_empty() {
            return false;
        }
        let Some(p) = self.ready.get(&key(text, lang)).cloned() else { return false };
        self.busy_until = Instant::now() + Duration::from_secs_f32(wav_secs(&p) + 0.2);
        let _ = self.tx.send(p);
        true
    }

    /// A count: the number spoken (English or Telugu), or a beep if the coach is talking.
    pub fn count(&mut self, n: u32, telugu: bool) {
        if !self.busy() && (1..=30).contains(&n) {
            let (t, l) = if telugu { (TE_NUM[n as usize - 1].to_string(), Lang::Te) } else { (n.to_string(), Lang::En) };
            if self.say(&t, l) {
                return;
            }
        }
        self.beep("count");
    }

    pub fn beep(&mut self, name: &str) {
        if self.beeps {
            let _ = self.tx.send(Path::new(BEEPS).join(format!("{name}.wav")));
        }
    }

    pub fn numbers(telugu: bool, upto: u32) -> Vec<(String, Lang)> {
        (1..=upto.min(30)).map(|n| if telugu { (TE_NUM[n as usize - 1].to_string(), Lang::Te) } else { (n.to_string(), Lang::En) }).collect()
    }

    /// How many of these phrases the voice pack has.
    pub fn ready_count(&self, list: &[(String, Lang)]) -> usize {
        list.iter().filter(|(t, l)| self.ready.contains_key(&key(t, *l))).count()
    }
}
