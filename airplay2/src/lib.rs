//! AirPlay 2 sending, the simple way: the Brick asks a TV (or any AirPlay 2 receiver) to play
//! a URL, and the TV fetches the song or the video itself. What it takes:
//!
//! - pairing once: the TV shows a 4-digit code; SRP-6a (3072-bit, SHA-512) proves we know it,
//!   then both sides swap long-term Ed25519 keys (HomeKit pairing, TLV8 messages)
//! - each session: pair-verify (X25519 + Ed25519), after which everything on the connection
//!   is ChaCha20-Poly1305 encrypted in 1024-byte frames
//! - SETUP (bplist), an event channel the TV talks back on, RECORD, then POST /play with the
//!   address; /rate pauses and resumes, /scrub seeks, /playback-info says where it is
//!
//! Pure Rust, no Apple code. Keys stay on the Brick (settings, mode 600).
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::ChaCha20Poly1305;
use ed25519_dalek::{Signer, Verifier};
use num_bigint::BigUint;
use sha2::{Digest, Sha512};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::time::Duration;

const N_HEX: &str = "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7EDEE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF0598DA48361C55D39A69163FA8FD24CF5F83655D23DCA3AD961C62F356208552BB9ED529077096966D670C354E4ABC9804F1746C08CA18217C32905E462E36CE3BE39E772C180E86039B2783A2EC07A28FB5C55DF06F4C52C9DE2BCBF6955817183995497CEA956AE515D2261898FA051015728E5A8AAAC42DAD33170D04507A33A85521ABDF1CBA64ECFB850458DBEF0A8AEA71575D060C7DB3970F85A6E1E4C7ABF5AE8CDB0933D71E8C94E04A25619DCEE3D2261AD2EE6BF12FFA06D98A0864D87602733EC86A64521F2B18177B200CBBE117577A615D6C770988C0BAD946E208E24FA074E5AB3143DB5BFCE0FD108E4B82D120A93AD2CAFFFFFFFFFFFFFFFF";
const UA: &str = "AirPlay/550.10";

pub type Res<T> = Result<T, String>;

fn rand(n: usize) -> Vec<u8> {
    let mut v = vec![0u8; n];
    getrandom::getrandom(&mut v).expect("random");
    v
}

fn hkdf(salt: &str, info: &str, secret: &[u8]) -> [u8; 32] {
    let h = hkdf::Hkdf::<Sha512>::new(Some(salt.as_bytes()), secret);
    let mut out = [0u8; 32];
    h.expand(info.as_bytes(), &mut out).expect("hkdf");
    out
}

/// ChaCha20-Poly1305 with an 8-byte nonce (4 zero bytes in front).
fn seal(key: &[u8; 32], nonce8: &[u8], data: &[u8], aad: &[u8]) -> Vec<u8> {
    let mut n = [0u8; 12];
    n[12 - nonce8.len()..].copy_from_slice(nonce8);
    ChaCha20Poly1305::new(key.into()).encrypt(&n.into(), Payload { msg: data, aad }).expect("seal")
}

fn open(key: &[u8; 32], nonce8: &[u8], data: &[u8], aad: &[u8]) -> Res<Vec<u8>> {
    let mut n = [0u8; 12];
    n[12 - nonce8.len()..].copy_from_slice(nonce8);
    ChaCha20Poly1305::new(key.into()).decrypt(&n.into(), Payload { msg: data, aad }).map_err(|_| "decrypt failed".to_string())
}

// ---------------------------------------------------------------- TLV8

mod tlv {
    pub const METHOD: u8 = 0;
    pub const IDENTIFIER: u8 = 1;
    pub const SALT: u8 = 2;
    pub const PUBLIC_KEY: u8 = 3;
    pub const PROOF: u8 = 4;
    pub const ENCRYPTED: u8 = 5;
    pub const SEQ: u8 = 6;
    pub const ERROR: u8 = 7;
    pub const SIGNATURE: u8 = 10;

    pub fn write(items: &[(u8, &[u8])]) -> Vec<u8> {
        let mut out = vec![];
        for (t, v) in items {
            if v.is_empty() {
                out.extend_from_slice(&[*t, 0]);
            }
            for c in v.chunks(255) {
                out.push(*t);
                out.push(c.len() as u8);
                out.extend_from_slice(c);
            }
        }
        out
    }

    /// Values by type (fragments of one value joined).
    pub fn read(mut d: &[u8]) -> std::collections::HashMap<u8, Vec<u8>> {
        let mut m: std::collections::HashMap<u8, Vec<u8>> = Default::default();
        let mut last: Option<u8> = None;
        while d.len() >= 2 {
            let (t, n) = (d[0], d[1] as usize);
            if d.len() < 2 + n {
                break;
            }
            let v = &d[2..2 + n];
            if last == Some(t) {
                m.get_mut(&t).unwrap().extend_from_slice(v);
            } else {
                m.insert(t, v.to_vec());
            }
            last = Some(t);
            d = &d[2 + n..];
        }
        m
    }
}

// ---------------------------------------------------------------- the connection

