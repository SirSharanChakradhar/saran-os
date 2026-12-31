//! The coach's poses: a move goes from key pose to key pose (body.rs draws the person), and,
//! for the lymph moves, lymph flows towards the nodes at the collarbones and the groin.
//!
//! A pose is a set of angles. Every angle is measured from "pointing straight down":
//! 90 is forward (side view) or out to the side (front view), 180 is straight up.
//! The figure is then dropped onto the floor (its lowest point touches it), so a squat
//! only has to bend the legs.
use saranpod_ui::design::color;
use saranpod_ui::gfx::Gfx;

#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Side,  // seen from the side, facing right; limb 0 is the near one
    Front, // facing us; limb 0 is on the left of the screen
}

#[derive(Clone, Copy, PartialEq)]
pub enum Bell {
    None,
    Two, // both hands on one bell
    One, // in hand 0
}

/// A pose on the floor (or any other the flat angles can't say): places in metres, x to the
/// body's left, y up, z ahead; turns in degrees [lean forward, turn left, tilt right].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Free {
    pub hip: [f32; 3],
    pub pel: [f32; 3],        // the pelvis
    pub chest: [f32; 3],      // the spine bends from the pelvis to it
    pub face: [f32; 3],       // and the neck from there to it
    pub foot: [[f32; 3]; 2],  // the ankles
    pub knee: [[f32; 3]; 2],  // which way the knees point
    pub hand: [[f32; 3]; 2],  // the wrists
    pub elbow: [[f32; 3]; 2], // which way the elbows point ([0, 0, 0]: back, as usual)
    pub flat: [f32; 2],       // the sole on the floor, toes turned this far (NaN: it follows the shin)
    pub point: [f32; 2],      // toes pointed, degrees
    pub palm: [f32; 2],       // the palm on the floor, fingers turned this far (NaN: it follows the arm)
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Pose {
    pub lean: f32,    // trunk tilt: forward (side) or towards screen-right (front)
    pub head: f32,    // head tilt on top of the trunk
    pub ua: [f32; 2], // upper arms
    pub fa: [f32; 2], // forearms
    pub th: [f32; 2], // thighs
    pub sh: [f32; 2], // shins
    pub heel: f32,    // heels up (or the foot pointed), degrees
    pub shrug: f32,   // shoulders lifted
    pub twist: f32,   // front view: shoulders turned (0..1 narrows them)
    // for the person only (moves3d.json)
    pub belly: f32,         // breathed in, 0..1
    pub roll: f32,          // shoulders rolled back
    pub grip: f32,          // fingers curled more
    pub ha: [i8; 2],        // a place on the body the hand rests on (body::PLACES), or -1
    pub ho: [[f32; 3]; 2],  // and how far from it
    pub free: Option<Free>,
}

/// Standing tall, arms relaxed.
pub const STAND: Pose = Pose { lean: 0.0, head: 0.0, ua: [6.0, 6.0], fa: [10.0, 10.0], th: [0.0, 0.0], sh: [0.0, 0.0], heel: 0.0, shrug: 0.0, twist: 0.0, belly: 0.0, roll: 0.0, grip: 0.0, ha: [-1, -1], ho: [[0.0; 3]; 2], free: None };

impl Pose {
    /// Both arms the same: upper arm, forearm.
    pub const fn arms(mut self, u: f32, f: f32) -> Pose {
        self.ua = [u, u];
        self.fa = [f, f];
        self
    }
    pub const fn arm0(mut self, u: f32, f: f32) -> Pose {
        self.ua[0] = u;
        self.fa[0] = f;
        self
    }
    pub const fn arm1(mut self, u: f32, f: f32) -> Pose {
        self.ua[1] = u;
        self.fa[1] = f;
        self
    }
    /// Both legs the same: thigh, shin.
    pub const fn legs(mut self, t: f32, s: f32) -> Pose {
        self.th = [t, t];
        self.sh = [s, s];
        self
    }
    pub const fn leg0(mut self, t: f32, s: f32) -> Pose {
        self.th[0] = t;
        self.sh[0] = s;
        self
    }
    pub const fn leg1(mut self, t: f32, s: f32) -> Pose {
        self.th[1] = t;
        self.sh[1] = s;
        self
    }

    /// The other side: limbs swapped (and, seen from the front, mirrored).
    pub fn swapped(mut self, view: View) -> Pose {
        self.ua.swap(0, 1);
        self.fa.swap(0, 1);
        self.th.swap(0, 1);
        self.sh.swap(0, 1);
        // places come in pairs, right then left, from the fifth on
        let m = |a: i8| if a < 4 { a } else { a ^ 1 };
        self.ha = [m(self.ha[1]), m(self.ha[0])];
        let o = self.ho;
        self.ho = [[-o[1][0], o[1][1], o[1][2]], [-o[0][0], o[0][1], o[0][2]]];
        self.free = self.free.map(Free::swapped);
        if view == View::Front {
            self.lean = -self.lean;
            self.head = -self.head;
            self.twist = -self.twist;
        }
        self
    }

