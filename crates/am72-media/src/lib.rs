//! FFmpeg decode, subtitles, watermark overlay. Phase 7.
//!
//! Scaffolded in Phase 1: the crate exists, the dependency direction is fixed,
//! and every entry point returns `Code::NotImplemented` so nothing can silently
//! appear to work before its phase.
#![deny(unsafe_code)]

#[cfg(windows)]
pub mod mpv;
#[cfg(windows)]
pub mod pdf;
#[cfg(windows)]
pub mod video;

use am72_core::{Am72Error, Code};

/// Marker for an entry point that belongs to a later phase.
pub fn not_yet() -> Am72Error {
    Am72Error::error(Code::NotImplemented)
}

#[cfg(test)]
mod tests {
    #[test]
    fn scaffold_reports_not_implemented() {
        assert_eq!(super::not_yet().code(), am72_core::Code::NotImplemented);
    }
}
