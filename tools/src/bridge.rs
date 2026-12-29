//! saranpod-bridge: runs on the PC that runs Claude Code, so SaranPod (on the Brick) can
//! show Claude's plan usage and answer Claude Code's yes/no permission prompts.
//!
//!   saranpod-bridge serve        the HTTP bridge (run it as a user service)
//!   saranpod-bridge hook         Claude Code `PermissionRequest` hook
//!   saranpod-bridge statusline   Claude Code status line (passes plan usage to the bridge)
//!   saranpod-bridge key          print the shared key to put in the Brick's apps.cfg
//!
//! Safety: the hook never allows anything by itself. If the bridge isn't running, the Brick
//! isn't listening, or nobody answers in time, it prints nothing and Claude Code shows its
//! normal prompt. Requests from other machines must carry the shared key.
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PORT: u16 = 8787;
const LOCAL: &str = "http://127.0.0.1:8787";
/// How long the hook waits for an answer from the Brick before falling back to the prompt.
const WAIT: Duration = Duration::from_secs(90);

fn key_path() -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    std::path::Path::new(&home).join(".config/saranpod/bridge.key")
}

/// The shared key (made on first use, readable only by you).
fn key() -> String {
    let p = key_path();
    if let Ok(k) = std::fs::read_to_string(&p) {
        if k.trim().len() >= 32 {
            return k.trim().to_string();
        }
    }
    let mut b = [0u8; 24];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).expect("random");
    let k: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    std::fs::write(&p, &k).expect("write key");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    k
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

struct Req {
    tool: String,
    detail: String,
    project: String,
    asked: u64,
    last_poll: Instant,
    decision: Option<bool>,
    /// session + tool + input, to recognise the same call when it runs
    sig: String,
    /// shown on the Brick from this moment (auto mode: only once Claude Code really asks you)
    show_at: Instant,
    session: String,
}

/// Identifies one tool call across hooks (PermissionRequest, PostToolUse).
fn sig(v: &Value) -> String {
    format!("{}|{}|{}", v["session_id"].as_str().unwrap_or(""), v["tool_name"].as_str().unwrap_or(""), v["tool_input"])
}

#[derive(Default)]
struct State {
    next: u64,
    reqs: HashMap<u64, Req>,
    usage: Value,
    usage_at: u64,
    brick_seen: Option<Instant>,
    brick_approves: bool,
    /// messages typed on the Brick (time, text), shown until the session echoes them
    sent: Vec<(u64, String)>,
}

/// One-line description of what Claude wants to do.
fn describe(tool: &str, input: &Value) -> String {
    let s = |k: &str| input.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let d = match tool {
        "Bash" => {
            let c = s("command");
            let d = s("description");
            if d.is_empty() { c } else { format!("{d}\n{c}") }
        }
        "Edit" | "Write" | "Read" | "MultiEdit" | "NotebookEdit" => s("file_path"),
        "WebFetch" => s("url"),
        "WebSearch" => s("query"),
        _ => serde_json::to_string(input).unwrap_or_default(),
    };
    d.chars().take(600).collect()
}