    fn mix(a: &Pose, b: &Pose, t: f32) -> Pose {
        // the short way round: 270 to 0 goes on through 360, not back through 180
        let l = |x: f32, y: f32| {
            let y = if y - x > 180.0 { y - 360.0 } else if y - x < -180.0 { y + 360.0 } else { y };
            x + (y - x) * t
        };
        let l2 = |x: [f32; 2], y: [f32; 2]| [l(x[0], y[0]), l(x[1], y[1])];
        Pose {
            lean: l(a.lean, b.lean),
            head: l(a.head, b.head),
            ua: l2(a.ua, b.ua),
            fa: l2(a.fa, b.fa),
            th: l2(a.th, b.th),
            sh: l2(a.sh, b.sh),
            heel: l(a.heel, b.heel),
            shrug: l(a.shrug, b.shrug),
            twist: l(a.twist, b.twist),
            belly: a.belly + (b.belly - a.belly) * t,
            roll: a.roll + (b.roll - a.roll) * t,
            grip: a.grip + (b.grip - a.grip) * t,
            ha: std::array::from_fn(|i| if t < 0.5 { a.ha[i] } else { b.ha[i] }),
            ho: std::array::from_fn(|i| if a.ha[i] == b.ha[i] { v3(a.ho[i], b.ho[i], t) } else if t < 0.5 { a.ho[i] } else { b.ho[i] }),
            free: match (&a.free, &b.free) {
                (Some(a), Some(b)) => Some(Free::mix(a, b, t)),
                _ => if t < 0.5 { a.free } else { b.free },
            },
        }
    }
}

fn v3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

impl Free {
    fn mix(a: &Free, b: &Free, t: f32) -> Free {
        let two = |x: &[[f32; 3]; 2], y: &[[f32; 3]; 2]| [v3(x[0], y[0], t), v3(x[1], y[1], t)];
        let each = |x: [f32; 2], y: [f32; 2]| std::array::from_fn(|i| match (x[i].is_nan(), y[i].is_nan()) {
            (false, false) => x[i] + (y[i] - x[i]) * t,
            _ => if t < 0.5 { x[i] } else { y[i] },
        });
        Free {
            hip: v3(a.hip, b.hip, t),
            pel: v3(a.pel, b.pel, t),
            chest: v3(a.chest, b.chest, t),
            face: v3(a.face, b.face, t),
            foot: two(&a.foot, &b.foot),
            knee: two(&a.knee, &b.knee),
            hand: two(&a.hand, &b.hand),
            elbow: two(&a.elbow, &b.elbow),
            flat: each(a.flat, b.flat),
            point: each(a.point, b.point),
            palm: each(a.palm, b.palm),
        }
    }
}

/// Where the move is at `t` (0..1 over one rep): eased from key pose to key pose, and back
/// to the first.
pub fn at(frames: &[Pose], t: f32) -> Pose {
    if frames.len() < 2 {
        return frames.first().copied().unwrap_or(STAND);
    }
    let n = frames.len() as f32;
    let p = t.rem_euclid(1.0) * n;
    let i = p.floor() as usize % frames.len();
    let f = p - p.floor();
    let e = f * f * (3.0 - 2.0 * f); // smoothstep
    Pose::mix(&frames[i], &frames[(i + 1) % frames.len()], e)
}

/// Lymph: glowing nodes, and drops flowing along `routes` towards them;
/// none below `floor` (a close view cuts her off there).
pub fn flow(g: &mut Gfx, routes: &[&[(f32, f32)]], nodes: &[(f32, f32)], floor: f32, clock: f32, c: u32) {
    let _keep = saranpod_ui::mode::as_is(); // light on her clothes, in light mode too
    let fade = |c: u32, a: f32| ((a.clamp(0.0, 1.0) * 255.0) as u32) << 24 | (c & 0x00ffffff);
    for (ri, r) in routes.iter().enumerate() {
        let lens: Vec<f32> = r.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).collect();
        let total = lens.iter().sum::<f32>().max(1.0);
        for d in 0..5 {
            let s = ((clock * 0.35 + d as f32 / 5.0 + ri as f32 * 0.13) % 1.0) * total;
            let mut gone = 0.0;
            for (w, l) in r.windows(2).zip(&lens) {
                if s <= gone + l {
                    let k = (s - gone) / l.max(0.01);
                    let (x, y) = (w[0].0 + (w[1].0 - w[0].0) * k, w[0].1 + (w[1].1 - w[0].1) * k);
                    let a = (s / total * std::f32::consts::PI).sin();
                    if y < floor {
                        g.circle(x, y, 7.0, fade(c, 0.3 * a));
                        g.circle(x, y, 3.6, fade(color::WHITE, 0.85 * a));
                    }
                    break;
                }
                gone += l;
            }
        }
    }
    let pulse = (clock * 2.4).sin() * 0.5 + 0.5;
    for (x, y) in nodes.iter().filter(|n| n.1 < floor) {
        g.circle(*x, *y, 10.0 + 5.0 * pulse, fade(c, 0.22));
        g.circle(*x, *y, 5.0, fade(c, 0.95));
    }
}
