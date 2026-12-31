//! The coach as a real person in 3D: a skinned body (Sports_Female_02 of Microsoft's
//! Rocketbox library, MIT; made by fit/coach/convert.py), posed from the same key poses as
//! the line figure and drawn by a small renderer of our own, so it needs no graphics driver.
//!
//! The body rests as a T, facing +z, y up, in metres. Limbs are solved like real ones: the
//! hand or foot goes where the pose puts it, elbows bend back and knees bend forward.
use crate::figure::{Bell, Free, Pose, View};

type V = [f32; 3];
type M = [f32; 9]; // by rows

const I: M = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

fn add(a: V, b: V, k: f32) -> V {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
fn sub(a: V, b: V) -> V {
    add(a, b, -1.0)
}
fn mul(a: V, k: f32) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V) -> f32 {
    dot(a, a).sqrt()
}
fn norm(a: V) -> V {
    let l = len(a);
    if l < 1e-6 { [0.0, -1.0, 0.0] } else { mul(a, 1.0 / l) }
}
fn mid(a: V, b: V) -> V {
    mul(add(a, b, 1.0), 0.5)
}
fn mm(a: &M, b: &M) -> M {
    std::array::from_fn(|i| (0..3).map(|k| a[i / 3 * 3 + k] * b[k * 3 + i % 3]).sum())
}
fn mv(m: &M, v: V) -> V {
    [m[0] * v[0] + m[1] * v[1] + m[2] * v[2], m[3] * v[0] + m[4] * v[1] + m[5] * v[2], m[6] * v[0] + m[7] * v[1] + m[8] * v[2]]
}
fn rx(d: f32) -> M {
    let (s, c) = d.to_radians().sin_cos();
    [1.0, 0.0, 0.0, 0.0, c, -s, 0.0, s, c]
}
fn ry(d: f32) -> M {
    let (s, c) = d.to_radians().sin_cos();
    [c, 0.0, s, 0.0, 1.0, 0.0, -s, 0.0, c]
}
fn rz(d: f32) -> M {
    let (s, c) = d.to_radians().sin_cos();
    [c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0]
}
/// Forward lean, turn to the body's left, tilt to its right.
fn euler(a: V) -> M {
    mm(&mm(&ry(a[1]), &rx(a[0])), &rz(-a[2]))
}
/// The turn that takes the axes a, b (and their cross) to x, y (and theirs).
fn frame(a: V, b: V, x: V, y: V) -> M {
    let (c, z) = (cross(a, b), cross(x, y));
    std::array::from_fn(|i| {
        let (r, k) = (i / 3, i % 3);
        x[r] * a[k] + y[r] * b[k] + z[r] * c[k]
    })
}
fn across(v: V) -> V {
    norm(cross(v, if v[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] }))
}

/// Two bones from `s` to `t`: which way each points, their joint bending towards `pole`.
fn reach(s: V, t: V, a: f32, b: f32, pole: V) -> (V, V) {
    let d = sub(t, s);
    let n = norm(d);
    let l = len(d).clamp((a - b).abs() + 0.01, a + b - 0.002);
    let x = (a * a - b * b + l * l) / (2.0 * l);
    let h = (a * a - x * x).max(0.0).sqrt();
    let p = sub(pole, mul(n, dot(pole, n)));
    let p = if len(p) < 1e-4 { across(n) } else { norm(p) };
    let e = add(add(s, n, x), p, h);
    (norm(sub(e, s)), norm(sub(add(s, n, l), e)))
}

/// The turns of an upper and a lower bone that share a hinge: at rest both point along `ra`
/// and bend towards `rb`; now they point along `u` and `l`.
fn hinge(ra: V, rb: V, u: V, l: V, pole: V) -> (M, M) {
    let mut b = sub(l, mul(u, dot(l, u)));
    if len(b) < 1e-3 {
        b = sub(pole, mul(u, dot(pole, u)));
        b = if len(b) < 1e-4 { across(u) } else { mul(b, -1.0) };
    }
    let b = norm(b);
    let n = norm(cross(u, b));
    (frame(ra, rb, u, b), frame(ra, rb, l, norm(cross(n, l))))
}

// ---------------------------------------------------------------- the body

struct Joint {
    name: String,
    parent: usize, // its own number for the first
    rest: V,
    bind: [f32; 12],
}

struct Tex {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
}

fn tex(b: &[u8]) -> Tex {
    let im = image::load_from_memory(b).expect("the coach's picture").to_rgba8();
    Tex { w: im.width() as usize, h: im.height() as usize, px: im.pixels().map(|p| p.0).collect() }
}

#[derive(Clone, Copy)]
struct Vert {
    p: V,
    n: V,
    uv: [f32; 2],
    j: [u8; 4],
    w: [f32; 4],
}

pub struct Body {
    joints: Vec<Joint>,
    verts: Vec<Vert>,
    idx: [Vec<u16>; 3], // the clothes and arms, the head, the loose hair
    tex: [Tex; 3],
    bell: (Vec<(V, V)>, Vec<u16>),
    at: Named,
}

/// The joints by name; 0 is the body's right, 1 its left.
#[derive(Clone, Copy)]
struct Named {
    hips: usize,
    spine: [usize; 3],
    neck: usize,
    head: usize,
    shoulder: [usize; 2],
    arm: [usize; 2],
    fore: [usize; 2],
    hand: [usize; 2],
    thigh: [usize; 2],
    shin: [usize; 2],
    foot: [usize; 2],
    toe: [usize; 2],
}

