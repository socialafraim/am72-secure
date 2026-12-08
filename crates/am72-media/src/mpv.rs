//! The conversation with libmpv: load the unpacked DLL, make a handle, hand it an
//! OpenGL context to draw into, and drive playback through commands.
//!
//! The DLL is loaded at run time rather than linked, because the engine only
//! exists on disk after the player unpacks it on the first video (see
//! `video::ensure_mpv`). Linking against it would make the player refuse to
//! start on a machine that has never opened a video.

#![allow(unsafe_code)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;

use am72_core::{Am72Error, Code};

/// The handful of entry points needed to prove the engine is alive.
struct Bindings {
    _library: libloading::Library,
    api_version: unsafe extern "C" fn() -> u64,
    create: unsafe extern "C" fn() -> *mut c_void,
    initialize: unsafe extern "C" fn(*mut c_void) -> c_int,
    terminate: unsafe extern "C" fn(*mut c_void),
    set_option_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    command: unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int,
    get_property_string: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
    free: unsafe extern "C" fn(*mut c_void),
    render_context_create:
        unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvRenderParam) -> c_int,
    render_context_set_update_callback:
        unsafe extern "C" fn(*mut c_void, Option<extern "C" fn(*mut c_void)>, *mut c_void),
    render_context_render: unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int,
    render_context_report_swap: unsafe extern "C" fn(*mut c_void),
    render_context_free: unsafe extern "C" fn(*mut c_void),
}

/// One entry of the parameter list mpv takes for rendering. The C API passes a
/// NULL-terminated array of these.
#[repr(C)]
#[derive(Debug)]
pub struct MpvRenderParam {
    kind: c_int,
    data: *mut c_void,
}

/// The OpenGL entry point mpv calls to reach the host's GL functions.
#[repr(C)]
struct OpenGlInitParams {
    get_proc_address: Option<extern "C" fn(*mut c_void, *const c_char) -> *mut c_void>,
    get_proc_address_ctx: *mut c_void,
}

/// The framebuffer mpv draws one video frame into.
#[repr(C)]
struct OpenGlFbo {
    fbo: c_int,
    width: c_int,
    height: c_int,
    internal_format: c_int,
}

const RENDER_PARAM_INVALID: c_int = 0;
const RENDER_PARAM_API_TYPE: c_int = 1;
const RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const RENDER_PARAM_OPENGL_FBO: c_int = 3;
const RENDER_PARAM_FLIP_Y: c_int = 6;
const RENDER_API_TYPE_OPENGL: &[u8] = b"opengl\0";

