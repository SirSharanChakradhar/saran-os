//! The coach on screen: a jointed figure that moves between a move's key poses, with its
//! kettlebell, the bell's path, a motion trail and, for the lymph moves, the flow of lymph
//! towards the nodes at the collarbone, armpits and groin.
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

#[derive(Clone, Copy, PartialEq)]
pub enum Anchor {
    Foot, // the near foot stays put (hinges, squats)
    Hip,  // the hips stay put (marching, lying)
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
}

/// Standing tall, arms relaxed.
pub const STAND: Pose = Pose { lean: 0.0, head: 0.0, ua: [6.0, 6.0], fa: [10.0, 10.0], th: [0.0, 0.0], sh: [0.0, 0.0], heel: 0.0, shrug: 0.0, twist: 0.0 };

impl Pose {
    pub const fn lean(mut self, v: f32) -> Pose {
        self.lean = v;
        self
    }
    pub const fn head(mut self, v: f32) -> Pose {
        self.head = v;
        self
    }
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
    pub const fn heel(mut self, v: f32) -> Pose {
        self.heel = v;
        self
    }
    pub const fn shrug(mut self, v: f32) -> Pose {
        self.shrug = v;
        self
    }
    pub const fn twist(mut self, v: f32) -> Pose {
        self.twist = v;
        self
    }

