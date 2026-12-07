//! Anti-clock-rollback state.
//!
//! The player remembers the highest clock value it has ever seen, in two places
//! that must agree, and refuses to run when the system clock is behind it - or
//! behind the package's creation date. Records are HMAC-signed with the package's
//! auth secret, so editing the registry or the file does not move the watermark
//! (ADR-0010, from the owner's blueprint).
//!
//! Storage sits behind [`StateStore`] so the rule itself is testable without a
//! registry, and so the Windows build and the tests exercise the same logic.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use am72_core::{Am72Error, Code};
use am72_crypto::{sign_clock_record, verify_clock_record, CLOCK_TOLERANCE_SECS};

/// One place the watermark is kept.
pub trait StateStore {
    /// The stored record, if any.
    fn read(&self) -> Option<String>;
    /// Persist a new record. Failures are not fatal: the other store still holds
    /// the watermark, and refusing to play because a write failed would be worse.
    fn write(&self, record: &str);
}

/// A record in a file, used for the hidden state file under the user's local
/// application data.
#[derive(Debug, Clone)]
pub struct FileStore {
    path: PathBuf,
}

impl FileStore {
    /// Store the record at `path`.
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self { path: path.as_ref().to_path_buf() }
    }

    /// The default location: `%LOCALAPPDATA%\AM72\clock.state`, or the current
    /// directory when the variable is missing.
    pub fn default_path() -> PathBuf {
        let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
        Path::new(&base).join("AM72").join("clock.state")
    }

    /// Where this store writes.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl StateStore for FileStore {
    fn read(&self) -> Option<String> {
        std::fs::read_to_string(&self.path).ok()
    }

    fn write(&self, record: &str) {
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&self.path, record);
    }
}

/// The watermark in the registry, under the current user.
#[cfg(windows)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RegistryStore;

#[cfg(windows)]
impl StateStore for RegistryStore {
    fn read(&self) -> Option<String> {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = hkcu.open_subkey(REG_PATH).ok()?;
        key.get_value::<String, _>("LastVerifiedSync").ok()
    }

    fn write(&self, record: &str) {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok((key, _)) = hkcu.create_subkey(REG_PATH) {
            let _ = key.set_value("LastVerifiedSync", &record.to_string());
        }
    }
}

/// Registry path the watermark is kept under.
#[cfg(windows)]
pub const REG_PATH: &str = r"Software\AM72\SystemState";

/// Check the clock against every store and advance the watermark.
///
/// `now` and `created_ts` are Unix seconds; `created_ts` of 0 means the package
/// does not record a creation time.
pub fn check_and_advance(
    auth_secret: &[u8; 32],
    created_ts: u64,
    now: u64,
    stores: &[&dyn StateStore],
) -> Result<(), Am72Error> {
    if created_ts > 0 && now.saturating_add(CLOCK_TOLERANCE_SECS) < created_ts {
        return Err(Am72Error::error(Code::TokenExpired)
            .with_detail("system clock is older than the package"));
    }

    let mut highest = 0u64;
    for store in stores {
        if let Some(record) = store.read() {
            if let Some(ts) = verify_clock_record(auth_secret, &record) {
                highest = highest.max(ts);
            }
        }
    }

    if now.saturating_add(CLOCK_TOLERANCE_SECS) < highest {
        return Err(
            Am72Error::error(Code::TokenExpired).with_detail("system clock was moved backwards")
        );
    }

    let record = sign_clock_record(auth_secret, highest.max(now));
    for store in stores {
        store.write(&record);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use am72_crypto::derive_secrets;

    #[derive(Default)]
    struct MemoryStore {
        record: std::cell::RefCell<Option<String>>,
    }

    impl StateStore for MemoryStore {
        fn read(&self) -> Option<String> {
            self.record.borrow().clone()
        }
        fn write(&self, record: &str) {
            *self.record.borrow_mut() = Some(record.to_string());
        }
    }

    fn secret() -> [u8; 32] {
        derive_secrets("master").0
    }

    #[test]
    fn a_fresh_machine_records_the_time() -> Result<(), Box<dyn std::error::Error>> {
        let store = MemoryStore::default();
        check_and_advance(&secret(), 0, 1_000, &[&store])?;
        let written = store.read().ok_or("no record written")?;
        assert_eq!(verify_clock_record(&secret(), &written), Some(1_000));
        Ok(())
    }

    #[test]
    fn a_rollback_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let store = MemoryStore::default();
        check_and_advance(&secret(), 0, 10_000, &[&store])?;
        let refused = check_and_advance(&secret(), 0, 5_000, &[&store]);
        assert_eq!(refused.map_err(|e| e.code()), Err(Code::TokenExpired));
        Ok(())
    }

    #[test]
    fn small_skew_is_tolerated() -> Result<(), Box<dyn std::error::Error>> {
        let store = MemoryStore::default();
        check_and_advance(&secret(), 0, 10_000, &[&store])?;
        check_and_advance(&secret(), 0, 10_000 - CLOCK_TOLERANCE_SECS + 1, &[&store])?;
        Ok(())
    }

    #[test]
    fn a_clock_older_than_the_package_is_refused() {
        let store = MemoryStore::default();
        let refused = check_and_advance(&secret(), 10_000, 5_000, &[&store]);
        assert_eq!(refused.map_err(|e| e.code()), Err(Code::TokenExpired));
    }

    #[test]
    fn a_tampered_record_does_not_hold_the_watermark() -> Result<(), Box<dyn std::error::Error>> {
        let store = MemoryStore::default();
        check_and_advance(&secret(), 0, 10_000, &[&store])?;
        store.write("999999|00ff");
        // A forged record is ignored, so an earlier clock is accepted again.
        check_and_advance(&secret(), 0, 6_000, &[&store])?;
        Ok(())
    }

    #[test]
    fn the_file_store_roundtrips() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join("am72-state-test");
        let _ = std::fs::remove_dir_all(&dir);
        let store = FileStore::new(dir.join("clock.state"));
        check_and_advance(&secret(), 0, 42, &[&store])?;
        let written = store.read().ok_or("no record written")?;
        assert_eq!(verify_clock_record(&secret(), &written), Some(42));
        Ok(())
    }
}
