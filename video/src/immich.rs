//! A video of your own Immich library, by its id.
use saranpod_hw::conf;
use std::sync::Arc;
use std::time::Duration;

/// An id goes into an address: letters, digits and dashes only.
fn safe(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn agent() -> ureq::Agent {
    // no redirects: the key must never follow one to another address
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(3)).timeout_read(Duration::from_secs(20)).redirects(0).build()
}

/// Ask Immich for the video, or the part of it that is wanted.
fn ask(a: &ureq::Agent, base: &str, id: &str, range: &str) -> Result<ureq::Response, String> {
    let key = conf::account("immich_key").ok_or("Immich isn't set up")?;
    match a.get(&format!("{base}/api/assets/{id}/video/playback")).set("x-api-key", &key).set("Range", range).call() {
        Ok(r) if r.status() < 300 => Ok(r),
        Ok(r) => Err(format!("The address answers with {}", r.status())),
        Err(ureq::Error::Status(401 | 403, _)) => Err("The Immich key needs asset.view".into()),
        Err(ureq::Error::Status(404, _)) => Err("Immich has no video for this one yet".into()),
        Err(ureq::Error::Status(c, _)) => Err(format!("Immich error {c}")),
        Err(_) => Err("Can't reach Immich".into()),
    }
}

/// The address the player reads `id` from, once Immich has answered at one of its addresses.
pub fn open(id: &str) -> Result<String, String> {
    if !safe(id) {
        return Err("Not a video".into());
    }
    let a = agent();
    let mut said = "Immich isn't set up".to_string();
    let bases = ["immich_url", "immich_public"].iter().filter_map(|k| conf::account(k)).map(|v| conf::address(&v));
    let base = bases.into_iter().find(|b| ask(&a, b, id, "bytes=0-1").map_err(|e| said = e).is_ok()).ok_or(said)?;
    let id = id.to_string();
    crate::relay::address(Arc::new(move |from, to| ask(&a, &base, &id, &format!("bytes={from}-{to}"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_ids_go_into_an_address() {
        assert!(safe("3f2a-11"));
        for bad in ["", "../albums", "a/b", "a?b", "a b"] {
            assert!(!safe(bad), "{bad}");
        }
    }
}
