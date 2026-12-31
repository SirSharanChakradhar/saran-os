//! Developer mode's readout in a corner of the screen: frame rate, frame time, processor,
//! memory, temperature, battery, Wi-Fi. Home, Music, Fitness and the Store apps all draw it from
//! here; what it shows and where is chosen in Settings › Developer (settings/dev-hud).

use crate::design::{color, size};
use crate::gfx::{Align, Gfx, F, H, W};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// To begin with: the few that say how fast it is (all of them hide a corner of Home).
const FIRST: &str = "fps,frame,cpu,temp";
const FILE: &str = "dev-hud";

/// What it can show: (key, its name in Settings, its name on the screen).
pub const ITEMS: [(&str, &str, &str); 7] = [
    ("fps", "Frame rate", "FPS"),
    ("frame", "Frame time", "Frame"),
    ("cpu", "Processor", "CPU"),
    ("mem", "Memory", "Memory"),
    ("temp", "Temperature", "Temp"),
    ("batt", "Battery", "Battery"),
    ("wifi", "Wi-Fi signal", "Wi-Fi"),
];
pub const PLACES: [&str; 4] = ["Top left", "Top right", "Bottom left", "Bottom right"];

#[derive(Clone, PartialEq, Debug)]
pub struct Hud {
    pub on: bool,
    pub place: usize,
    pub show: Vec<bool>, // as ITEMS
}

fn parse(t: Option<&str>) -> Hud {
    let get = |k: &str| t.unwrap_or("").lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::trim);
    Hud {
        // (up to 1.2.7 the file just being there meant on)
        on: t.is_some() && get("on") != Some("0"),
        place: get("place").and_then(|v| v.parse().ok()).filter(|&p| p < PLACES.len()).unwrap_or(2),
        show: ITEMS.iter().map(|i| get("show").unwrap_or(FIRST).split(',').any(|x| x == i.0)).collect(),
    }
}

impl Hud {
    fn text(&self) -> String {
        let show: Vec<&str> = ITEMS.iter().zip(&self.show).filter(|x| *x.1).map(|x| x.0 .0).collect();
        format!("on={}\nplace={}\nshow={}\n", self.on as u8, self.place, show.join(","))
    }
}

struct State {
    cfg: Hud,
    read: Option<Instant>,
    frames: VecDeque<Instant>,
    ms: f32,
    facts: Vec<String>, // as ITEMS, the two about frames left empty
    looked: Option<Instant>,
    cpu: (u64, u64), // busy, all
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = s.get_or_insert_with(|| State { cfg: parse(None), read: None, frames: VecDeque::new(), ms: 0.0, facts: vec![], looked: None, cpu: (0, 0) });
    if s.read.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
        s.read = Some(Instant::now());
        s.cfg = parse(std::fs::read_to_string(crate::conf::settings(FILE)).ok().as_deref());
    }
    f(s)
}

pub fn get() -> Hud {
    with(|s| s.cfg.clone())
}

pub fn set(h: Hud) {
    let _ = crate::conf::write(FILE, &h.text());
    with(|s| s.cfg = h);
}

pub fn on() -> bool {
    with(|s| s.cfg.on)
}

/// A frame is on the screen; it took `ms` to make.
pub fn frame(ms: f32) {
    with(|s| s.ms = ms);
    tick();
}

/// A frame of a movement is on the screen (made from pictures already drawn).
pub fn tick() {
    with(|s| {
        s.frames.push_back(Instant::now());
        while s.frames.len() > 60 {
            s.frames.pop_front();
        }
    });
}

/// Frames a second while something moves. Saran draws only what changes, so nothing moving is
/// "still", not a slow screen.
fn rate(ago: &[f32]) -> Option<f32> {
    // seconds ago, oldest first: the last run of frames close together, within a second
    let mut run = 0;
    for w in ago.windows(2).rev() {
        if w[0] > 1.0 || w[0] - w[1] > 0.2 {
            break;
        }
        run += 1;
    }
    let (first, last) = (ago.get(ago.len().checked_sub(run + 1)?)?, ago.last()?);
    (run >= 3 && *last < 0.5).then(|| run as f32 / (first - last).max(0.001))
}

