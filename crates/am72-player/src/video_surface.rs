//! The video surface: mpv decodes, this window paints.
//!
//! mpv is given an OpenGL context that belongs to this window, so it draws each
//! frame into a framebuffer we own instead of opening a window of its own. The
//! frame is read back into an egui texture and painted inside the player, which
//! is what keeps the capture shield and the watermark on top of the picture
//! (ADR-0012). Audio comes out of the same process; nothing is ever handed to
//! the system player.

#![allow(unsafe_code)]

use std::ffi::{c_char, c_void, CStr};

use am72_core::{Am72Error, Code};
use am72_media::mpv::{Engine, Renderer};
use eframe::egui;
use eframe::glow;
use eframe::glow::HasContext;

/// Widest frame we ask mpv to draw. Above this the read-back costs more than the
/// picture gains on a lecture recording.
const MAX_WIDTH: u32 = 1280;

/// One open video: the engine, the framebuffer it draws into, and the texture
/// the window paints.
pub struct VideoSurface {
    // Dropped in this order: the renderer frees its context before the engine
    // goes away, and the stream outlives both because mpv is still reading it.
    renderer: Renderer,
    engine: Engine,
    _stream: am72_stream::MemoryStream,
    framebuffer: glow::Framebuffer,
    /// The colour attachment the framebuffer draws into. Kept so the pair stays
    /// alive together; mpv writes through the framebuffer, not through this name.
    _color: glow::Texture,
    texture: egui::TextureHandle,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl std::fmt::Debug for VideoSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoSurface")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl VideoSurface {
    /// Unpack the engine if this machine has never played a video, start it, and
    /// point it at the in-memory stream.
    pub fn open(
        gl: &glow::Context,
        ctx: &egui::Context,
        stream: am72_stream::MemoryStream,
        width: u32,
        height: u32,
    ) -> Result<Self, Am72Error> {
        let dll = am72_media::video::ensure_mpv()?;
        let engine = Engine::open_with(
            &dll,
            &[
                ("vo", "libmpv"),
                ("hwdec", "auto-safe"),
                ("audio-client-name", "AM72 Player"),
                ("idle", "yes"),
                ("keep-open", "no"),
                ("terminal", "no"),
                ("osc", "no"),
            ],
        )?;
        // SAFETY: the GL context belongs to this window and stays current for as
        // long as the surface lives; mpv only loads function pointers here.
        let renderer = unsafe { engine.renderer(gl_proc_address, std::ptr::null_mut())? };

        let (width, height) = fit(width.max(2), height.max(2));
        // SAFETY: ordinary GL object creation on the window's current context.
        let (framebuffer, color) = unsafe {
            let color = gl.create_texture().map_err(|error| {
                Am72Error::error(Code::RuntimeUnavailable).with_detail(format!("texture: {error}"))
            })?;
            gl.bind_texture(glow::TEXTURE_2D, Some(color));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                width as i32,
                height as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                None,
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            let framebuffer = gl.create_framebuffer().map_err(|error| {
                Am72Error::error(Code::RuntimeUnavailable)
                    .with_detail(format!("framebuffer: {error}"))
            })?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(color),
                0,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            (framebuffer, color)
        };

        let blank = egui::ColorImage::new(
            [width as usize, height as usize],
            egui::Color32::from_rgb(8, 8, 10),
        );
        let texture = ctx.load_texture("am72-video", blank, egui::TextureOptions::LINEAR);

        let surface = Self {
            renderer,
            engine,
            _stream: stream,
            framebuffer,
            _color: color,
            texture,
            width,
            height,
            pixels: vec![0u8; (width * height * 4) as usize],
        };
        let url = surface._stream.url().to_string();
        surface.engine.command(&["loadfile", &url])?;
        Ok(surface)
    }

    /// The texture the window paints.
    pub fn texture(&self) -> &egui::TextureHandle {
        &self.texture
    }

