//! Saran Fitness: lymph-flow routines, kettlebell training and warm-ups, with an animated
//! coach that shows each move, a voice that counts your reps, and a record of your days.
//!
//! Screens: Home (Workouts · Moves · Activity), a routine's page, the workout player, the
//! finish card and Settings. The exercise library is moves.json.
mod body;
mod coach;
mod figure;
mod moves;

use saranpod_ui::design::{color, size};
use coach::{Coach, DATA, Lang};
use moves::{Library, Step};
use saranpod_ui::app::{K, Ui};
use saranpod_ui::gfx::{Align, F, Gfx, H, W};
use saranpod_ui::widgets as wd;
use std::collections::HashSet;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tiny_skia::Pixmap;

const GREY: u32 = color::GRAY;
const DIM: u32 = color::TEXT2;
const CARD: u32 = 0x14ffffff;
/// The person's place on every page with a list: x, y, width, height. Her words go under it.
const STAGE: (f32, f32, f32, f32) = (32.0, 140.0, 440.0, 380.0);
/// The list beside her: x, y, width.
const LIST: (f32, f32, f32) = (496.0, 160.0, CW - 48.0 - 496.0);
const TABS: [&str; 3] = ["Workouts", "Moves", "Activity"];

fn alpha(c: u32, a: f32) -> u32 {
    (((a.clamp(0.0, 1.0) * 255.0) as u32) << 24) | (c & 0x00ffffff)
}

fn unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn mmss(s: f32) -> String {
    let s = s.max(0.0).round() as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

// ---------------------------------------------------------------- settings and history

struct Cfg {
    voice: bool,
    beeps: bool,
    telugu: bool,
    bell: u32,   // kettlebell kg
    weight: u32, // body kg
}

impl Cfg {
    fn load() -> Cfg {
        let t = std::fs::read_to_string(format!("{DATA}/settings.cfg")).unwrap_or_default();
        let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim().to_string());
        Cfg {
            voice: get("voice").map(|v| v == "1").unwrap_or(true),
            beeps: get("beeps").map(|v| v == "1").unwrap_or(true),
            telugu: get("telugu").map(|v| v == "1").unwrap_or(false),
            bell: get("bell").and_then(|v| v.parse().ok()).unwrap_or(12),
            weight: get("weight").and_then(|v| v.parse().ok()).unwrap_or(70),
        }
    }
    fn save(&self) {
        let _ = std::fs::create_dir_all(DATA);
        let b = |v: bool| if v { 1 } else { 0 };
        let _ = std::fs::write(
            format!("{DATA}/settings.cfg"),
            format!("voice={}\nbeeps={}\ntelugu={}\nbell={}\nweight={}\n", b(self.voice), b(self.beeps), b(self.telugu), self.bell, self.weight),
        );
    }
}

#[derive(Clone)]
struct Session {
    when: i64,
    name: String,
    secs: u32,
    reps: u32,
    kcal: u32,
}

fn history() -> Vec<Session> {
    std::fs::read_to_string(format!("{DATA}/history.txt"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let v: Vec<&str> = l.split('\t').collect();
            Some(Session { when: v.first()?.parse().ok()?, name: v.get(1)?.to_string(), secs: v.get(2)?.parse().ok()?, reps: v.get(3)?.parse().ok()?, kcal: v.get(4)?.parse().ok()? })
        })
        .collect()
}

fn add_history(s: &Session) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(DATA);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(format!("{DATA}/history.txt")) {
        let _ = writeln!(f, "{}\t{}\t{}\t{}\t{}", s.when, s.name.replace('\t', " "), s.secs, s.reps, s.kcal);
    }
}

/// Local day number (days since 1970 in local time).
fn day_of(t: i64) -> i64 {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let tt = t as libc::time_t;
    unsafe { libc::localtime_r(&tt, &mut tm) };
    (t + tm.tm_gmtoff as i64).div_euclid(86400)
}

/// Days in a row with a workout, ending today or yesterday.
fn streak(h: &[Session]) -> u32 {
    let days: HashSet<i64> = h.iter().map(|s| day_of(s.when)).collect();
    let today = day_of(unix());
    let mut d = if days.contains(&today) { today } else { today - 1 };
    let mut n = 0;
    while days.contains(&d) {
        n += 1;
        d -= 1;
    }
    n
}

// ---------------------------------------------------------------- the workout player

#[derive(Clone)]
struct Block {
    mv: usize,
    amount: u32, // reps, or seconds when timed
    timed: bool,
    side: u8, // 0 both, 1 first side, 2 second side
    set: u32,
    sets: u32,
    rest: u32,   // rest after this block
    say: String, // what the coach says before it
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Ready,
    Work,
    Rest,
}

struct Player {
    name: String,
    cat: usize,
    blocks: Vec<Block>,
    i: usize,
    phase: Phase,
    since: Instant, // phase start (moved on by pauses)
    paused: Option<Instant>,
    started: Instant,
    count: u32,
    reps: u32,
    kcal: f32,
    work: f32,
    last_tick: i64,
    said_ten: bool,
    half: i64, // breathing: last half-breath spoken
    quit: Option<Instant>,
    fit: Option<(usize, u8, Fit)>,
    toast: Option<(String, Instant)>,
}

fn amount_text(b: &Block, lib: &Library) -> String {
    let m = &lib.moves[b.mv];
    let each = if m.sided && b.side == 1 { " each side" } else { "" };
    if b.timed {
        if b.amount >= 60 && b.amount % 60 == 0 {
            let n = b.amount / 60;
            format!("{n} minute{}{each}", if n == 1 { "" } else { "s" })
        } else {
            format!("{} seconds{each}", b.amount)
        }
    } else if m.breath {
        format!("{} breaths{each}", b.amount)
    } else {
        format!("{} reps{each}", b.amount)
    }
}

impl Player {
    fn new(lib: &Library, name: &str, cat: usize, steps: &[Step]) -> Player {
        let mut blocks: Vec<Block> = vec![];
        for (si, s) in steps.iter().enumerate() {
            let m = &lib.moves[s.mv];
            let (amount, timed) = if s.reps > 0 { (s.reps, false) } else { (s.secs.max(10), true) };
            let sides: &[u8] = if m.sided { &[1, 2] } else { &[0] };
            for set in 1..=s.sets {
                for &side in sides {
                    let last_side = side != 1;
                    let rest = if !last_side {
                        6 // switch sides
                    } else if set < s.sets {
                        s.rest.max(8)
                    } else if si + 1 < steps.len() {
                        s.rest.max(8)
                    } else {
                        0
                    };
                    blocks.push(Block { mv: s.mv, amount, timed, side, set, sets: s.sets, rest, say: String::new() });
                }
            }
        }
        // what the coach says before each block: the move's name and its tip the first time
        let mut seen = HashSet::new();
        for k in 0..blocks.len() {
            let b = blocks[k].clone();
            let m = &lib.moves[b.mv];
            let first = seen.insert(b.mv);
            let prev_same = k > 0 && blocks[k - 1].mv == b.mv;
            blocks[k].say = if k == 0 {
                format!("{name}. First up, {}. {}. {}", m.name, amount_text(&b, lib), m.cue)
            } else if prev_same && b.side == 2 {
                "Switch sides.".to_string()
            } else if prev_same {
                format!("Rest. Set {} coming up.", b.set)
            } else if first {
                format!("Rest. Next up, {}. {}. {}", m.name, amount_text(&b, lib), m.cue)
            } else {
                format!("Rest. Next up, {}. {}.", m.name, amount_text(&b, lib))
            };
        }
        let now = Instant::now();
        Player {
            name: name.into(),
            cat,
            blocks,
            i: 0,
            phase: Phase::Ready,
            since: now,
            paused: None,
            started: now,
            count: 0,
            reps: 0,
            kcal: 0.0,
            work: 0.0,
            last_tick: -1,
            said_ten: false,
            half: -1,
            quit: None,
            fit: None,
            toast: None,
        }
    }

