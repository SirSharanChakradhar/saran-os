//! The exercise library (moves.json, built in): moves with their key poses, and routines.
use saranpod_ui::design::color;
use crate::figure::{Anchor, Bell, Pose, STAND, View};
use serde_json::Value;

pub struct Cat {
    pub id: String,
    pub name: String,
    pub color: u32,
    pub about: String,
}

pub struct Move {
    pub id: String,
    pub cat: usize,
    pub name: String,
    pub view: View,
    pub bell: Bell,
    pub anchor: Anchor,
    pub tempo: f32, // seconds for one turn of the animation
    pub beats: u32, // reps counted in one turn (marching: 2 steps)
    pub breath: bool,
    pub sided: bool,
    pub hard: bool,
    pub met: f32,
    pub muscles: String,
    pub steps: Vec<String>,
    pub cue: String,
    pub frames: Vec<Pose>,
}

impl Move {
    /// Seconds per counted rep.
    pub fn rep_secs(&self) -> f32 {
        self.tempo / self.beats.max(1) as f32
    }
    pub fn lymph(&self) -> bool {
        self.cat == 0
    }
    /// The frames for one side: side 2 is the mirror image.
    pub fn frames_for(&self, side: u8) -> Vec<Pose> {
        if side == 2 { self.frames.iter().map(|p| p.swapped(self.view)).collect() } else { self.frames.clone() }
    }
}

#[derive(Clone)]
pub struct Step {
    pub mv: usize,
    pub reps: u32, // 0 = timed
    pub secs: u32,
    pub sets: u32,
    pub rest: u32,
}

pub struct Routine {
    pub id: String,
    pub name: String,
    pub cat: usize,
    pub tagline: String,
    pub steps: Vec<Step>,
}

pub struct Library {
    pub cats: Vec<Cat>,
    pub moves: Vec<Move>,
    pub routines: Vec<Routine>,
}

fn hex(s: &str) -> u32 {
    color::BLACK | u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0xffffff)
}

fn f(v: &Value) -> f32 {
    v.as_f64().unwrap_or(0.0) as f32
}

fn pair(v: &Value) -> Option<(f32, f32)> {
    let a = v.as_array()?;
    Some((f(a.first()?), f(a.get(1)?)))
}

fn pose(v: &Value) -> Pose {
    let mut p = STAND;
    let Some(o) = v.as_object() else { return p };
    for (k, val) in o {
        match k.as_str() {
            "lean" => p.lean = f(val),
            "head" => p.head = f(val),
            "heel" => p.heel = f(val),
            "shrug" => p.shrug = f(val),
            "twist" => p.twist = f(val),
            "arms" => {
                if let Some((u, l)) = pair(val) {
                    p = p.arms(u, l);
                }
            }
            "arm0" => {
                if let Some((u, l)) = pair(val) {
                    p = p.arm0(u, l);
                }
            }
            "arm1" => {
                if let Some((u, l)) = pair(val) {
                    p = p.arm1(u, l);
                }
            }
            "legs" => {
                if let Some((t, s)) = pair(val) {
                    p = p.legs(t, s);
                }
            }
            "leg0" => {
                if let Some((t, s)) = pair(val) {
                    p = p.leg0(t, s);
                }
            }
            "leg1" => {
                if let Some((t, s)) = pair(val) {
                    p = p.leg1(t, s);
                }
            }
            _ => {}
        }
    }
    p
}