pub struct Resp {
    pub code: u32,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn plist(&self) -> Option<plist::Value> {
        plist::Value::from_reader(std::io::Cursor::new(&self.body)).ok()
    }
}

struct Crypt {
    out: [u8; 32],
    inp: [u8; 32],
    oc: u64,
    ic: u64,
    raw: Vec<u8>, // encrypted bytes not yet a whole frame
}

/// An HTTP/RTSP connection to the receiver, encrypted once verified.
pub struct Conn {
    tcp: TcpStream,
    crypt: Option<Crypt>,
    plain: Vec<u8>,
    cseq: u32,
    pub dacp: String,
    pub active_remote: String,
    pub session_id: u32,
}

impl Conn {
    pub fn open(addr: SocketAddr) -> Res<Conn> {
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| format!("connect: {e}"))?;
        tcp.set_read_timeout(Some(Duration::from_secs(10))).ok();
        tcp.set_nodelay(true).ok();
        let r = rand(16);
        Ok(Conn {
            tcp,
            crypt: None,
            plain: vec![],
            cseq: 0,
            dacp: r[..8].iter().map(|b| format!("{b:02X}")).collect(),
            active_remote: u32::from_le_bytes([r[8], r[9], r[10], r[11]]).to_string(),
            session_id: u32::from_le_bytes([r[12], r[13], r[14], r[15]]),
        })
    }

    pub fn local_ip(&self) -> String {
        self.tcp.local_addr().map(|a| a.ip().to_string()).unwrap_or_default()
    }

    fn enable(&mut self, out: [u8; 32], inp: [u8; 32]) {
        self.crypt = Some(Crypt { out, inp, oc: 0, ic: 0, raw: vec![] });
    }

    fn send_raw(&mut self, data: &[u8]) -> Res<()> {
        let bytes = match self.crypt.as_mut() {
            None => data.to_vec(),
            Some(c) => {
                let mut out = vec![];
                for frame in data.chunks(1024) {
                    let len = (frame.len() as u16).to_le_bytes();
                    let ct = seal(&c.out, &c.oc.to_le_bytes(), frame, &len);
                    c.oc += 1;
                    out.extend_from_slice(&len);
                    out.extend_from_slice(&ct);
                }
                out
            }
        };
        self.tcp.write_all(&bytes).map_err(|e| format!("send: {e}"))
    }

    /// More plaintext from the wire.
    fn fill(&mut self) -> Res<()> {
        let mut buf = [0u8; 4096];
        let n = self.tcp.read(&mut buf).map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            return Err("closed".into());
        }
        match self.crypt.as_mut() {
            None => self.plain.extend_from_slice(&buf[..n]),
            Some(c) => {
                c.raw.extend_from_slice(&buf[..n]);
                while c.raw.len() >= 2 {
                    let len = u16::from_le_bytes([c.raw[0], c.raw[1]]) as usize;
                    if c.raw.len() < 2 + len + 16 {
                        break;
                    }
                    let aad = [c.raw[0], c.raw[1]];
                    let pt = open(&c.inp, &c.ic.to_le_bytes(), &c.raw[2..2 + len + 16], &aad)?;
                    c.ic += 1;
                    self.plain.extend_from_slice(&pt);
                    c.raw.drain(..2 + len + 16);
                }
            }
        }
        Ok(())
    }

    fn read_resp(&mut self) -> Res<Resp> {
        let end = loop {
            if let Some(i) = self.plain.windows(4).position(|w| w == b"\r\n\r\n") {
                break i;
            }
            self.fill()?;
        };
        let head = String::from_utf8_lossy(&self.plain[..end]).to_string();
        self.plain.drain(..end + 4);
        let mut lines = head.lines();
        let code = lines.next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse().ok()).unwrap_or(0);
        let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))).collect();
        let len: usize = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
        while self.plain.len() < len {
            self.fill()?;
        }
        let body: Vec<u8> = self.plain.drain(..len).collect();
        Ok(Resp { code, headers, body })
    }

    /// One request, one answer.
    pub fn req(&mut self, method: &str, uri: &str, proto: &str, ctype: Option<&str>, extra: &[(&str, String)], body: &[u8]) -> Res<Resp> {
        let mut h = format!("{method} {uri} {proto}\r\nCSeq: {}\r\nUser-Agent: {UA}\r\nDACP-ID: {}\r\nActive-Remote: {}\r\nClient-Instance: {}\r\n", self.cseq, self.dacp, self.active_remote, self.dacp);
        self.cseq += 1;
        for (k, v) in extra {
            h.push_str(&format!("{k}: {v}\r\n"));
        }
        if let Some(c) = ctype {
            h.push_str(&format!("Content-Type: {c}\r\n"));
        }
        h.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
        let mut all = h.into_bytes();
        all.extend_from_slice(body);
        self.send_raw(&all)?;
        self.read_resp()
    }

    fn pair_post(&mut self, path: &str, body: &[u8]) -> Res<std::collections::HashMap<u8, Vec<u8>>> {
        let r = self.req("POST", path, "HTTP/1.1", Some("application/octet-stream"), &[("X-Apple-HKP", "3".into()), ("Connection", "keep-alive".into())], body)?;
        if r.code != 200 {
            return Err(format!("{path}: {}", r.code));
        }
        let t = tlv::read(&r.body);
        if let Some(e) = t.get(&tlv::ERROR) {
            return Err(format!("{path}: error {}", e.first().copied().unwrap_or(0)));
        }
        Ok(t)
    }

    /// An RTSP exchange with a bplist body (or none).
    pub fn rtsp(&mut self, method: &str, uri: Option<&str>, body: Option<&plist::Value>) -> Res<Resp> {
        let u = uri.map(String::from).unwrap_or_else(|| format!("rtsp://{}/{}", self.local_ip(), self.session_id));
        let mut b = vec![];
        if let Some(v) = body {
            plist::to_writer_binary(&mut b, v).map_err(|e| e.to_string())?;
        }
        self.req(method, &u, "RTSP/1.0", body.map(|_| "application/x-apple-binary-plist"), &[], &b)
    }
}

