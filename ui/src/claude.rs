//! Claude Code questions on the Brick. A background thread polls `saranpod-bridge` on the PC;
//! when Claude asks a yes/no question, any SaranPod screen shows an alert over itself
//! (and wakes the screen). A = Allow, X = Deny, B = leave it to the laptop.
//!
//! Settings come from private/accounts.cfg (hw::conf): bridge=, bridge_key=.
use crate::design::size;
use crate::design::color;
use crate::gfx::{Align, F, Gfx, H, W};
use crate::widgets as wd;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::Arc;
use std::time::Duration;

fn flag() -> String {
    crate::conf::private(crate::conf::CLAUDE_APPROVALS)
}
/// How long the PC waits for an answer (matches saranpod-bridge).
pub const WAIT_SECS: i64 = 90;
pub const ORANGE: u32 = 0xffd97757;

// joystick buttons (same on every SaranPod app)
const BTN_B: u8 = 0;
const BTN_A: u8 = 1;
const BTN_X: u8 = 3;

#[derive(Clone, Default, PartialEq)]
pub struct Ask {
    pub id: u64,
    pub tool: String,
    pub detail: String,
    pub project: String,
    pub asked: i64, // PC clock
}

/// Who a chat line is from.
#[derive(Clone, Copy, PartialEq)]
pub enum Who {
    You,
    Claude,
    /// a step Claude took (a tool it ran)
    Step,
    /// a picture Claude sent (its text: "name width height", then the caption under it)
    Picture,
}

/// The pictures of the chat that are here: None when the laptop no longer has one.
type Pictures = Arc<std::sync::Mutex<Vec<(String, Option<Arc<tiny_skia::Pixmap>>)>>>;
/// How many are kept, the newest ones.
const PICTURES: usize = 6;

#[derive(Clone, Default, PartialEq)]
pub struct Status {
    pub reachable: bool,
    pub host: String,
    pub five: Option<(f32, i64)>, // used %, resets at (unix)
    pub week: Option<(f32, i64)>,
    pub model: String,
    pub usage_at: i64,
    pub pending: Vec<Ask>,
    pub skew: i64, // PC clock minus ours
    /// the live Claude Code conversation, oldest first
    pub chat: Vec<(Who, String)>,
    /// Claude is busy on a reply
    pub working: bool,
    /// pictures fetched so far (a new one is a reason to draw again)
    pub fetched: u32,
}