/// A posed body: every point where it is now, and what surrounds it.
pub struct Posed {
    v: Vec<(V, V)>,
    hi: Vec<f32>,
    bell: Option<(V, V)>, // its middle, and the way it hangs
    pub lo: V,
    pub hi_: V,
    /// Right hand, left hand, right foot, left foot, right knee, left knee, belly, collarbones, groin.
    pub key: [V; 9],
}

/// Places a hand can rest: the joint, and from it to the skin.
pub const PLACES: [&str; 12] = ["belly", "chest", "chin", "head", "collar0", "collar1", "shoulder0", "shoulder1", "hip0", "hip1", "knee0", "knee1"];

impl Body {
    pub fn load() -> Body {
        let b: &[u8] = include_bytes!("../coach/coach.body");
        assert_eq!(&b[..4], b"SBD1");
        let mut p = 4;
        let mut take = |n: usize| {
            p += n;
            &b[p - n..p]
        };
        let u32s = |s: &[u8]| -> Vec<usize> { s.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as usize).collect() };
        let f32s = |s: &[u8]| -> Vec<f32> { s.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect() };
        let head = u32s(take(24));
        let joints: Vec<Joint> = (0..head[0])
            .map(|i| {
                let name = String::from_utf8_lossy(take(20)).trim_end_matches('\0').to_string();
                let parent = i32::from_le_bytes(take(4).try_into().unwrap());
                let f = f32s(take(60));
                Joint { name, parent: if parent < 0 { i } else { parent as usize }, rest: [f[0], f[1], f[2]], bind: f[3..15].try_into().unwrap() }
            })
            .collect();
        let verts = (0..head[1])
            .map(|_| {
                let f = f32s(take(32));
                let j = take(8);
                Vert { p: [f[0], f[1], f[2]], n: [f[3], f[4], f[5]], uv: [f[6], f[7]], j: j[..4].try_into().unwrap(), w: std::array::from_fn(|i| j[4 + i] as f32 / 255.0) }
            })
            .collect();
        let idx = std::array::from_fn(|i| take(head[2 + i] * 2).chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect());
        let one = |n: &str| joints.iter().position(|j| j.name == n).unwrap_or_else(|| panic!("no joint {n}"));
        let two = |n: &str| [one(&format!("Right{n}")), one(&format!("Left{n}"))];
        let at = Named {
            hips: one("Hips"),
            spine: [one("Spine"), one("Spine1"), one("Spine2")],
            neck: one("Neck"),
            head: one("Head"),
            shoulder: two("Shoulder"),
            arm: two("Arm"),
            fore: two("ForeArm"),
            hand: two("Hand"),
            thigh: two("UpLeg"),
            shin: two("Leg"),
            foot: two("Foot"),
            toe: two("ToeBase"),
        };
        let tex = [tex(include_bytes!("../coach/coach-body.jpg")), tex(include_bytes!("../coach/coach-head.jpg")), tex(include_bytes!("../coach/coach-hair.png"))];
        Body { joints, verts, idx, tex, bell: bell_mesh(), at }
    }

    /// Where every joint is and how it is turned, from the turns that were set (the others follow).
    fn joints_at(&self, set: &[Option<M>], curl: &[f32], lift: &[V], base: V) -> (Vec<M>, Vec<V>) {
        let (mut r, mut p) = (vec![I; self.joints.len()], vec![[0.0; 3]; self.joints.len()]);
        for (i, j) in self.joints.iter().enumerate() {
            let up = if j.parent == i { I } else { r[j.parent] };
            r[i] = set[i].unwrap_or_else(|| if curl[i] == 0.0 { up } else { mm(&up, &rz(curl[i])) });
            p[i] = add(if j.parent == i { add(j.rest, base, 1.0) } else { add(p[j.parent], mv(&up, j.rest), 1.0) }, lift[i], 1.0);
        }
        (r, p)
    }

    fn place(&self, a: usize, o: V, r: &[M], p: &[V]) -> V {
        let n = &self.at;
        let (j, b) = match a {
            0 => (n.spine[0], [0.0, 0.03, 0.13]),
            1 => (n.spine[2], [0.0, 0.03, 0.14]),
            2 => (n.head, [0.0, -0.01, 0.13]),
            3 => (n.head, [0.0, 0.2, 0.0]),
            4 | 5 => (n.neck, [if a == 4 { -0.07 } else { 0.07 }, -0.07, 0.12]),
            6 | 7 => (n.arm[a - 6], [if a == 6 { 0.02 } else { -0.02 }, 0.03, 0.09]),
            8 | 9 => (n.thigh[a - 8], [if a == 8 { -0.1 } else { 0.1 }, 0.1, 0.0]),
            _ => (n.shin[a - 10], [0.0, 0.05, 0.08]),
        };
        add(p[j], mv(&r[j], add(b, o, 1.0)), 1.0)
    }

    pub fn pose(&self, ps: &Pose, view: View, bell: Bell, holds: usize, focus: &[String]) -> Posed {
        let n = self.at;
        let count = self.joints.len();
        let side = view == View::Side;
        let plane = |d: f32| if side { rx(d) } else { rz(-d) };
        let limb = |s: usize, d: f32| mv(&if side { rx(-d) } else { rz(if s == 0 { -d } else { d }) }, [0.0, -1.0, 0.0]);
        let mut set: Vec<Option<M>> = vec![None; count];
        let mut curl = vec![0.0; count];
        let mut lift = vec![[0.0; 3]; count];
        let mut base = [0.0; 3];
        // the trunk
        if let Some(f) = &ps.free {
            let at = |t: f32| euler(std::array::from_fn(|i| f.pel[i] + (f.chest[i] - f.pel[i]) * t));
            set[n.hips] = Some(at(0.0));
            for (i, t) in [0.3, 0.65, 1.0].into_iter().enumerate() {
                set[n.spine[i]] = Some(at(t));
            }
            let face = |t: f32| euler(std::array::from_fn(|i| f.chest[i] + (f.face[i] - f.chest[i]) * t));
            set[n.neck] = Some(face(0.45));
            set[n.head] = Some(face(1.0));
            base = sub(f.hip, self.joints[n.hips].rest);
        } else {
            let tw = ps.twist * 40.0;
            set[n.hips] = Some(plane(ps.lean * 0.35));
            set[n.spine[0]] = Some(plane(ps.lean * 0.6));
            set[n.spine[1]] = Some(mm(&plane(ps.lean * 0.85), &ry(tw * 0.45)));
            set[n.spine[2]] = Some(mm(&plane(ps.lean), &ry(tw * 0.85)));
            set[n.neck] = Some(mm(&plane(ps.lean + ps.head * 0.45), &ry(tw)));
            set[n.head] = Some(mm(&plane(ps.lean + ps.head), &ry(tw)));
        }
        let chest = set[n.spine[2]].unwrap();
        for s in 0..2 {
            set[n.shoulder[s]] = Some(chest);
            lift[n.arm[s]] = mv(&chest, [0.0, ps.shrug * 0.025, -ps.roll * 0.035]);
        }
        let (r, p) = self.joints_at(&set, &curl, &lift, base);
        let bone = |j: usize| len(self.joints[j].rest);

        // where the hands and feet go
        let (mut hand, mut foot, mut elbow, mut knee) = ([[0.0; 3]; 2], [[0.0; 3]; 2], [[0.0; 3]; 2], [[0.0; 3]; 2]);
        for s in 0..2 {
            elbow[s] = add(p[n.arm[s]], limb(s, ps.ua[s]), bone(n.fore[s]));
            hand[s] = add(elbow[s], limb(s, ps.fa[s]), bone(n.hand[s]));
            knee[s] = add(p[n.thigh[s]], limb(s, ps.th[s]), bone(n.shin[s]));
            foot[s] = add(knee[s], limb(s, ps.sh[s]), bone(n.foot[s]));
            if let Some(f) = &ps.free {
                (hand[s], foot[s]) = (f.hand[s], f.foot[s]);
            }
        }
        if bell == Bell::Two && ps.ha[0] < 0 && ps.ha[1] < 0 {
            // both hands meet on the handle
            let (m, x) = (mid(hand[0], hand[1]), mv(&chest, [0.06, 0.0, 0.0]));
            hand = [sub(m, x), add(m, x, 1.0)];
        }
        for s in 0..2 {
            if ps.ha[s] >= 0 {
                hand[s] = self.place(ps.ha[s] as usize, ps.ho[s], &r, &p);
            }
        }

        // the limbs
        let back = mv(&chest, [0.0, 0.0, -1.0]);
        let hips = set[n.hips].unwrap();
        let ahead = mv(&hips, [0.0, 0.0, 1.0]);
        for s in 0..2 {
            let sg = if s == 0 { -1.0 } else { 1.0 };
            let out = mv(&chest, [sg, 0.0, 0.0]);
            let from = p[n.arm[s]];
            let mut pole = norm([back[0] * 0.8 + out[0] * 0.45, back[1] * 0.8 - 0.35 + out[1] * 0.45, back[2] * 0.8 + out[2] * 0.45]);
            match &ps.free {
                Some(f) => {
                    if len(f.elbow[s]) > 0.01 {
                        pole = norm(f.elbow[s]);
                    }
                }
                None => {
                    let h = sub(elbow[s], mid(from, hand[s]));
                    if len(h) > 0.02 {
                        pole = norm(add(pole, norm(h), 1.2));
                    }
                }
            }
            let (u, l) = reach(from, hand[s], bone(n.fore[s]), bone(n.hand[s]), pole);
            let (a, b) = hinge([sg, 0.0, 0.0], [0.0, 0.0, 1.0], u, l, pole);
            set[n.arm[s]] = Some(a);
            set[n.fore[s]] = Some(b);
            let fore = b;

            let from = p[n.thigh[s]];
            let mut pole = norm([ahead[0] + out[0] * 0.15, ahead[1], ahead[2] + out[2] * 0.15]);
            match &ps.free {
                Some(f) => pole = norm(f.knee[s]),
                None => {
                    let h = sub(knee[s], mid(from, foot[s]));
                    if len(h) > 0.02 && dot(h, pole) > 0.0 {
                        pole = norm(add(pole, norm(h), 1.0));
                    }
                }
            }
            let (u, l) = reach(from, foot[s], bone(n.shin[s]), bone(n.foot[s]), pole);
            let (a, b) = hinge([0.0, -1.0, 0.0], [0.0, 0.0, -1.0], u, l, pole);
            set[n.thigh[s]] = Some(a);
            set[n.shin[s]] = Some(b);
            set[n.foot[s]] = Some(match &ps.free {
                Some(f) if !f.flat[s].is_nan() => mm(&ry(f.flat[s]), &rx(f.point[s])),
                Some(f) => mm(&b, &rx(f.point[s])),
                None => {
                    let heel = (ps.heel * 1.5).min(55.0);
                    if l[1] < -0.55 { mm(&ry(ahead[0].atan2(ahead[2]).to_degrees()), &rx(heel)) } else { mm(&b, &rx(heel - 10.0)) }
                }
            });
            if ps.ha[s] >= 0 {
                // the palm rests on the body, the fingers carrying on from the arm
                let (j, into) = match ps.ha[s] {
                    0 => (n.spine[0], [0.0, 0.0, -1.0]),
                    2 | 3 => (n.head, [0.0, 0.0, -1.0]),
                    8 | 9 => (n.hips, [-sg * 0.8, 0.0, -0.6]),
                    10 | 11 => (n.thigh[ps.ha[s] as usize - 10], [0.0, 0.0, -1.0]),
                    _ => (n.spine[2], [0.0, 0.0, -1.0]),
                };
                let turn = if j == n.thigh[0] || j == n.thigh[1] { r[j] } else { set[j].unwrap() };
                let into = norm(mv(&turn, into));
                let arm = mv(&fore, [sg, 0.0, 0.0]);
                let along = sub(arm, mul(into, dot(arm, into)));
                if len(along) > 0.2 {
                    set[n.hand[s]] = Some(frame([sg, 0.0, 0.0], [0.0, -1.0, 0.0], norm(along), into));
                }
            }
            if let Some(f) = &ps.free
                && !f.palm[s].is_nan()
            {
                set[n.hand[s]] = Some(ry(f.palm[s] - sg * 90.0)); // flat on the floor, fingers ahead
            }
            // the fingers: at ease, closed round a bell, flatter where the hand rests
            let grips = bell == Bell::Two || bell == Bell::One && s == holds;
            let flat = ps.free.as_ref().is_some_and(|f| !f.palm[s].is_nan());
            let c = if grips { 58.0 } else if flat { 0.0 } else if ps.ha[s] >= 0 { 4.0 + ps.grip } else { 12.0 };
            for (i, j) in self.joints.iter().enumerate() {
                if j.name.starts_with(if s == 0 { "Right" } else { "Left" }) && j.name.contains("Hand") && i != n.hand[s] && !j.name.contains("Thumb") {
                    curl[i] = -sg * c;
                }
            }
        }
        let (r, mut p) = self.joints_at(&set, &curl, &lift, base);
        let hung = match bell {
            Bell::None => None,
            Bell::One => {
                // it swings out from the hand; with the hand up it rests on the back of the forearm
                let d = norm(sub(p[n.hand[holds]], p[n.fore[holds]]));
                let up = ((d[1] - 0.2) / 0.5).clamp(0.0, 1.0);
                let rest = mv(&chest, [if holds == 0 { -0.12 } else { 0.12 }, -0.06, -0.02]);
                let from = add(mul(d, 0.2 * (1.0 - up)), rest, up);
                Some((add(p[n.hand[holds]], from, 1.0), norm(from)))
            }
            Bell::Two => {
                let d = if ps.ha[0] >= 0 {
                    mv(&chest, [0.0, -1.0, 0.0]) // held by its horns at the chest: it hangs from them
                } else {
                    norm(add(norm(sub(p[n.hand[0]], p[n.fore[0]])), norm(sub(p[n.hand[1]], p[n.fore[1]])), 1.0))
                };
                Some((add(mid(p[n.hand[0]], p[n.hand[1]]), d, if ps.ha[0] >= 0 { 0.11 } else { 0.2 }), d))
            }
        };

        // the skin over the joints; the belly swells with the breath
        let mats: Vec<[f32; 12]> = (0..count)
            .map(|i| {
                let b = &self.joints[i].bind;
                let swell = if i == n.spine[0] { ps.belly } else if i == n.spine[1] { ps.belly * 0.55 } else { 0.0 };
                let k = [1.0 + 0.05 * swell, 1.0, 1.0 + 0.3 * swell];
                let mut o = [0.0; 12];
                for y in 0..3 {
                    for x in 0..4 {
                        o[y * 4 + x] = (0..3).map(|q| r[i][y * 3 + q] * k[q] * b[q * 4 + x]).sum::<f32>() + if x == 3 { p[i][y] } else { 0.0 };
                    }
                }
                o
            })
            .collect();
        let mut glow = vec![0.0f32; count];
        for a in focus {
            let list: Vec<usize> = match a.as_str() {
                "belly" => n.spine[..2].to_vec(),
                "chest" => vec![n.spine[2]],
                "back" => n.spine.to_vec(),
                "neck" => vec![n.neck],
                "head" => vec![n.head],
                "shoulders" => [n.shoulder, n.arm].concat(),
                "arms" => [n.arm, n.fore].concat(),
                "forearms" => [n.fore, n.hand].concat(),
                "hips" => vec![n.hips],
                "glutes" => [vec![n.hips], n.thigh.to_vec()].concat(),
                "thighs" => n.thigh.to_vec(),
                "calves" => [n.shin, n.foot].concat(),
                "legs" => [n.thigh, n.shin].concat(),
                _ => vec![],
            };
            list.into_iter().for_each(|i| glow[i] = 1.0);
        }
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        let mut hot = Vec::with_capacity(self.verts.len());
        let mut v: Vec<(V, V)> = self
            .verts
            .iter()
            .map(|q| {
                let mut m = [0.0f32; 12];
                let mut h = 0.0;
                for (j, w) in q.j.iter().zip(q.w) {
                    if w > 0.0 {
                        m.iter_mut().zip(&mats[*j as usize]).for_each(|(o, x)| *o += x * w);
                        h += glow[*j as usize] * w;
                    }
                }
                hot.push(h);
                let row = |y: usize, a: V| m[y * 4] * a[0] + m[y * 4 + 1] * a[1] + m[y * 4 + 2] * a[2];
                let at: V = std::array::from_fn(|y| row(y, q.p) + m[y * 4 + 3]);
                for i in 0..3 {
                    lo[i] = lo[i].min(at[i]);
                    hi[i] = hi[i].max(at[i]);
                }
                (at, norm(std::array::from_fn(|y| row(y, q.n))))
            })
            .collect();
        // down (or up) onto the floor
        if let Some((b, _)) = hung {
            lo[1] = lo[1].min(b[1] - 0.12);
        }
        let dy = -lo[1];
        v.iter_mut().for_each(|q| q.0[1] += dy);
        p.iter_mut().for_each(|q| q[1] += dy);
        (lo[1], hi[1]) = (0.0, hi[1] + dy);
        let palm = |s: usize| add(p[n.hand[s]], norm(sub(p[n.hand[s]], p[n.fore[s]])), 0.08);
        let on = |j: usize, o: V| add(p[j], mv(&r[j], o), 1.0);
        let key = [palm(0), palm(1), p[n.toe[0]], p[n.toe[1]], p[n.shin[0]], p[n.shin[1]], on(n.spine[0], [0.0, 0.03, 0.12]), on(n.neck, [0.0, -0.05, 0.08]), on(n.hips, [0.0, -0.05, 0.1])];
        Posed { v, hi: hot, bell: hung.map(|(b, d)| (add(b, [0.0, dy, 0.0], 1.0), d)), lo, hi_: hi, key }
    }
}