fn serve() {
    let k = key();
    let st = Arc::new(Mutex::new(State::default()));
    let server = tiny_http::Server::http(("0.0.0.0", PORT)).expect("port 8787 in use?");
    eprintln!("saranpod-bridge on :{PORT}");
    let reply = |r: tiny_http::Request, code: u16, v: Value| {
        let h = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
        let _ = r.respond(tiny_http::Response::from_string(v.to_string()).with_status_code(code).with_header(h));
    };
    for mut r in server.incoming_requests() {
        let local = r.remote_addr().map(|a| a.ip().is_loopback()).unwrap_or(false);
        let keyed = r.headers().iter().any(|h| h.field.equiv("X-Key") && h.value.as_str() == k);
        let url = r.url().to_string();
        let (path, query) = url.split_once('?').unwrap_or((&url, ""));
        let q = |name: &str| query.split('&').find_map(|kv| kv.strip_prefix(&format!("{name}="))).unwrap_or("").to_string();
        let mut body = String::new();
        let _ = r.as_reader().take(1 << 20).read_to_string(&mut body);
        let mut s = st.lock().unwrap();
        // forget requests whose hook has gone (answered in the terminal, or timed out)
        s.reqs.retain(|_, q| q.last_poll.elapsed() < Duration::from_secs(4));
        match (r.method().as_str(), path) {
            // ---- from Claude Code on this PC (localhost only)
            ("POST", "/usage") if local => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    if v.get("rate_limits").is_some() {
                        s.usage = json!({ "rate_limits": v["rate_limits"], "model": v["model"]["display_name"] });
                        s.usage_at = now();
                    }
                }
                drop(s);
                reply(r, 200, json!({}));
            }
            ("POST", "/hook/request") if local => {
                let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                let wait = s.brick_approves && s.brick_seen.map(|t| t.elapsed() < Duration::from_secs(8)).unwrap_or(false);
                if !wait {
                    drop(s);
                    reply(r, 200, json!({ "wait": false }));
                    continue;
                }
                s.next += 1;
                let id = s.next;
                let tool = v["tool_name"].as_str().unwrap_or("?").to_string();
                let cwd = v["cwd"].as_str().unwrap_or("");
                let project = cwd.rsplit('/').next().unwrap_or(cwd).to_string();
                let detail = describe(&tool, &v["tool_input"]);
                s.reqs.insert(id, Req { tool, detail, project, asked: now(), last_poll: Instant::now(), decision: None, sig: sig(&v), show_at: Instant::now() + if v["permission_mode"] == "auto" { Duration::from_secs(24 * 3600) } else { Duration::from_millis(1500) }, session: v["session_id"].as_str().unwrap_or("").to_string() });
                drop(s);
                reply(r, 200, json!({ "wait": true, "id": id }));
            }
            ("POST", "/hook/notify") if local => {
                // Claude Code is showing a permission prompt: that session's question is real, show it now
                let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                let kind = v["notification_type"].as_str().unwrap_or("");
                let msg = v["message"].as_str().unwrap_or("").to_lowercase();
                if kind == "permission_prompt" || msg.contains("permission") {
                    let sess = v["session_id"].as_str().unwrap_or("").to_string();
                    for q in s.reqs.values_mut().filter(|q| q.session == sess) {
                        q.show_at = q.show_at.min(Instant::now());
                    }
                }
                drop(s);
                reply(r, 200, json!({ "ok": true }));
            }
            ("POST", "/hook/done") if local => {
                // the tool ran, so its question was answered somewhere else: take it off the Brick
                let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                let sg = sig(&v);
                s.reqs.retain(|_, q| q.sig != sg);
                drop(s);
                reply(r, 200, json!({ "ok": true }));
            }
            ("GET", "/hook/decision") if local => {
                let id: u64 = q("id").parse().unwrap_or(0);
                let d = match s.reqs.get_mut(&id) {
                    Some(req) => {
                        req.last_poll = Instant::now();
                        match req.decision {
                            Some(true) => "allow",
                            Some(false) => "deny",
                            None => "pending",
                        }
                    }
                    None => "gone",
                };
                if d != "pending" {
                    s.reqs.remove(&id);
                }
                drop(s);
                reply(r, 200, json!({ "decision": d }));
            }
            // ---- from the Brick (needs the key)
            ("GET", "/status") if keyed => {
                s.brick_seen = Some(Instant::now());
                s.brick_approves = q("approvals") == "1";
                let mut pending: Vec<Value> = s
                    .reqs
                    .iter()
                    // a short grace: questions answered at once (auto-approve, the laptop) never show
                    .filter(|(_, q)| q.decision.is_none() && Instant::now() >= q.show_at)
                    .map(|(id, q)| json!({ "id": id, "tool": q.tool, "detail": q.detail, "project": q.project, "asked": q.asked }))
                    .collect();
                pending.sort_by_key(|v| v["id"].as_u64());
                let host = std::fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_string();
                let v = json!({ "host": host, "now": now(), "usage": s.usage, "usage_at": s.usage_at, "pending": pending });
                drop(s);
                reply(r, 200, v);
            }
            // ---- chat: the Brick reads the live Claude Code session and writes into it
            ("GET", "/feed") if keyed => {
                let sent = s.sent.clone();
                drop(s);
                let mut v = feed();
                // what was typed on the Brick reaches the session as a notification, not as a
                // message of yours: put it in the conversation by time
                if let Some(list) = v["messages"].as_array_mut() {
                    for (t, x) in sent {
                        list.push(json!({ "who": "you", "text": x, "t": t }));
                    }
                    list.sort_by_key(|m| m["t"].as_u64().unwrap_or(0));
                }
                reply(r, 200, v);
            }
            ("GET", "/picture") if keyed => {
                drop(s);
                match picture(&q("id")) {
                    Some(b) => {
                        let _ = r.respond(tiny_http::Response::from_data(b));
                    }
                    None => reply(r, 404, json!({ "error": "no such picture" })),
                }
            }
            ("POST", "/chat") if keyed => {
                let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                let text = v["text"].as_str().unwrap_or("").replace(['\n', '\r'], " ");
                let ok = !text.trim().is_empty();
                if ok {
                    use std::io::Write;
                    let line = format!("{}\n", text.trim());
                    let _ = std::fs::OpenOptions::new().create(true).append(true).open(inbox_path()).and_then(|mut f| f.write_all(line.as_bytes()));
                    s.sent.push((now(), text.trim().to_string()));
                    let n = s.sent.len();
                    if n > 20 {
                        s.sent.drain(..n - 20);
                    }
                }
                drop(s);
                reply(r, if ok { 200 } else { 400 }, json!({ "ok": ok }));
            }
            ("POST", "/answer") if keyed => {
                let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                let id = v["id"].as_u64().unwrap_or(0);
                let ok = match s.reqs.get_mut(&id) {
                    Some(req) => {
                        req.decision = v["allow"].as_bool();
                        true
                    }
                    None => false,
                };
                drop(s);
                reply(r, if ok { 200 } else { 404 }, json!({ "ok": ok }));
            }
            _ => {
                drop(s);
                reply(r, 403, json!({ "error": "forbidden" }));
            }
        }
    }
}

