//! How many times a code has been used on this machine.
//!
//! A play limit can only be counted where the plays happen, so the count lives
//! in `%LOCALAPPDATA%/UDRM_Runtime/plays/`, one small file per code. It is a
//! speed bump, not a lock: someone who deletes the file gets their plays back.
//! The honest limit is the expiry date and the machine binding.

use std::path::{Path, PathBuf};

use am72_core::{Am72Error, Code};
use sha2::{Digest, Sha256};

/// Count one play of `code` and refuse when the code is used up.
///
/// Returns the number of plays used, counting this one. `max_plays` of zero
/// means unlimited, and nothing is written.
pub fn register_play(code: &str, max_plays: u32) -> Result<u32, Am72Error> {
    let base = match std::env::var("LOCALAPPDATA") {
        Ok(dir) if !dir.trim().is_empty() => PathBuf::from(dir).join("UDRM_Runtime").join("plays"),
        _ => std::env::temp_dir().join("UDRM_Runtime").join("plays"),
    };
    register_in(&base, code, max_plays)
}

/// The same count against an explicit directory, so a test can watch it work.
pub fn register_in(base: &Path, code: &str, max_plays: u32) -> Result<u32, Am72Error> {
    if max_plays == 0 {
        return Ok(0);
    }
    std::fs::create_dir_all(base).map_err(|error| {
        Am72Error::error(Code::RuntimeUnavailable).with_detail(format!("plays dir: {error}"))
    })?;
    let path = base.join(format!("{}.txt", digest(code)));
    let used: u32 =
        std::fs::read_to_string(&path).ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0);
    if used >= max_plays {
        return Err(Am72Error::error(Code::TokenPlays)
            .with_detail(format!("this code has been used {used} of {max_plays} times")));
    }
    let now = used + 1;
    std::fs::write(&path, now.to_string()).map_err(|error| {
        Am72Error::error(Code::RuntimeUnavailable).with_detail(format!("plays file: {error}"))
    })?;
    Ok(now)
}

fn digest(code: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(code.trim().as_bytes());
    let out = hasher.finalize();
    let mut text = String::with_capacity(32);
    for byte in &out[..16] {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_play_limit_stops_after_the_last_allowed_play() -> Result<(), Box<dyn std::error::Error>> {
        let base = std::env::temp_dir().join(format!("am72-plays-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let code = "LIFE-AAAA-BBBB-CCCC-DDDD-EEEE-FFFF";
        assert_eq!(register_in(&base, code, 2)?, 1);
        assert_eq!(register_in(&base, code, 2)?, 2);
        let refused = register_in(&base, code, 2).err().ok_or("the third play was allowed")?;
        assert_eq!(refused.code(), Code::TokenPlays);
        // A different code has its own count.
        assert_eq!(register_in(&base, "LIFE-1111-2222-3333-4444-5555-6666", 2)?, 1);
        // Zero means unlimited and writes nothing.
        assert_eq!(register_in(&base, code, 0)?, 0);
        let _ = std::fs::remove_dir_all(&base);
        Ok(())
    }
}
