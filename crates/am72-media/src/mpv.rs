//! The smallest possible conversation with libmpv: load the unpacked DLL, make a
//! handle, ask it for its version.
//!
//! The DLL is loaded at run time rather than linked, because the engine only
//! exists on disk after the player unpacks it on the first video (see
//! `video::ensure_mpv`). Linking against it would make the player refuse to
//! start on a machine that has never opened a video.

#![allow(unsafe_code)]

use std::path::Path;

use am72_core::{Am72Error, Code};

/// The handful of entry points needed to prove the engine is alive.
struct Bindings {
    _library: libloading::Library,
    api_version: unsafe extern "C" fn() -> u64,
    create: unsafe extern "C" fn() -> *mut std::ffi::c_void,
    initialize: unsafe extern "C" fn(*mut std::ffi::c_void) -> i32,
    terminate: unsafe extern "C" fn(*mut std::ffi::c_void),
}

/// An initialised mpv handle.
pub struct Engine {
    bindings: Bindings,
    handle: *mut std::ffi::c_void,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine").field("api_version", &self.api_version()).finish()
    }
}

impl Engine {
    /// Load the engine from the unpacked DLL and start it.
    pub fn open(dll: &Path) -> Result<Self, Am72Error> {
        let unavailable = || Am72Error::error(Code::RuntimeUnavailable);

        // SAFETY: loading a DLL we unpacked ourselves and verified by hash; every
        // symbol is looked up by name and the types below match mpv's C API.
        unsafe {
            let library = libloading::Library::new(dll).map_err(|error| {
                unavailable().with_detail(format!("load {}: {error}", dll.display()))
            })?;
            let api_version = *library
                .get::<unsafe extern "C" fn() -> u64>(b"mpv_client_api_version\0")
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let create = *library
                .get::<unsafe extern "C" fn() -> *mut std::ffi::c_void>(b"mpv_create\0")
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let initialize = *library
                .get::<unsafe extern "C" fn(*mut std::ffi::c_void) -> i32>(b"mpv_initialize\0")
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let terminate = *library
                .get::<unsafe extern "C" fn(*mut std::ffi::c_void)>(b"mpv_terminate_destroy\0")
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;

            let bindings =
                Bindings { _library: library, api_version, create, initialize, terminate };
            let handle = (bindings.create)();
            if handle.is_null() {
                return Err(unavailable().with_detail("mpv_create returned null"));
            }
            let engine = Engine { bindings, handle };
            let status = (engine.bindings.initialize)(engine.handle);
            if status < 0 {
                return Err(unavailable().with_detail(format!("mpv_initialize: {status}")));
            }
            Ok(engine)
        }
    }

    /// mpv's client API version, packed as major << 16 | minor.
    pub fn api_version(&self) -> u64 {
        // SAFETY: the function pointer came from the loaded library.
        unsafe { (self.bindings.api_version)() }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: the handle came from mpv_create and is destroyed once.
        unsafe { (self.bindings.terminate)(self.handle) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unpacked_engine_starts_and_reports_its_api_version(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dll = crate::video::ensure_mpv()?;
        let engine = Engine::open(&dll)?;
        let version = engine.api_version();
        let major = version >> 16;
        let minor = version & 0xffff;
        assert!(major >= 2, "mpv client api {major}.{minor} is older than 2.0");
        Ok(())
    }
}