// ---------------------------------------------------------------- pairing

/// What pairing leaves us: the TV's id and key, ours.
#[derive(Clone, Debug)]
pub struct Keys {
    pub atv_id: Vec<u8>,
    pub atv_ltpk: [u8; 32],
    pub our_id: Vec<u8>,
    pub our_seed: [u8; 32], // Ed25519 secret
}

fn hx(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhx(s: &str) -> Vec<u8> {
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()).collect()
}

impl Keys {
    pub fn to_text(&self) -> String {
        format!("atv_id={}\natv_ltpk={}\nour_id={}\nour_seed={}\n", hx(&self.atv_id), hx(&self.atv_ltpk), hx(&self.our_id), hx(&self.our_seed))
    }
    pub fn from_text(t: &str) -> Option<Keys> {
        let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(unhx);
        Some(Keys { atv_id: get("atv_id")?, atv_ltpk: get("atv_ltpk")?.try_into().ok()?, our_id: get("our_id")?, our_seed: get("our_seed")?.try_into().ok()? })
    }
}

fn h(parts: &[&[u8]]) -> Vec<u8> {
    let mut d = Sha512::new();
    for p in parts {
        d.update(p);
    }
    d.finalize().to_vec()
}

/// Ask the TV to show its code. Returns what step two needs.
pub fn pair_start(c: &mut Conn) -> Res<(Vec<u8>, Vec<u8>)> {
    c.req("POST", "/pair-pin-start", "HTTP/1.1", Some("application/octet-stream"), &[("X-Apple-HKP", "3".into())], &[])?;
    let t = c.pair_post("/pair-setup", &tlv::write(&[(tlv::METHOD, &[0]), (tlv::SEQ, &[1])]))?;
    let salt = t.get(&tlv::SALT).cloned().ok_or("no salt")?;
    let pk = t.get(&tlv::PUBLIC_KEY).cloned().ok_or("no key")?;
    Ok((salt, pk))
}

/// Finish pairing with the code the TV shows.
pub fn pair_finish(c: &mut Conn, salt: &[u8], b_pub: &[u8], pin: &str) -> Res<Keys> {
    let n = BigUint::parse_bytes(N_HEX.as_bytes(), 16).ok_or("prime")?;
    let g = BigUint::from(5u32);
    let nb = n.to_bytes_be();
    let pad = |v: &BigUint| {
        let b = v.to_bytes_be();
        let mut p = vec![0u8; nb.len().saturating_sub(b.len())];
        p.extend_from_slice(&b);
        p
    };
    let user = b"Pair-Setup";
    let seed: [u8; 32] = rand(32).try_into().unwrap();
    let a = BigUint::from_bytes_be(&seed);
    let a_pub = g.modpow(&a, &n);
    let b = BigUint::from_bytes_be(b_pub);
    let k = BigUint::from_bytes_be(&h(&[&nb, &pad(&g)]));
    let x = BigUint::from_bytes_be(&h(&[salt, &h(&[user, b":", pin.as_bytes()])]));
    let u = BigUint::from_bytes_be(&h(&[&pad(&a_pub), &pad(&b)]));
    let v = g.modpow(&x, &n);
    let kv = (&k * &v) % &n;
    let base = ((&b + &n) - kv) % &n;
    let s = base.modpow(&(&a + &u * &x), &n);
    let key = h(&[&s.to_bytes_be()]); // K = H(S)
    let hn = h(&[&nb]);
    let hg = h(&[&g.to_bytes_be()]);
    let xor: Vec<u8> = hn.iter().zip(hg.iter()).map(|(p, q)| p ^ q).collect();
    let xor_int = BigUint::from_bytes_be(&xor).to_bytes_be();
    let m1 = h(&[&xor_int, &h(&[user]), salt, &a_pub.to_bytes_be(), &b.to_bytes_be(), &key]);
    let t = c.pair_post("/pair-setup", &tlv::write(&[(tlv::SEQ, &[3]), (tlv::PUBLIC_KEY, &a_pub.to_bytes_be()), (tlv::PROOF, &m1)]))?;
    let m2 = t.get(&tlv::PROOF).ok_or("wrong code")?;
    if *m2 != h(&[&a_pub.to_bytes_be(), &m1, &key]) {
        return Err("wrong code".into());
    }
    // our long-term key, signed over what the code proved
    let sk = ed25519_dalek::SigningKey::from_bytes(&rand(32).try_into().unwrap());
    let our_pk = sk.verifying_key().to_bytes();
    let our_id = format!("{:08X}-SARAN-{}", u32::from_le_bytes(rand(4).try_into().unwrap()), hx(&rand(4))).into_bytes();
    let dev_x = hkdf("Pair-Setup-Controller-Sign-Salt", "Pair-Setup-Controller-Sign-Info", &key);
    let sess = hkdf("Pair-Setup-Encrypt-Salt", "Pair-Setup-Encrypt-Info", &key);
    let mut info = dev_x.to_vec();
    info.extend_from_slice(&our_id);
    info.extend_from_slice(&our_pk);
    let sig = sk.sign(&info).to_bytes();
    let inner = tlv::write(&[(tlv::IDENTIFIER, &our_id), (tlv::PUBLIC_KEY, &our_pk), (tlv::SIGNATURE, &sig)]);
    let enc = seal(&sess, b"PS-Msg05", &inner, &[]);
    let t = c.pair_post("/pair-setup", &tlv::write(&[(tlv::SEQ, &[5]), (tlv::ENCRYPTED, &enc)]))?;
    let back = open(&sess, b"PS-Msg06", t.get(&tlv::ENCRYPTED).ok_or("no answer")?, &[])?;
    let bt = tlv::read(&back);
    let atv_id = bt.get(&tlv::IDENTIFIER).cloned().ok_or("no id")?;
    let atv_ltpk: [u8; 32] = bt.get(&tlv::PUBLIC_KEY).cloned().ok_or("no key")?.try_into().map_err(|_| "key size")?;
    Ok(Keys { atv_id, atv_ltpk, our_id, our_seed: sk.to_bytes() })
}

