//! Saran Fitness: lymph-flow routines, kettlebell training and warm-ups, with an animated
//! coach that shows each move, a voice that counts your reps, and a record of your days.
//!
//! Screens: Home (Workouts · Moves · Activity), a routine's page, the workout player, the
//! finish card and Settings. The exercise library is moves.json.
mod coach;
mod figure;
mod moves;

use saranpod_ui::design::color;
use coach::{Coach, DATA, Lang};
use figure::{Fit, Look};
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
}

/// A move's figure, drawn at `t`, in its look.
#[allow(clippy::too_many_arguments)]
fn draw_move(g: &mut Gfx, lib: &Library, mv: usize, side: u8, fit: Fit, t: f32, clock: f32, dim: f32, full: bool) {
    let m = &lib.moves[mv];
    let c = lib.cats[m.cat].color;
    let look = Look {
        body: alpha(color::WHITE, 0.96 * dim),
        glow: alpha(c, dim),
        far: alpha(color::WHITE, 0.38 * dim),
        floor: true,
        trail: full,
        bell_path: full,
        lymph: full && m.lymph(),
    };
    figure::draw(g, &m.frames_for(side), m.view, m.bell, m.anchor, fit, t, m.tempo, clock, &look);
}

fn move_fit(lib: &Library, mv: usize, side: u8, x: f32, y: f32, w: f32, h: f32) -> Fit {
    let m = &lib.moves[mv];
    figure::fit(&m.frames_for(side), m.view, m.bell, m.anchor, x, y, w, h)
}