/// A ball with a handle above it, points and their normals.
fn bell_mesh() -> (Vec<(V, V)>, Vec<u16>) {
    use std::f32::consts::{PI, TAU};
    let (mut v, mut ix) = (vec![], vec![]);
    let mut net = |v: &mut Vec<(V, V)>, a: usize, b: usize, f: &dyn Fn(f32, f32) -> (V, V)| {
        let o = v.len();
        for i in 0..=a {
            for j in 0..=b {
                v.push(f(i as f32 / a as f32, j as f32 / b as f32));
            }
        }
        for i in 0..a {
            for j in 0..b {
                let q = o + i * (b + 1) + j;
                ix.extend([q, q + b + 1, q + 1, q + 1, q + b + 1, q + b + 2].map(|x| x as u16));
            }
        }
    };
    net(&mut v, 12, 20, &|i, j| {
        let (a, b) = (PI * i, TAU * j);
        let n = [a.sin() * b.cos(), a.cos(), a.sin() * b.sin()];
        ([n[0] * 0.09, n[1] * 0.086 - 0.02, n[2] * 0.09], n)
    });
    net(&mut v, 14, 8, &|i, j| {
        let (a, b) = (PI * i, TAU * j);
        let n = [b.cos() * a.cos(), b.cos() * a.sin(), b.sin()];
        ([a.cos() * 0.06 + n[0] * 0.014, a.sin() * 0.075 + 0.055 + n[1] * 0.014, n[2] * 0.014], n)
    });
    (v, ix)
}