/// Prove who we are on a fresh connection; from here on it is encrypted.
/// Returns the shared secret (other channels derive their keys from it).
pub fn verify(c: &mut Conn, k: &Keys) -> Res<Vec<u8>> {
    let es = x25519_dalek::StaticSecret::from(<[u8; 32]>::try_from(rand(32)).unwrap());
    let ep = x25519_dalek::PublicKey::from(&es).to_bytes();
    let t = c.pair_post("/pair-verify", &tlv::write(&[(tlv::SEQ, &[1]), (tlv::PUBLIC_KEY, &ep)]))?;
    let their: [u8; 32] = t.get(&tlv::PUBLIC_KEY).cloned().ok_or("no key")?.try_into().map_err(|_| "key size")?;
    let shared = es.diffie_hellman(&x25519_dalek::PublicKey::from(their)).to_bytes();
    let key = hkdf("Pair-Verify-Encrypt-Salt", "Pair-Verify-Encrypt-Info", &shared);
    let inner = tlv::read(&open(&key, b"PV-Msg02", t.get(&tlv::ENCRYPTED).ok_or("no data")?, &[])?);
    let id = inner.get(&tlv::IDENTIFIER).cloned().unwrap_or_default();
    let sig = inner.get(&tlv::SIGNATURE).cloned().unwrap_or_default();
    if id != k.atv_id {
        return Err("not the paired TV".into());
    }
    let mut info = their.to_vec();
    info.extend_from_slice(&id);
    info.extend_from_slice(&ep);
    let vk = ed25519_dalek::VerifyingKey::from_bytes(&k.atv_ltpk).map_err(|_| "bad key")?;
    let sg = ed25519_dalek::Signature::from_slice(&sig).map_err(|_| "bad signature")?;
    vk.verify(&info, &sg).map_err(|_| "signature does not match")?;
    let sk = ed25519_dalek::SigningKey::from_bytes(&k.our_seed);
    let mut mine = ep.to_vec();
    mine.extend_from_slice(&k.our_id);
    mine.extend_from_slice(&their);
    let my_sig = sk.sign(&mine).to_bytes();
    let enc = seal(&key, b"PV-Msg03", &tlv::write(&[(tlv::IDENTIFIER, &k.our_id), (tlv::SIGNATURE, &my_sig)]), &[]);
    c.pair_post("/pair-verify", &tlv::write(&[(tlv::SEQ, &[3]), (tlv::ENCRYPTED, &enc)]))?;
    c.enable(hkdf("Control-Salt", "Control-Write-Encryption-Key", &shared), hkdf("Control-Salt", "Control-Read-Encryption-Key", &shared));
    Ok(shared.to_vec())
}

// ---------------------------------------------------------------- playing a URL

/// Answers the TV's clock questions (NTP-style timing), for as long as the session lives.
pub fn timing_server(stop: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Res<u16> {
    let s = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    let port = s.local_addr().map_err(|e| e.to_string())?.port();
    s.set_read_timeout(Some(Duration::from_millis(500))).ok();
    std::thread::spawn(move || {
        let mut buf = [0u8; 128];
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok((n, from)) = s.recv_from(&mut buf) {
                if n >= 32 {
                    let now = ntp_now();
                    let mut r = [0u8; 32];
                    r[0] = 0x80;
                    r[1] = 0xd3;
                    r[2] = 0x00;
                    r[3] = 0x07;
                    r[8..16].copy_from_slice(&buf[24..32]);
                    r[16..24].copy_from_slice(&now);
                    r[24..32].copy_from_slice(&now);
                    let _ = s.send_to(&r, from);
                }
            }
        }
    });
    Ok(port)
}

