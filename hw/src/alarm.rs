//! Alarms and the timer's end, shared by the Clock app (which sets them), sysd (which rings
//! them, whatever is on the screen) and Home (which shows the ringing screen and wakes a
//! sleeping Brick in time).
//!
//! settings/alarms.cfg has one alarm a line: `07:30 1111100 on` (the days Monday to Sunday;
//! none = the next time it is 07:30, once).
use crate::conf;

/// The timer's end (unix milliseconds) while it runs, then " sleep" if it stops the music
/// instead of ringing. Home writes it.
const TIMER: &str = "/tmp/saran-timer";
/// A snoozed alarm: unix seconds, then its time ("07:30").
const SNOOZE: &str = "/tmp/saran-snooze";
/// There while something rings: "alarm 07:30" or "timer". Taking it away stops the ringing.
/// (In saran-run, the folder an app in its jail can see too, so that it makes way.)
const RINGING: &str = "/tmp/saran-run/ringing";
/// Somebody asked where the Brick is: sysd rings it and takes this away.
const CALL: &str = "/tmp/saran-find";
const RTC: &str = "/sys/class/rtc/rtc0";

pub const SNOOZE_MIN: i64 = 9;
/// It gives up after this long, and says that it was missed.
pub const RING_SECS: i64 = 600;
/// Later than this, it isn't rung any more (the Brick was off or asleep), only told.
const LATE_SECS: i64 = 600;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alarm {
    pub h: i32,
    pub m: i32,
    pub days: u8, // bit 0 Monday … bit 6 Sunday; 0 = once
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Alarm(String), // its time, "07:30"
    Timer,
    Sleep, // the timer, set to stop what plays: nothing rings
    Find,  // somebody looks for the Brick (Find my Brick)
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl Alarm {
    pub fn time(&self) -> String {
        format!("{:02}:{:02}", self.h, self.m)
    }

    /// The first time it rings after `t` (local time, summer time and all).
    pub fn next(&self, t: i64) -> Option<i64> {
        if !self.on {
            return None;
        }
        (0..=7).find_map(|d| {
            // SAFETY: plain libc time calls on our own struct
            unsafe {
                let tt = t as libc::time_t;
                let mut tm: libc::tm = std::mem::zeroed();
                libc::localtime_r(&tt, &mut tm);
                (tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec, tm.tm_isdst) = (tm.tm_mday + d, self.h, self.m, 0, -1);
                let at = libc::mktime(&mut tm) as i64;
                let day = 1u8 << ((tm.tm_wday + 6) % 7);
                (at > t && (self.days == 0 || self.days & day != 0)).then_some(at)
            }
        })
    }

    /// "Every day", "Weekdays", "Mon Wed", or "Once".
    pub fn repeat(&self) -> String {
        const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        match self.days & 0x7f {
            0 => "Once".into(),
            0x7f => "Every day".into(),
            0x1f => "Weekdays".into(),
            0x60 => "Weekends".into(),
            d => (0..7).filter(|i| d & (1 << i) != 0).map(|i| DAYS[i]).collect::<Vec<_>>().join(" "),
        }
    }

    fn line(&self) -> String {
        let days: String = (0..7).map(|i| if self.days & (1 << i) != 0 { '1' } else { '0' }).collect();
        format!("{} {days} {}\n", self.time(), if self.on { "on" } else { "off" })
    }

    fn read(l: &str) -> Option<Alarm> {
        let mut w = l.split_whitespace();
        let (h, m) = w.next()?.split_once(':')?;
        let (h, m) = (h.parse().ok()?, m.parse().ok()?);
        let days = w.next()?.chars().take(7).enumerate().fold(0, |d, (i, c)| d | ((c == '1') as u8) << i);
        let on = w.next()? == "on";
        ((0..24).contains(&h) && (0..60).contains(&m)).then_some(Alarm { h, m, days, on })
    }
}

fn parse(t: &str) -> Vec<Alarm> {
    t.lines().filter_map(Alarm::read).collect()
}

/// Every alarm, earliest in the day first.
pub fn load() -> Vec<Alarm> {
    parse(&std::fs::read_to_string(conf::settings(conf::ALARMS)).unwrap_or_default())
}

pub fn save(v: &mut [Alarm]) {
    v.sort_by_key(|a| (a.h, a.m));
    crate::write_atomic(&conf::settings(conf::ALARMS), &v.iter().map(Alarm::line).collect::<String>());
}

/// The timer runs until `end` (unix milliseconds), or not at all. `sleep`: it stops the music.
pub fn set_timer(end: Option<u64>, sleep: bool) {
    let _ = match end {
        Some(e) => std::fs::write(TIMER, format!("{e}{}", if sleep { " sleep" } else { "" })),
        None => std::fs::remove_file(TIMER),
    };
}

fn timer() -> Option<(i64, What)> {
    read_timer(&std::fs::read_to_string(TIMER).ok()?)
}

fn read_timer(t: &str) -> Option<(i64, What)> {
    let mut w = t.split_whitespace();
    let ms: i64 = w.next()?.parse().ok()?;
    Some(((ms + 999) / 1000, if w.next() == Some("sleep") { What::Sleep } else { What::Timer }))
}

fn snoozed() -> Option<(i64, String)> {
    let t = std::fs::read_to_string(SNOOZE).ok()?;
    let (at, time) = t.trim().split_once(' ')?;
    Some((at.parse().ok()?, time.into()))
}

/// Everything set to ring after `t`: when, and what.
fn coming(alarms: &[Alarm], snoozed: Option<(i64, String)>, timer: Option<(i64, What)>, t: i64) -> Vec<(i64, What)> {
    let mut v: Vec<(i64, What)> = alarms.iter().filter_map(|a| Some((a.next(t)?, What::Alarm(a.time())))).collect();
    v.extend(snoozed.filter(|s| s.0 > t).map(|(at, time)| (at, What::Alarm(time))));
    v.extend(timer.filter(|x| x.0 > t));
    v.sort_by_key(|x| x.0);
    v
}

/// The next time anything rings (the Brick must be awake for it).
pub fn next() -> Option<i64> {
    coming(&load(), snoozed(), timer(), now()).first().map(|x| x.0)
}

/// What sysd asks each second: what came due since it last asked, and whether it is too late
/// to ring it. A jump of more than a day is the clock being set, not time passing.
pub fn due(last: &mut i64, t: i64) -> Option<(What, bool)> {
    let from = std::mem::replace(last, t);
    if t <= from || t - from > 86400 {
        return None;
    }
    let mut alarms = load();
    let (at, what) = coming(&alarms, snoozed(), timer(), from).into_iter().filter(|x| x.0 <= t).next_back()?;
    // done with: the ones for one time, the snooze, the timer
    let mut once = false;
    for a in alarms.iter_mut().filter(|a| a.days == 0 && a.next(from).is_some_and(|x| x <= t)) {
        (a.on, once) = (false, true);
    }
    if once {
        save(&mut alarms);
    }
    if snoozed().is_some_and(|s| s.0 <= t) {
        let _ = std::fs::remove_file(SNOOZE);
    }
    if timer().is_some_and(|e| e.0 <= t) {
        set_timer(None, false);
    }
    Some((what, t - at > LATE_SECS))
}

// ---------------------------------------------------------------- ringing

pub fn ring(w: &What) {
    let _ = std::fs::create_dir_all(crate::bus::RUN);
    let _ = std::fs::write(RINGING, match w {
        What::Alarm(t) => format!("alarm {t}"),
        What::Timer | What::Sleep => "timer".into(),
        What::Find => "find".into(),
    });
}

pub fn ringing() -> Option<What> {
    let t = std::fs::read_to_string(RINGING).ok()?;
    Some(match t.trim() {
        "find" => What::Find,
        t => t.strip_prefix("alarm ").map_or(What::Timer, |t| What::Alarm(t.into())),
    })
}

/// Find my Brick: ring, whatever is on the screen.
pub fn call() {
    let _ = std::fs::write(CALL, "");
}

/// (sysd, each second: true once for a call)
pub fn called() -> bool {
    std::fs::remove_file(CALL).is_ok()
}

pub fn stop() {
    let _ = std::fs::remove_file(RINGING);
}

/// Quiet now, and again in a few minutes.
pub fn snooze() {
    if let Some(What::Alarm(time)) = ringing() {
        let _ = std::fs::write(SNOOZE, format!("{} {time}", now() + SNOOZE_MIN * 60));
    }
    stop();
}

// ---------------------------------------------------------------- waking up

/// Have the clock chip wake the Brick in `secs`. By the chip's own time, which needn't be
/// ours. False when it can't: then the Brick has to stay awake.
pub fn wake_in(secs: i64) -> bool {
    let (at, now) = (format!("{RTC}/wakealarm"), std::fs::read_to_string(format!("{RTC}/since_epoch")).ok().and_then(|t| t.trim().parse::<i64>().ok()));
    let Some(now) = now else { return false };
    let when = (now + secs.max(2)).to_string();
    let _ = std::fs::write(&at, "0"); // (a new time is refused while an old one is set)
    std::fs::write(&at, &when).is_ok() && std::fs::read_to_string(&at).is_ok_and(|t| t.trim() == when)
}

/// The clock chip takes a wake-up time at all (tried once).
pub fn can_wake() -> bool {
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CAN.get_or_init(|| {
        let ok = wake_in(3600);
        wake_off();
        ok
    })
}

pub fn wake_off() {
    let _ = std::fs::write(format!("{RTC}/wakealarm"), "0");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: i32, h: i32, m: i32) -> i64 {
        // January 2027: the 1st is a Friday, the 4th a Monday
        unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            (tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_isdst) = (127, 0, day, h, m, -1);
            libc::mktime(&mut tm) as i64
        }
    }

    #[test]
    fn lines() {
        let v = parse("07:30 1111100 on\n22:05 0000000 off\nrubbish\n25:00 1111111 on\n6:5 0000011 on\n");
        assert_eq!(v.iter().map(Alarm::repeat).collect::<Vec<_>>(), ["Weekdays", "Once", "Weekends"]);
        assert_eq!(v.iter().map(Alarm::line).collect::<String>(), "07:30 1111100 on\n22:05 0000000 off\n06:05 0000011 on\n");
        assert_eq!(Alarm { h: 7, m: 0, days: 0b101, on: true }.repeat(), "Mon Wed");
    }

    #[test]
    fn next_time() {
        let a = |days, on| Alarm { h: 7, m: 30, days, on };
        assert_eq!(a(0, true).next(at(1, 7, 29)), Some(at(1, 7, 30)));
        assert_eq!(a(0, true).next(at(1, 7, 30)), Some(at(2, 7, 30))); // only after, never the same moment twice
        assert_eq!(a(0x1f, true).next(at(1, 8, 0)), Some(at(4, 7, 30))); // Friday to Monday
        assert_eq!(a(0b10000, true).next(at(1, 8, 0)), Some(at(8, 7, 30))); // the same day next week
        assert_eq!(a(0x7f, false).next(at(1, 8, 0)), None);
        assert_eq!(a(0, true).next(at(31, 8, 0)), Some(at(32, 7, 30))); // into the next month
    }

    #[test]
    fn what_comes_first() {
        let al = [Alarm { h: 7, m: 30, days: 0, on: true }];
        let t = at(1, 7, 0);
        let v = coming(&al, Some((t + 60, "06:50".into())), read_timer(&format!("{} sleep", (t + 5) * 1000)), t);
        assert_eq!(v.iter().map(|x| x.1.clone()).collect::<Vec<_>>(), [What::Sleep, What::Alarm("06:50".into()), What::Alarm("07:30".into())]);
        assert_eq!(coming(&al, Some((t, "06:50".into())), Some((t - 1, What::Timer)), t).len(), 1); // past ones don't come again
    }
}