// ---------------------------------------------------------------- drawing

/// The camera: what it looks at, from which side and how high, and how many metres fit the height.
#[derive(Clone, Copy, Debug)]
pub struct Cam {
    pub at: V,
    pub yaw: f32,
    pub pitch: f32,
    pub size: f32,
    pub wall: Option<f32>,
    pub mat: Option<[f32; 4]>, // from x, to x, from z, to z
}

/// World to picture: x, y in points of the picture, and 1/distance.
struct Eye {
    from: V,
    x: V,
    y: V,
    z: V,
    f: f32,
    cx: f32,
    cy: f32,
}

impl Eye {
    fn new(c: &Cam, w: f32, h: f32) -> Eye {
        const FOV: f32 = 24.0;
        let t = (FOV / 2.0f32).to_radians().tan();
        let z = mv(&mm(&ry(c.yaw), &rx(-c.pitch)), [0.0, 0.0, 1.0]); // towards the camera
        let x = norm(cross([0.0, 1.0, 0.0], z));
        // (the view is as tall as `size`; a narrow picture keeps the whole width instead)
        let d = c.size / 2.0 / t;
        Eye { from: add(c.at, z, d), x, y: cross(z, x), z, f: h / 2.0 / t, cx: w / 2.0, cy: h / 2.0 }
    }
    fn see(&self, p: V) -> V {
        let d = sub(p, self.from);
        let i = 1.0 / (-dot(d, self.z)).max(0.05);
        [self.cx + dot(d, self.x) * i * self.f, self.cy - dot(d, self.y) * i * self.f, i]
    }
}

