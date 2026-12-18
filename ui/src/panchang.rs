//! Panchang worked out on the Brick: the Sun and the Moon from Meeus' formulas (good to a
//! few arc-minutes, so end times land within a few minutes), Lahiri ayanamsa, and sunrise
//! for the place Weather uses. No network needed once the place is known.
use std::f64::consts::PI;

pub const TITHI: [&str; 15] = ["Pratipada", "Dvitiya", "Tritiya", "Chaturthi", "Panchami", "Shashthi", "Saptami", "Ashtami", "Navami", "Dashami", "Ekadashi", "Dvadashi", "Trayodashi", "Chaturdashi", "Purnima"];
pub const NAKSHATRA: [&str; 27] = [
    "Ashwini", "Bharani", "Krittika", "Rohini", "Mrigashira", "Ardra", "Punarvasu", "Pushya", "Ashlesha", "Magha", "Purva Phalguni", "Uttara Phalguni", "Hasta", "Chitra", "Swati", "Vishakha", "Anuradha", "Jyeshtha", "Mula", "Purva Ashadha", "Uttara Ashadha", "Shravana", "Dhanishta", "Shatabhisha", "Purva Bhadrapada", "Uttara Bhadrapada", "Revati",
];
pub const YOGA: [&str; 27] = [
    "Vishkambha", "Priti", "Ayushman", "Saubhagya", "Shobhana", "Atiganda", "Sukarma", "Dhriti", "Shula", "Ganda", "Vriddhi", "Dhruva", "Vyaghata", "Harshana", "Vajra", "Siddhi", "Vyatipata", "Variyan", "Parigha", "Shiva", "Siddha", "Sadhya", "Shubha", "Shukla", "Brahma", "Indra", "Vaidhriti",
];
const KARANA: [&str; 7] = ["Bava", "Balava", "Kaulava", "Taitila", "Gara", "Vanija", "Vishti"];
pub const MASA: [&str; 12] = ["Chaitra", "Vaishakha", "Jyeshtha", "Ashadha", "Shravana", "Bhadrapada", "Ashvin", "Kartika", "Margashirsha", "Pausha", "Magha", "Phalguna"];
pub const VARA: [&str; 7] = ["Ravivara", "Somavara", "Mangalavara", "Budhavara", "Guruvara", "Shukravara", "Shanivara"];
const SAMVATSARA: [&str; 60] = [
    "Prabhava", "Vibhava", "Shukla", "Pramoduta", "Prajotpatti", "Angirasa", "Shrimukha", "Bhava", "Yuva", "Dhatu", "Ishvara", "Bahudhanya", "Pramathi", "Vikrama", "Vrisha", "Chitrabhanu", "Svabhanu", "Tarana", "Parthiva", "Vyaya", "Sarvajit", "Sarvadhari", "Virodhi", "Vikriti", "Khara", "Nandana", "Vijaya", "Jaya", "Manmatha", "Durmukhi", "Hevilambi", "Vilambi", "Vikari", "Sharvari", "Plava", "Shubhakrit", "Shobhakrit", "Krodhi", "Vishvavasu", "Parabhava", "Plavanga", "Kilaka", "Saumya", "Sadharana", "Virodhikrit", "Paridhavi", "Pramadicha", "Ananda", "Rakshasa", "Nala", "Pingala", "Kalayukti", "Siddharthi", "Raudri", "Durmati", "Dundubhi", "Rudhirodgari", "Raktakshi", "Krodhana", "Akshaya",
];

fn rad(d: f64) -> f64 {
    d * PI / 180.0
}
fn norm(d: f64) -> f64 {
    d.rem_euclid(360.0)
}
fn jd(unix: f64) -> f64 {
    unix / 86400.0 + 2440587.5
}

/// The Sun's apparent longitude (tropical), degrees.
fn sun(unix: f64) -> f64 {
    let t = (jd(unix) - 2451545.0) / 36525.0;
    let l0 = 280.46646 + 36000.76983 * t + 0.0003032 * t * t;
    let m = rad(357.52911 + 35999.05029 * t - 0.0001537 * t * t);
    let c = (1.914602 - 0.004817 * t - 0.000014 * t * t) * m.sin() + (0.019993 - 0.000101 * t) * (2.0 * m).sin() + 0.000289 * (3.0 * m).sin();
    let om = rad(125.04 - 1934.136 * t);
    norm(l0 + c - 0.00569 - 0.00478 * om.sin())
}

