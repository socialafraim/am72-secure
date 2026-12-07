//! Core types shared by every AM72 Secure crate: error codes, secret containers,
//! versioning and the minimal log sink.
//!
//! Phase 1 scaffold. No cryptography lives here and none may be added here.
#![forbid(unsafe_code)]

pub mod error;
pub mod log;
pub mod secret;
pub mod version;

pub use error::{Am72Error, Code, Severity};
pub use secret::Secret;
pub use version::{version_string, VERSION};