#[derive(Clone, Copy)]
struct Dot {
    p: V,         // on the picture, and 1/distance
    a: [f32; 4], // u, v, light, highlight
}

enum Ink<'a> {
    Tex(&'a Tex, bool), // (true: with holes, as the hair)
    Flat([f32; 3]),
}

/// A finished picture: premultiplied RGBA.
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

const FINE: usize = 2; // samples a point, each way

impl Body {
    /// Draw a posed body. `accent` lights the working muscles; `glow` (0..1) says how much.
    pub fn draw(&self, po: &Posed, cam: &Cam, w: usize, h: usize, accent: u32, glow: f32) -> Picture {
        let (fw, fh) = (w * FINE, h * FINE);
        let eye = Eye::new(cam, fw as f32, fh as f32);
        let (key, fill, rim) = (norm([-0.45, 0.8, 0.6]), norm([0.7, 0.25, 0.5]), norm([0.2, 0.5, -0.9]));
        // the lights turn with the camera, so a face is never dark
        let turn = ry(cam.yaw);
        let (key, fill, rim) = (mv(&turn, key), mv(&turn, fill), mv(&turn, rim));
        let light = |n: V| 0.60 + 0.14 * n[1] + 0.66 * dot(n, key).max(0.0) + 0.26 * dot(n, fill).max(0.0) + 0.25 * dot(n, rim).max(0.0);
        let dots: Vec<Dot> = po.v.iter().zip(&self.verts).zip(&po.hi).map(|((v, q), h)| Dot { p: eye.see(v.0), a: [q.uv[0], q.uv[1], light(v.1), h * glow] }).collect();
        let flat = |p: V, n: V| Dot { p: eye.see(p), a: [0.0, 0.0, light(n), 0.0] };
        let mut extra: Vec<(Vec<Dot>, Vec<u16>, [f32; 3])> = vec![];
        let quad = |c: [V; 4], n: V, ink: [f32; 3]| (c.map(|p| flat(p, n)).to_vec(), vec![0u16, 1, 2, 0, 2, 3], ink);
        if let Some([x0, x1, z0, z1]) = cam.mat {
            // a quiet mat, with a breath of the workout's colour
            let y = -0.012;
            let c = [16, 8, 0].map(|s| ((accent >> s) & 255) as f32 * 0.16 + 44.0);
            extra.push(quad([[x0, y, z0], [x0, y, z1], [x1, y, z1], [x1, y, z0]], [0.0, 1.0, 0.0], c));
        }
        // (seen from behind the wall, it steps aside)
        if let Some(z) = cam.wall.filter(|_| cam.yaw.to_radians().cos() < 0.0) {
            let x = cam.at[0];
            extra.push(quad([[x - 0.65, 0.0, z], [x + 0.65, 0.0, z], [x + 0.65, 1.25, z], [x - 0.65, 1.25, z]], [0.0, 0.0, -1.0], [104.0, 100.0, 96.0]));
        }
        if let Some((at, d)) = po.bell {
            let up = mul(d, -1.0);
            let x = norm(sub([1.0, 0.0, 0.0], mul(up, up[0])));
            let m = frame([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], up, x);
            let v = self.bell.0.iter().map(|(p, n)| flat(add(at, mv(&m, *p), 1.0), mv(&m, *n))).collect();
            extra.push((v, self.bell.1.clone(), [58.0, 58.0, 66.0]));
        }
        let tint = [16, 8, 0].map(|s| ((accent >> s) & 255) as f32);

        // each core draws its own band of the picture
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 3);
        let rows = h.div_ceil(cores);
        let mut px = vec![0u8; w * h * 4];
        std::thread::scope(|sc| {
            for (i, out) in px.chunks_mut(rows * w * 4).enumerate() {
                let (dots, extra, eye) = (&dots, &extra, &eye);
                sc.spawn(move || {
                    let n = out.len() / (w * 4);
                    let mut band = Band { w: fw, y0: i * rows * FINE, h: n * FINE, col: vec![0; fw * n * FINE], far: vec![0.0; fw * n * FINE], tint };
                    for (v, ix, c) in extra {
                        band.mesh(v, ix, &Ink::Flat(*c));
                    }
                    for k in 0..3 {
                        band.mesh(dots, &self.idx[k], &Ink::Tex(&self.tex[k], k == 2));
                    }
                    band.shrink(out, w);
                    if cam.mat.is_none() {
                        shadow(out, w, i * rows, eye, po);
                    }
                });
            }
        });
        Picture { w, h, px }
    }

    /// Where points of the world are in a picture of that size.
    pub fn see(cam: &Cam, w: usize, h: usize, p: V) -> (f32, f32) {
        let q = Eye::new(cam, w as f32, h as f32).see(p);
        (q[0], q[1])
    }
}