    /// Everything the coach will say, to make ahead.
    fn phrases(&self, lib: &Library, telugu: bool) -> Vec<(String, Lang)> {
        let mut v: Vec<(String, Lang)> = self.blocks.iter().map(|b| (b.say.clone(), Lang::En)).collect();
        for t in ["Ten seconds.", "Breathe in.", "And out.", "Workout complete. Great work!", "Workout ended. Well done for showing up."] {
            v.push((t.into(), Lang::En));
        }
        let most = self.blocks.iter().filter(|b| !b.timed && !lib.moves[b.mv].breath).map(|b| b.amount).max().unwrap_or(0);
        v.extend(Coach::numbers(telugu, most));
        v.sort();
        v.dedup();
        v
    }

    fn elapsed(&self) -> f32 {
        let end = self.paused.unwrap_or_else(Instant::now);
        end.saturating_duration_since(self.since).as_secs_f32()
    }

    fn phase_len(&self, lib: &Library) -> f32 {
        let b = &self.blocks[self.i];
        match self.phase {
            Phase::Ready => 9.0,
            Phase::Rest => self.blocks.get(self.i.wrapping_sub(1)).map(|p| p.rest as f32).unwrap_or(5.0),
            Phase::Work => {
                if b.timed {
                    b.amount as f32
                } else {
                    b.amount as f32 * lib.moves[b.mv].rep_secs()
                }
            }
        }
    }

    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.since = Instant::now();
        self.count = 0;
        self.last_tick = -1;
        self.said_ten = false;
        self.half = -1;
    }

    /// Advance the clock. Returns true when the workout is over.
    fn tick(&mut self, lib: &Library, coach: &mut Coach, cfg: &Cfg) -> bool {
        if self.paused.is_some() {
            return false;
        }
        let e = self.elapsed();
        let len = self.phase_len(lib);
        let b = self.blocks[self.i].clone();
        let m = &lib.moves[b.mv];
        match self.phase {
            Phase::Ready | Phase::Rest => {
                if self.last_tick < 0 {
                    self.last_tick = 99;
                    if self.phase == Phase::Rest {
                        coach.beep("rest");
                    }
                    coach.say(&b.say, Lang::En);
                }
                let left = (len - e).ceil() as i64;
                if left <= 3 && left >= 1 && left < self.last_tick {
                    self.last_tick = left;
                    coach.beep("tick");
                }
                if e >= len {
                    coach.beep("go");
                    self.enter(Phase::Work);
                }
            }
            Phase::Work => {
                if m.breath {
                    // "in" at the start of each breath, "out" halfway
                    let h = (e / (m.tempo / 2.0)).floor() as i64;
                    if h != self.half {
                        self.half = h;
                        if !coach.busy() {
                            coach.say(if h % 2 == 0 { "Breathe in." } else { "And out." }, Lang::En);
                        }
                    }
                    self.count = (e / m.tempo).floor() as u32;
                } else if !b.timed {
                    let c = ((e / m.rep_secs()).floor() as u32).min(b.amount);
                    if c > self.count {
                        self.count = c;
                        coach.count(c, cfg.telugu);
                    }
                }
                if b.timed {
                    let left = (len - e).ceil() as i64;
                    if !self.said_ten && left == 10 && b.amount >= 25 && !m.breath {
                        self.said_ten = true;
                        coach.say("Ten seconds.", Lang::En);
                    }
                    if (1..=3).contains(&left) && left != self.last_tick && !m.breath {
                        self.last_tick = left;
                        coach.beep("tick");
                    }
                }
                if e >= len {
                    return self.finish_block(lib, coach, cfg, e);
                }
            }
        }
        false
    }

    /// The work part of the block is done (or skipped after `e` seconds).
    fn finish_block(&mut self, lib: &Library, coach: &mut Coach, cfg: &Cfg, e: f32) -> bool {
        let b = &self.blocks[self.i];
        let m = &lib.moves[b.mv];
        let reps = if b.timed || m.breath { 0 } else { ((e / m.rep_secs()).floor() as u32).min(b.amount) };
        self.reps += reps;
        self.work += e;
        // calories: MET × kg × hours (a bell adds a little to the bell moves)
        let met = m.met * if m.bell != figure::Bell::None { 1.0 + (cfg.bell as f32 - 12.0).max(0.0) * 0.015 } else { 1.0 };
        self.kcal += met * cfg.weight as f32 * e / 3600.0;
        let rest = b.rest;
        if self.i + 1 >= self.blocks.len() {
            return true;
        }
        self.i += 1;
        if rest > 0 {
            self.enter(Phase::Rest);
        } else {
            coach.beep("go");
            self.enter(Phase::Work);
        }
        false
    }

    fn skip(&mut self, lib: &Library, coach: &mut Coach, cfg: &Cfg) -> bool {
        self.paused = None;
        match self.phase {
            Phase::Work => {
                let e = self.elapsed();
                self.finish_block(lib, coach, cfg, e)
            }
            _ => {
                coach.beep("go");
                self.enter(Phase::Work);
                false
            }
        }
    }

    fn back(&mut self) {
        self.paused = None;
        if self.phase == Phase::Work && self.elapsed() > 3.0 {
            self.enter(Phase::Work);
        } else {
            self.i = self.i.saturating_sub(1);
            self.enter(Phase::Work);
        }
    }

    fn pause(&mut self) {
        match self.paused.take() {
            Some(p) => {
                let d = p.elapsed();
                self.since += d;
                self.started += d;
            }
            None => self.paused = Some(Instant::now()),
        }
    }

    fn total_secs(&self) -> f32 {
        self.paused.unwrap_or_else(Instant::now).saturating_duration_since(self.started).as_secs_f32()
    }

    fn left_secs(&self, lib: &Library) -> f32 {
        let mut s = (self.phase_len(lib) - self.elapsed()).max(0.0);
        let rest_of = |b: &Block| if b.timed { b.amount as f32 } else { b.amount as f32 * lib.moves[b.mv].rep_secs() };
        if self.phase != Phase::Work {
            s += rest_of(&self.blocks[self.i]);
        }
        for k in self.i + 1..self.blocks.len() {
            s += rest_of(&self.blocks[k]) + self.blocks[k - 1].rest as f32;
        }
        if self.phase == Phase::Work {
            s += self.blocks[self.i].rest as f32 * (self.i + 1 < self.blocks.len()) as u8 as f32;
        }
        s
    }
}

// ---------------------------------------------------------------- app

enum Screen {
    Home,
    Routine { r: usize, sel: usize },
    Play(Box<Player>),
    Done { s: Session, streak: u32, complete: bool },
    Settings { sel: usize },
}

struct App {
    lib: Library,
    coach: Coach,
    cfg: Cfg,
    tab: usize,
    sel: [usize; 3],
    screen: Screen,
    clock: Instant,
    layer: Option<(String, Pixmap)>,
    hist: Vec<Session>,
    toast: Option<(String, Instant)>,
    warming: Vec<(String, Lang)>,
    done_at: Option<Instant>,
    turn: f32,   // how far she is turned round (◀ ▶), degrees
    turned: f32, // and how far she has got
}

/// The person every screen shares, read once.
fn coach() -> &'static body::Body {
    static BODY: std::sync::OnceLock<body::Body> = std::sync::OnceLock::new();
    BODY.get_or_init(body::Body::load)
}

/// Where a move is drawn, and the camera that keeps all of it in sight.
#[derive(Clone)]
struct Fit {
    x: f32,
    y: f32,
    w: usize,
    h: usize,
    cam: body::Cam,
}

/// The hand that holds a one-hand bell.
fn holds(side: u8) -> usize {
    (side == 2) as usize
}