fn inbox_path() -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    std::path::Path::new(&home).join(".config/saranpod/inbox.txt")
}

/// The newest Claude Code session's conversation: what you said and Claude's replies (no
/// tool calls), the last 40, and whether Claude is still working.
fn feed() -> Value {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let dir = std::path::Path::new(&home).join(".claude/projects");
    let mut newest: Option<(SystemTime, std::path::PathBuf)> = None;
    for d in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
            let p = f.path();
            if p.extension().map(|e| e == "jsonl").unwrap_or(false) {
                if let Ok(t) = f.metadata().and_then(|m| m.modified()) {
                    if newest.as_ref().map(|(n, _)| t > *n).unwrap_or(true) {
                        newest = Some((t, p));
                    }
                }
            }
        }
    }
    let Some((at, path)) = newest else { return json!({ "messages": [], "working": false }) };
    let quiet = at.elapsed().map(|d| d.as_secs()).unwrap_or(0);
    // asked for about once a second: read again only when something was written
    let mut read = READ.lock().unwrap();
    if read.as_ref().map(|(t, p, _, _)| *t != at || *p != path).unwrap_or(true) {
        let (msgs, working) = conversation(&path);
        *read = Some((at, path, msgs, working));
    }
    let (_, _, msgs, working) = read.as_ref().unwrap();
    json!({ "messages": msgs, "working": *working && quiet < 300, "quiet": quiet })
}

type Heard = (SystemTime, std::path::PathBuf, Vec<Value>, bool);
static READ: Mutex<Option<Heard>> = Mutex::new(None);

/// The pictures Claude sent in the conversation, by the name the Brick asks for them with.
/// Nothing else on this computer can be asked for.
static PICTURES: Mutex<std::collections::BTreeMap<String, std::path::PathBuf>> = Mutex::new(std::collections::BTreeMap::new());

/// One sent file as a chat line, when it is a picture that is still there.
fn picture_line(file: &str, caption: &str, t: u64) -> Option<Value> {
    let path = std::path::PathBuf::from(file);
    let ext = path.extension()?.to_str()?.to_lowercase();
    if !["png", "jpg", "jpeg", "webp"].contains(&ext.as_str()) {
        return None;
    }
    let (w, h) = image::image_dimensions(&path).ok()?;
    use sha2::Digest;
    let id: String = sha2::Sha256::digest(file.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
    PICTURES.lock().unwrap().insert(id.clone(), path);
    Some(json!({ "who": "picture", "text": caption, "img": id, "w": w, "h": h, "t": t }))
}

/// A sent picture, small enough for the Brick's screen.
fn picture(id: &str) -> Option<Vec<u8>> {
    let path = PICTURES.lock().unwrap().get(id)?.clone();
    let img = image::open(path).ok()?;
    let img = if img.width() > 640 || img.height() > 640 { img.thumbnail(640, 640) } else { img };
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img.to_rgb8()).write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
    Some(out.into_inner())
}