/// An initialised mpv handle.
pub struct Engine {
    bindings: std::sync::Arc<Bindings>,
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
        Self::open_with(dll, &[])
    }

    /// Load the engine and start it with the given options already set. Options
    /// have to be in place before initialisation, which is why they are passed
    /// here instead of being set afterwards.
    pub fn open_with(dll: &Path, options: &[(&str, &str)]) -> Result<Self, Am72Error> {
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
                .get::<unsafe extern "C" fn(*mut c_void)>(b"mpv_terminate_destroy\0")
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let set_option_string = *library
                .get::<unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int>(
                    b"mpv_set_option_string\0",
                )
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let command = *library
                .get::<unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int>(
                    b"mpv_command\0",
                )
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let get_property_string = *library
                .get::<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char>(
                    b"mpv_get_property_string\0",
                )
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let free = *library
                .get::<unsafe extern "C" fn(*mut c_void)>(b"mpv_free\0")
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let render_context_create =
                *library
                    .get::<unsafe extern "C" fn(
                        *mut *mut c_void,
                        *mut c_void,
                        *mut MpvRenderParam,
                    ) -> c_int>(b"mpv_render_context_create\0")
                    .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let render_context_set_update_callback =
                *library
                    .get::<unsafe extern "C" fn(
                        *mut c_void,
                        Option<extern "C" fn(*mut c_void)>,
                        *mut c_void,
                    )>(b"mpv_render_context_set_update_callback\0")
                    .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let render_context_render = *library
                .get::<unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int>(
                    b"mpv_render_context_render\0",
                )
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let render_context_report_swap = *library
                .get::<unsafe extern "C" fn(*mut c_void)>(b"mpv_render_context_report_swap\0")
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;
            let render_context_free = *library
                .get::<unsafe extern "C" fn(*mut c_void)>(b"mpv_render_context_free\0")
                .map_err(|error| unavailable().with_detail(format!("symbol: {error}")))?;

            let bindings = Bindings {
                _library: library,
                api_version,
                create,
                initialize,
                terminate,
                set_option_string,
                command,
                get_property_string,
                free,
                render_context_create,
                render_context_set_update_callback,
                render_context_render,
                render_context_report_swap,
                render_context_free,
            };
            let handle = (bindings.create)();
            if handle.is_null() {
                return Err(unavailable().with_detail("mpv_create returned null"));
            }
            let engine = Engine { bindings: std::sync::Arc::new(bindings), handle };
            for (name, value) in options {
                let status = engine.set_option(name, value)?;
                if status < 0 {
                    return Err(unavailable()
                        .with_detail(format!("mpv_set_option_string {name}={value}: {status}")));
                }
            }
            let status = (engine.bindings.initialize)(engine.handle);
            if status < 0 {
                return Err(unavailable().with_detail(format!("mpv_initialize: {status}")));
            }
            Ok(engine)
        }
    }

    /// Set one option. Before initialisation this is the only way to configure
    /// the engine; afterwards mpv wants commands instead.
    fn set_option(&self, name: &str, value: &str) -> Result<c_int, Am72Error> {
        let name = CString::new(name).map_err(|_| {
            Am72Error::error(Code::RuntimeUnavailable).with_detail("option name has a NUL")
        })?;
        let value = CString::new(value).map_err(|_| {
            Am72Error::error(Code::RuntimeUnavailable).with_detail("option value has a NUL")
        })?;
        // SAFETY: the handle is live and both strings outlive the call.
        Ok(unsafe { (self.bindings.set_option_string)(self.handle, name.as_ptr(), value.as_ptr()) })
    }

    /// Run one mpv command, for example `loadfile` or `seek`.
    pub fn command(&self, arguments: &[&str]) -> Result<(), Am72Error> {
        let mut owned = Vec::with_capacity(arguments.len() + 1);
        for argument in arguments {
            owned.push(CString::new(*argument).map_err(|_| {
                Am72Error::error(Code::RuntimeUnavailable).with_detail("command has a NUL")
            })?);
        }
        let mut pointers: Vec<*const c_char> = owned.iter().map(|value| value.as_ptr()).collect();
        pointers.push(std::ptr::null());
        // SAFETY: the handle is live and the NULL-terminated array outlives the call.
        let status = unsafe { (self.bindings.command)(self.handle, pointers.as_ptr()) };
        if status < 0 {
            return Err(Am72Error::error(Code::RuntimeUnavailable)
                .with_detail(format!("mpv_command {:?}: {status}", arguments.first())));
        }
        Ok(())
    }

    /// Read one property as text, for example `time-pos` or `duration`.
    /// Nothing is returned when mpv has no value yet, which is normal before the
    /// first frame arrives.
    pub fn property(&self, name: &str) -> Option<String> {
        let name = CString::new(name).ok()?;
        // SAFETY: the handle is live; mpv returns a string it owns, which is
        // copied out and then handed back with mpv_free.
        unsafe {
            let raw = (self.bindings.get_property_string)(self.handle, name.as_ptr());
            if raw.is_null() {
                return None;
            }
            let text = CStr::from_ptr(raw).to_string_lossy().to_string();
            (self.bindings.free)(raw as *mut c_void);
            Some(text)
        }
    }

    /// Read one property as a number.
    pub fn number(&self, name: &str) -> Option<f64> {
        self.property(name).and_then(|text| text.trim().parse().ok())
    }

    /// Hand mpv an OpenGL context so it can draw frames into our framebuffer
    /// instead of opening a window of its own.
    ///
    /// # Safety
    /// `get_proc_address` must be the host GL loader for the context that is
    /// current on the calling thread, and that context must stay current for the
    /// renderer's lifetime.
    pub unsafe fn renderer(
        &self,
        get_proc_address: extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
        get_proc_address_ctx: *mut c_void,
    ) -> Result<Renderer, Am72Error> {
        let unavailable = || Am72Error::error(Code::RuntimeUnavailable);
        let mut init =
            OpenGlInitParams { get_proc_address: Some(get_proc_address), get_proc_address_ctx };
        let mut api_type = RENDER_API_TYPE_OPENGL.as_ptr() as *mut c_void;
        let mut params = [
            MpvRenderParam {
                kind: RENDER_PARAM_API_TYPE,
                data: &mut api_type as *mut *mut c_void as *mut c_void,
            },
            MpvRenderParam {
                kind: RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: &mut init as *mut OpenGlInitParams as *mut c_void,
            },
            MpvRenderParam { kind: RENDER_PARAM_INVALID, data: std::ptr::null_mut() },
        ];
        let mut context: *mut c_void = std::ptr::null_mut();
        // SAFETY: parameter list is NULL-terminated and every data pointer stays
        // valid for the duration of the call.
        let status = unsafe {
            (self.bindings.render_context_create)(&mut context, self.handle, params.as_mut_ptr())
        };
        if status < 0 || context.is_null() {
            return Err(unavailable().with_detail(format!("mpv_render_context_create: {status}")));
        }
        Ok(Renderer { context, bindings: std::sync::Arc::clone(&self.bindings) })
    }

    /// mpv's client API version, packed as major << 16 | minor.
    pub fn api_version(&self) -> u64 {
        // SAFETY: the function pointer came from the loaded library.
        unsafe { (self.bindings.api_version)() }
    }
}