/// A soft shadow under the feet, behind what is drawn.
fn shadow(out: &mut [u8], w: usize, y0: usize, eye: &Eye, po: &Posed) {
    let k = 1.0 / FINE as f32;
    let c = [(po.lo[0] + po.hi_[0]) / 2.0, 0.0, (po.lo[2] + po.hi_[2]) / 2.0];
    let (rx, rz) = (((po.hi_[0] - po.lo[0]) * 0.55 + 0.05).max(0.3), ((po.hi_[2] - po.lo[2]) * 0.55 + 0.05).max(0.26));
    let at = |p: V| {
        let q = eye.see(p);
        (q[0] * k, q[1] * k)
    };
    let (o, a, b) = (at(c), at(add(c, [rx, 0.0, 0.0], 1.0)), at(add(c, [0.0, 0.0, rz], 1.0)));
    let (a, b) = ((a.0 - o.0, a.1 - o.1), (b.0 - o.0, b.1 - o.1));
    let det = a.0 * b.1 - a.1 * b.0;
    if det.abs() < 1.0 {
        return;
    }
    for (y, row) in out.chunks_mut(w * 4).enumerate() {
        let dy = (y0 + y) as f32 + 0.5 - o.1;
        if dy.abs() > a.1.abs() + b.1.abs() {
            continue;
        }
        for (x, p) in row.chunks_mut(4).enumerate() {
            let dx = x as f32 + 0.5 - o.0;
            let (u, v) = ((dx * b.1 - dy * b.0) / det, (dy * a.0 - dx * a.1) / det);
            let r = u * u + v * v;
            if r < 1.0 && p[3] < 255 {
                let s = (1.0 - r).powi(2) * 0.5 * (255 - p[3]) as f32;
                p[3] += s as u8;
            }
        }
    }
}