fn ntp_now() -> [u8; 8] {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let secs = d.as_secs() + 2_208_988_800;
    let frac = ((d.subsec_nanos() as u64) << 32) / 1_000_000_000;
    let mut o = [0u8; 8];
    o[..4].copy_from_slice(&(secs as u32).to_be_bytes());
    o[4..].copy_from_slice(&(frac as u32).to_be_bytes());
    o
}

/// The event channel: the TV connects nothing, we connect to it and answer what it says.
pub fn event_channel(addr: SocketAddr, shared: Vec<u8>, stop: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    std::thread::spawn(move || {
        let mut tries = 0;
        let tcp = loop {
            match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
                Ok(t) => break t,
                Err(_) if tries < 5 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(300));
                }
                Err(_) => return,
            }
        };
        tcp.set_read_timeout(Some(Duration::from_millis(800))).ok();
        let mut c = Conn { tcp, crypt: None, plain: vec![], cseq: 0, dacp: String::new(), active_remote: String::new(), session_id: 0 };
        c.enable(hkdf("Events-Salt", "Events-Read-Encryption-Key", &shared), hkdf("Events-Salt", "Events-Write-Encryption-Key", &shared));
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            match c.read_resp() {
                Ok(r) => {
                    let cseq = r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("CSeq")).map(|(_, v)| v.clone()).unwrap_or_default();
                    let _ = c.send_raw(format!("RTSP/1.0 200 OK\r\nContent-Length: 0\r\nAudio-Latency: 0\r\nCSeq: {cseq}\r\n\r\n").as_bytes());
                }
                Err(e) if e.contains("read:") => continue, // just quiet
                Err(_) => return,
            }
        }
    });
}

pub fn d(pairs: &[(&str, plist::Value)]) -> plist::Value {
    let mut m = plist::Dictionary::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v.clone());
    }
    plist::Value::Dictionary(m)
}