fn facts(cpu: &mut (u64, u64)) -> Vec<String> {
    let r = |p: &str| std::fs::read_to_string(p).unwrap_or_default().trim().to_string();
    let n = |p: &str| r(p).parse::<f32>().unwrap_or(0.0);
    let stat: Vec<u64> = r("/proc/stat").lines().next().unwrap_or("").split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    let all: u64 = stat.iter().sum();
    let busy = all - stat.get(3).unwrap_or(&0) - stat.get(4).unwrap_or(&0);
    let pct = if cpu.1 > 0 && all > cpu.1 { format!("{}%  ", busy.saturating_sub(cpu.0) * 100 / (all - cpu.1)) } else { String::new() };
    *cpu = (busy, all);
    let mem = r("/proc/meminfo").lines().find(|l| l.starts_with("MemAvailable")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) / 1024;
    let (batt, charging) = saranpod_hw::battery();
    // "wlan0: 0000   70.  -40.  -256 …": the third number is the level in dBm
    let dbm = r("/proc/net/wireless").lines().find(|l| l.trim_start().starts_with("wlan")).and_then(|l| Some(l.split_whitespace().nth(3)?.trim_end_matches('.').to_string()));
    vec![
        String::new(),
        String::new(),
        format!("{pct}{:.0} MHz", n("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq") / 1000.0),
        format!("{mem} MB free"),
        format!("{:.0} °C", n("/sys/class/thermal/thermal_zone0/temp") / 1000.0),
        format!("{batt}%  {:.2} V{}", n("/sys/class/power_supply/axp2202-battery/voltage_now") / 1e6, if charging { " +" } else { "" }),
        dbm.map_or("off".into(), |d| format!("{d} dBm")),
    ]
}

const LINE: f32 = 32.0;
const WIDE: f32 = 330.0;

/// Draw it, last of all.
pub fn draw(g: &mut Gfx) {
    let Some((place, lines)) = with(|s| {
        if !s.cfg.on || !s.cfg.show.contains(&true) {
            return None;
        }
        if s.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            s.looked = Some(Instant::now());
            s.facts = facts(&mut s.cpu);
        }
        let ago: Vec<f32> = s.frames.iter().map(|t| t.elapsed().as_secs_f32()).collect();
        let lines: Vec<(&str, String)> = ITEMS
            .iter()
            .enumerate()
            .filter(|(i, _)| s.cfg.show[*i])
            .map(|(i, it)| {
                (it.2, match i {
                    0 => rate(&ago).map_or("still".into(), |r| format!("{r:.0}")),
                    1 => format!("{:.0} ms", s.ms),
                    _ => s.facts[i].clone(),
                })
            })
            .collect();
        Some((s.cfg.place, lines))
    }) else {
        return;
    };
    let _keep = crate::mode::as_is(); // the same in light and dark
    let h = lines.len() as f32 * LINE + 20.0;
    let x = if place % 2 == 0 { 16.0 } else { W as f32 - 16.0 - WIDE };
    let y = if place < 2 { 16.0 } else { H as f32 - 16.0 - h };
    g.pill(x, y, WIDE, h, 18.0, color::SCRIM_BAR);
    for (i, (name, v)) in lines.iter().enumerate() {
        let base = y + 10.0 + LINE * i as f32 + 25.0;
        g.text(F::Med, size::CAPTION, name, x + 18.0, base, color::ON_ART2, Align::Left);
        g.text(F::Semi, size::CAPTION, v, x + WIDE - 18.0, base, color::GREEN, Align::Right);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rate_is_of_what_moves() {
        let run: Vec<f32> = (0..20).rev().map(|i| 0.01 + i as f32 / 30.0).collect(); // 30 a second
        assert!((rate(&run).unwrap() - 30.0).abs() < 0.5);
        let old: Vec<f32> = run.iter().map(|t| t + 2.0).collect();
        assert_eq!(rate(&old), None); // it stopped
        assert_eq!(rate(&[3.0, 2.0, 1.0, 0.0]), None); // the readout's own once a second
        assert_eq!(rate(&[]), None);
        // a pause, then moving again: only the last run counts
        let mut two = vec![0.95, 0.9];
        two.extend((0..10).rev().map(|i| i as f32 / 20.0));
        assert!((rate(&two).unwrap() - 20.0).abs() < 0.5);
    }

    #[test]
    fn kept_and_read_back() {
        assert!(!parse(None).on && parse(Some("1")).on); // the older file
        let mut h = parse(Some("1"));
        assert!(h.show.iter().filter(|s| **s).count() == 4 && h.place == 2);
        (h.on, h.place, h.show[2]) = (false, 1, false);
        assert_eq!(parse(Some(&h.text())), h);
        h.show = vec![false; ITEMS.len()];
        assert_eq!(parse(Some(&h.text())), h);
    }
}