/// A move's person, drawn at `t` (0..1 of a rep).
#[allow(clippy::too_many_arguments)]
fn draw_move(g: &mut Gfx, lib: &Library, mv: usize, side: u8, fit: &Fit, t: f32, clock: f32, dim: f32, full: bool) {
    let m = &lib.moves[mv];
    let c = lib.cats[m.cat].color;
    let p = coach().pose(&figure::at(&m.frames_for(side), t), m.view, m.bell, holds(side), &m.focus);
    let glow = if full { 0.7 + 0.25 * (clock * 3.0).sin() } else { 0.6 };
    let mut pic = coach().draw(&p, &fit.cam, fit.w, fit.h, c, glow);
    if dim < 1.0 {
        // resting: she steps back a little
        let k = (dim * 256.0) as u32;
        pic.px.iter_mut().for_each(|b| *b = (*b as u32 * k >> 8) as u8);
    }
    let img = Pixmap::from_vec(pic.px, tiny_skia::IntSize::from_wh(pic.w as u32, pic.h as u32).unwrap()).unwrap();
    g.image_live(&img, fit.x, fit.y, fit.w as f32, fit.h as f32, 0.0);
    if full && m.lymph() {
        let see = |k: [f32; 3]| {
            let (x, y) = body::Body::see(&fit.cam, fit.w, fit.h, k);
            (fit.x + x, fit.y + y)
        };
        let k = p.key.map(see);
        figure::flow(g, &[&[k[2], k[4], k[8]], &[k[3], k[5], k[8]], &[k[8], k[6], k[7]], &[k[0], k[7]], &[k[1], k[7]]], &[k[7], k[8]], fit.y + fit.h as f32 - 6.0, clock, c);
    }
}

/// The box and camera for a move, worked out once for each size it is drawn at.
fn move_fit(lib: &Library, mv: usize, side: u8, x: f32, y: f32, w: f32, h: f32) -> Fit {
    thread_local!(static CAMS: std::cell::RefCell<std::collections::HashMap<(usize, u8, usize, usize), body::Cam>> = Default::default());
    let m = &lib.moves[mv];
    let (iw, ih) = (w.round() as usize, h.round() as usize);
    let cam = CAMS.with(|c| *c.borrow_mut().entry((mv, side, iw, ih)).or_insert_with(|| body::camera(coach(), &m.frames_for(side), m.view, m.bell, holds(side), &m.shot, side, w / h)));
    Fit { x: x.round(), y: y.round(), w: iw, h: ih, cam }
}

impl Fit {
    /// Seen from further round, and from a little further away, so all of her stays in sight.
    fn round(mut self, deg: f32) -> Fit {
        let off = (deg + 180.0).rem_euclid(360.0) - 180.0;
        self.cam.yaw += deg;
        self.cam.size *= 1.0 + 0.2 * (off.abs() / 45.0).min(1.0);
        self
    }
}

/// `saran-fit --picture FILE W H MOVE SIDE T YAW`: one picture of the person, for checking poses.
fn picture(a: &[String]) {
    let mut lib = Library::load();
    lib.hide(&std::fs::read_to_string(format!("{DATA}/hidden.txt")).unwrap_or_default());
    let i = lib.moves.iter().position(|m| m.id == a[3]).expect("no such move");
    let n = |i: usize| a[i].parse::<f32>().unwrap();
    let side = n(4) as u8;
    let mut fit = move_fit(&lib, i, side, 0.0, 0.0, n(1), n(2));
    if a[6] != "-" {
        fit.cam.yaw = n(6);
    }
    let m = &lib.moves[i];
    let t0 = Instant::now();
    let p = coach().pose(&figure::at(&m.frames_for(side), n(5)), m.view, m.bell, holds(side), &m.focus);
    let t1 = Instant::now();
    let pic = coach().draw(&p, &fit.cam, fit.w, fit.h, lib.cats[m.cat].color, 0.6);
    eprintln!("{} pose {:?} draw {:?}", m.id, t1 - t0, t1.elapsed());
    let mut img = Pixmap::new(fit.w as u32, fit.h as u32).unwrap();
    img.fill(tiny_skia::Color::from_rgba8(28, 30, 38, 255));
    let top = Pixmap::from_vec(pic.px, tiny_skia::IntSize::from_wh(pic.w as u32, pic.h as u32).unwrap()).unwrap();
    img.draw_pixmap(0, 0, top.as_ref(), &Default::default(), tiny_skia::Transform::identity(), None);
    image::save_buffer(&a[0], img.data(), img.width(), img.height(), image::ColorType::Rgba8).unwrap();
}

/// The move that stands for a routine: the first of its own kind that isn't just breathing.
fn signature(lib: &Library, r: usize) -> usize {
    let rt = &lib.routines[r];
    let own = |s: &&Step| !lib.moves[s.mv].breath && lib.moves[s.mv].cat == rt.cat;
    rt.steps.iter().find(own).or(rt.steps.first()).map(|s| s.mv).unwrap_or(0)
}

/// Moves in library order, grouped by category: (category, move) rows.
fn move_rows(lib: &Library) -> Vec<(usize, Option<usize>)> {
    let mut v = vec![];
    for (c, _) in lib.cats.iter().enumerate() {
        v.push((c, None));
        for (i, m) in lib.moves.iter().enumerate() {
            if m.cat == c {
                v.push((c, Some(i)));
            }
        }
    }
    v
}

fn backdrop(g: &mut Gfx, color: u32) {
    g.fill(color::BLACK);
    g.vgradient(0.0, 0.0, W as f32, H as f32, alpha(color, 0.20), color::BLACK);
    for i in 0..10 {
        g.circle(W as f32 - 120.0, 40.0, 460.0 - i as f32 * 40.0, alpha(color, 0.025));
    }
}

fn chip(g: &mut Gfx, x: f32, y: f32, text: &str, fill: u32, ink: u32) -> f32 {
    let w = g.fonts.width(F::Bold, size::CAPTION, text) + 32.0;
    g.pill(x, y, w, 44.0, 22.0, fill);
    g.text(F::Bold, size::CAPTION, text, x + w / 2.0, y + 31.0, ink, Align::Center);
    w
}

/// Content width: screens end where the side rail begins.
const CW: f32 = wd::RAIL_EDGE + 48.0;

fn hint_row(g: &mut Gfx, l: &[(&str, &str)], r: &[(&str, &str)]) {
    wd::rail_hints(g, l, r);
}

impl App {
    fn color(&self) -> u32 {
        match &self.screen {
            Screen::Home => match self.tab {
                0 => self.lib.cats[self.lib.routines[self.sel[0]].cat].color,
                1 => {
                    let rows = move_rows(&self.lib);
                    self.lib.cats[rows[self.sel[1].min(rows.len() - 1)].0].color
                }
                _ => 0xffff375f,
            },
            Screen::Routine { r, .. } => self.lib.cats[self.lib.routines[*r].cat].color,
            Screen::Play(p) => self.lib.cats[p.cat].color,
            Screen::Done { .. } => color::GREEN,
            Screen::Settings { .. } => color::GRAY,
        }
    }

    fn start(&mut self, name: &str, cat: usize, steps: Vec<Step>) {
        let p = Player::new(&self.lib, name, cat, &steps);
        self.screen = Screen::Play(Box::new(p));
        self.layer = None;
    }


    fn warm_routine(&mut self, r: usize) {
        let rt = &self.lib.routines[r];
        let p = Player::new(&self.lib, &rt.name, rt.cat, &rt.steps);
        self.warming = p.phrases(&self.lib, self.cfg.telugu);
    }

    // ---- input