/// Some rows of the picture at twice its size, with how near each point is.
struct Band {
    w: usize,
    y0: usize,
    h: usize,
    col: Vec<u32>,
    far: Vec<f32>,
    tint: [f32; 3],
}

impl Band {
    fn mesh(&mut self, v: &[Dot], ix: &[u16], ink: &Ink) {
        for t in ix.chunks_exact(3) {
            self.tri(v[t[0] as usize], v[t[1] as usize], v[t[2] as usize], ink);
        }
    }

    fn tri(&mut self, a: Dot, b: Dot, c: Dot, ink: &Ink) {
        let (ax, ay, bx, by, cx, cy) = (a.p[0], a.p[1], b.p[0], b.p[1], c.p[0], c.p[1]);
        let top = ay.min(by).min(cy).max(self.y0 as f32);
        let end = ay.max(by).max(cy).min((self.y0 + self.h) as f32);
        if top >= end {
            return;
        }
        let area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
        if area.abs() < 1e-6 {
            return;
        }
        // (the skin seen from inside is behind the skin seen from outside; only hair has two sides)
        if area > 0.0 && matches!(ink, Ink::Tex(_, false)) {
            return;
        }
        let k = 1.0 / area;
        // how much of b and of c a point has: a plane each
        let (bdx, bdy) = ((cy - ay) * k, -(cx - ax) * k);
        let (cdx, cdy) = (-(by - ay) * k, (bx - ax) * k);
        let grad = |f: fn(&Dot) -> f32| {
            let (fa, fb, fc) = (f(&a), f(&b), f(&c));
            let (dx, dy) = ((fb - fa) * bdx + (fc - fa) * cdx, (fb - fa) * bdy + (fc - fa) * cdy);
            (fa - dx * ax - dy * ay, dx, dy)
        };
        let (z, u, v, l, hi) = (grad(|d| d.p[2]), grad(|d| d.a[0]), grad(|d| d.a[1]), grad(|d| d.a[2]), grad(|d| d.a[3]));
        let (b0, c0) = (-bdx * ax - bdy * ay, -cdx * ax - cdy * ay);
        let edges = [(b0, bdx, bdy), (c0, cdx, cdy), (1.0 - b0 - c0, -bdx - cdx, -bdy - cdy)];
        let lit = hi.0 != 0.0 || hi.1 != 0.0 || hi.2 != 0.0;
        for y in (top - 0.5).ceil().max(self.y0 as f32) as usize..(end + 0.5).floor().min((self.y0 + self.h) as f32) as usize {
            let py = y as f32 + 0.5;
            let (mut x0, mut x1) = (ax.min(bx).min(cx).max(0.0), ax.max(bx).max(cx).min(self.w as f32));
            for (o, dx, dy) in edges {
                let e = o + dy * py;
                if dx > 1e-9 {
                    x0 = x0.max(-e / dx);
                } else if dx < -1e-9 {
                    x1 = x1.min(-e / dx);
                } else if e < 0.0 {
                    x1 = x0 - 1.0;
                }
            }
            let (i0, i1) = ((x0 - 0.5).ceil().max(0.0) as usize, ((x1 + 0.5).floor().max(0.0) as usize).min(self.w));
            if i0 >= i1 {
                continue;
            }
            let row = (y - self.y0) * self.w;
            let px = i0 as f32 + 0.5;
            let s = |g: (f32, f32, f32)| (g.0 + g.1 * px + g.2 * py, g.1);
            let ((mut pz, dz), (mut pu, du), (mut pv, dv), (mut pl, dl), (mut ph, dh)) = (s(z), s(u), s(v), s(l), s(hi));
            let far = &mut self.far[row + i0..row + i1];
            let col = &mut self.col[row + i0..row + i1];
            for (f, o) in far.iter_mut().zip(col) {
                if pz > *f {
                    let c = match ink {
                        Ink::Flat(c) => Some(*c),
                        Ink::Tex(t, holes) => {
                            let x = ((pu * t.w as f32) as i32).rem_euclid(t.w as i32) as usize;
                            let y = ((pv * t.h as f32) as i32).rem_euclid(t.h as i32) as usize;
                            let q = t.px[y * t.w + x];
                            if *holes && q[3] < 110 { None } else { Some([q[0] as f32, q[1] as f32, q[2] as f32]) }
                        }
                    };
                    if let Some(mut c) = c {
                        c = c.map(|v| v * pl);
                        if lit && ph > 0.01 {
                            // (a light on the working muscles, not paint: the clothes stay clothes)
                            c = std::array::from_fn(|i| c[i] * (1.0 - ph * 0.12) + self.tint[i] * pl * ph * 0.2);
                        }
                        let b = c.map(|v| (v as i32).clamp(0, 255) as u32);
                        *o = 0xff000000 | b[2] << 16 | b[1] << 8 | b[0];
                        *f = pz;
                    }
                }
                pz += dz;
                pu += du;
                pv += dv;
                pl += dl;
                ph += dh;
            }
        }
    }