/// The Moon's longitude (tropical), degrees: the main terms of Meeus ch. 47.
fn moon(unix: f64) -> f64 {
    let t = (jd(unix) - 2451545.0) / 36525.0;
    let lp = 218.3164477 + 481267.88123421 * t - 0.0015786 * t * t;
    let d = rad(297.8501921 + 445267.1114034 * t - 0.0018819 * t * t);
    let m = rad(357.5291092 + 35999.0502909 * t);
    let mp = rad(134.9633964 + 477198.8675055 * t + 0.0087414 * t * t);
    let f = rad(93.2720950 + 483202.0175233 * t - 0.0036539 * t * t);
    let e = 1.0 - 0.002516 * t;
    // (D, M, M', F, coefficient in 1e-6 degrees)
    const TERMS: [(f64, f64, f64, f64, f64); 27] = [
        (0., 0., 1., 0., 6288774.),
        (2., 0., -1., 0., 1274027.),
        (2., 0., 0., 0., 658314.),
        (0., 0., 2., 0., 213618.),
        (0., 1., 0., 0., -185116.),
        (0., 0., 0., 2., -114332.),
        (2., 0., -2., 0., 58793.),
        (2., -1., -1., 0., 57066.),
        (2., 0., 1., 0., 53322.),
        (2., -1., 0., 0., 45758.),
        (0., 1., -1., 0., -40923.),
        (1., 0., 0., 0., -34720.),
        (0., 1., 1., 0., -30383.),
        (2., 0., 0., -2., 15327.),
        (0., 0., 1., 2., -12528.),
        (0., 0., 1., -2., 10980.),
        (4., 0., -1., 0., 10675.),
        (0., 0., 3., 0., 10034.),
        (4., 0., -2., 0., 8548.),
        (2., 1., -1., 0., -7888.),
        (2., 1., 0., 0., -6766.),
        (1., 0., -1., 0., -5163.),
        (1., 1., 0., 0., 4987.),
        (2., -1., 1., 0., 4036.),
        (2., 0., 2., 0., 3994.),
        (4., 0., 0., 0., 3861.),
        (2., 0., -3., 0., 3665.),
    ];
    let mut sl = 0.0;
    for (a, b, c, dd, k) in TERMS {
        let mut v = k * (a * d + b * m + c * mp + dd * f).sin();
        if b != 0.0 {
            v *= if b.abs() == 2.0 { e * e } else { e };
        }
        sl += v;
    }
    let a1 = rad(119.75 + 131.849 * t);
    let a2 = rad(53.09 + 479264.290 * t);
    sl += 3958.0 * a1.sin() + 1962.0 * (rad(lp) - f).sin() + 318.0 * a2.sin();
    let om = rad(125.04 - 1934.136 * t);
    norm(lp + sl / 1e6 - 0.00478 * om.sin())
}

/// Lahiri ayanamsa, degrees.
fn ayanamsa(unix: f64) -> f64 {
    23.85305 + 0.0139689 * (jd(unix) - 2451545.0) / 365.25
}

fn elong(u: f64) -> f64 {
    norm(moon(u) - sun(u))
}
fn tithi_i(u: f64) -> i32 {
    (elong(u) / 12.0) as i32
}
fn nak_i(u: f64) -> i32 {
    (norm(moon(u) - ayanamsa(u)) / (360.0 / 27.0)) as i32
}
fn yoga_i(u: f64) -> i32 {
    (norm(moon(u) + sun(u) - 2.0 * ayanamsa(u)) / (360.0 / 27.0)) as i32
}
fn karana_i(u: f64) -> i32 {
    (elong(u) / 6.0) as i32
}

/// When `f` next changes after `u`: 20-minute steps, then halving to the minute.
fn end_of(f: fn(f64) -> i32, u: f64) -> f64 {
    let v = f(u);
    let (mut a, mut b) = (u, u);
    for _ in 0..(3 * 24 * 3) {
        b += 1200.0;
        if f(b) != v {
            break;
        }
        a = b;
    }
    while b - a > 30.0 {
        let m = (a + b) / 2.0;
        if f(m) == v { a = m } else { b = m }
    }
    b
}

pub fn karana_name(k: i32) -> &'static str {
    match k {
        0 => "Kimstughna",
        57 => "Shakuni",
        58 => "Chatushpada",
        59 => "Naga",
        _ => KARANA[((k - 1) % 7) as usize],
    }
}

/// Sunrise and sunset (unix seconds) on the local day around `noon` (unix of local noon).
pub fn sun_times(noon: f64, lat: f64, lon: f64) -> Option<(f64, f64)> {
    let n = (jd(noon) - 2451545.0 + 0.0008).round();
    let js = n - lon / 360.0;
    let m = norm(357.5291 + 0.98560028 * js);
    let c = 1.9148 * rad(m).sin() + 0.02 * rad(2.0 * m).sin() + 0.0003 * rad(3.0 * m).sin();
    let lam = norm(m + c + 180.0 + 102.9372);
    let jt = 2451545.0 + js + 0.0053 * rad(m).sin() - 0.0069 * rad(2.0 * lam).sin();
    let dec = (rad(lam).sin() * rad(23.4397).sin()).asin();
    let cw = (rad(-0.833).sin() - rad(lat).sin() * dec.sin()) / (rad(lat).cos() * dec.cos());
    if !(-1.0..=1.0).contains(&cw) {
        return None; // polar day or night
    }
    let w0 = cw.acos().to_degrees();
    let unix = |j: f64| (j - 2440587.5) * 86400.0;
    Some((unix(jt - w0 / 360.0), unix(jt + w0 / 360.0)))
}