    /// The other side: limbs swapped (and, seen from the front, mirrored).
    pub fn swapped(mut self, view: View) -> Pose {
        self.ua.swap(0, 1);
        self.fa.swap(0, 1);
        self.th.swap(0, 1);
        self.sh.swap(0, 1);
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

// ---------------------------------------------------------------- the body

// lengths, in figure units (a person is about 190 tall)
const TRUNK: f32 = 54.0;
const NECK: f32 = 7.0;
const HEAD_R: f32 = 11.5;
const UARM: f32 = 28.0;
const FARM: f32 = 26.0;
const THIGH: f32 = 42.0;
const SHIN: f32 = 40.0;
const FOOT: f32 = 12.0;
const SHOULDER: f32 = 15.0; // half the shoulders' width (front)
const HIPW: f32 = 9.0;

fn dir(deg: f32) -> (f32, f32) {
    let a = deg.to_radians();
    (a.sin(), a.cos())
}

/// The joints of one pose, in figure units, hips at (0, 0) before grounding.
#[derive(Clone, Copy, Default)]
pub struct Body {
    pub hip: [(f32, f32); 2],
    pub knee: [(f32, f32); 2],
    pub ankle: [(f32, f32); 2],
    pub toe: [(f32, f32); 2],
    pub neck: (f32, f32),
    pub head: (f32, f32),
    pub shoulder: [(f32, f32); 2],
    pub elbow: [(f32, f32); 2],
    pub hand: [(f32, f32); 2],
    pub bell: Option<(f32, f32)>,
    pub pelvis: (f32, f32),
}

fn add(a: (f32, f32), d: (f32, f32), k: f32) -> (f32, f32) {
    (a.0 + d.0 * k, a.1 + d.1 * k)
}

pub fn body(p: &Pose, view: View, bell: Bell, anchor: Anchor) -> Body {
    // limb direction: seen from the front, limb 0 points to the left of the screen
    let limb = |i: usize, deg: f32| {
        let (x, y) = dir(deg);
        if view == View::Front && i == 0 { (-x, y) } else { (x, y) }
    };
    let trunk = dir(180.0 - p.lean);
    let perp = (-trunk.1, trunk.0); // to the screen-right of the trunk (front view)
    let pelvis = (0.0, 0.0);
    let mut b = Body { pelvis, ..Default::default() };
    let half_hip = if view == View::Front { HIPW } else { 0.0 };
    let half_sh = if view == View::Front { SHOULDER * (1.0 - 0.55 * p.twist.abs()) } else { 0.0 };
    for i in 0..2 {
        let s = if i == 0 { -1.0 } else { 1.0 };
        b.hip[i] = add(pelvis, perp, s * half_hip);
        b.knee[i] = add(b.hip[i], limb(i, p.th[i]), THIGH);
        b.ankle[i] = add(b.knee[i], limb(i, p.sh[i]), SHIN);
        let foot_deg = if view == View::Front { p.sh[i] + 70.0 } else { p.sh[i] + 90.0 - p.heel };
        let foot_len = if view == View::Front { FOOT * 0.55 } else { FOOT };
        b.toe[i] = add(b.ankle[i], limb(i, foot_deg), foot_len);
        if view == View::Front && p.heel > 0.0 {
            // seen from the front, a heel raise just lifts the ankle a little
            b.ankle[i].1 -= p.heel * 0.12;
        }
    }
    b.neck = add(pelvis, trunk, TRUNK);
    b.head = add(b.neck, dir(180.0 - p.lean - p.head), NECK + HEAD_R);
    let top = add(pelvis, trunk, TRUNK - 5.0 + p.shrug);
    for i in 0..2 {
        let s = if i == 0 { -1.0 } else { 1.0 };
        b.shoulder[i] = add(top, perp, s * half_sh);
        b.elbow[i] = add(b.shoulder[i], limb(i, p.ua[i]), UARM);
        b.hand[i] = add(b.elbow[i], limb(i, p.fa[i]), FARM);
    }
    b.bell = match bell {
        Bell::None => None,
        Bell::One => Some(add(b.hand[0], limb(0, p.fa[0]), 9.0)),
        Bell::Two => {
            let m = ((b.hand[0].0 + b.hand[1].0) / 2.0, (b.hand[0].1 + b.hand[1].1) / 2.0);
            let d = dir((p.fa[0] + p.fa[1]) / 2.0);
            let d = if view == View::Front { (0.0, d.1) } else { d };
            Some(add(m, d, 9.0))
        }
    };
    // onto the floor: the lowest point touches y = 0
    let mut low = f32::MIN;
    for q in b.points() {
        low = low.max(q.1);
    }
    low = low.max(b.head.1 + HEAD_R);
    if let Some(k) = b.bell {
        low = low.max(k.1 + 9.0);
    }
    let dx = match (anchor, view) {
        (Anchor::Foot, View::Side) => -b.ankle[0].0,
        _ => 0.0,
    };
    b.shift(dx, -low);
    b
}

impl Body {
    fn points(&self) -> Vec<(f32, f32)> {
        let mut v = vec![self.neck, self.pelvis];
        for i in 0..2 {
            v.extend([self.hip[i], self.knee[i], self.ankle[i], self.toe[i], self.shoulder[i], self.elbow[i], self.hand[i]]);
        }
        v
    }

    fn shift(&mut self, dx: f32, dy: f32) {
        let m = |p: &mut (f32, f32)| {
            p.0 += dx;
            p.1 += dy;
        };
        m(&mut self.neck);
        m(&mut self.head);
        m(&mut self.pelvis);
        for i in 0..2 {
            for p in [&mut self.hip[i], &mut self.knee[i], &mut self.ankle[i], &mut self.toe[i], &mut self.shoulder[i], &mut self.elbow[i], &mut self.hand[i]] {
                m(p);
            }
        }
        if let Some(k) = self.bell.as_mut() {
            m(k);
        }
    }

    /// Bounding box (x0, y0, x1, y1).
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut grow = |p: (f32, f32), r: f32| {
            b.0 = b.0.min(p.0 - r);
            b.1 = b.1.min(p.1 - r);
            b.2 = b.2.max(p.0 + r);
            b.3 = b.3.max(p.1 + r);
        };
        for p in self.points() {
            grow(p, 5.0);
        }
        grow(self.head, HEAD_R);
        if let Some(k) = self.bell {
            grow(k, 10.0);
        }
        b
    }
}

/// How a move's figure fits a box: the same scale and place for every frame of the move,
/// so the figure doesn't swim.
#[derive(Clone, Copy)]
pub struct Fit {
    pub k: f32,
    pub ox: f32,
    pub oy: f32, // the floor
    pub x0: f32, // the box, left and right (the floor line stays inside)
    pub x1: f32,
}

pub fn fit(frames: &[Pose], view: View, bell: Bell, anchor: Anchor, x: f32, y: f32, w: f32, h: f32) -> Fit {
    let mut bb = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for k in 0..(frames.len().max(1) * 6) {
        let t = k as f32 / (frames.len().max(1) * 6) as f32;
        let b = body(&at(frames, t), view, bell, anchor).bounds();
        bb = (bb.0.min(b.0), bb.1.min(b.1), bb.2.max(b.2), bb.3.max(b.3));
    }
    // always room for a standing person, so lying moves don't look giant
    bb.1 = bb.1.min(-190.0);
    bb.0 = bb.0.min(-50.0);
    bb.2 = bb.2.max(50.0);
    let k = (w / (bb.2 - bb.0)).min(h / (bb.3 - bb.1)) * 0.92;
    let ox = x + w / 2.0 - (bb.0 + bb.2) / 2.0 * k;
    let oy = y + h - 6.0;
    Fit { k, ox, oy, x0: x, x1: x + w }
}

// ---------------------------------------------------------------- drawing

pub struct Look {
    pub body: u32,   // the near limbs and trunk
    pub glow: u32,   // the colour behind them
    pub far: u32,    // the far limbs
    pub floor: bool, // floor line and shadow
    pub trail: bool, // a fading copy of where it just was
    pub bell_path: bool,
    pub lymph: bool, // lymph flow and nodes
}

fn alpha(c: u32, a: f32) -> u32 {
    let base = ((c >> 24) & 0xff) as f32 / 255.0;
    (((base * a).clamp(0.0, 1.0) * 255.0) as u32) << 24 | (c & 0x00ffffff)
}

fn lerp(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// Draw the move at `t` (0..1 of a rep); `clock` (seconds) drives the lymph flow.
#[allow(clippy::too_many_arguments)]
pub fn draw(g: &mut Gfx, frames: &[Pose], view: View, bell: Bell, anchor: Anchor, fit: Fit, t: f32, tempo: f32, clock: f32, look: &Look) {
    let k = fit.k;
    let sc = |p: (f32, f32)| (fit.ox + p.0 * k, fit.oy + p.1 * k);
    let now = body(&at(frames, t), view, bell, anchor);

    if look.floor {
        let (x0, _, x1, _) = now.bounds();
        let (sx0, fy) = sc((x0, 0.0));
        let (sx1, _) = sc((x1, 0.0));
        let cx = (sx0 + sx1) / 2.0;
        // a soft shadow under the feet
        for i in 0..6 {
            let r = (sx1 - sx0) * 0.5 + 24.0 - i as f32 * 5.0;
            g.pill(cx - r, fy - 5.0 + i as f32 * 0.5, r * 2.0, 10.0 - i as f32, 5.0, 0x0a000000);
        }
        // the floor, fading out at both ends
        let (fx0, fx1) = ((fit.ox - 150.0 * k).max(fit.x0), (fit.ox + 150.0 * k).min(fit.x1));
        let n = 24;
        for i in 0..n {
            let a = (i as f32 + 0.5) / n as f32;
            let fade = 1.0 - (a * 2.0 - 1.0).abs();
            let xa = fx0 + (fx1 - fx0) * i as f32 / n as f32;
            let xb = fx0 + (fx1 - fx0) * (i + 1) as f32 / n as f32;
            g.line(&[(xa, fy + 1.0), (xb, fy + 1.0)], 2.0, alpha(0x40ffffff, fade));
        }
    }

    // the bell's path over a whole rep, faint
    if look.bell_path && bell != Bell::None {
        let pts: Vec<(f32, f32)> = (0..=48).filter_map(|i| body(&at(frames, i as f32 / 48.0), view, bell, anchor).bell.map(sc)).collect();
        if pts.len() > 2 {
            for (i, w) in pts.windows(2).enumerate() {
                let a = 0.10 + 0.10 * ((i as f32 / 4.0 + clock * 3.0).sin() * 0.5 + 0.5);
                g.line(&[w[0], w[1]], 3.0 * k.max(0.6), alpha(look.glow, a));
            }
        }
    }

    // a trail: where it was a moment ago
    if look.trail {
        for (j, back) in [0.10f32, 0.05].iter().enumerate() {
            let past = body(&at(frames, t - back / tempo.max(0.3)), view, bell, anchor);
            let a = if j == 0 { 0.10 } else { 0.18 };
            skeleton(g, &past, view, &sc, k, alpha(look.body, a), alpha(look.body, a * 0.7), None, true);
        }
    }

    // glow behind, then the body
    skeleton(g, &now, view, &sc, k * 1.9, alpha(look.glow, 0.16), alpha(look.glow, 0.10), None, false);
    skeleton(g, &now, view, &sc, k, look.body, look.far, Some(look.glow), false);

    if look.lymph {
        lymph(g, &now, view, &sc, k, clock, look.glow);
    }
}

/// The figure's lines: far limbs first (dimmer), trunk and head, near limbs on top.
#[allow(clippy::too_many_arguments)]
fn skeleton(g: &mut Gfx, b: &Body, view: View, sc: &dyn Fn((f32, f32)) -> (f32, f32), k: f32, near: u32, far: u32, accent: Option<u32>, ghost: bool) {
    let w_limb = 7.2 * k;
    let w_trunk = 11.0 * k;
    let (back, front) = match view {
        View::Side => (1usize, 0usize),
        View::Front => (0, 1), // both are equal from the front
    };
    let side_col = |i: usize| if view == View::Side && i == back { far } else { near };
    // far leg and arm behind the trunk (side view)
    let leg = |g: &mut Gfx, i: usize, c: u32| {
        g.line(&[sc(b.hip[i]), sc(b.knee[i]), sc(b.ankle[i]), sc(b.toe[i])], w_limb * 1.08, c);
    };
    let arm = |g: &mut Gfx, i: usize, c: u32| {
        g.line(&[sc(b.shoulder[i]), sc(b.elbow[i]), sc(b.hand[i])], w_limb * 0.92, c);
    };
    if view == View::Side {
        leg(g, back, side_col(back));
        arm(g, back, side_col(back));
    }
    // trunk: pelvis to neck, and the shoulder line from the front
    g.line(&[sc(b.pelvis), sc(b.neck)], w_trunk, near);
    if view == View::Front {
        g.line(&[sc(b.shoulder[0]), sc(b.shoulder[1])], w_limb * 1.1, near);
        g.line(&[sc(b.hip[0]), sc(b.hip[1])], w_limb * 0.9, near);
        leg(g, 0, near);
        leg(g, 1, near);
    } else {
        leg(g, front, near);
    }
    let (hx, hy) = sc(b.head);
    g.circle(hx, hy, HEAD_R * k * if ghost { 1.0 } else { 1.04 }, near);
    if let (Some(a), false, View::Side) = (accent, ghost, view) {
        // a little light on the face, so you can tell which way it faces: across the head
        // from the neck, turned forward
        let up = (b.head.0 - b.neck.0, b.head.1 - b.neck.1);
        let n = (up.0 * up.0 + up.1 * up.1).sqrt().max(0.01);
        let fwd = (-up.1 / n, up.0 / n); // the trunk's "up" turned a quarter towards the front
        let fwd = if fwd.0 < 0.0 { (-fwd.0, -fwd.1) } else { fwd };
        g.circle(hx + fwd.0 * HEAD_R * k * 0.5, hy + fwd.1 * HEAD_R * k * 0.5, HEAD_R * k * 0.22, alpha(a, 0.9));
    }
    if view == View::Front {
        arm(g, 0, near);
        arm(g, 1, near);
    } else {
        arm(g, front, near);
    }
    // the kettlebell: iron ball, handle, a highlight
    if let (Some(p), false) = (b.bell, ghost) {
        let (x, y) = sc(p);
        let r = 9.5 * k;
        g.circle(x, y + r * 0.25, r * 1.05, 0xff2c2c30);
        g.circle(x, y + r * 0.25, r, 0xff3d3d44);
        g.circle(x - r * 0.35, y - r * 0.05, r * 0.32, 0x55ffffff);
        g.arc(x, y - r * 0.55, r * 0.62, std::f32::consts::PI, std::f32::consts::TAU, r * 0.28, 0xff3d3d44);
        if let Some(a) = accent {
            g.ring(x, y + r * 0.25, r * 1.05, 1.5, alpha(a, 0.5));
        }
    }
}

/// Lymph: glowing nodes, and drops flowing up the limbs towards them.
fn lymph(g: &mut Gfx, b: &Body, view: View, sc: &dyn Fn((f32, f32)) -> (f32, f32), k: f32, clock: f32, c: u32) {
    let pulse = (clock * 2.4).sin() * 0.5 + 0.5;
    let collar = lerp(b.neck, b.shoulder[0], 0.25);
    let collar2 = lerp(b.neck, b.shoulder[1], 0.25);
    let groin = b.pelvis;
    // routes: from a far point to a node
    let mut routes: Vec<Vec<(f32, f32)>> = vec![];
    for i in 0..2 {
        routes.push(vec![b.toe[i], b.ankle[i], b.knee[i], b.hip[i], groin]);
        routes.push(vec![b.hand[i], b.elbow[i], b.shoulder[i]]);
    }
    routes.push(vec![groin, lerp(groin, b.neck, 0.5), b.neck]);
    let drops = 5;
    for (ri, r) in routes.iter().enumerate() {
        if view == View::Side && (ri == 2 || ri == 3) {
            continue; // the far limbs are behind
        }
        let lens: Vec<f32> = r.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).collect();
        let total: f32 = lens.iter().sum::<f32>().max(1.0);
        for d in 0..drops {
            let s = ((clock * 0.35 + d as f32 / drops as f32 + ri as f32 * 0.13) % 1.0) * total;
            let mut acc = 0.0;
            for (j, l) in lens.iter().enumerate() {
                if s <= acc + l {
                    let p = lerp(r[j], r[j + 1], (s - acc) / l.max(0.01));
                    let (x, y) = sc(p);
                    let fade = (s / total * std::f32::consts::PI).sin();
                    g.circle(x, y, 3.2 * k.max(0.5) + 1.0, alpha(c, 0.25 * fade));
                    g.circle(x, y, 1.8 * k.max(0.5) + 0.6, alpha(color::WHITE, 0.85 * fade));
                    break;
                }
                acc += l;
            }
        }
    }
    // the nodes
    let mut nodes = vec![collar, groin];
    if view == View::Front {
        nodes.extend([collar2, b.shoulder[0], b.shoulder[1]]);
    } else {
        nodes.push(b.shoulder[0]);
    }
    for n in nodes {
        let (x, y) = sc(n);
        g.circle(x, y, (6.0 + 3.0 * pulse) * k.max(0.5), alpha(c, 0.22));
        g.circle(x, y, 3.0 * k.max(0.5) + 1.0, alpha(c, 0.95));
    }
}
