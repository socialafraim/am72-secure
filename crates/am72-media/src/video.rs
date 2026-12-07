//! Video drawn inside the player's own window.
//!
//! The engine is libmpv. It decodes into a framebuffer we own, and the window
//! paints that framebuffer as a texture, so the capture shield and the moving
//! watermark apply to the picture and the loopback address never leaves the
//! process (ADR-0012). The system player is never used.
//!
//! libmpv is a 116 MB DLL, so what is embedded is the 31 MB compressed package
//! from `vendor/mpv/`; it is unpacked once into `%LOCALAPPDATA%\UDRM_Runtime\`
//! and checked against its SHA-256 before it is loaded.

use std::io::Cursor;
use std::path::PathBuf;

use am72_core::{Am72Error, Code};
use sha2::{Digest, Sha256};

/// The whole dev package, from `vendor/mpv/`.
pub const MPV_ARCHIVE: &[u8] = include_bytes!("../../../vendor/mpv/libmpv-2-20261108.7z");

/// The DLL inside that archive.
pub const MPV_DLL_SHA256: &str = "cd99c0f06abd0090a4d216f24755aefa2d7cc594b623959dce961dc52333cd46";

const MPV_DLL_NAME: &str = "libmpv-2.dll";

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Unpack libmpv once into the runtime folder, verify it, and return its path.
pub fn ensure_mpv() -> Result<PathBuf, Am72Error> {
    // One unpack at a time: two threads writing the same 116 MB file at once is
    // how the pdfium test failed before, and the same trap is here.
    let guard = match crate::pdf::UNPACK_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let dir = crate::pdf::runtime_dir();
    std::fs::create_dir_all(&dir).map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    let dll = dir.join(MPV_DLL_NAME);

    let matches = std::fs::read(&dll).is_ok_and(|bytes| sha256_hex(&bytes) == MPV_DLL_SHA256);
    if !matches {
        unpack_dll(&dir)?;
    }

    let written = std::fs::read(&dll).map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    if sha256_hex(&written) != MPV_DLL_SHA256 {
        return Err(Am72Error::error(Code::RuntimeUnavailable)
            .with_detail("the unpacked libmpv-2.dll does not match its recorded hash"));
    }
    crate::pdf::put_on_dll_path(&dir)?;
    drop(guard);
    Ok(dll)
}

fn unpack_dll(dir: &std::path::Path) -> Result<(), Am72Error> {
    let staging = dir.join(format!("{MPV_DLL_NAME}.new"));
    let file =
        std::fs::File::create(&staging).map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    let mut writer = std::io::BufWriter::new(file);

    let mut reader = sevenz_rust::SevenZReader::new(
        Cursor::new(MPV_ARCHIVE),
        MPV_ARCHIVE.len() as u64,
        sevenz_rust::Password::empty(),
    )
    .map_err(|error| {
        Am72Error::error(Code::RuntimeUnavailable).with_detail(format!("7z: {error}"))
    })?;

    let mut found = false;
    reader
        .for_each_entries(|entry, input| {
            if !entry.name().ends_with(MPV_DLL_NAME) {
                return Ok(true);
            }
            found = true;
            std::io::copy(input, &mut writer)
                .map_err(|error| sevenz_rust::Error::Other(format!("write: {error}").into()))?;
            Ok(false)
        })
        .map_err(|error| {
            Am72Error::error(Code::RuntimeUnavailable).with_detail(format!("7z: {error}"))
        })?;

    if !found {
        return Err(Am72Error::error(Code::RuntimeUnavailable)
            .with_detail("the mpv archive has no libmpv-2.dll"));
    }
    std::fs::rename(&staging, dir.join(MPV_DLL_NAME))
        .map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_unpacks_into_the_runtime_folder_with_the_right_hash(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dll = ensure_mpv()?;
        assert_eq!(dll.file_name().and_then(|n| n.to_str()), Some(MPV_DLL_NAME));
        assert!(dll.starts_with(crate::pdf::runtime_dir()), "unpacked outside the runtime folder");
        let bytes = std::fs::read(&dll)?;
        assert_eq!(sha256_hex(&bytes), MPV_DLL_SHA256);
        // A Windows DLL, not a truncated write.
        assert!(bytes.starts_with(b"MZ"), "the unpacked file is not a DLL");
        assert!(bytes.len() > 100_000_000, "the unpacked DLL is too small: {}", bytes.len());
        Ok(())
    }
}