/// mpv's render context: draws one video frame into a framebuffer we own, so the
/// picture lands inside our window and never in a window of mpv's own.
pub struct Renderer {
    context: *mut c_void,
    bindings: std::sync::Arc<Bindings>,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer").finish_non_exhaustive()
    }
}

impl Renderer {
    /// Ask mpv to wake the host when a new frame is ready. The callback runs on
    /// an mpv thread, so it must only signal, never touch the UI.
    ///
    /// # Safety
    /// `data` is handed back to `callback` untouched; it must stay valid for as
    /// long as the render context lives.
    pub unsafe fn set_update_callback(
        &self,
        callback: extern "C" fn(*mut c_void),
        data: *mut c_void,
    ) {
        // SAFETY: the context is live; mpv copies both values.
        unsafe {
            (self.bindings.render_context_set_update_callback)(self.context, Some(callback), data)
        }
    }

    /// Draw the current frame into `fbo`. `flip_y` is 0 because GL framebuffers
    /// are already bottom-up.
    pub fn render(&self, fbo: u32, width: u32, height: u32) -> Result<(), Am72Error> {
        let mut target = OpenGlFbo {
            fbo: fbo as c_int,
            width: width as c_int,
            height: height as c_int,
            internal_format: 0,
        };
        let mut flip: c_int = 0;
        let mut params = [
            MpvRenderParam {
                kind: RENDER_PARAM_OPENGL_FBO,
                data: &mut target as *mut OpenGlFbo as *mut c_void,
            },
            MpvRenderParam {
                kind: RENDER_PARAM_FLIP_Y,
                data: &mut flip as *mut c_int as *mut c_void,
            },
            MpvRenderParam { kind: RENDER_PARAM_INVALID, data: std::ptr::null_mut() },
        ];
        // SAFETY: parameter list is NULL-terminated; mpv draws on the current GL context.
        let status =
            unsafe { (self.bindings.render_context_render)(self.context, params.as_mut_ptr()) };
        if status < 0 {
            return Err(Am72Error::error(Code::RuntimeUnavailable)
                .with_detail(format!("mpv_render_context_render: {status}")));
        }
        // SAFETY: the context is live.
        unsafe { (self.bindings.render_context_report_swap)(self.context) };
        Ok(())
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: the context came from mpv_render_context_create and is freed once.
        unsafe { (self.bindings.render_context_free)(self.context) }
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