/// The move a routine shows on its card: the first that isn't just breathing.
fn signature(lib: &Library, r: usize) -> usize {
    let rt = &lib.routines[r];
    rt.steps.iter().map(|s| s.mv).find(|&m| !lib.moves[m].breath && lib.moves[m].id != "neck").unwrap_or(rt.steps[0].mv)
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
    let w = g.fonts.width(F::Bold, 16.0, text) + 28.0;
    g.pill(x, y, w, 32.0, 16.0, fill);
    g.text(F::Bold, 16.0, text, x + w / 2.0, y + 22.0, ink, Align::Center);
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
                    K::B => self.screen = Screen::Home,
                    _ => {}
                }
            }
            Screen::Play(p) => {
                match k {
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
                        K::Left => *s = s.saturating_sub(1),
                        K::Right => *s = (*s + 1).min(n - 1),
                        K::Up if *s >= 3 => *s -= 3,
                        K::Down if *s + 3 < n => *s += 3,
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
                        K::Left => (0..6).for_each(|_| go(-1)),
                        K::Right => (0..6).for_each(|_| go(1)),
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
                                    self.toast = Some(("That isn't in the voice pack yet".into(), Instant::now()));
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

    fn finish(&mut self, complete: bool) {
        let Screen::Play(p) = &self.screen else { return };
        let s = Session { when: unix(), name: p.name.clone(), secs: p.total_secs() as u32, reps: p.reps, kcal: p.kcal.round() as u32 };
        if s.secs >= 30 {
            add_history(&s);
        }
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
        g.glass_text(F::Bold, 50.0, title, 48.0, 112.0, color::WHITE, Align::Left);
        if !sub.is_empty() {
            g.text(F::Semi, 19.0, sub, 50.0, 144.0, DIM, Align::Left);
        }
    }

    fn draw_home(&mut self, g: &mut Gfx, sys: &saranpod_ui::sys::Sys, clock: f32) {
        let key = format!("home{}:{:?}", self.tab, self.sel);
        let color = self.color();
        self.static_layer(g, key, |a, g| {
            backdrop(g, color);
            let st = streak(&a.hist);
            let week: u32 = a.hist.iter().filter(|s| day_of(s.when) > day_of(unix()) - 7).map(|s| s.secs).sum::<u32>() / 60;
            let sub = if a.hist.is_empty() {
                "Your first workout is one button away".to_string()
            } else {
                format!("{} day streak · {} min this week", st, week)
            };
            a.header(g, sys, "Fitness", &sub);
            // tabs
            let mut x = CW - 48.0;
            for (i, t) in TABS.iter().enumerate().rev() {
                let w = g.fonts.width(F::Bold, 18.0, t) + 36.0;
                x -= w;
                let on = i == a.tab;
                g.pill(x, 84.0, w, 40.0, 20.0, if on { color::WHITE } else { 0x1fffffff });
                g.text(F::Bold, 18.0, t, x + w / 2.0, 110.0, if on { color::BLACK } else { 0xddffffff }, Align::Center);
                x -= 10.0;
            }
            match a.tab {
                0 => a.workouts_static(g),
                1 => a.moves_static(g),
                _ => a.activity_static(g),
            }
            let hints: Vec<(&str, &str)> = match a.tab {
                0 => vec![("A", "Open"), ("START", "Settings")],
                1 => vec![("A", "Try it"), ("Y", "Hear how")],
                _ => vec![("START", "Settings")],
            };
            hint_row(g, &[("B", "Close"), ("L1", "‹"), ("R1", "›")], &hints);
        });
        // the moving parts
        match self.tab {
            0 => {
                let i = self.sel[0];
                let (x, y, w, _) = card_rect(i);
                let mv = signature(&self.lib, i);
                let fit = move_fit(&self.lib, mv, 1, x + 20.0, y + 14.0, w - 40.0, 150.0);
                let m = &self.lib.moves[mv];
                draw_move(g, &self.lib, mv, 1, fit, clock / m.tempo, clock, 1.0, false);
            }
            1 => {
                let rows = move_rows(&self.lib);
                if let Some(mv) = rows.get(self.sel[1]).and_then(|r| r.1) {
                    let fit = move_fit(&self.lib, mv, 1, 520.0, 180.0, 440.0, 290.0);
                    let m = &self.lib.moves[mv];
                    draw_move(g, &self.lib, mv, 1, fit, clock / m.tempo, clock, 1.0, true);
                }
            }
            _ => {}
        }
    }

    fn workouts_static(&self, g: &mut Gfx) {
        for (i, rt) in self.lib.routines.iter().enumerate() {
            let (x, y, w, h) = card_rect(i);
            let c = self.lib.cats[rt.cat].color;
            g.pill(x, y, w, h, 26.0, CARD);
            g.vgradient(x + 1.0, y + 1.0, w - 2.0, 170.0, alpha(c, 0.18), alpha(c, 0.0));
            if i == self.sel[0] {
                g.focus(x, y, w, h, 26.0);
            } else {
                // resting cards: the move stands still
                let mv = signature(&self.lib, i);
                let fit = move_fit(&self.lib, mv, 1, x + 20.0, y + 14.0, w - 40.0, 150.0);
                draw_move(g, &self.lib, mv, 1, fit, 0.3, 0.0, 0.55, false);
            }
            let mins = (self.lib.routine_secs(rt) as f32 / 60.0).round() as u32;
            g.text(F::Bold, 23.0, &g.fit(F::Bold, 23.0, &rt.name, w - 36.0), x + 18.0, y + h - 58.0, color::WHITE, Align::Left);
            g.text(F::Med, 15.0, &g.fit(F::Med, 15.0, &rt.tagline, w - 36.0), x + 18.0, y + h - 34.0, GREY, Align::Left);
            let tag = format!("{} min · {} moves", mins, rt.steps.len());
            g.text(F::Bold, 14.0, &tag.to_uppercase(), x + 18.0, y + h - 12.0, c, Align::Left);
            let cat = &self.lib.cats[rt.cat].name;
            let cw = g.fonts.width(F::Bold, 12.0, &cat.to_uppercase()) + 20.0;
            g.pill(x + w - cw - 14.0, y + 14.0, cw, 24.0, 12.0, alpha(c, 0.22));
            g.text(F::Bold, 12.0, &cat.to_uppercase(), x + w - cw / 2.0 - 14.0, y + 31.0, c, Align::Center);
        }
    }

    fn moves_static(&self, g: &mut Gfx) {
        let rows = move_rows(&self.lib);
        let (lx, ly, lw, rh) = (48.0, 168.0, 430.0, 44.0);
        let visible = 12usize;
        let sel = self.sel[1];
        let top = sel.saturating_sub(visible / 2).min(rows.len().saturating_sub(visible));
        g.pill(lx, ly - 8.0, lw, visible as f32 * rh + 16.0, 24.0, CARD);
        for (k, (c, mv)) in rows.iter().enumerate().skip(top).take(visible) {
            let y = ly + (k - top) as f32 * rh;
            let col = self.lib.cats[*c].color;
            match mv {
                None => {
                    g.text(F::Bold, 14.0, &self.lib.cats[*c].name.to_uppercase(), lx + 22.0, y + 30.0, col, Align::Left);
                }
                Some(m) => {
                    let m = &self.lib.moves[*m];
                    if k == sel {
                        g.pill(lx + 8.0, y + 2.0, lw - 16.0, rh - 4.0, 14.0, 0x24ffffff);
                    }
                    g.circle(lx + 30.0, y + rh / 2.0, 5.0, col);
                    g.text(F::Semi, 19.0, &m.name, lx + 48.0, y + 29.0, color::WHITE, Align::Left);
                    if m.bell != figure::Bell::None {
                        g.text(F::Med, 13.0, if m.hard { "ADVANCED" } else { "BELL" }, lx + lw - 22.0, y + 28.0, if m.hard { color::RED } else { GREY }, Align::Right);
                    }
                }
            }
        }
        // the panel on the right
        let (px, py, pw, ph) = (500.0, 160.0, CW - 548.0, 540.0);
        g.pill(px, py, pw, ph, 28.0, CARD);
        if let Some(mv) = rows.get(sel).and_then(|r| r.1) {
            let m = &self.lib.moves[mv];
            let col = self.lib.cats[m.cat].color;
            let y0 = py + 330.0;
            g.text(F::Bold, 28.0, &m.name, px + 24.0, y0 + 10.0, color::WHITE, Align::Left);
            g.text(F::Semi, 16.0, &m.muscles, px + 24.0, y0 + 36.0, col, Align::Left);
            let mut y = y0 + 70.0;
            for (n, s) in m.steps.iter().enumerate() {
                g.circle(px + 36.0, y - 6.0, 12.0, alpha(col, 0.22));
                g.text(F::Bold, 14.0, &(n + 1).to_string(), px + 36.0, y - 1.0, col, Align::Center);
                for (j, line) in wd::wrap(g, F::Med, 17.0, s, pw - 84.0, 2).iter().enumerate() {
                    g.text(F::Med, 17.0, line, px + 58.0, y + j as f32 * 21.0, 0xddffffff, Align::Left);
                }
                y += 46.0;
            }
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
        g.text(F::Bold, 18.0, if st == 1 { "day streak" } else { "day streak" }, x + 150.0, y + 210.0, color::ORANGE, Align::Center);
        g.text(F::Med, 14.0, "a week fills the ring", x + 150.0, y + 234.0, GREY, Align::Center);
        // totals
        let mins: u32 = h.iter().map(|s| s.secs).sum::<u32>() / 60;
        let kcal: u32 = h.iter().map(|s| s.kcal).sum();
        let reps: u32 = h.iter().map(|s| s.reps).sum();
        let tiles = [(h.len().to_string(), "workouts"), (mins.to_string(), "minutes"), (reps.to_string(), "reps"), (kcal.to_string(), "kcal")];
        for (i, (v, l)) in tiles.iter().enumerate() {
            let (tx, ty) = (x + (i % 2) as f32 * 155.0, y + 266.0 + (i / 2) as f32 * 112.0);
            g.pill(tx, ty, 145.0, 100.0, 24.0, CARD);
            g.text(F::Bold, 34.0, v, tx + 18.0, ty + 52.0, color::WHITE, Align::Left);
            g.text(F::Semi, 15.0, l, tx + 18.0, ty + 80.0, GREY, Align::Left);
        }
        // the last 7 days
        let (bx, by, bw, bh) = (372.0, 168.0, CW - 420.0, 250.0);
        g.pill(bx, by, bw, bh, 28.0, CARD);
        g.text(F::Bold, 20.0, "Last 7 days", bx + 24.0, by + 38.0, color::WHITE, Align::Left);
        let per: Vec<u32> = (0..7).map(|k| h.iter().filter(|s| day_of(s.when) == today - 6 + k).map(|s| s.secs).sum::<u32>() / 60).collect();
        let most = per.iter().copied().max().unwrap_or(0).max(10) as f32;
        let names = ["S", "M", "T", "W", "T", "F", "S"];
        for (k, m) in per.iter().enumerate() {
            let cx = bx + 50.0 + k as f32 * (bw - 100.0) / 6.0;
            let full = 140.0;
            let hgt = (*m as f32 / most * full).max(6.0);
            g.pill(cx - 14.0, by + 66.0, 28.0, full, 14.0, 0x14ffffff);
            g.pill(cx - 14.0, by + 66.0 + full - hgt, 28.0, hgt, 14.0, if *m > 0 { color::GREEN } else { color::FILL });
            let wd_ix = ((today - 6 + k as i64 + 4).rem_euclid(7)) as usize; // 1970-01-01 was a Thursday
            g.text(F::Bold, 14.0, names[wd_ix], cx, by + 232.0, if k == 6 { color::WHITE } else { GREY }, Align::Center);
        }
        // recent sessions
        let (rx, ry, rw) = (372.0, 434.0, CW - 420.0);
        g.pill(rx, ry, rw, 266.0, 28.0, CARD);
        g.text(F::Bold, 20.0, "Recent", rx + 24.0, ry + 38.0, color::WHITE, Align::Left);
        if h.is_empty() {
            g.text(F::Med, 17.0, "Finished workouts show up here.", rx + 24.0, ry + 80.0, GREY, Align::Left);
        }
        for (k, s) in h.iter().rev().take(4).enumerate() {
            let y = ry + 80.0 + k as f32 * 46.0;
            let ago = today - day_of(s.when);
            let when = match ago {
                0 => "Today".to_string(),
                1 => "Yesterday".to_string(),
                n => format!("{n} days ago"),
            };
            g.text(F::Semi, 18.0, &g.fit(F::Semi, 18.0, &s.name, rw - 260.0), rx + 24.0, y, color::WHITE, Align::Left);
            g.text(F::Med, 14.0, &when, rx + 24.0, y + 20.0, GREY, Align::Left);
            g.text(F::Semi, 16.0, &format!("{} min · {} kcal", (s.secs + 30) / 60, s.kcal), rx + rw - 24.0, y + 8.0, DIM, Align::Right);
        }
    }

    fn draw_routine(&mut self, g: &mut Gfx, sys: &saranpod_ui::sys::Sys, r: usize, sel: usize, clock: f32) {
        let ready = self.coach.ready_count(&self.warming);
        let key = format!("rt{r}:{sel}:{}", ready * 10 / self.warming.len().max(1));
        let color = self.color();
        self.static_layer(g, key, |a, g| {
            backdrop(g, color);
            let rt = &a.lib.routines[r];
            let mins = (a.lib.routine_secs(rt) as f32 / 60.0).round();
            a.header(g, sys, &rt.name, &format!("{} · about {} min", rt.tagline, mins));
            // the figure card (left)
            let (fx, fy, fw, fh) = (48.0, 168.0, 420.0, 532.0);
            g.pill(fx, fy, fw, fh, 28.0, CARD);
            let m = &a.lib.moves[rt.steps[sel].mv];
            let c = a.lib.cats[m.cat].color;
            g.text(F::Bold, 26.0, &g.fit(F::Bold, 26.0, &m.name, fw - 48.0), fx + 24.0, fy + 392.0, color::WHITE, Align::Left);
            g.text(F::Semi, 15.0, &m.muscles, fx + 24.0, fy + 418.0, c, Align::Left);
            for (j, line) in wd::wrap(g, F::Med, 17.0, &m.cue, fw - 48.0, 4).iter().enumerate() {
                g.text(F::Med, 17.0, line, fx + 24.0, fy + 452.0 + j as f32 * 22.0, 0xccffffff, Align::Left);
            }
            // the steps (right)
            let (lx, ly, lw) = (488.0, 168.0, CW - 536.0);
            let rh = 46.0;
            let n = rt.steps.len();
            let visible = 9usize;
            let top = sel.saturating_sub(visible / 2).min(n.saturating_sub(visible));
            g.pill(lx, ly, lw, visible.min(n) as f32 * rh + 20.0, 28.0, CARD);
            for (k, s) in rt.steps.iter().enumerate().skip(top).take(visible) {
                let y = ly + 10.0 + (k - top) as f32 * rh;
                let mv = &a.lib.moves[s.mv];
                if k == sel {
                    g.pill(lx + 8.0, y + 2.0, lw - 16.0, rh - 4.0, 16.0, 0x24ffffff);
                }
                g.text(F::Bold, 15.0, &format!("{}", k + 1), lx + 32.0, y + 29.0, GREY, Align::Center);
                g.text(F::Semi, 19.0, &g.fit(F::Semi, 19.0, &mv.name, lw - 200.0), lx + 56.0, y + 30.0, color::WHITE, Align::Left);
                let amt = if s.reps > 0 {
                    let each = if mv.sided { "/side" } else { "" };
                    if s.sets > 1 { format!("{} × {}{each}", s.sets, s.reps) } else { format!("{}{each}", s.reps) }
                } else {
                    mmss(s.secs as f32)
                };
                g.text(F::Bold, 17.0, &amt, lx + lw - 24.0, y + 30.0, a.lib.cats[mv.cat].color, Align::Right);
            }
            // the start button and the voice getting ready
            let by = ly + visible.min(n) as f32 * rh + 40.0;
            g.pill(lx, by, lw, 64.0, 32.0, c);
            g.play(lx + 44.0, by + 32.0, 22.0, color::BLACK);
            g.text(F::Bold, 24.0, "Start workout", lx + lw / 2.0 + 14.0, by + 41.0, color::BLACK, Align::Center);
            let total = a.warming.len().max(1);
            let note = if !a.coach.has_voice() {
                "No coach voice on this card: beeps will count for you".to_string()
            } else if !a.cfg.voice {
                "Coach voice is off (Settings)".to_string()
            } else if ready < total {
                format!("The voice pack is missing {} of this workout's phrases: beeps fill in", total - ready)
            } else {
                "Coach voice ready".to_string()
            };
            g.text(F::Med, 15.0, &note, lx + lw / 2.0, by + 92.0, GREY, Align::Center);
            hint_row(g, &[("B", "Back")], &[("A", "Start"), ("Y", "Hear how")]);
        });
        let mv = self.lib.routines[r].steps[sel].mv;
        let fit = move_fit(&self.lib, mv, 1, 68.0, 180.0, 380.0, 340.0);
        let m = &self.lib.moves[mv];
        draw_move(g, &self.lib, mv, 1, fit, clock / m.tempo, clock, 1.0, true);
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
        if p.fit.map(|f| (f.0, f.1)) != Some(need) {
            p.fit = Some((b.mv, side, move_fit(lib, b.mv, side, 30.0, 90.0, 520.0, 570.0)));
        }
        let fit = p.fit.unwrap().2;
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
            Phase::Ready => ("GET READY", color::YELLOW),
            Phase::Work => ("WORK", col),
            Phase::Rest => ("REST · NEXT UP", color::GRAY),
        };
        chip(g, rx, 64.0, label, alpha(lc, 0.22), lc);
        let name = g.fit(F::Bold, 40.0, &m.name, CW - rx - 40.0);
        g.text(F::Bold, 40.0, &name, rx, 148.0, color::WHITE, Align::Left);
        let mut sub = vec![];
        if b.sets > 1 {
            sub.push(format!("Set {} of {}", b.set, b.sets));
        }
        if b.side > 0 {
            sub.push(if b.side == 1 { "First side".into() } else { "Second side".into() });
        }
        sub.push(amount_text(&b, lib).replace(" each side", ""));
        g.text(F::Semi, 20.0, &sub.join(" · "), rx, 182.0, DIM, Align::Left);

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
                g.text(F::Semi, 18.0, &format!("{} left", mmss(len - e)), cx, cy + 40.0, DIM, Align::Center);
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
                g.text(F::Semi, 20.0, &format!("of {}", b.amount), cx, cy + 70.0, DIM, Align::Center);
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
                g.text(F::Semi, 20.0, small, cx, cy + 70.0, DIM, Align::Center);
            }
        }

        // the tip, and what comes next
        let tip = if p.phase == Phase::Work { m.steps.get(1).cloned().unwrap_or_default() } else { m.cue.clone() };
        for (j, line) in wd::wrap(g, F::Med, 19.0, &tip, CW - rx - 48.0, 3).iter().enumerate() {
            g.text(F::Med, 19.0, line, rx, 556.0 + j as f32 * 25.0, 0xccffffff, Align::Left);
        }
        if p.phase == Phase::Work {
            if let Some(nb) = p.blocks.get(p.i + 1) {
                let nm = &lib.moves[nb.mv];
                let t = if nb.mv == b.mv { format!("Next · {} (rest {} s)", if nb.side == 2 { "other side" } else { "next set" }, b.rest) } else { format!("Next · {}", nm.name) };
                g.text(F::Semi, 17.0, &t, rx, 652.0, GREY, Align::Left);
            } else {
                g.text(F::Semi, 17.0, "Last one. Finish strong!", rx, 652.0, color::GREEN, Align::Left);
            }
        }

        // the whole workout: a bar of blocks, time gone and time left
        let (bx, by, bw) = (48.0, 690.0, CW - 96.0);
        let n = p.blocks.len() as f32;
        let gap = 3.0;
        let seg = (bw - gap * (n - 1.0)) / n;
        for k in 0..p.blocks.len() {
            let x = bx + k as f32 * (seg + gap);
            let c = if k < p.i { col } else if k == p.i { color::WHITE } else { color::FILL2 };
            g.pill(x, by, seg.max(2.0), 6.0, 3.0, c);
        }
        g.text(F::Semi, 16.0, &format!("{}  ·  {}", p.name, mmss(p.total_secs())), bx, by + 32.0, DIM, Align::Left);
        g.text(F::Semi, 16.0, &format!("about {} left", mmss((p.left_secs(lib) / 10.0).round() * 10.0)), bx + bw, by + 32.0, DIM, Align::Right);

        // overlays
        if p.paused.is_some() {
            g.rect(0.0, 0.0, W as f32, H as f32, 0xb0000000);
            g.text(F::Bold, 64.0, "Paused", W as f32 / 2.0, 340.0, color::WHITE, Align::Center);
            g.text(F::Med, 20.0, "Take your time. Water, breathe, then carry on.", W as f32 / 2.0, 384.0, DIM, Align::Center);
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
        g.text(F::Semi, 20.0, &line, cx, cy + 224.0, DIM, Align::Center);
        let tiles = [(mmss(s.secs as f32), "time"), (s.reps.to_string(), "reps"), (s.kcal.to_string(), "kcal")];
        let tw = 200.0;
        for (i, (v, l)) in tiles.iter().enumerate() {
            let x = cx - 1.5 * tw - 20.0 + i as f32 * (tw + 20.0);
            g.pill(x, cy + 260.0, tw, 104.0, 26.0, CARD);
            g.text(F::Bold, 38.0, v, x + tw / 2.0, cy + 316.0, color::WHITE, Align::Center);
            g.text(F::Semi, 15.0, l, x + tw / 2.0, cy + 344.0, GREY, Align::Center);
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
            a.header(g, sys, "Settings", "Fitness");
            let rows: [(&str, String, &str); 6] = [
                ("Coach voice", if a.cfg.voice { "On".into() } else { "Off".into() }, "Says each move and counts your reps"),
                ("Count in", if a.cfg.telugu { "Telugu".into() } else { "English".into() }, "The language for counting reps"),
                ("Beeps", if a.cfg.beeps { "On".into() } else { "Off".into() }, "Ticks before each start, a chime to finish"),
                ("Kettlebell", format!("{} kg", a.cfg.bell), "Your bell, for the calorie count"),
                ("Body weight", format!("{} kg", a.cfg.weight), "For the calorie count"),
                (
                    "Voice pack",
                    format!("{ready} of {total}"),
                    "The coach's phrases, made with Saran's voices",
                ),
            ];
            let (x, y0, w, rh) = (48.0, 170.0, CW - 96.0, 78.0);
            g.pill(x, y0, w, rows.len() as f32 * rh + 16.0, 28.0, CARD);
            for (i, (name, val, about)) in rows.iter().enumerate() {
                let y = y0 + 8.0 + i as f32 * rh;
                if i == sel {
                    g.pill(x + 8.0, y + 2.0, w - 16.0, rh - 4.0, 20.0, 0x24ffffff);
                }
                g.text(F::Semi, 22.0, name, x + 30.0, y + 36.0, color::WHITE, Align::Left);
                g.text(F::Med, 15.0, about, x + 30.0, y + 60.0, GREY, Align::Left);
                g.text(F::Bold, 20.0, val, x + w - 60.0, y + 46.0, color::WHITE, Align::Right);
                g.chevron(x + w - 36.0, y + rh / 2.0, 0x88ffffff);
            }
            g.text(F::Med, 15.0, "Gentle lymph moves are safe for most people. If you have swelling, heart or kidney trouble, ask your doctor first.", W as f32 / 2.0, 680.0, GREY, Align::Center);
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

fn card_rect(i: usize) -> (f32, f32, f32, f32) {
    let gap = 20.0;
    let (w, h) = (((wd::RAIL_EDGE - 48.0 - 2.0 * gap) / 3.0).floor(), 252.0); // three beside the rail
    let x = 48.0 + (i % 3) as f32 * (w + gap);
    let y = 170.0 + (i / 3) as f32 * (h + gap);
    (x, y, w, h)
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
            say(&format!("  k={} ox={} oy={}", fit.k, fit.ox, fit.oy));
            for k in 0..12 {
                let t = k as f32 / 12.0;
                let p = figure::at(&m.frames_for(side), t);
                say(&format!("  t={t:.2} {:?}", p));
                draw_move(&mut g, &lib, i, side, fit, t, t * 3.0, 1.0, true);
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
    if std::env::args().any(|a| a == "--selftest") {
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
    };
    // the counts, made early so the first workout already has them
    loop {
        if saranpod_ui::app::signalled().is_some() {
            break;
        }
        // a moving screen: about 30 frames a second
        let keys = ui.keys(Duration::from_millis(30));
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