#[derive(Clone, Default)]
pub struct Day {
    pub samvatsara: String,
    pub masa: String,
    pub paksha: String,
    pub tithi: (String, i64),     // name, ends (unix)
    pub nakshatra: (String, i64),
    pub yoga: (String, i64),
    pub karana: (String, i64),
    pub vara: String,
    pub lit: f32,                 // moon lit fraction 0..1
    pub waxing: bool,
    pub sun: Option<(i64, i64)>,  // sunrise, sunset
    pub kalam: Vec<(&'static str, i64, i64, bool)>, // name, from, to, good
}

/// Everything for the moment `now` (unix), with `off` the local UTC offset in seconds.
pub fn compute(now: i64, off: i64, place: Option<(f64, f64)>) -> Day {
    let u = now as f64;
    let e = elong(u);
    let t = tithi_i(u);
    let tname = if t == 29 { "Amavasya".to_string() } else { TITHI[(t % 15) as usize].to_string() };
    let paksha = if t < 15 { "Shukla Paksha" } else { "Krishna Paksha" };
    // the last new moon: the month is named after the sign the Sun is in then (amanta)
    let mut nm = u - e / 360.0 * 29.530588 * 86400.0;
    for _ in 0..4 {
        let mut x = elong(nm);
        if x > 180.0 {
            x -= 360.0;
        }
        nm -= x / 12.1907 * 86400.0;
    }
    let rasi = (norm(sun(nm) - ayanamsa(nm)) / 30.0) as usize;
    let masa_i = (rasi + 1) % 12;
    // Shaka year: a new one starts with Chaitra
    let (year, month) = {
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let tt = (now + off) as libc::time_t;
        unsafe { libc::gmtime_r(&tt, &mut tm) };
        (tm.tm_year + 1900, tm.tm_mon + 1)
    };
    let shaka = if month <= 4 && masa_i >= 9 { year - 79 } else { year - 78 };
    let samv = SAMVATSARA[((shaka + 11).rem_euclid(60)) as usize];
    let k = karana_i(u);
    let lit = ((1.0 - rad(e).cos()) / 2.0) as f32;
    // the local day: sunrise, sunset and the kalams
    let local_midnight = (now + off).div_euclid(86400) * 86400 - off;
    let wd = (((now + off).div_euclid(86400) + 4).rem_euclid(7)) as usize; // 1970-01-01 was a Thursday
    let sun_t = place.and_then(|(la, lo)| sun_times((local_midnight + 43200) as f64, la, lo)).map(|(r, s)| (r as i64, s as i64));
    let mut kalam = vec![];
    if let Some((r, s)) = sun_t {
        let part = (s - r) / 8;
        const RAHU: [i64; 7] = [7, 1, 6, 4, 5, 3, 2];
        const YAMA: [i64; 7] = [4, 3, 2, 1, 0, 6, 5];
        const GULI: [i64; 7] = [6, 5, 4, 3, 2, 1, 0];
        kalam.push(("Brahma Muhurta", r - 96 * 60, r - 48 * 60, true));
        let mid = (r + s) / 2;
        let muh = (s - r) / 15;
        kalam.push(("Abhijit", mid - muh / 2, mid + muh / 2, true));
        kalam.push(("Rahu Kalam", r + RAHU[wd] * part, r + (RAHU[wd] + 1) * part, false));
        kalam.push(("Yamaganda", r + YAMA[wd] * part, r + (YAMA[wd] + 1) * part, false));
        kalam.push(("Gulika", r + GULI[wd] * part, r + (GULI[wd] + 1) * part, false));
        kalam.sort_by_key(|k| k.1);
    }
    Day {
        samvatsara: samv.to_string(),
        masa: MASA[masa_i].to_string(),
        paksha: paksha.to_string(),
        tithi: (tname, end_of(tithi_i, u) as i64),
        nakshatra: (NAKSHATRA[nak_i(u).clamp(0, 26) as usize].to_string(), end_of(nak_i, u) as i64),
        yoga: (YOGA[yoga_i(u).clamp(0, 26) as usize].to_string(), end_of(yoga_i, u) as i64),
        karana: (karana_name(k).to_string(), end_of(karana_i, u) as i64),
        vara: VARA[wd].to_string(),
        lit,
        waxing: t < 15,
        sun: sun_t,
        kalam,
    }
}

/// The tithi at sunrise on a local day (`midnight` = unix of its local midnight): the one the
/// day is named after. Sunrise from the place, or 6 am without one.
pub fn day_tithi(midnight: i64, place: Option<(f64, f64)>) -> i32 {
    let rise = place.and_then(|(la, lo)| sun_times((midnight + 43200) as f64, la, lo)).map(|r| r.0).unwrap_or((midnight + 6 * 3600) as f64);
    tithi_i(rise)
}

/// A short tithi name for a calendar cell.
pub fn tithi_short(t: i32) -> &'static str {
    if t == 29 {
        return "Amavasya";
    }
    TITHI[(t % 15) as usize]
}