    fn key(&mut self, k: K) -> bool {
        if !matches!(k, K::Left | K::Right | K::A | K::X | K::Y) {
            self.turn = 0.0; // another move: from its own best side
        }
        match &mut self.screen {
            Screen::Home => return self.home_key(k),
            Screen::Routine { r, sel } => {
                let (r, n) = (*r, self.lib.routines[*r].steps.len());
                match k {
                    K::Up => *sel = sel.saturating_sub(1),
                    K::Down => *sel = (*sel + 1).min(n - 1),
                    K::A | K::Start => {
                        let rt = &self.lib.routines[r];
                        let (name, cat, steps) = (rt.name.clone(), rt.cat, rt.steps.clone());
                        self.start(&name, cat, steps);
                    }
                    K::Y => {
                        let m = &self.lib.moves[self.lib.routines[r].steps[*sel].mv];
                        let t = format!("{}. {}", m.name, m.steps.join(" "));
                        self.coach.say(&t, Lang::En);
                    }
                    K::Left => self.turn -= 45.0,
                    K::Right => self.turn += 45.0,
                    K::B => self.screen = Screen::Home,
                    _ => {}
                }
            }
            Screen::Play(p) => {
                match k {
                    K::Left => self.turn -= 45.0,
                    K::Right => self.turn += 45.0,
                    K::A => p.pause(),
                    K::R1 => {
                        if p.skip(&self.lib, &mut self.coach, &self.cfg) {
                            self.finish(true);
                        }
                    }
                    K::L1 => p.back(),
                    K::Up | K::Down => {
                        let b = &mut p.blocks[p.i];
                        let step = if b.timed { 5 } else { 1 };
                        b.amount = if k == K::Up { b.amount + step } else { b.amount.saturating_sub(step).max(step) };
                        p.toast = Some((format!("{}", amount_text(b, &self.lib)), Instant::now()));
                    }
                    K::X => {
                        self.cfg.voice = !self.cfg.voice;
                        self.coach.voice = self.cfg.voice;
                        self.cfg.save();
                        p.toast = Some((if self.cfg.voice { "Coach voice on".into() } else { "Coach voice off".into() }, Instant::now()));
                    }
                    K::B | K::Menu => {
                        if p.quit.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
                            self.finish(false);
                        } else {
                            p.quit = Some(Instant::now());
                        }
                    }
                    _ => {}
                }
            }
            Screen::Done { .. } => {
                if matches!(k, K::A | K::B | K::Start) {
                    self.hist = history();
                    self.screen = Screen::Home;
                    self.tab = if k == K::A { 2 } else { self.tab };
                }
            }
            Screen::Settings { sel } => {
                let n = 6;
                match k {
                    K::Up => *sel = sel.saturating_sub(1),
                    K::Down => *sel = (*sel + 1).min(n - 1),
                    K::Left | K::Right | K::A => {
                        let d: i32 = if k == K::Left { -1 } else { 1 };
                        match *sel {
                            0 => {
                                self.cfg.voice = !self.cfg.voice;
                                self.coach.voice = self.cfg.voice;
                            }
                            1 => self.cfg.telugu = !self.cfg.telugu,
                            2 => {
                                self.cfg.beeps = !self.cfg.beeps;
                                self.coach.beeps = self.cfg.beeps;
                            }
                            3 => self.cfg.bell = (self.cfg.bell as i32 + 2 * d).clamp(2, 48) as u32,
                            4 => self.cfg.weight = (self.cfg.weight as i32 + d).clamp(30, 200) as u32,
                            _ => {}
                        }
                        self.cfg.save();
                    }
                    K::B | K::Start => self.screen = Screen::Home,
                    _ => {}
                }
            }
        }
        self.layer = None;
        false
    }

    fn home_key(&mut self, k: K) -> bool {
        let rows = move_rows(&self.lib);
        match k {
            K::L1 => self.tab = (self.tab + 2) % 3,
            K::R1 => self.tab = (self.tab + 1) % 3,
            K::B | K::Menu => return true,
            K::Start => self.screen = Screen::Settings { sel: 0 },
            _ => match self.tab {
                0 => {
                    let n = self.lib.routines.len();
                    let s = &mut self.sel[0];
                    match k {
                        K::Up => *s = s.saturating_sub(1),
                        K::Down => *s = (*s + 1).min(n - 1),
                        K::Left => self.turn -= 45.0,
                        K::Right => self.turn += 45.0,
                        K::A => {
                            let r = *s;
                            self.warm_routine(r);
                            self.screen = Screen::Routine { r, sel: 0 };
                        }
                        _ => {}
                    }
                }
                1 => {
                    let s = &mut self.sel[1];
                    let mut go = |d: i32| {
                        let mut i = *s as i32;
                        loop {
                            i += d;
                            if i < 0 || i >= rows.len() as i32 {
                                return;
                            }
                            if rows[i as usize].1.is_some() {
                                *s = i as usize;
                                return;
                            }
                        }
                    };
                    match k {
                        K::Up => go(-1),
                        K::Down => go(1),
                        K::Left => self.turn -= 45.0,
                        K::Right => self.turn += 45.0,
                        K::A => {
                            if let Some(mv) = rows[*s].1 {
                                let m = &self.lib.moves[mv];
                                let (name, cat) = (m.name.clone(), m.cat);
                                let steps = try_steps(&self.lib, mv);
                                self.start(&name, cat, steps);
                            }
                        }
                        K::Y => {
                            if let Some(mv) = rows[*s].1 {
                                let m = &self.lib.moves[mv];
                                let t = format!("{}. {}", m.name, m.steps.join(" "));
                                if !self.coach.say(&t, Lang::En) {
                                    self.toast = Some((if self.coach.has_voice() { "That isn't in the voice pack yet" } else { "Get Coach Voice in the Store" }.into(), Instant::now()));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
        }
        false
    }

    /// Write down the workout going on, if there is one.
    fn keep(&self) -> Option<Session> {
        let Screen::Play(p) = &self.screen else { return None };
        let s = Session { when: unix(), name: p.name.clone(), secs: p.total_secs() as u32, reps: p.reps, kcal: p.kcal.round() as u32 };
        if s.secs >= 30 {
            add_history(&s);
        }
        Some(s)
    }

    fn finish(&mut self, complete: bool) {
        let Some(s) = self.keep() else { return };
        if complete {
            self.coach.beep("done");
            self.coach.say("Workout complete. Great work!", Lang::En);
        } else {
            self.coach.say("Workout ended. Well done for showing up.", Lang::En);
        }
        self.hist = history();
        let st = streak(&self.hist);
        self.screen = Screen::Done { s, streak: st, complete };
        self.layer = None;
    }

    // ---- drawing

    /// Draw the parts that change only when something is pressed, or reuse them.
    fn static_layer(&mut self, g: &mut Gfx, key: String, draw: impl FnOnce(&mut App, &mut Gfx)) {
        if let Some((k, px)) = &self.layer {
            if *k == key {
                g.px.data_mut().copy_from_slice(px.data());
                return;
            }
        }
        draw(self, g);
        self.layer = Some((key, g.px.clone()));
    }

    fn draw(&mut self, g: &mut Gfx, sys: &saranpod_ui::sys::Sys) {
        let clock = self.clock.elapsed().as_secs_f32();
        self.turned += (self.turn - self.turned) * 0.3;
        match &self.screen {
            Screen::Home => self.draw_home(g, sys, clock),
            Screen::Routine { r, sel } => {
                let (r, sel) = (*r, *sel);
                self.draw_routine(g, sys, r, sel, clock)
            }
            Screen::Play(_) => self.draw_play(g, clock),
            Screen::Done { .. } => self.draw_done(g, clock),
            Screen::Settings { sel } => {
                let sel = *sel;
                self.draw_settings(g, sys, sel)
            }
        }
        if let Some((t, at)) = &self.toast {
            if at.elapsed() < Duration::from_millis(2200) {
                wd::toast(g, t);
            } else {
                self.toast = None;
            }
        }
    }

    fn header(&self, g: &mut Gfx, sys: &saranpod_ui::sys::Sys, title: &str, sub: &str) {
        wd::status(g, sys, 48.0, W as f32 - 48.0);
        g.text(F::Bold, size::TITLE1, title, 48.0, 112.0, color::WHITE, Align::Left);
        if !sub.is_empty() {
            g.text(F::Semi, size::CAPTION, sub, 50.0, 146.0, DIM, Align::Left);
        }
    }

    fn draw_home(&mut self, g: &mut Gfx, sys: &saranpod_ui::sys::Sys, clock: f32) {
        let key = format!("home{}:{:?}:{}", self.tab, self.sel, self.step_now(clock));
        let color = self.color();
        self.static_layer(g, key, |a, g| {
            backdrop(g, color);
            let st = streak(&a.hist);
            let week: u32 = a.hist.iter().filter(|s| day_of(s.when) > day_of(unix()) - 7).map(|s| s.secs).sum::<u32>() / 60;
            a.header(g, sys, "Fitness", &if a.hist.is_empty() { String::new() } else { format!("{st} day streak · {week} min") });
            // tabs
            let mut x = CW - 48.0;
            for (i, t) in TABS.iter().enumerate().rev() {
                let w = g.fonts.width(F::Bold, size::CAPTION, t) + 36.0;
                x -= w;
                let on = i == a.tab;
                g.pill(x, 80.0, w, 48.0, 24.0, if on { color::WHITE } else { 0x1fffffff });
                g.text(F::Bold, size::CAPTION, t, x + w / 2.0, 113.0, if on { color::BLACK } else { 0xddffffff }, Align::Center);
                x -= 10.0;
            }
            match a.tab {
                0 => a.workouts_static(g),
                1 => a.moves_static(g),
                _ => a.activity_static(g),
            }
            let hints: Vec<(&str, &str)> = match a.tab {
                0 => vec![("A", "Open"), ("◀ ▶", "Turn"), ("START", "Settings")],
                1 => vec![("A", "Try it"), ("Y", "Hear how"), ("◀ ▶", "Turn")],
                _ => vec![("START", "Settings")],
            };
            hint_row(g, &[("B", "Close"), ("L1", "‹"), ("R1", "›")], &hints);
        });
        // the person, moving
        let mv = match self.tab {
            0 => Some(signature(&self.lib, self.sel[0])),
            1 => move_rows(&self.lib).get(self.sel[1]).and_then(|r| r.1),
            _ => None,
        };
        if let Some(mv) = mv {
            self.on_stage(g, mv, clock, self.tab == 1);
        }
    }

    /// Which of a move's instructions stands under it: they take turns.
    fn step_now(&self, clock: f32) -> usize {
        if self.tab == 0 && matches!(self.screen, Screen::Home) { 0 } else { (clock / 4.0) as usize }
    }

    fn on_stage(&self, g: &mut Gfx, mv: usize, clock: f32, full: bool) {
        let (x, y, w, h) = STAGE;
        let fit = move_fit(&self.lib, mv, 1, x, y, w, h).round(self.turned);
        draw_move(g, &self.lib, mv, 1, &fit, clock / self.lib.moves[mv].tempo, clock, 1.0, full);
    }

    /// The words under the person: a name, a line in the workout's colour, and what to do.
    fn words(&self, g: &mut Gfx, name: &str, line: &str, about: &str, c: u32) {
        let (x, y, w, h) = STAGE;
        let (x, w, y) = (x + 16.0, w - 16.0, y + h);
        let n = g.fit(F::Bold, size::TITLE3, name, w);
        g.text(F::Bold, size::TITLE3, &n, x, y + 34.0, color::WHITE, Align::Left);
        let l = g.fit(F::Semi, size::CAPTION, line, w);
        g.text(F::Semi, size::CAPTION, &l, x, y + 70.0, c, Align::Left);
        for (j, t) in wd::wrap(g, F::Med, size::CAPTION, about, w, 3).iter().enumerate() {
            g.text(F::Med, size::CAPTION, t, x, y + 108.0 + j as f32 * 31.0, 0xddffffff, Align::Left);
        }
    }

    fn workouts_static(&self, g: &mut Gfx) {
        let (lx, ly, lw) = LIST;
        let (n, sel, rh) = (self.lib.routines.len(), self.sel[0], 88.0);
        let visible = 6usize;
        let top = sel.saturating_sub(visible / 2).min(n.saturating_sub(visible));
        for (i, rt) in self.lib.routines.iter().enumerate().skip(top).take(visible) {
            let y = ly + (i - top) as f32 * rh;
            let c = self.lib.cats[rt.cat].color;
            if i == sel {
                g.pill(lx, y + 3.0, lw, rh - 6.0, 24.0, 0x24ffffff);
            }
            g.circle(lx + 30.0, y + rh / 2.0, 7.0, c);
            let name = g.fit(F::Semi, size::BODY, &rt.name, lw - 80.0);
            g.text(F::Semi, size::BODY, &name, lx + 56.0, y + 39.0, color::WHITE, Align::Left);
            let mins = (self.lib.routine_secs(rt) as f32 / 60.0).round() as u32;
            g.text(F::Med, size::CAPTION, &format!("{mins} min · {} moves", rt.steps.len()), lx + 56.0, y + 72.0, GREY, Align::Left);
        }
        let rt = &self.lib.routines[sel];
        let cat = &self.lib.cats[rt.cat];
        self.words(g, &rt.name, &cat.name, &rt.tagline, cat.color);
    }

    fn moves_static(&self, g: &mut Gfx) {
        let rows = move_rows(&self.lib);
        let (lx, ly, lw) = LIST;
        let (sel, rh, visible) = (self.sel[1], 58.0, 9usize);
        let top = sel.saturating_sub(visible / 2).min(rows.len().saturating_sub(visible));
        for (k, (c, mv)) in rows.iter().enumerate().skip(top).take(visible) {
            let y = ly + (k - top) as f32 * rh;
            let col = self.lib.cats[*c].color;
            let Some(m) = mv else {
                g.text(F::Bold, size::CAPTION, &self.lib.cats[*c].name, lx + 20.0, y + 40.0, col, Align::Left);
                continue;
            };
            let m = &self.lib.moves[*m];
            if k == sel {
                g.pill(lx, y + 2.0, lw, rh - 4.0, 20.0, 0x24ffffff);
            }
            let room = if m.hard { 130.0 } else { 0.0 };
            let name = g.fit(F::Semi, size::BODY, &m.name, lw - 44.0 - room);
            g.text(F::Semi, size::BODY, &name, lx + 20.0, y + 40.0, color::WHITE, Align::Left);
            if m.hard {
                g.text(F::Med, size::CAPTION, "Harder", lx + lw - 20.0, y + 39.0, GREY, Align::Right);
            }
        }
        if let Some(mv) = rows.get(sel).and_then(|r| r.1) {
            let m = &self.lib.moves[mv];
            let step = m.steps.get(self.step_now(self.clock.elapsed().as_secs_f32()) % m.steps.len().max(1)).cloned().unwrap_or_default();
            self.words(g, &m.name, &m.muscles, &step, self.lib.cats[m.cat].color);
        }
    }

    fn activity_static(&self, g: &mut Gfx) {
        let h = &self.hist;
        let st = streak(h);
        let today = day_of(unix());
        // streak card
        let (x, y) = (48.0, 168.0);
        g.pill(x, y, 300.0, 250.0, 28.0, CARD);
        g.circle(x + 150.0, y + 104.0, 70.0, alpha(color::ORANGE, 0.12));
        g.arc(x + 150.0, y + 104.0, 70.0, -1.5708, -1.5708 + std::f32::consts::TAU * (st.min(7) as f32 / 7.0).max(0.01), 10.0, color::ORANGE);
        g.text(F::Bold, 64.0, &st.to_string(), x + 150.0, y + 126.0, color::WHITE, Align::Center);
        g.text(F::Bold, size::CAPTION, "day streak", x + 150.0, y + 210.0, color::ORANGE, Align::Center);
        // totals
        let mins: u32 = h.iter().map(|s| s.secs).sum::<u32>() / 60;
        let kcal: u32 = h.iter().map(|s| s.kcal).sum();
        let reps: u32 = h.iter().map(|s| s.reps).sum();
        let tiles = [(h.len().to_string(), "workouts"), (mins.to_string(), "minutes"), (reps.to_string(), "reps"), (kcal.to_string(), "kcal")];
        for (i, (v, l)) in tiles.iter().enumerate() {
            let (tx, ty) = (x + (i % 2) as f32 * 155.0, y + 266.0 + (i / 2) as f32 * 112.0);
            g.pill(tx, ty, 145.0, 100.0, 24.0, CARD);
            g.text(F::Bold, 34.0, v, tx + 18.0, ty + 46.0, color::WHITE, Align::Left);
            g.text(F::Semi, size::CAPTION, l, tx + 18.0, ty + 82.0, GREY, Align::Left);
        }
        // the last 7 days
        let (bx, by, bw, bh) = (372.0, 168.0, CW - 420.0, 250.0);
        g.pill(bx, by, bw, bh, 28.0, CARD);
        g.text(F::Bold, size::CAPTION, "Last 7 days", bx + 24.0, by + 38.0, color::WHITE, Align::Left);
        let per: Vec<u32> = (0..7).map(|k| h.iter().filter(|s| day_of(s.when) == today - 6 + k).map(|s| s.secs).sum::<u32>() / 60).collect();
        let most = per.iter().copied().max().unwrap_or(0).max(10) as f32;
        let names = ["S", "M", "T", "W", "T", "F", "S"];
        for (k, m) in per.iter().enumerate() {
            let cx = bx + 50.0 + k as f32 * (bw - 100.0) / 6.0;
            let full = 128.0;
            let hgt = (*m as f32 / most * full).max(6.0);
            g.pill(cx - 14.0, by + 66.0, 28.0, full, 14.0, 0x14ffffff);
            g.pill(cx - 14.0, by + 66.0 + full - hgt, 28.0, hgt, 14.0, if *m > 0 { color::GREEN } else { color::FILL });
            let wd_ix = ((today - 6 + k as i64 + 4).rem_euclid(7)) as usize; // 1970-01-01 was a Thursday
            g.text(F::Bold, size::CAPTION, names[wd_ix], cx, by + 234.0, if k == 6 { color::WHITE } else { GREY }, Align::Center);
        }
        // recent sessions
        let (rx, ry, rw) = (372.0, 434.0, CW - 420.0);
        g.pill(rx, ry, rw, 266.0, 28.0, CARD);
        g.text(F::Bold, size::CAPTION, "Recent", rx + 24.0, ry + 38.0, color::WHITE, Align::Left);
        if h.is_empty() {
            g.text(F::Med, size::CAPTION, "Finished workouts show up here.", rx + 24.0, ry + 80.0, GREY, Align::Left);
        }
        for (k, s) in h.iter().rev().take(3).enumerate() {
            let y = ry + 84.0 + k as f32 * 66.0;
            let ago = today - day_of(s.when);
            let when = match ago {
                0 => "Today".to_string(),
                1 => "Yesterday".to_string(),
                n => format!("{n} days ago"),
            };
            g.text(F::Semi, size::CAPTION, &g.fit(F::Semi, size::CAPTION, &s.name, rw - 48.0), rx + 24.0, y, color::WHITE, Align::Left);
            g.text(F::Med, size::CAPTION, &when, rx + 24.0, y + 30.0, GREY, Align::Left);
            g.text(F::Semi, size::CAPTION, &format!("{} min · {} kcal", (s.secs + 30) / 60, s.kcal), rx + rw - 24.0, y + 30.0, DIM, Align::Right);
        }
    }

    fn draw_routine(&mut self, g: &mut Gfx, sys: &saranpod_ui::sys::Sys, r: usize, sel: usize, clock: f32) {
        let ready = self.coach.ready_count(&self.warming);
        let step = self.step_now(clock);
        let key = format!("rt{r}:{sel}:{step}:{}", ready * 10 / self.warming.len().max(1));
        let color = self.color();
        self.static_layer(g, key, |a, g| {
            backdrop(g, color);
            let rt = &a.lib.routines[r];
            a.header(g, sys, &rt.name, "");
            let mins = (a.lib.routine_secs(rt) as f32 / 60.0).round();
            g.text(F::Semi, size::CAPTION, &format!("About {mins} min"), CW - 48.0, 112.0, DIM, Align::Right);
            let m = &a.lib.moves[rt.steps[sel].mv];
            let c = a.lib.cats[m.cat].color;
            a.words(g, &m.name, &m.muscles, m.steps.get(step % m.steps.len().max(1)).map(String::as_str).unwrap_or(""), c);
            // the steps
            let (lx, ly, lw) = LIST;
            let (rh, visible, n) = (54.0, 7usize, rt.steps.len());
            let top = sel.saturating_sub(visible / 2).min(n.saturating_sub(visible));
            for (k, s) in rt.steps.iter().enumerate().skip(top).take(visible) {
                let y = ly + (k - top) as f32 * rh;
                let mv = &a.lib.moves[s.mv];
                if k == sel {
                    g.pill(lx, y + 2.0, lw, rh - 4.0, 20.0, 0x24ffffff);
                }
                let amt = match (s.reps, s.sets) {
                    (0, _) => mmss(s.secs as f32),
                    (n, 1) => format!("{n}{}", if mv.sided { " a side" } else { "" }),
                    (n, sets) => format!("{sets} × {n}{}", if mv.sided { " a side" } else { "" }),
                };
                let aw = g.fonts.width(F::Semi, size::CAPTION, &amt);
                let name = g.fit(F::Semi, size::CAPTION, &mv.name, lw - 56.0 - aw);
                g.text(F::Semi, size::CAPTION, &name, lx + 20.0, y + 37.0, color::WHITE, Align::Left);
                g.text(F::Semi, size::CAPTION, &amt, lx + lw - 20.0, y + 37.0, a.lib.cats[mv.cat].color, Align::Right);
            }
            // the start button, and whether the voice is ready
            let by = ly + visible as f32 * rh + 18.0;
            g.pill(lx, by, lw, 72.0, 36.0, color);
            g.play(lx + 48.0, by + 36.0, 24.0, color::BLACK);
            g.text(F::Bold, size::BODY, "Start workout", lx + lw / 2.0 + 14.0, by + 47.0, color::BLACK, Align::Center);
            let total = a.warming.len().max(1);
            let note = if !a.coach.has_voice() {
                "Voice: Coach Voice in the Store".to_string()
            } else if ready < total {
                "Beeps count where the voice can't".to_string()
            } else if !a.cfg.voice {
                "Coach voice is off".to_string()
            } else {
                "Coach voice ready".to_string()
            };
            g.text(F::Med, size::CAPTION, &note, lx + lw / 2.0, by + 110.0, GREY, Align::Center);
            hint_row(g, &[("B", "Back")], &[("A", "Start"), ("Y", "Hear how"), ("◀ ▶", "Turn")]);
        });
        self.on_stage(g, self.lib.routines[r].steps[sel].mv, clock, true);
    }

    fn draw_play(&mut self, g: &mut Gfx, clock: f32) {
        let Screen::Play(p) = &mut self.screen else { return };
        let lib = &self.lib;
        let b = p.blocks[p.i].clone();
        let m = &lib.moves[b.mv];
        let col = lib.cats[m.cat].color;
        let e = p.elapsed();
        let len = p.phase_len(lib);
        // background (drawn fresh: cheap enough, and the glow breathes)
        g.fill(color::BLACK);
        let glow = match p.phase {
            Phase::Work => 0.26,
            _ => 0.14,
        };
        g.vgradient(0.0, 0.0, W as f32, H as f32, alpha(col, glow), color::BLACK);
        // the figure: the move being done, or the next one while resting
        let side = b.side.max(1);
        let need = (b.mv, side);
        if p.fit.as_ref().map(|f| (f.0, f.1)) != Some(need) {
            p.fit = Some((b.mv, side, move_fit(lib, b.mv, side, 24.0, 40.0, 550.0, 630.0)));
        }
        let fit = &p.fit.as_ref().unwrap().2.clone().round(self.turned);
        let t = match p.phase {
            Phase::Work if p.paused.is_none() => e / m.tempo,
            Phase::Work => e / m.tempo,
            _ => clock / m.tempo * 0.6,
        };
        let dim = if p.phase == Phase::Work { 1.0 } else { 0.55 };
        draw_move(g, lib, b.mv, side, fit, t, clock, dim, p.phase == Phase::Work);

        // right side
        let rx = 590.0;
        let (label, lc) = match p.phase {
            Phase::Ready => ("Get ready", color::YELLOW),
            Phase::Work => ("Go", col),
            Phase::Rest => ("Rest · next up", color::GRAY),
        };
        chip(g, rx, 50.0, label, alpha(lc, 0.22), lc);
        let name = g.fit(F::Bold, size::TITLE2, &m.name, CW - rx - 40.0);
        g.text(F::Bold, size::TITLE2, &name, rx, 148.0, color::WHITE, Align::Left);
        let mut sub = vec![];
        if b.sets > 1 {
            sub.push(format!("Set {} of {}", b.set, b.sets));
        }
        if b.side > 0 {
            sub.push(if b.side == 1 { "First side".into() } else { "Second side".into() });
        }
        sub.push(amount_text(&b, lib).replace(" each side", ""));
        g.text(F::Semi, size::CAPTION, &sub.join(" · "), rx, 186.0, DIM, Align::Left);

        // the ring
        let (cx, cy, r) = (rx + 190.0, 364.0, 128.0);
        let a0 = -std::f32::consts::FRAC_PI_2;
        let frac = (e / len.max(0.01)).clamp(0.0, 1.0);
        match p.phase {
            Phase::Work if m.breath => {
                // the ring breathes with you
                let ph = (e / m.tempo).fract();
                let s = if ph < 0.5 { ph * 2.0 } else { 2.0 - ph * 2.0 };
                let s = s * s * (3.0 - 2.0 * s);
                g.circle(cx, cy, r * (0.62 + 0.38 * s) + 14.0, alpha(col, 0.10));
                g.circle(cx, cy, r * (0.62 + 0.38 * s), alpha(col, 0.22));
                g.ring(cx, cy, r * (0.62 + 0.38 * s), 3.0, col);
                g.text(F::Bold, 44.0, if ph < 0.5 { "In" } else { "Out" }, cx, cy + 4.0, color::WHITE, Align::Center);
                g.text(F::Semi, size::CAPTION, &format!("{} left", mmss(len - e)), cx, cy + 40.0, DIM, Align::Center);
            }
            Phase::Work if !b.timed => {
                g.arc(cx, cy, r, 0.0, std::f32::consts::TAU, 20.0, 0x1fffffff);
                // smooth: the part of the rep in progress shows too
                let f = ((e / m.rep_secs()) / b.amount as f32).clamp(0.0, 1.0);
                g.arc(cx, cy, r, a0, a0 + std::f32::consts::TAU * f.max(0.002), 20.0, col);
                // a dot for each rep
                for k in 0..b.amount.min(40) {
                    let a = a0 + std::f32::consts::TAU * (k as f32 + 1.0) / b.amount as f32;
                    g.circle(cx + (r + 26.0) * a.cos(), cy + (r + 26.0) * a.sin(), 3.0, if k < p.count { col } else { color::FILL });
                }
                g.text(F::Bold, 104.0, &p.count.to_string(), cx, cy + 34.0, color::WHITE, Align::Center);
                g.text(F::Semi, size::CAPTION, &format!("of {}", b.amount), cx, cy + 70.0, DIM, Align::Center);
            }
            _ => {
                g.arc(cx, cy, r, 0.0, std::f32::consts::TAU, 20.0, 0x1fffffff);
                let c = if p.phase == Phase::Work { col } else { color::WHITE };
                g.arc(cx, cy, r, a0, a0 + std::f32::consts::TAU * (1.0 - frac).max(0.002), 20.0, c);
                let left = (len - e).max(0.0);
                let big = if p.phase == Phase::Work { mmss(left.ceil()) } else { format!("{}", left.ceil() as i64) };
                g.text(F::Bold, if p.phase == Phase::Work { 82.0 } else { 104.0 }, &big, cx, cy + 32.0, color::WHITE, Align::Center);
                let small = match p.phase {
                    Phase::Work => "left",
                    Phase::Ready => "starting in",
                    Phase::Rest => "rest",
                };
                g.text(F::Semi, size::CAPTION, small, cx, cy + 70.0, DIM, Align::Center);
            }
        }

        // the tip, and what comes next
        let tip = if p.phase == Phase::Work { m.steps.get(1).cloned().unwrap_or_default() } else { m.cue.clone() };
        for (j, line) in wd::wrap(g, F::Med, size::CAPTION, &tip, CW - rx - 40.0, 3).iter().enumerate() {
            g.text(F::Med, size::CAPTION, line, rx, 554.0 + j as f32 * 31.0, 0xccffffff, Align::Left);
        }
        if p.phase == Phase::Work {
            if let Some(nb) = p.blocks.get(p.i + 1) {
                let nm = &lib.moves[nb.mv];
                let t = if nb.mv == b.mv { format!("Next · {}", if nb.side == 2 { "other side" } else { "next set" }) } else { format!("Next · {}", nm.name) };
                let t = g.fit(F::Semi, size::CAPTION, &t, CW - rx - 40.0);
                g.text(F::Semi, size::CAPTION, &t, rx, 660.0, GREY, Align::Left);
            } else {
                g.text(F::Semi, size::CAPTION, "Last one. Finish strong!", rx, 660.0, color::GREEN, Align::Left);
            }
        }

        // the whole workout: a bar of blocks, time gone and time left
        let (bx, by, bw) = (48.0, 692.0, CW - 96.0);
        let n = p.blocks.len() as f32;
        let gap = 3.0;
        let seg = (bw - gap * (n - 1.0)) / n;
        for k in 0..p.blocks.len() {
            let x = bx + k as f32 * (seg + gap);
            let c = if k < p.i { col } else if k == p.i { color::WHITE } else { color::FILL2 };
            g.pill(x, by, seg.max(2.0), 6.0, 3.0, c);
        }
        g.text(F::Semi, size::CAPTION, &format!("{}  ·  {}", p.name, mmss(p.total_secs())), bx, by + 40.0, DIM, Align::Left);
        g.text(F::Semi, size::CAPTION, &format!("about {} left", mmss((p.left_secs(lib) / 10.0).round() * 10.0)), bx + bw, by + 40.0, DIM, Align::Right);

        // overlays
        if p.paused.is_some() {
            g.rect(0.0, 0.0, W as f32, H as f32, 0xb0000000);
            g.text(F::Bold, 64.0, "Paused", W as f32 / 2.0, 340.0, color::WHITE, Align::Center);
            g.text(F::Med, size::CAPTION, "Take your time. Water, breathe, then carry on.", W as f32 / 2.0, 384.0, DIM, Align::Center);
            hint_row(g, &[("B", "End")], &[("L1", "Again"), ("R1", "Skip"), ("A", "Resume")]);
        } else if p.quit.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            wd::toast(g, "Press B again to end the workout");
        } else if let Some((t, at)) = &p.toast {
            if at.elapsed() < Duration::from_millis(1600) {
                wd::toast(g, t);
            }
        }
    }

    fn draw_done(&mut self, g: &mut Gfx, clock: f32) {
        let Screen::Done { s, streak, complete } = &self.screen else { return };
        let (s, streak, complete) = (s.clone(), *streak, *complete);
        backdrop(g, color::GREEN);
        let (cx, cy) = (CW / 2.0, 250.0);
        // the badge: a ring that fills once, then shines
        let t = (clock - self.clock_done()).clamp(0.0, 1.2) / 1.2;
        let ease = 1.0 - (1.0 - t).powi(3);
        g.circle(cx, cy, 120.0, 0x1430d158);
        g.arc(cx, cy, 104.0, -1.5708, -1.5708 + std::f32::consts::TAU * ease.max(0.01), 16.0, color::GREEN);
        if t >= 1.0 {
            g.line(&[(cx - 40.0, cy + 2.0), (cx - 10.0, cy + 32.0), (cx + 46.0, cy - 30.0)], 16.0, color::WHITE);
            // sparks around the ring
            for k in 0..14 {
                let a = k as f32 / 14.0 * std::f32::consts::TAU + clock * 0.3;
                let rr = 150.0 + 10.0 * (clock * 3.0 + k as f32).sin();
                g.circle(cx + rr * a.cos(), cy + rr * a.sin(), 3.0, if k % 2 == 0 { color::YELLOW } else { 0xff64d2ff });
            }
        }
        g.text(F::Bold, 44.0, if complete { "Workout complete" } else { "Good effort" }, cx, cy + 190.0, color::WHITE, Align::Center);
        let line = if streak > 1 { format!("{} · {streak} day streak", s.name) } else { s.name.clone() };
        g.text(F::Semi, size::CAPTION, &line, cx, cy + 224.0, DIM, Align::Center);
        let tiles = [(mmss(s.secs as f32), "time"), (s.reps.to_string(), "reps"), (s.kcal.to_string(), "kcal")];
        let tw = 200.0;
        for (i, (v, l)) in tiles.iter().enumerate() {
            let x = cx - 1.5 * tw - 20.0 + i as f32 * (tw + 20.0);
            g.pill(x, cy + 260.0, tw, 104.0, 26.0, CARD);
            g.text(F::Bold, 38.0, v, x + tw / 2.0, cy + 316.0, color::WHITE, Align::Center);
            g.text(F::Semi, size::CAPTION, l, x + tw / 2.0, cy + 344.0, GREY, Align::Center);
        }
        hint_row(g, &[("B", "Home")], &[("A", "See activity")]);
    }

    fn clock_done(&self) -> f32 {
        self.done_at.map(|t| t.duration_since(self.clock).as_secs_f32()).unwrap_or(0.0)
    }

    fn draw_settings(&mut self, g: &mut Gfx, sys: &saranpod_ui::sys::Sys, sel: usize) {
        let all = all_phrases(&self.lib);
        let ready = self.coach.ready_count(&all);
        let total = all.len();
        let key = format!("set{sel}:{}:{}:{}:{}:{}:{}", self.cfg.voice, self.cfg.telugu, self.cfg.beeps, self.cfg.bell, self.cfg.weight, ready);
        self.static_layer(g, key, |a, g| {
            backdrop(g, color::GRAY);
            a.header(g, sys, "Settings", "");
            let rows: [(&str, String, &str); 6] = [
                ("Coach voice", if a.cfg.voice { "On".into() } else { "Off".into() }, "Says each move and counts your reps"),
                ("Count in", if a.cfg.telugu { "Telugu".into() } else { "English".into() }, "The language for counting reps"),
                ("Beeps", if a.cfg.beeps { "On".into() } else { "Off".into() }, "Ticks before each start, a chime to finish"),
                ("Kettlebell", format!("{} kg", a.cfg.bell), "Your bell, for the calorie count"),
                ("Body weight", format!("{} kg", a.cfg.weight), "For the calorie count"),
                (
                    "Voice pack",
                    format!("{ready} of {total}"),
                    if ready == 0 { "Get Coach Voice in the Store" } else { "Phrases the coach can say" },
                ),
            ];
            let (x, y0, w, rh) = (48.0, 160.0, CW - 96.0, 72.0);
            g.pill(x, y0, w, rows.len() as f32 * rh + 16.0, 28.0, CARD);
            for (i, (name, val, about)) in rows.iter().enumerate() {
                let y = y0 + 8.0 + i as f32 * rh;
                if i == sel {
                    g.pill(x + 8.0, y + 2.0, w - 16.0, rh - 4.0, 20.0, 0x24ffffff);
                }
                g.text(F::Semi, size::CAPTION, name, x + 30.0, y + 32.0, color::WHITE, Align::Left);
                g.text(F::Med, size::CAPTION, about, x + 30.0, y + 61.0, GREY, Align::Left);
                g.text(F::Bold, size::CAPTION, val, x + w - 60.0, y + 45.0, color::WHITE, Align::Right);
                g.chevron(x + w - 36.0, y + rh / 2.0, 0x88ffffff);
            }
            let safe = "Go gently. With swelling, heart or kidney trouble, or a new hip or knee, ask your doctor first.";
            for (j, t) in wd::wrap(g, F::Med, size::CAPTION, safe, w - 20.0, 2).iter().enumerate() {
                g.text(F::Med, size::CAPTION, t, x + 10.0, 646.0 + j as f32 * 31.0, GREY, Align::Left);
            }
            hint_row(g, &[("B", "Done")], &[("◀ ▶", "Change")]);
        });
    }
}

/// Steps to try one move on its own: two sets of what the routines usually ask.
fn try_steps(lib: &Library, mv: usize) -> Vec<Step> {
    let usual = lib.routines.iter().flat_map(|r| r.steps.iter()).find(|s| s.mv == mv).cloned();
    let m = &lib.moves[mv];
    let mut s = usual.unwrap_or(Step { mv, reps: if m.breath { 0 } else { 10 }, secs: 45, sets: 2, rest: 30 });
    s.sets = if m.breath || s.reps == 0 { 1 } else { 2 };
    s.rest = s.rest.max(20);
    vec![s]
}

/// Every phrase the coach can say: (language, text). `saran-fit --phrases` prints them for
/// the voice pack.
fn all_phrases(lib: &Library) -> Vec<(String, Lang)> {
    let mut v = vec![];
    for rt in &lib.routines {
        v.extend(Player::new(lib, &rt.name, rt.cat, &rt.steps).phrases(lib, false));
    }
    for (i, m) in lib.moves.iter().enumerate() {
        v.extend(Player::new(lib, &m.name, m.cat, &try_steps(lib, i)).phrases(lib, false));
        v.push((format!("{}. {}", m.name, m.steps.join(" ")), Lang::En));
    }
    v.extend(Coach::numbers(false, 30));
    v.extend(Coach::numbers(true, 30));
    v.sort();
    v.dedup();
    v
}

/// `saran-fit --selftest`: draw every move, card and player screen off-screen, logging each
/// step first, so a drawing fault shows which move caused it.
fn selftest() {
    use std::io::Write;
    let mut log = std::fs::File::create("/tmp/fit-selftest.log").unwrap();
    let mut say = |s: &str| {
        let _ = writeln!(log, "{s}");
        let _ = log.flush();
    };
    let font_dir = std::env::var("SARANPOD_FONTS").unwrap_or_else(|_| "/usr/saranpod/SaranPod.pak/res/fonts".into());
    let mut g = Gfx::new(saranpod_ui::gfx::Fonts::load(&font_dir));
    let lib = Library::load();
    for (i, m) in lib.moves.iter().enumerate() {
        for side in [1u8, 2] {
            say(&format!("move {} side {side}: fit", m.id));
            let fit = move_fit(&lib, i, side, 30.0, 96.0, 520.0, 590.0);
            say(&format!("  {:?}", fit.cam));
            for k in 0..12 {
                let t = k as f32 / 12.0;
                let p = figure::at(&m.frames_for(side), t);
                say(&format!("  t={t:.2} {:?}", p));
                draw_move(&mut g, &lib, i, side, &fit, t, t * 3.0, 1.0, true);
            }
        }
    }
    say("all moves drawn");
}

fn main() {
    if std::env::args().any(|a| a == "--phrases") {
        for (t, l) in all_phrases(&Library::load()) {
            println!("{}\t{}\t{}", coach::key(&t, l), l.code(), t);
        }
        return;
    }
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--picture") {
        picture(&args[2..]);
        return;
    }
    if args.iter().any(|a| a == "--selftest") {
        selftest();
        return;
    }
    saranpod_ui::init_log("fitness");
    let mut ui = Ui::new();
    let cfg = Cfg::load();
    let coach = Coach::new(cfg.voice, cfg.beeps);
    let mut app = App {
        lib: Library::load(),
        coach,
        cfg,
        tab: 0,
        sel: [0, 1, 0],
        screen: Screen::Home,
        clock: Instant::now(),
        layer: None,
        hist: history(),
        toast: None,
        warming: vec![],
        done_at: None,
        turn: 0.0,
        turned: 0.0,
    };
    // the counts, made early so the first workout already has them
    loop {
        if saranpod_ui::app::signalled().is_some() {
            app.keep(); // (the Brick is switched off in the middle of a workout)
            break;
        }
        // a moving screen: about 30 frames a second
        saranpod_ui::park::busy(matches!(app.screen, Screen::Play(_)));
        let left = Instant::now();
        let keys = ui.keys(Duration::from_millis(30));
        // it was left open behind Home, or closed there: the workout stood still from that moment
        if keys.contains(&K::Shown) {
            if let Screen::Play(p) = &mut app.screen {
                p.paused.get_or_insert(left);
            }
            app.layer = None;
            if saranpod_ui::app::signalled().is_some() {
                app.keep();
                break;
            }
        }
        let mut quit = false;
        for k in keys {
            quit |= app.key(k);
        }
        if quit {
            break;
        }
        if let Screen::Play(p) = &mut app.screen {
            if p.tick(&app.lib, &mut app.coach, &app.cfg) {
                app.finish(true);
                app.done_at = Some(Instant::now());
            }
        }
        if matches!(app.screen, Screen::Done { .. }) && app.done_at.is_none() {
            app.done_at = Some(Instant::now());
        }
        if !matches!(app.screen, Screen::Done { .. }) {
            app.done_at = None;
        }
        app.draw(&mut ui.g, &ui.sys);
        ui.present();
    }
}