impl Library {
    pub fn load() -> Library {
        let v: Value = serde_json::from_str(include_str!("../moves.json")).expect("moves.json");
        let cats: Vec<Cat> = v["categories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| Cat { id: c["id"].as_str().unwrap_or("").into(), name: c["name"].as_str().unwrap_or("").into(), color: hex(c["color"].as_str().unwrap_or("#ffffff")), about: c["about"].as_str().unwrap_or("").into() })
            .collect();
        let cat_ix = |id: &str| cats.iter().position(|c| c.id == id).unwrap_or(0);
        let moves: Vec<Move> = v["moves"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| Move {
                id: m["id"].as_str().unwrap_or("").into(),
                cat: cat_ix(m["cat"].as_str().unwrap_or("")),
                name: m["name"].as_str().unwrap_or("").into(),
                view: if m["view"] == "front" { View::Front } else { View::Side },
                bell: match m["bell"].as_str() {
                    Some("two") => Bell::Two,
                    Some("one") => Bell::One,
                    _ => Bell::None,
                },
                anchor: if m["anchor"] == "hip" || m["view"] == "front" { Anchor::Hip } else { Anchor::Foot },
                tempo: m["tempo"].as_f64().unwrap_or(2.0) as f32,
                beats: m["beats"].as_u64().unwrap_or(1) as u32,
                breath: m["breath"].as_bool().unwrap_or(false),
                sided: m["sided"].as_bool().unwrap_or(false),
                hard: m["hard"].as_bool().unwrap_or(false),
                met: m["met"].as_f64().unwrap_or(3.0) as f32,
                muscles: m["muscles"].as_str().unwrap_or("").into(),
                steps: m["steps"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default(),
                cue: m["cue"].as_str().unwrap_or("").into(),
                frames: m["frames"].as_array().map(|a| a.iter().map(pose_ordered).collect()).unwrap_or_default(),
            })
            .collect();
        let mv_ix = |id: &str| moves.iter().position(|m| m.id == id);
        let routines = v["routines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| Routine {
                id: r["id"].as_str().unwrap_or("").into(),
                name: r["name"].as_str().unwrap_or("").into(),
                cat: cat_ix(r["cat"].as_str().unwrap_or("")),
                tagline: r["tagline"].as_str().unwrap_or("").into(),
                steps: r["steps"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|s| {
                        Some(Step {
                            mv: mv_ix(s["move"].as_str()?)?,
                            reps: s["reps"].as_u64().unwrap_or(0) as u32,
                            secs: s["secs"].as_u64().unwrap_or(0) as u32,
                            sets: s["sets"].as_u64().unwrap_or(1).max(1) as u32,
                            rest: s["rest"].as_u64().unwrap_or(0) as u32,
                        })
                    })
                    .collect(),
            })
            .collect();
        Library { cats, moves, routines }
    }

    /// About how long a routine takes, in seconds.
    pub fn routine_secs(&self, r: &Routine) -> u32 {
        r.steps
            .iter()
            .map(|s| {
                let m = &self.moves[s.mv];
                let one = if s.reps > 0 { (s.reps as f32 * m.rep_secs()) as u32 } else { s.secs };
                let sides = if m.sided { 2 } else { 1 };
                (one + 5) * s.sets * sides + s.rest * s.sets
            })
            .sum()
    }
}

/// A pose with both-sides keys applied before one-side keys, whatever order the map keeps.
fn pose_ordered(v: &Value) -> Pose {
    let Some(o) = v.as_object() else { return STAND };
    let mut both = serde_json::Map::new();
    let mut one = serde_json::Map::new();
    for (k, val) in o {
        if k.ends_with('0') || k.ends_with('1') { one.insert(k.clone(), val.clone()) } else { both.insert(k.clone(), val.clone()) };
    }
    let mut p = pose(&Value::Object(both));
    let o = pose(&Value::Object(one));
    // one-side keys: copy only the limbs they name
    if let Some(m) = v.as_object() {
        if m.contains_key("arm0") {
            p.ua[0] = o.ua[0];
            p.fa[0] = o.fa[0];
        }
        if m.contains_key("arm1") {
            p.ua[1] = o.ua[1];
            p.fa[1] = o.fa[1];
        }
        if m.contains_key("leg0") {
            p.th[0] = o.th[0];
            p.sh[0] = o.sh[0];
        }
        if m.contains_key("leg1") {
            p.th[1] = o.th[1];
            p.sh[1] = o.sh[1];
        }
    }
    p
}
