//! Work that sleep would cut off: an update coming down or going in, songs being saved.
use std::path::Path;
use std::time::{Duration, SystemTime};

/// Where Music saves songs from the server, each as `<name>.part` until it is whole.
pub const SONGS: &str = "/mnt/SDCARD/Music/Downloaded";
/// How an update is going (written by `saran-update`).
pub const UPDATE: &str = "/tmp/saran-update";

/// Written to in the last `secs`: a download that hangs, or a program that died, is not busy.
fn fresh(p: &Path, secs: u64) -> bool {
    let age = |t: SystemTime| t.elapsed().unwrap_or_default();
    p.metadata().and_then(|m| m.modified()).is_ok_and(|t| age(t) < Duration::from_secs(secs))
}

/// Songs are being saved in `dir`. Between two songs there is no .part file for a moment, but
/// the folder has just changed.
fn saving(dir: &Path, secs: u64) -> bool {
    fresh(dir, secs.min(20)) || std::fs::read_dir(dir).is_ok_and(|d| d.flatten().any(|e| e.path().extension().is_some_and(|x| x == "part") && fresh(&e.path(), secs)))
}

fn updating_by(file: &Path) -> bool {
    let t = std::fs::read_to_string(file).unwrap_or_default();
    // (unpacking is one long step)
    t.starts_with("getting") && fresh(file, 60) || t.starts_with("installing") && fresh(file, 300)
}

pub fn songs() -> bool {
    saving(Path::new(SONGS), 60)
}

pub fn updating() -> bool {
    updating_by(Path::new(UPDATE))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn old(p: &Path, secs: u64) {
        std::fs::File::open(p).unwrap().set_modified(SystemTime::now() - Duration::from_secs(secs)).unwrap();
    }

    #[test]
    fn only_work_that_moves_counts() {
        let d = std::env::temp_dir().join(format!("saran-busy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert!(!saving(&d, 60), "no folder");
        std::fs::create_dir_all(&d).unwrap();
        let part = d.join("a.flac.part");
        std::fs::write(&part, "x").unwrap();
        old(&d, 500);
        assert!(saving(&d, 60), "a song is coming in");
        old(&part, 90);
        assert!(!saving(&d, 60), "it hangs");
        let s = d.join("status");
        std::fs::write(&s, "getting 40").unwrap();
        assert!(updating_by(&s));
        old(&s, 90);
        assert!(!updating_by(&s), "the updater died");
        std::fs::write(&s, "installing Unpacking").unwrap();
        old(&s, 90);
        assert!(updating_by(&s), "a long step");
        std::fs::write(&s, "failed No connection").unwrap();
        assert!(!updating_by(&s));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
