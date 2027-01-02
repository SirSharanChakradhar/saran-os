//! The exercise library (moves.json, built in): moves with their key poses, and routines.
use saranpod_ui::design::color;
use crate::body::{PLACES, Shot};
use crate::figure::{Bell, Free, Pose, STAND, View};
use serde_json::Value;

pub struct Cat {
    pub id: String,
    pub name: String,
    pub color: u32,
}

pub struct Move {
    pub id: String,
    pub cat: usize,
    pub name: String,
    pub view: View,
    pub bell: Bell,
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
    pub body: Vec<Pose>, // the same for the person: more exact, and on the floor
    pub focus: Vec<String>,
    pub shot: Shot,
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
        let frames = if self.body.is_empty() { &self.frames } else { &self.body };
        if side == 2 { frames.iter().map(|p| p.swapped(self.view)).collect() } else { frames.clone() }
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

/// A pose with what `v` names changed.
fn over(mut p: Pose, v: &Value) -> Pose {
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
            "belly" => p.belly = f(val),
            "roll" => p.roll = f(val),
            "grip" => p.grip = f(val),
            "hands" => p.ha = std::array::from_fn(|i| val[i].as_str().and_then(|n| PLACES.iter().position(|x| *x == n)).map(|n| n as i8).unwrap_or(-1)),
            "off0" => p.ho[0] = xyz(val),
            "off1" => p.ho[1] = xyz(val),
            "floor" => p.free = Some(free(val)),
            _ => {}
        }
    }
    p
}

fn xyz(v: &Value) -> [f32; 3] {
    std::array::from_fn(|i| f(&v[i]))
}

fn free(v: &Value) -> Free {
    let two = |k: &str| [xyz(&v[format!("{k}0")]), xyz(&v[format!("{k}1")])];
    let num = |k: &str, none: f32| std::array::from_fn(|i| v[format!("{k}{i}")].as_f64().map(|x| x as f32).unwrap_or(none));
    let chest = xyz(&v["chest"]);
    Free { hip: xyz(&v["hip"]), pel: xyz(&v["pel"]), chest, face: if v["face"].is_array() { xyz(&v["face"]) } else { chest }, foot: two("foot"), knee: two("knee"), hand: two("hand"), elbow: two("elbow"), flat: num("flat", f32::NAN), point: num("point", 0.0), palm: num("palm", f32::NAN) }
}

/// What moves3d.json says of a move, for the person: `keys` (each starts from the move's own
/// frame `from`), `all` (put on every one), `focus`, `cam`.
fn for_body(m: &mut Move, v: &Value) {
    m.focus = v["focus"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let cam = &v["cam"];
    let n = |k: &str| cam[k].as_f64().map(|x| x as f32);
    m.shot = Shot { yaw: n("yaw"), pitch: n("pitch"), from: n("from"), wall: v["prop"] == "wall", mat: v["prop"] == "mat" };
    let own = &m.frames;
    let base = |i: usize| own.get(i.min(own.len().saturating_sub(1))).copied().unwrap_or(STAND);
    let all = |p: Pose| over(p, &v["all"]);
    m.body = match v["keys"].as_array() {
        Some(k) => k.iter().enumerate().map(|(i, k)| both_then_one(all(base(k["from"].as_u64().map(|x| x as usize).unwrap_or(i))), k)).collect(),
        None => own.iter().map(|p| all(*p)).collect(),
    };
}

/// Keys for both sides first, then those for one, whatever order the file keeps.
fn both_then_one(p: Pose, v: &Value) -> Pose {
    let Some(o) = v.as_object() else { return p };
    let part = |one: bool| Value::Object(o.iter().filter(|(k, _)| (k.ends_with('0') || k.ends_with('1')) == one).map(|(k, v)| (k.clone(), v.clone())).collect());
    over(over(p, &part(false)), &part(true))
}

impl Library {
    pub fn load() -> Library {
        let v: Value = serde_json::from_str(include_str!("../moves.json")).expect("moves.json");
        let cats: Vec<Cat> = v["categories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| Cat { id: c["id"].as_str().unwrap_or("").into(), name: c["name"].as_str().unwrap_or("").into(), color: hex(c["color"].as_str().unwrap_or("#ffffff")) })
            .collect();
        let cat_ix = |id: &str| cats.iter().position(|c| c.id == id).unwrap_or(0);
        let mut moves: Vec<Move> = v["moves"]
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
                tempo: m["tempo"].as_f64().unwrap_or(2.0) as f32,
                beats: m["beats"].as_u64().unwrap_or(1) as u32,
                breath: m["breath"].as_bool().unwrap_or(false),
                sided: m["sided"].as_bool().unwrap_or(false),
                hard: m["hard"].as_bool().unwrap_or(false),
                met: m["met"].as_f64().unwrap_or(3.0) as f32,
                muscles: m["muscles"].as_str().unwrap_or("").into(),
                steps: m["steps"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default(),
                cue: m["cue"].as_str().unwrap_or("").into(),
                frames: m["frames"].as_array().map(|a| a.iter().map(|v| both_then_one(STAND, v)).collect()).unwrap_or_default(),
                body: vec![],
                focus: vec![],
                shot: Shot::default(),
            })
            .collect();
        let v3: Value = serde_json::from_str(include_str!("../moves3d.json")).expect("moves3d.json");
        moves.iter_mut().for_each(|m| for_body(m, &v3[&m.id]));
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

    /// Leaves out the workouts someone doesn't want to see: their ids, one a line. Their moves
    /// stay in the library. A list that would leave nothing is ignored.
    pub fn hide(&mut self, ids: &str) {
        let shown = |r: &Routine| !ids.lines().any(|l| l.trim() == r.id);
        if self.routines.iter().any(shown) {
            self.routines.retain(shown);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_workouts_go_but_never_all() {
        let mut lib = Library::load();
        let (n, moves) = (lib.routines.len(), lib.moves.len());
        lib.hide("reset5\n hip_quick \nnot_one\n");
        assert_eq!((lib.routines.len(), lib.moves.len()), (n - 2, moves));
        let all: Vec<String> = lib.routines.iter().map(|r| r.id.clone()).collect();
        lib.hide(&all.join("\n"));
        assert_eq!(lib.routines.len(), n - 2);
    }
}
