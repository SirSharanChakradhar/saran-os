//! When Home mode may speak: shared by the announcer and by what decides if the Brick sleeps.
use crate::conf;

/// The speaker it may use is there.
pub fn speaker_ok() -> bool {
    conf::get(conf::HOME_MODE, "speaker").is_some_and(|s| s == "any") || crate::load().sink == crate::SINK_BLUETOOTH
}

/// Quiet hours (quiet=22-7): nothing is said at hour `h`.
pub fn quiet(h: u32) -> bool {
    in_hours(&conf::get(conf::HOME_MODE, "quiet").unwrap_or_else(|| "22-7".into()), h)
}

fn in_hours(q: &str, h: u32) -> bool {
    let mut it = q.split('-').filter_map(|x| x.trim().parse::<u32>().ok());
    match (it.next(), it.next()) {
        (Some(a), Some(b)) if a > b => h >= a || h < b,
        (Some(a), Some(b)) => h >= a && h < b,
        _ => false,
    }
}

/// Home mode is on and needs the Brick awake at hour `h`: it could say something now, or there
/// is a charger, so staying awake costs nothing.
pub fn awake(charging: bool, h: u32) -> bool {
    conf::get(conf::HOME_MODE, "on").is_some_and(|v| v == "1") && needs(charging, quiet(h), speaker_ok())
}

fn needs(charging: bool, quiet: bool, speaker: bool) -> bool {
    charging || (speaker && !quiet)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hours() {
        assert!(in_hours("22-7", 22) && in_hours("22-7", 3) && !in_hours("22-7", 7) && !in_hours("22-7", 12));
        assert!(in_hours("1-5", 1) && !in_hours("1-5", 5) && !in_hours("none", 3));
    }
    #[test]
    fn on_battery_it_stays_awake_only_to_speak() {
        assert!(needs(true, true, false)); // the charger
        assert!(needs(false, false, true)); // a speaker, by day
        assert!(!needs(false, true, true)); // at night
        assert!(!needs(false, false, false)); // no speaker
    }
}