    /// Draw the frame mpv has ready into our framebuffer and upload it.
    pub fn paint(&mut self, gl: &glow::Context) -> Result<(), Am72Error> {
        self.renderer.render(self.framebuffer.0.get(), self.width, self.height)?;
        // SAFETY: reading the framebuffer we just rendered into, on the same
        // context, into a buffer sized for exactly that rectangle.
        unsafe {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.framebuffer));
            gl.read_pixels(
                0,
                0,
                self.width as i32,
                self.height as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(&mut self.pixels),
            );
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
        }
        // OpenGL hands the rows bottom-up; egui wants them top-down.
        let row = (self.width * 4) as usize;
        let mut flipped = vec![0u8; self.pixels.len()];
        for y in 0..self.height as usize {
            let from = (self.height as usize - 1 - y) * row;
            flipped[y * row..(y + 1) * row].copy_from_slice(&self.pixels[from..from + row]);
        }
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [self.width as usize, self.height as usize],
            &flipped,
        );
        self.texture.set(image, egui::TextureOptions::LINEAR);
        Ok(())
    }

    /// Pause or resume without giving up the picture.
    pub fn set_paused(&self, paused: bool) -> Result<(), Am72Error> {
        self.engine.command(&["set", "pause", if paused { "yes" } else { "no" }])
    }

    /// Where the picture is, in seconds.
    pub fn position(&self) -> f64 {
        self.engine.number("time-pos").unwrap_or(0.0)
    }

    /// How long the whole file is, in seconds. Zero until mpv has read it.
    pub fn duration(&self) -> f64 {
        self.engine.number("duration").unwrap_or(0.0)
    }

    /// Jump to a position, in seconds.
    pub fn seek(&self, seconds: f64) -> Result<(), Am72Error> {
        let at = format!("{seconds:.2}");
        self.engine.command(&["seek", &at, "absolute"])
    }

    /// Volume from 0 to 100.
    pub fn set_volume(&self, volume: f64) -> Result<(), Am72Error> {
        let level = format!("{volume:.0}");
        self.engine.command(&["set", "volume", &level])
    }

    /// Playback speed, 1.0 being normal.
    pub fn set_speed(&self, speed: f64) -> Result<(), Am72Error> {
        let rate = format!("{speed:.2}");
        self.engine.command(&["set", "speed", &rate])
    }
}

impl Drop for VideoSurface {
    fn drop(&mut self) {
        // The GL objects belong to a context we do not own here; freeing them
        // needs that context current, and eframe destroys it after this window
        // closes. mpv's render context is freed by its own Drop first.
    }
}

/// Keep the render size inside what read-back can afford, and even.
fn fit(width: u32, height: u32) -> (u32, u32) {
    if width <= MAX_WIDTH {
        return (width + width % 2, height + height % 2);
    }
    let scale = MAX_WIDTH as f64 / width as f64;
    let height = ((height as f64 * scale) as u32) | 1;
    (MAX_WIDTH, height + 1)
}

/// The GL loader mpv calls back into. On Windows the driver hands out its
/// entry points through `wglGetProcAddress`, and the few functions that live in
/// `opengl32.dll` itself come from the library's own export table.
extern "C" fn gl_proc_address(_user_data: *mut c_void, name: *const c_char) -> *mut c_void {
    if name.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: `name` is a NUL-terminated function name supplied by mpv, and the
    // library stays loaded for the life of the process.
    unsafe {
        let Some(library) = opengl_library() else {
            return std::ptr::null_mut();
        };
        if let Ok(get_proc) = library
            .get::<unsafe extern "C" fn(*const c_char) -> *mut c_void>(b"wglGetProcAddress\0")
        {
            let address = get_proc(name);
            // The driver answers 0, 1, 2 or 3 (and -1) when it does not know the
            // name, so those mean "look in opengl32.dll instead".
            let bogus = address.is_null()
                || address as isize == 1
                || address as isize == 2
                || address as isize == 3
                || address as isize == -1;
            if !bogus {
                return address;
            }
        }
        let symbol = CStr::from_ptr(name).to_bytes_with_nul();
        match library.get::<*mut c_void>(symbol) {
            Ok(pointer) => *pointer,
            Err(_) => std::ptr::null_mut(),
        }
    }
}

fn opengl_library() -> Option<&'static libloading::Library> {
    static LIBRARY: std::sync::OnceLock<Option<libloading::Library>> = std::sync::OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            // SAFETY: loading a system library; the handle is kept for the
            // process lifetime so no code pointer can dangle.
            unsafe { libloading::Library::new("opengl32.dll").ok() }
        })
        .as_ref()
}