/// A session playing on the TV.
pub struct Player {
    c: Conn,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

fn uuid() -> String {
    let r = rand(16);
    let x = hx(&r).to_uppercase();
    format!("{}-{}-{}-{}-{}", &x[..8], &x[8..12], &x[12..16], &x[16..20], &x[20..])
}

impl Player {
    /// Connect, verify, set up, and play this URL from the start position (seconds).
    pub fn play(addr: SocketAddr, k: &Keys, url: &str, start: f32, name: &str) -> Res<Player> {
        let mut c = Conn::open(addr)?;
        let shared = verify(&mut c, k)?;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let tport = timing_server(stop.clone())?;
        let mac = "AA:BB:CC:DD:EE:FF";
        let setup = d(&[
            ("deviceID", mac.into()),
            ("sessionUUID", uuid().into()),
            ("timingPort", (tport as u64).into()),
            ("timingProtocol", "NTP".into()),
            ("isMultiSelectAirPlay", true.into()),
            ("groupContainsGroupLeader", false.into()),
            ("macAddress", mac.into()),
            ("model", "iPhone14,3".into()),
            ("name", name.into()),
            ("osBuildVersion", "20F66".into()),
            ("osName", "iPhone OS".into()),
            ("osVersion", "16.5".into()),
            ("senderSupportsRelay", false.into()),
            ("sourceVersion", "690.7.1".into()),
            ("statsCollectionEnabled", false.into()),
        ]);
        let r = c.rtsp("SETUP", None, Some(&setup))?;
        if r.code != 200 {
            return Err(format!("SETUP: {}", r.code));
        }
        let ev = r.plist().and_then(|p| p.as_dictionary().and_then(|m| m.get("eventPort")).and_then(|v| v.as_unsigned_integer())).unwrap_or(0);
        if ev > 0 {
            event_channel(SocketAddr::new(addr.ip(), ev as u16), shared.clone(), stop.clone());
        }
        let r = c.rtsp("RECORD", None, None)?;
        if r.code != 200 {
            return Err(format!("RECORD: {}", r.code));
        }
        let body = d(&[
            ("Content-Location", url.into()),
            ("Start-Position-Seconds", (start as f64).into()),
            ("uuid", uuid().into()),
            ("streamType", 1u64.into()),
            ("mediaType", "file".into()),
            ("mightSupportStorePastisKeyRequests", true.into()),
            ("playbackRestrictions", 0u64.into()),
            ("volume", 1.0f64.into()),
            ("referenceRestrictions", 3u64.into()),
            ("SenderMACAddress", mac.into()),
            ("model", "iPhone14,3".into()),
            ("clientBundleID", "os.saran.music".into()),
            ("clientProcName", "Saran".into()),
            ("osBuildVersion", "20G1116".into()),
            ("rate", 1.0f64.into()),
        ]);
        let mut b = vec![];
        plist::to_writer_binary(&mut b, &body).map_err(|e| e.to_string())?;
        let mut code = 0;
        for _ in 0..3 {
            let r = c.req("POST", "/play", "HTTP/1.1", Some("application/x-apple-binary-plist"), &[("X-Apple-ProtocolVersion", "1".into()), ("X-Apple-Stream-ID", "1".into())], &b)?;
            code = r.code;
            if code != 500 {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        if code >= 400 {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            return Err(format!("the TV said {code} to /play"));
        }
        let mut p = Player { c, stop };
        let zero = d(&[("flags", 0u64.into()), ("value", 0u64.into()), ("epoch", 0u64.into()), ("timescale", 0u64.into())]);
        let _ = p.c.rtsp("PUT", Some("/setProperty?isInterestedInDateRange"), Some(&d(&[("value", true.into())])));
        let _ = p.c.rtsp("PUT", Some("/setProperty?actionAtItemEnd"), Some(&d(&[("value", 0u64.into())])));
        let _ = p.c.rtsp("POST", Some("/rate?value=1.000000"), None);
        let _ = p.c.rtsp("PUT", Some("/setProperty?forwardEndTime"), Some(&d(&[("value", zero.clone())])));
        let _ = p.c.rtsp("PUT", Some("/setProperty?reverseEndTime"), Some(&d(&[("value", zero)])));
        Ok(p)
    }

    pub fn rate(&mut self, playing: bool) -> Res<()> {
        self.c.rtsp("POST", Some(if playing { "/rate?value=1.000000" } else { "/rate?value=0.000000" }), None).map(|_| ())
    }

    pub fn seek(&mut self, t: f32) -> Res<()> {
        self.c.rtsp("POST", Some(&format!("/scrub?position={t:.6}")), None).map(|_| ())
    }

    /// Keep the session alive (every couple of seconds).
    pub fn feedback(&mut self) -> Res<()> {
        self.c.rtsp("POST", Some("/feedback"), None).map(|_| ())
    }

    /// (position, duration, rate); None when nothing plays any more.
    pub fn info(&mut self) -> Res<Option<(f32, f32, f32)>> {
        let r = self.c.req("GET", "/playback-info", "HTTP/1.1", None, &[], &[])?;
        let Some(p) = r.plist() else { return Ok(None) };
        let m = p.as_dictionary().ok_or("not a dictionary")?;
        if let Some(e) = m.get("error") {
            return Err(format!("the TV reports an error: {e:?}"));
        }
        let f = |k: &str| m.get(k).and_then(|v| v.as_real().or_else(|| v.as_signed_integer().map(|i| i as f64))).map(|v| v as f32);
        Ok(f("duration").map(|dur| (f("position").unwrap_or(0.0), dur, f("rate").unwrap_or(0.0))))
    }

    pub fn stop(mut self) {
        let _ = self.c.rtsp("POST", Some("/stop"), None);
        let _ = self.c.rtsp("TEARDOWN", None, None);
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------- finding receivers

/// An AirPlay receiver on the network.
#[derive(Clone, Debug)]
pub struct Device {
    pub name: String,
    pub addr: SocketAddr,
    pub id: String, // its device id (stable; names keys)
}

/// Look for AirPlay receivers for `wait`.
pub fn discover(wait: Duration) -> Vec<Device> {
    let Ok(d) = mdns_sd::ServiceDaemon::new() else { return vec![] };
    let Ok(rx) = d.browse("_airplay._tcp.local.") else { return vec![] };
    let end = std::time::Instant::now() + wait;
    let mut out: Vec<Device> = vec![];
    while let Some(left) = end.checked_duration_since(std::time::Instant::now()) {
        let Ok(ev) = rx.recv_timeout(left) else { break };
        if let mdns_sd::ServiceEvent::ServiceResolved(info) = ev {
            let Some(ip) = info.get_addresses().iter().find(|a| a.is_ipv4()).copied() else { continue };
            let name = info.get_fullname().split("._airplay").next().unwrap_or("").replace("\\032", " ").trim_start_matches("[TV]").trim().replace('^', "'");
            let id = info.get_property_val_str("deviceid").unwrap_or("").to_string();
            if !out.iter().any(|x| x.id == id && x.addr.ip() == ip) {
                out.push(Device { name, addr: SocketAddr::new(ip, info.get_port()), id });
            }
        }
    }
    let _ = d.shutdown();
    out
}

// ---------------------------------------------------------------- streaming sound

/// Samples per packet (stereo frames), the rate, and how far ahead the TV buffers.
pub const SPF: usize = 352;
pub const SR: u32 = 44100;
const LATENCY: u32 = 22050 + SR;

fn ntp_u64() -> u64 {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    ((d.as_secs() + 2_208_988_800) << 32) | (((d.subsec_nanos() as u64) << 32) / 1_000_000_000)
}

/// A live sound stream to one receiver. `fill` is called for each packet (SPF stereo frames,
/// interleaved i16) at the pace of real time, like a sound card's callback.
pub struct Stream {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    alive: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ctl: std::sync::mpsc::Sender<f32>,
}

impl Stream {
    /// `volume` is 0..1 (None leaves the receiver's own volume alone).
    pub fn start<F: FnMut(&mut [i16]) + Send + 'static>(addr: SocketAddr, k: &Keys, name: &str, volume: Option<f32>, mut fill: F) -> Res<Stream> {
        use std::sync::atomic::Ordering::Relaxed;
        let mut c = Conn::open(addr)?;
        let shared = verify(&mut c, k)?;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let alive = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let fail = |e: String, stop: &std::sync::Arc<std::sync::atomic::AtomicBool>| {
            stop.store(true, Relaxed);
            e
        };
        let tport = timing_server(stop.clone())?;
        let mac = "AA:BB:CC:DD:EE:FF";
        let base = d(&[
            ("deviceID", mac.into()),
            ("sessionUUID", uuid().into()),
            ("timingPort", (tport as u64).into()),
            ("timingProtocol", "NTP".into()),
            ("isMultiSelectAirPlay", true.into()),
            ("groupContainsGroupLeader", false.into()),
            ("macAddress", mac.into()),
            ("model", "iPhone14,3".into()),
            ("name", name.into()),
            ("osBuildVersion", "20F66".into()),
            ("osName", "iPhone OS".into()),
            ("osVersion", "16.5".into()),
            ("senderSupportsRelay", false.into()),
            ("sourceVersion", "690.7.1".into()),
            ("statsCollectionEnabled", false.into()),
        ]);
        let r = c.rtsp("SETUP", None, Some(&base)).map_err(|e| fail(e, &stop))?;
        if r.code != 200 {
            return Err(fail(format!("SETUP: {}", r.code), &stop));
        }
        let ev = r.plist().and_then(|p| p.as_dictionary().and_then(|m| m.get("eventPort")).and_then(|v| v.as_unsigned_integer())).unwrap_or(0);
        if ev > 0 {
            event_channel(SocketAddr::new(addr.ip(), ev as u16), shared.clone(), stop.clone());
        }
        // the sound key: any 32 bytes we both know
        let shk = hkdf("Events-Salt", "Events-Write-Encryption-Key", &shared);
        let ctl_sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| fail(e.to_string(), &stop))?;
        let ctl_port = ctl_sock.local_addr().map_err(|e| e.to_string())?.port();
        let stream = d(&[(
            "streams",
            plist::Value::Array(vec![d(&[
                ("audioFormat", 0x800u64.into()),
                ("audioMode", "default".into()),
                ("controlPort", (ctl_port as u64).into()),
                ("ct", 1u64.into()),
                ("isMedia", true.into()),
                ("latencyMax", 88200u64.into()),
                ("latencyMin", 11025u64.into()),
                ("shk", plist::Value::Data(shk.to_vec())),
                ("spf", (SPF as u64).into()),
                ("sr", (SR as u64).into()),
                ("type", 0x60u64.into()),
                ("supportsDynamicStreamID", false.into()),
                ("streamConnectionID", (c.session_id as u64).into()),
            ])]),
        )]);
        let r = c.rtsp("SETUP", None, Some(&stream)).map_err(|e| fail(e, &stop))?;
        if r.code != 200 {
            return Err(fail(format!("SETUP stream: {}", r.code), &stop));
        }
        let p = r.plist().ok_or_else(|| fail("SETUP stream: no answer".into(), &stop))?;
        let s0 = p.as_dictionary().and_then(|m| m.get("streams")).and_then(|v| v.as_array()).and_then(|a| a.first()).and_then(|v| v.as_dictionary()).cloned().ok_or_else(|| fail("SETUP stream: no streams".into(), &stop))?;
        let port = |k: &str| s0.get(k).and_then(|v| v.as_unsigned_integer()).unwrap_or(0) as u16;
        let (data_port, their_ctl) = (port("dataPort"), port("controlPort"));
        if data_port == 0 {
            return Err(fail("no data port".into(), &stop));
        }
        let ssrc = c.session_id;
        let start_ts = ((ntp_u64() >> 16) * SR as u64 >> 16) as u32;
        let seq0 = u16::from_le_bytes(rand(2).try_into().unwrap());
        c.rtsp("RECORD", None, None).map_err(|e| fail(e, &stop))?;
        let sess = r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("Session")).map(|(_, v)| v.clone()).unwrap_or_else(|| "1".into());
        let u = format!("rtsp://{}/{}", c.local_ip(), c.session_id);
        let _ = c.req("FLUSH", &u, "RTSP/1.0", None, &[("Range", "npt=0-".into()), ("Session", sess), ("RTP-Info", format!("seq={seq0};rtptime={LATENCY}"))], &[]);
        let set_vol = |c: &mut Conn, v: f32| {
            let db = if v <= 0.001 { -144.0 } else { -30.0 + 30.0 * v.clamp(0.0, 1.0) };
            let u = format!("rtsp://{}/{}", c.local_ip(), c.session_id);
            let _ = c.req("SET_PARAMETER", &u, "RTSP/1.0", Some("text/parameters"), &[], format!("volume: {db:.6}\r\n").as_bytes());
        };
        if let Some(v) = volume {
            set_vol(&mut c, v);
        }

        // the RTSP connection: feedback every 2 s, volume changes
        let (ctl, crx) = std::sync::mpsc::channel::<f32>();
        {
            let (stop, alive) = (stop.clone(), alive.clone());
            std::thread::spawn(move || {
                let mut last = std::time::Instant::now();
                while !stop.load(Relaxed) {
                    if let Ok(v) = crx.recv_timeout(Duration::from_millis(250)) {
                        set_vol(&mut c, v);
                    }
                    if last.elapsed() >= Duration::from_secs(2) {
                        last = std::time::Instant::now();
                        if c.rtsp("POST", Some("/feedback"), None).is_err() {
                            alive.store(false, Relaxed);
                            stop.store(true, Relaxed);
                        }
                    }
                }
                let _ = c.rtsp("TEARDOWN", None, None);
            });
        }

        // the sound itself, plus sync packets and resends
        let data = UdpSocket::bind("0.0.0.0:0").map_err(|e| fail(e.to_string(), &stop))?;
        let data_to = SocketAddr::new(addr.ip(), data_port);
        let ctl_to = SocketAddr::new(addr.ip(), their_ctl);
        ctl_sock.set_read_timeout(Some(Duration::from_millis(2))).ok();
        {
            let stop = stop.clone();
            std::thread::Builder::new().name("airplay".into()).spawn(move || {
                let key: [u8; 32] = shk;
                let cipher = ChaCha20Poly1305::new((&key).into());
                let mut backlog: std::collections::VecDeque<(u16, Vec<u8>)> = Default::default();
                let mut pcm = vec![0i16; SPF * 2];
                let mut seq = seq0;
                let mut sent: u64 = 0; // frames
                let mut counter: u64 = 0;
                let t0 = std::time::Instant::now();
                let mut next_sync = t0;
                let mut first = true;
                while !stop.load(Relaxed) {
                    let head = start_ts.wrapping_add(sent as u32);
                    let rtptime = (sent as u32).wrapping_add(LATENCY);
                    if std::time::Instant::now() >= next_sync {
                        next_sync += Duration::from_secs(1);
                        let ntp = (((head as u64) << 16) / SR as u64) << 16;
                        let mut s = vec![if first { 0x90 } else { 0x80 }, 0xd4, 0x00, 0x07];
                        s.extend_from_slice(&rtptime.wrapping_sub(LATENCY).to_be_bytes());
                        s.extend_from_slice(&((ntp >> 32) as u32).to_be_bytes());
                        s.extend_from_slice(&(ntp as u32).to_be_bytes());
                        s.extend_from_slice(&rtptime.to_be_bytes());
                        let _ = ctl_sock.send_to(&s, ctl_to);
                    }
                    fill(&mut pcm);
                    let mut pkt = vec![0x80, if first { 0xe0 } else { 0x60 }];
                    pkt.extend_from_slice(&seq.to_be_bytes());
                    pkt.extend_from_slice(&rtptime.to_be_bytes());
                    pkt.extend_from_slice(&ssrc.to_be_bytes());
                    let body: Vec<u8> = pcm.iter().flat_map(|s| s.to_be_bytes()).collect();
                    let mut nonce = [0u8; 12];
                    nonce[4..].copy_from_slice(&counter.to_le_bytes());
                    let ct = cipher.encrypt(&nonce.into(), Payload { msg: &body, aad: &pkt[4..12] }).expect("seal");
                    pkt.extend_from_slice(&ct);
                    pkt.extend_from_slice(&counter.to_le_bytes());
                    let _ = data.send_to(&pkt, data_to);
                    backlog.push_back((seq, pkt));
                    if backlog.len() > 1000 {
                        backlog.pop_front();
                    }
                    counter += 1;
                    seq = seq.wrapping_add(1);
                    sent += SPF as u64;
                    first = false;
                    // resend what the TV missed
                    let mut buf = [0u8; 64];
                    while let Ok((n, from)) = ctl_sock.recv_from(&mut buf) {
                        if n >= 8 && buf[1] & 0x7f == 0x55 {
                            let (lost, count) = (u16::from_be_bytes([buf[4], buf[5]]), u16::from_be_bytes([buf[6], buf[7]]));
                            for i in 0..count {
                                let want = lost.wrapping_add(i);
                                if let Some((_, p)) = backlog.iter().find(|(s, _)| *s == want) {
                                    let mut r = vec![0x80, 0xd6];
                                    r.extend_from_slice(&p[2..4]);
                                    r.extend_from_slice(p);
                                    let _ = ctl_sock.send_to(&r, from);
                                }
                            }
                        }
                    }
                    // keep to real time
                    let due = Duration::from_secs_f64(sent as f64 / SR as f64);
                    let now = t0.elapsed();
                    if due > now {
                        std::thread::sleep(due - now);
                    }
                }
            }).map_err(|e| e.to_string())?;
        }
        Ok(Stream { stop, alive, ctl })
    }

    pub fn volume(&self, v: f32) {
        let _ = self.ctl.send(v);
    }

    /// False once the receiver went away.
    pub fn alive(&self) -> bool {
        self.alive.load(std::sync::atomic::Ordering::Relaxed) && !self.stop.load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