    /// Four samples become a point, so the edges are smooth.
    fn shrink(&self, out: &mut [u8], w: usize) {
        for (y, row) in out.chunks_mut(w * 4).enumerate() {
            let (a, b) = (&self.col[y * 2 * self.w..][..self.w], &self.col[(y * 2 + 1) * self.w..][..self.w]);
            for ((p, a), b) in row.chunks_exact_mut(4).zip(a.chunks_exact(2)).zip(b.chunks_exact(2)) {
                if (a[0] | a[1] | b[0] | b[1]) == 0 {
                    continue;
                }
                // two channels at a time
                let lo = |c: u32| c & 0x00ff00ff;
                let hi = |c: u32| c >> 8 & 0x00ff00ff;
                let l = (lo(a[0]) + lo(a[1]) + lo(b[0]) + lo(b[1]) + 0x00020002) >> 2 & 0x00ff00ff;
                let h = (hi(a[0]) + hi(a[1]) + hi(b[0]) + hi(b[1]) + 0x00020002) >> 2 & 0x00ff00ff;
                p.copy_from_slice(&(l | h << 8).to_le_bytes());
            }
        }
    }
}

/// One camera for a whole move, so the person doesn't swim: every frame of it fits, just.
#[allow(clippy::too_many_arguments)]
pub fn camera(b: &Body, frames: &[Pose], view: View, bell: Bell, holds: usize, shot: &Shot, side: u8, aspect: f32) -> Cam {
    let (mut lo, mut hi, mut pts) = ([f32::MAX; 3], [f32::MIN; 3], vec![]);
    let n = frames.len().max(1) * 3;
    for i in 0..n {
        let p = b.pose(&crate::figure::at(frames, i as f32 / n as f32), view, bell, holds, &[]);
        for k in 0..3 {
            lo[k] = lo[k].min(p.lo[k]);
            hi[k] = hi[k].max(p.hi_[k]);
        }
        pts.extend(p.v.iter().step_by(23).map(|q| q.0));
        if let Some((b, _)) = p.bell {
            pts.extend([[0.1, 0.0, 0.0], [-0.1, 0.0, 0.0], [0.0, 0.1, 0.0], [0.0, -0.1, 0.0]].map(|o| add(b, o, 1.0)));
        }
    }
    // (a close view: only what is above `from` has to fit)
    if let Some(y) = shot.from {
        pts.retain(|p| p[1] >= y);
    }
    let mat = shot.mat.then(|| [(lo[0] - 0.1).min(-0.36), (hi[0] + 0.1).max(0.36), lo[2] - 0.12, hi[2] + 0.12]);
    if let Some([x0, x1, z0, z1]) = mat {
        pts.extend([[x0, 0.0, z0], [x0, 0.0, z1], [x1, 0.0, z0], [x1, 0.0, z1]]);
    }
    let wall = shot.wall.then_some(hi[2] + 0.03);
    if let Some(z) = wall {
        pts.extend([[lo[0], 1.25, z], [hi[0], 1.25, z]]);
    }
    let yaw = shot.yaw.unwrap_or(if view == View::Side { -40.0 } else { -18.0 });
    let mid = |k: usize| (lo[k] + hi[k]) / 2.0;
    let mut cam = Cam { at: [mid(0), mid(1), mid(2)], yaw: if side == 2 { -yaw } else { yaw }, pitch: shot.pitch.unwrap_or(6.0), size: 2.2, wall, mat };
    // look, then step nearer or back and aim at the middle, until it fits
    for _ in 0..4 {
        let eye = Eye::new(&cam, aspect, 1.0);
        let (mut x, mut y) = ((f32::MAX, f32::MIN), (f32::MAX, f32::MIN));
        for p in &pts {
            let q = eye.see(*p);
            x = (x.0.min(q[0]), x.1.max(q[0]));
            y = (y.0.min(q[1]), y.1.max(q[1]));
        }
        let (dx, dy) = (((x.0 + x.1) - aspect) / 2.0 * cam.size, ((y.0 + y.1) - 1.0) / 2.0 * cam.size);
        cam.at = add(add(cam.at, eye.x, dx), eye.y, -dy);
        cam.size *= ((x.1 - x.0) / aspect).max(y.1 - y.0) * 1.05;
    }
    cam
}

/// How a move likes to be looked at.
#[derive(Clone, Default)]
pub struct Shot {
    pub yaw: Option<f32>,
    pub pitch: Option<f32>,
    pub from: Option<f32>, // a close view: her from this height up
    pub wall: bool,
    pub mat: bool,
}

impl Free {
    /// The other side of a floor pose.
    pub fn swapped(mut self) -> Free {
        let m = |v: V| [-v[0], v[1], v[2]];
        let t = |v: V| [v[0], -v[1], -v[2]];
        self.hip = m(self.hip);
        (self.pel, self.chest, self.face) = (t(self.pel), t(self.chest), t(self.face));
        for l in [&mut self.foot, &mut self.knee, &mut self.hand, &mut self.elbow] {
            *l = [m(l[1]), m(l[0])];
        }
        self.point.swap(0, 1);
        self.flat = [-self.flat[1], -self.flat[0]];
        self.palm = [-self.palm[1], -self.palm[0]];
        self
    }
}