pub struct Watcher {
    rx: Receiver<Status>,
    pub status: Status,
    approvals: Arc<AtomicBool>,
    url: Arc<std::sync::Mutex<String>>,
    key: String,
    dismissed: HashSet<u64>,
    pictures: Pictures,
    /// the chat is on screen and its pictures are wanted
    wanted: Arc<AtomicBool>,
    /// a new question arrived: the app should wake its screen
    pub wake: bool,
    /// Claude wrote something new (cleared when the chat is seen)
    pub replied: bool,
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl Watcher {
    /// Starts polling if the bridge is set up (Settings › Accounts).
    pub fn start() -> Option<Watcher> {
        let (url, key) = (crate::conf::account("bridge")?, crate::conf::account("bridge_key")?);
        let (tx, rx) = channel();
        let approvals = Arc::new(AtomicBool::new(std::path::Path::new(&flag()).exists()));
        let url = Arc::new(std::sync::Mutex::new(url));
        let (shared, k, on) = (url.clone(), key.clone(), approvals.clone());
        let (pictures, wanted) = (Pictures::default(), Arc::new(AtomicBool::new(false)));
        let (pics, want) = (pictures.clone(), wanted.clone());
        std::thread::spawn(move || {
            let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(2)).timeout(Duration::from_secs(4)).build();
            let mut fails = 0u32;
            let mut fetched = 0u32;
            loop {
                let u = shared.lock().unwrap().clone();
                let a = on.load(Ordering::Relaxed) as u8;
                let mut st = agent.get(&format!("{u}/status?approvals={a}")).set("X-Key", &k).call().ok().and_then(|r| r.into_json::<serde_json::Value>().ok()).map(parse).unwrap_or_default();
                if st.reachable {
                    if let Some(f) = agent.get(&format!("{u}/feed")).set("X-Key", &k).call().ok().and_then(|r| r.into_json::<serde_json::Value>().ok()) {
                        st.working = f["working"].as_bool().unwrap_or(false);
                        st.chat = f["messages"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .map(|m| {
                                        let who = match m["who"].as_str() {
                                            Some("claude") => Who::Claude,
                                            Some("step") => Who::Step,
                                            Some("picture") => {
                                                let t = format!("{} {} {}\n{}", m["img"].as_str().unwrap_or("-"), m["w"].as_u64().unwrap_or(4), m["h"].as_u64().unwrap_or(3), m["text"].as_str().unwrap_or(""));
                                                return (Who::Picture, t);
                                            }
                                            _ => Who::You,
                                        };
                                        (who, m["text"].as_str().unwrap_or("").to_string())
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                    }
                }
                let ok = st.reachable;
                // the laptop's address changed (DHCP): look for it on this network, after
                // 3 misses and then every 5 minutes while it stays away
                fails = if ok { 0 } else { fails + 1 };
                if fails == 3 || (fails > 3 && fails % 30 == 0) {
                    if let Some(found) = find_bridge(&k) {
                        if found != u {
                            let _ = crate::conf::set_account("bridge", &found);
                            *shared.lock().unwrap() = found;
                        }
                        fails = 0;
                    }
                }
                st.fetched = fetched;
                let shown: Vec<String> = st.chat.iter().rev().filter(|m| m.0 == Who::Picture).take(PICTURES).filter_map(|m| m.1.split(' ').next().map(String::from)).collect();
                if tx.send(st).is_err() {
                    return;
                }
                // the chat's pictures, one at a time and newest first, so a question is never held up
                if ok && want.swap(false, Ordering::Relaxed) {
                    let next = {
                        let mut have = pics.lock().unwrap();
                        have.retain(|(id, _)| shown.contains(id));
                        shown.into_iter().find(|id| !have.iter().any(|(h, _)| h == id))
                    };
                    if let Some(id) = next {
                        let got = match agent.get(&format!("{u}/picture?id={id}")).set("X-Key", &k).call() {
                            Ok(r) => {
                                let mut b = Vec::new();
                                use std::io::Read;
                                r.into_reader().take(4 << 20).read_to_end(&mut b).is_ok().then(|| crate::gfx::decode(&b, 640).map(Arc::new))
                            }
                            Err(ureq::Error::Status(..)) => Some(None),
                            Err(_) => None,
                        };
                        match got {
                            Some(p) => {
                                pics.lock().unwrap().push((id, p));
                                fetched += 1;
                                continue;
                            }
                            None => want.store(true, Ordering::Relaxed), // the network: try again
                        }
                    }
                }
                // quick while the PC answers (questions show up fast), slow when it's away
                std::thread::sleep(Duration::from_millis(if ok { 1000 } else { 10_000 }));
            }
        });
        Some(Watcher { rx, status: Status::default(), approvals, url, key, dismissed: HashSet::new(), pictures, wanted, wake: false, replied: false })
    }

    /// The chat is being drawn: fetch its pictures.
    pub fn want_pictures(&self) {
        self.wanted.store(true, Ordering::Relaxed);
    }

    /// A picture of the chat: None while it is on its way, Some(None) when it is gone.
    pub fn picture(&self, id: &str) -> Option<Option<Arc<tiny_skia::Pixmap>>> {
        self.pictures.lock().unwrap().iter().find(|(i, _)| i == id).map(|(_, p)| p.clone())
    }

    pub fn approvals_on(&self) -> bool {
        self.approvals.load(Ordering::Relaxed)
    }

    pub fn set_approvals(&mut self, on: bool) {
        self.approvals.store(on, Ordering::Relaxed);
        if on {
            let _ = std::fs::write(flag(), "1");
        } else {
            let _ = std::fs::remove_file(flag());
        }
    }

    /// Take the latest status. True if anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(s) = self.rx.try_recv() {
            let fresh = s.pending.iter().any(|p| !self.status.pending.iter().any(|q| q.id == p.id));
            if fresh && self.approvals_on() {
                self.wake = true;
            }
            let replies = |c: &Vec<(Who, String)>| c.iter().filter(|m| m.0 == Who::Claude).count();
            if !self.status.chat.is_empty() && replies(&s.chat) > replies(&self.status.chat) {
                self.wake = true;
                self.replied = true;
            }
            // the watcher reports about once a second: only a real change needs a redraw
            if s != self.status {
                self.status = s;
                changed = true;
            }
        }
        let live: HashSet<u64> = self.status.pending.iter().map(|p| p.id).collect();
        self.dismissed.retain(|id| live.contains(id));
        changed
    }

    /// The question to show as an alert right now, if any.
    pub fn alert(&self) -> Option<&Ask> {
        if !self.approvals_on() {
            return None;
        }
        self.status.pending.iter().find(|p| !self.dismissed.contains(&p.id))
    }

    /// Send a message into the Claude Code session (shown at once, confirmed by the feed).
    pub fn send(&mut self, text: String) {
        self.status.chat.push((Who::You, text.clone()));
        let (url, key) = (self.url.lock().unwrap().clone(), self.key.clone());
        std::thread::spawn(move || {
            let _ = ureq::post(&format!("{url}/chat")).set("X-Key", &key).timeout(Duration::from_secs(4)).send_json(serde_json::json!({ "text": text }));
        });
    }

    pub fn answer(&mut self, id: u64, allow: bool) {
        self.status.pending.retain(|q| q.id != id);
        let (url, key) = (self.url.lock().unwrap().clone(), self.key.clone());
        std::thread::spawn(move || {
            let _ = ureq::post(&format!("{url}/answer")).set("X-Key", &key).timeout(Duration::from_secs(4)).send_json(serde_json::json!({ "id": id, "allow": allow }));
        });
    }

    /// Buttons while an alert is up. Returns true if the button was used.
    pub fn button(&mut self, b: u8) -> bool {
        let Some(id) = self.alert().map(|a| a.id) else { return false };
        match b {
            BTN_A => self.answer(id, true),
            BTN_X => self.answer(id, false),
            BTN_B => {
                self.dismissed.insert(id);
            }
            _ => {}
        }
        true // nothing else reacts while the alert is up
    }

    /// Seconds left before the PC gives up and asks in the terminal.
    pub fn seconds_left(&self, a: &Ask) -> i64 {
        (WAIT_SECS - (unix_now() + self.status.skew - a.asked)).clamp(0, WAIT_SECS)
    }

    /// iOS-style alert over the current screen.
    pub fn draw_alert(&self, g: &mut Gfx) {
        let Some(a) = self.alert().cloned() else { return };
        g.frost_behind();
        g.rect(0.0, 0.0, W as f32, H as f32, 0x66000000);
        let (w, h) = (700.0f32, 420.0f32);
        let (x, y) = (W as f32 / 2.0 - w / 2.0, H as f32 / 2.0 - h / 2.0 - 10.0);
        g.shadow(x, y, w, h, 40.0, 2.5);
        g.glass(x, y, w, h, 40.0);
        g.pill(x, y, w, h, 40.0, 0x40000000);
        // header
        g.circle(x + 58.0, y + 60.0, 28.0, ORANGE);
        g.glyph("sparkle", x + 58.0, y + 60.0, 30.0, color::WHITE);
        g.text(F::Bold, size::BODY, "Claude is asking", x + 102.0, y + 56.0, color::WHITE, Align::Left);
        let more = self.status.pending.len().saturating_sub(1);
        let sub = format!("{} · {}{}", a.tool, if a.project.is_empty() { self.status.host.clone() } else { a.project.clone() }, if more > 0 { format!(" · {more} more") } else { String::new() });
        let sub = g.fit(F::Med, size::CAPTION, &sub, w - 140.0);
        g.text(F::Med, size::CAPTION, &sub, x + 102.0, y + 84.0, 0xb3ffffff, Align::Left);
        // what it wants to do
        let (bx, by, bw) = (x + 30.0, y + 112.0, w - 60.0);
        g.pill(bx, by, bw, 150.0, 20.0, 0x59000000);
        for (k, l) in wd::wrap(g, F::Med, size::CAPTION, &a.detail, bw - 40.0, 5).iter().enumerate() {
            g.text(F::Med, size::CAPTION, l, bx + 20.0, by + 32.0 + k as f32 * 26.0, 0xf2ffffff, Align::Left);
        }
        // time left
        let left = self.seconds_left(&a);
        let frac = left as f32 / WAIT_SECS as f32;
        g.pill(bx, by + 168.0, bw, 6.0, 3.0, color::FILL2);
        g.pill(bx, by + 168.0, (bw * frac).max(6.0), 6.0, 3.0, if left < 20 { color::RED } else { ORANGE });
        g.text(F::Med, size::CAPTION, &format!("{left}s, then it asks on the laptop"), bx, by + 200.0, color::TEXT2, Align::Left);
        // buttons
        let (b_y, b_h) = (y + h - 92.0, 66.0);
        let half = (w - 60.0 - 16.0) / 2.0;
        let deny_x = x + 30.0;
        let allow_x = deny_x + half + 16.0;
        g.pill(deny_x, b_y, half, b_h, b_h / 2.0, color::FILL);
        g.pill(allow_x, b_y, half, b_h, b_h / 2.0, color::BLUE);
        let badge = |g: &mut Gfx, cx: f32, cy: f32, t: &str, bg: u32, fg: u32| {
            g.circle(cx, cy, 15.0, bg);
            g.text(F::Bold, size::CAPTION, t, cx, cy + 6.0, fg, Align::Center);
        };
        badge(g, deny_x + half / 2.0 - 52.0, b_y + b_h / 2.0, "X", color::WHITE, color::BG);
        g.text(F::Bold, size::CAPTION, "Deny", deny_x + half / 2.0 + 14.0, b_y + b_h / 2.0 + 9.0, color::WHITE, Align::Center);
        badge(g, allow_x + half / 2.0 - 56.0, b_y + b_h / 2.0, "A", color::WHITE, color::BLUE);
        g.text(F::Bold, size::CAPTION, "Allow", allow_x + half / 2.0 + 12.0, b_y + b_h / 2.0 + 9.0, color::WHITE, Align::Center);
        wd::hints(g, &[], &[("B", "Ask on the laptop")]);
    }
}

fn parse(v: serde_json::Value) -> Status {
    let lim = &v["usage"]["rate_limits"];
    let win = |w: &str| lim[w]["used_percentage"].as_f64().map(|p| (p as f32, lim[w]["resets_at"].as_i64().unwrap_or(0)));
    Status {
        reachable: true,
        host: v["host"].as_str().unwrap_or("").to_string(),
        five: win("five_hour"),
        week: win("seven_day"),
        model: v["usage"]["model"].as_str().unwrap_or("").to_string(),
        usage_at: v["usage_at"].as_i64().unwrap_or(0),
        skew: v["now"].as_i64().map(|n| n - unix_now()).unwrap_or(0),
        pending: v["pending"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|p| Ask {
                        id: p["id"].as_u64().unwrap_or(0),
                        tool: p["tool"].as_str().unwrap_or("?").to_string(),
                        detail: p["detail"].as_str().unwrap_or("").to_string(),
                        project: p["project"].as_str().unwrap_or("").to_string(),
                        asked: p["asked"].as_i64().unwrap_or(0),
                    })
                    .collect()
            })
            .unwrap_or_default(),
            ..Default::default()
    }
}

/// Look for the bridge on this network (the Brick's /24): every address with port 8787 open
/// is asked for /status with the key; the first that answers is the laptop.
fn find_bridge(key: &str) -> Option<String> {
    use std::net::{SocketAddr, TcpStream, UdpSocket};
    // our own address, without sending anything
    let me = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("1.1.1.1:80").map(|_| s)).and_then(|s| s.local_addr()).ok()?;
    let std::net::IpAddr::V4(v4) = me.ip() else { return None };
    let [a, b, c, _] = v4.octets();
    let open: Vec<String> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..16u32)
            .map(|t| {
                sc.spawn(move || {
                    (1..=254u32)
                        .filter(|i| i % 16 == t)
                        .filter_map(|i| {
                            let ip = format!("{a}.{b}.{c}.{i}");
                            let sa: SocketAddr = format!("{ip}:8787").parse().ok()?;
                            TcpStream::connect_timeout(&sa, Duration::from_millis(150)).ok().map(|_| format!("http://{ip}:8787"))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    open.into_iter().find(|u| ureq::get(&format!("{u}/status")).set("X-Key", key).timeout(Duration::from_secs(3)).call().is_ok())
}