/// The last lines of a conversation file, and whether Claude is busy on a reply.
fn conversation(path: &std::path::Path) -> (Vec<Value>, bool) {
    // only the tail: transcripts grow to many megabytes
    let data = std::fs::read(path).unwrap_or_default();
    let tail = &data[data.len().saturating_sub(12_000_000)..];
    let text = String::from_utf8_lossy(tail);
    let mut msgs: Vec<Value> = Vec::new();
    let mut working = false;
    for line in text.lines().skip(1) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let kind = v["type"].as_str().unwrap_or("");
        if kind != "user" && kind != "assistant" {
            continue;
        }
        let c = &v["message"]["content"];
        let mut said = String::new();
        let mut tools = false;
        let t = iso_secs(v["timestamp"].as_str().unwrap_or(""));
        if let Some(t) = c.as_str() {
            said = t.to_string();
        } else if let Some(items) = c.as_array() {
            for it in items {
                match it["type"].as_str() {
                    Some("text") => said += it["text"].as_str().unwrap_or(""),
                    Some("tool_use") => {
                        tools = true;
                        // each step Claude takes, as one short line
                        let name = it["name"].as_str().unwrap_or("Tool");
                        let inp = &it["input"];
                        let what = ["description", "file_path", "query", "url", "prompt", "command"].iter().find_map(|k| inp[*k].as_str()).unwrap_or("");
                        let name = name.rsplit("__").next().unwrap_or(name);
                        if name == "SendUserFile" {
                            let caption = inp["caption"].as_str().unwrap_or("");
                            let files = inp["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str());
                            msgs.extend(files.enumerate().filter_map(|(i, f)| picture_line(f, if i == 0 { caption } else { "" }, t)));
                            continue;
                        }
                        let line: String = what.lines().next().unwrap_or("").chars().take(90).collect();
                        let step = if line.is_empty() { name.to_string() } else { format!("{name} · {line}") };
                        msgs.push(json!({ "who": "step", "text": step, "t": t }));
                    }
                    Some("tool_result") => tools = true,
                    _ => {}
                }
            }
        }
        if kind == "assistant" {
            working = tools || said.is_empty();
        }
        let said = said.trim();
        if said.is_empty() || said.starts_with('<') || said.starts_with("This session is being continued") {
            continue;
        }
        if kind == "assistant" {
            working = false;
        }
        let who = if kind == "assistant" { "claude" } else { "you" };
        msgs.push(json!({ "who": who, "text": said.chars().take(4000).collect::<String>(), "t": t }));
    }
    let n = msgs.len();
    let msgs: Vec<Value> = msgs.into_iter().skip(n.saturating_sub(60)).collect();
    (msgs, working)
}

/// "2026-12-28T01:09:12.345Z" → unix seconds (UTC).
fn iso_secs(t: &str) -> u64 {
    let n = |a: usize, b: usize| t.get(a..b).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    let (y, m, d) = (n(0, 4), n(5, 7), n(8, 10));
    // days from civil (Howard Hinnant)
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    (days * 86400 + n(11, 13) * 3600 + n(14, 16) * 60 + n(17, 19)).max(0) as u64
}

fn agent(timeout_ms: u64) -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_millis(timeout_ms)).timeout(Duration::from_millis(timeout_ms * 4)).build()
}

/// PermissionRequest hook. Prints a decision only when the Brick answered; otherwise
/// prints nothing (Claude Code then shows its normal prompt).
fn hook() {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let a = agent(300);
    let Ok(r) = a.post(&format!("{LOCAL}/hook/request")).set("Content-Type", "application/json").send_string(&input) else { return };
    let Ok(v) = r.into_json::<Value>() else { return };
    if !v["wait"].as_bool().unwrap_or(false) {
        return;
    }
    let id = v["id"].as_u64().unwrap_or(0);
    let start = Instant::now();
    while start.elapsed() < WAIT {
        std::thread::sleep(Duration::from_millis(400));
        let d = a.get(&format!("{LOCAL}/hook/decision?id={id}")).call().ok().and_then(|r| r.into_json::<Value>().ok());
        let Some(d) = d else { return };
        let decision = match d["decision"].as_str() {
            Some("allow") => json!({ "behavior": "allow" }),
            Some("deny") => json!({ "behavior": "deny", "message": "Denied from SaranPod on the Brick", "interrupt": false }),
            Some("pending") => continue,
            _ => return,
        };
        println!("{}", json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": decision } }));
        return;
    }
}

/// Status line: hand the plan usage to the bridge, print a short line.
fn statusline() {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let _ = agent(150).post(&format!("{LOCAL}/usage")).set("Content-Type", "application/json").send_string(&input);
    let v: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let model = v["model"]["display_name"].as_str().unwrap_or("Claude");
    let pct = |w: &str| v["rate_limits"][w]["used_percentage"].as_f64();
    let mut line = model.to_string();
    if let Some(p) = pct("five_hour") {
        line += &format!(" · 5h {p:.0}%");
    }
    if let Some(p) = pct("seven_day") {
        line += &format!(" · week {p:.0}%");
    }
    println!("{line}");
}

/// PostToolUse hook: tells the bridge this call is running/ran. Never prints anything.
fn done() {
    forward("done");
}

/// Notification hook: forwards Claude Code's notifications (permission prompts). Prints nothing.
fn notify() {
    forward("notify");
}

fn forward(what: &str) {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let _ = agent(300).post(&format!("{LOCAL}/hook/{what}")).set("Content-Type", "application/json").send_string(&input);
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("serve") => serve(),
        Some("hook") => hook(),
        Some("done") => done(),
        Some("notify") => notify(),
        Some("statusline") => statusline(),
        Some("key") => println!("{}", key()),
        _ => eprintln!("usage: saranpod-bridge serve | hook | done | notify | statusline | key"),
    }
}
