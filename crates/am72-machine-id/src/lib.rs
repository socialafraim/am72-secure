//! Device identity: the machine tag the owner and the recipient exchange.
//!
//! The tag is `HWID-XXXX-XXXX-XXXX-XXXX`: the first 16 hex characters of
//! `SHA-256(MachineGuid | volume serial)`, in the shape the owner's blueprint
//! asks for (ADR-0010). It is stable across reboots, differs between machines,
//! and carries no secret - the owner needs it to mint an activation code bound
//! to one machine.

#![deny(unsafe_code)]

use am72_core::{Am72Error, Code};
use sha2::{Digest, Sha256};

/// Build the machine tag from its two inputs. The MachineGuid is trimmed and
/// upper-cased first so a differently cased or padded registry value cannot
/// produce a second tag for the same machine.
pub fn tag_from_parts(machine_guid: &str, volume_serial: u32) -> String {
    let mut hasher = Sha256::new();
    hasher.update(machine_guid.trim().to_uppercase().as_bytes());
    hasher.update(b"|");
    hasher.update(format!("{volume_serial:#010x}").as_bytes());
    let digest = hasher.finalize();
    let hexed = hex::encode_upper(&digest[..8]);
    format!(
        "HWID-{}-{}-{}-{}",
        &hexed[0..4],
        &hexed[4..8],
        &hexed[8..12],
        &hexed[12..16]
    )
}

/// Read this machine's tag.
#[cfg(windows)]
pub fn tag() -> Result<String, Am72Error> {
    let guid = win::machine_guid().ok_or_else(|| device_error("MachineGuid unavailable"))?;
    let serial =
        win::volume_serial("C:\\").ok_or_else(|| device_error("volume serial unavailable"))?;
    Ok(tag_from_parts(&guid, serial))
}

/// Read this machine's tag. The tag is derived from Windows state, so other
/// platforms report that the entry point belongs to a later phase.
#[cfg(not(windows))]
pub fn tag() -> Result<String, Am72Error> {
    Err(Am72Error::error(Code::NotImplemented).with_detail("device tag requires Windows"))
}

fn device_error(detail: &str) -> Am72Error {
    Am72Error::error(Code::TokenDevice).with_detail(detail)
}

#[cfg(windows)]
mod win {
    //! The only unsafe code in this crate: one read-only Win32 call. The
    //! registry read goes through `winreg`, which is safe.

    pub fn machine_guid() -> Option<String> {
        use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
        use winreg::RegKey;

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let key = hklm
            .open_subkey_with_flags(
                r"SOFTWARE\Microsoft\Cryptography",
                KEY_READ | KEY_WOW64_64KEY,
            )
            .ok()?;
        key.get_value::<String, _>("MachineGuid").ok()
    }

    #[allow(unsafe_code)]
    pub fn volume_serial(root: &str) -> Option<u32> {
        use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW;

        let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let mut serial: u32 = 0;
        // SAFETY: `wide` is a NUL-terminated UTF-16 buffer that outlives the call,
        // and every optional out-parameter is either null or `&mut serial`.
        let ok = unsafe {
            GetVolumeInformationW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                0,
                &mut serial,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        if ok == 0 {
            None
        } else {
            Some(serial)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tag_from_parts;

    #[test]
    fn tag_has_the_owner_shape() {
        let tag = tag_from_parts("2f4c1a90-1b7e-4a11-9a5f-0c2f9a1d7e33", 0x1a2b_3c4d);
        assert!(tag.starts_with("HWID-"), "tag was {tag}");
        assert_eq!(tag.len(), 24, "tag was {tag}");
        let groups: Vec<&str> = tag.split('-').collect();
        assert_eq!(groups.len(), 5);
        assert_eq!(groups[0], "HWID");
        for group in &groups[1..] {
            assert_eq!(group.len(), 4);
            assert!(group
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase()));
        }
    }

    #[test]
    fn tag_is_stable_and_case_insensitive() {
        let a = tag_from_parts("2f4c1a90-1b7e-4a11-9a5f-0c2f9a1d7e33", 7);
        let b = tag_from_parts("  2F4C1A90-1B7E-4A11-9A5F-0C2F9A1D7E33 ", 7);
        assert_eq!(a, b);
    }

    #[test]
    fn different_machines_get_different_tags() {
        let a = tag_from_parts("guid-a", 1);
        let b = tag_from_parts("guid-b", 1);
        let c = tag_from_parts("guid-a", 2);
        assert_ne!(a, b);
        assert_ne!(a, c);
    }
}
