//! The video surface: a real child window that mpv draws into.
//!
//! egui owns the top-level window and its swapchain, so mpv cannot draw on it
//! (`This window has no drawing surface for video`). The player therefore gives
//! mpv a window of its own: a child of the player window, class `STATIC`, style
//! `WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS`. Its handle goes to mpv as `wid`,
//! and every frame the player moves it over the picture area with `MoveWindow`.
//!
//! Because that child paints over the egui canvas, the moving watermark cannot
//! be an egui shape: mpv draws it itself, through an OSD overlay repositioned
//! every four seconds, so it stays over the picture, survives fullscreen, and
//! is covered by the capture shield along with the child window (ADR-0015).
//!
//! Audio comes out of the same process and the bytes come from the in-memory
//! loopback URL, so nothing is ever written to disk.

#![allow(unsafe_code)]

use std::ffi::c_void;

use am72_core::{Am72Error, Code};
use am72_media::mpv::Engine;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, MoveWindow, WS_CHILD, WS_CLIPSIBLINGS, WS_VISIBLE,
};

/// The control bar under the picture, in points. The child window never covers
/// it, which is why it is a separate bottom panel in the player.
pub const CONTROL_BAR_HEIGHT: f32 = 48.0;

/// How often the watermark jumps to a new place, in seconds.
const WATERMARK_PERIOD: f64 = 4.0;

/// One open video: the child window, the engine drawing into it, and the
/// loopback server feeding it.
pub struct VideoSurface {
    // Dropped in this order: the engine goes before the window it draws into,
    // and the stream outlives both because mpv is still reading it.
    engine: Engine,
    _stream: am72_stream::MemoryStream,
    child: ChildWindow,
    /// What the watermark says. Empty means no watermark at all.
    watermark: String,
    /// Watermark position in video pixels, and the step it walks.
    at: (i32, i32),
    step: (i32, i32),
    /// When the watermark last moved, in seconds of application time.
    moved_at: f64,
    size: (i32, i32),
}

impl std::fmt::Debug for VideoSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoSurface")
            .field("size", &self.size)
            .field("watermark", &!self.watermark.is_empty())
            .finish_non_exhaustive()
    }
}

impl VideoSurface {
    /// Create the child window and point mpv at it.
    ///
    /// `parent` is the player's own window handle. The stream is already
    /// serving the decrypted bytes over loopback.
    pub fn open(
        parent: isize,
        stream: am72_stream::MemoryStream,
        watermark: String,
    ) -> Result<Self, Am72Error> {
        let dll = am72_media::video::ensure_mpv()?;
        let child = ChildWindow::create(parent)?;
        let wid = child.handle().to_string();
        let engine = Engine::open_with(
            &dll,
            &[
                // The handle mpv draws into. Set before anything is loaded, so
                // the video output is created on a window that already exists.
                ("wid", wid.as_str()),
                ("vo", "gpu"),
                ("hwdec", "auto-safe"),
                ("audio-client-name", "AM72 Player"),
                ("idle", "yes"),
                ("keep-open", "yes"),
                ("terminal", "no"),
                // The player has its own control bar; mpv's on-screen
                // controller would sit on top of it.
                ("osc", "no"),
                ("osd-level", "1"),
                ("osd-duration", "5000"),
                ("input-default-bindings", "no"),
                ("input-vo-keyboard", "no"),
                ("no-border", "yes"),
            ],
        )?;

        let mut surface = Self {
            engine,
            _stream: stream,
            child,
            watermark,
            at: (60, 50),
            step: (26, 17),
            moved_at: -WATERMARK_PERIOD,
            size: (640, 360),
        };
        // The child window is a separate HWND, so it needs its own shield: the
        // one the player applies to the top-level window does not cover it.
        am72_shield::exclude_from_capture(surface.child.handle());
        let url = surface._stream.url().to_string();
        surface.engine.command(&["loadfile", &url])?;
        surface.tick(0.0);
        Ok(surface)
    }

    /// Put the child window over the picture area, in physical pixels relative
    /// to the player's client area.
    pub fn place(&mut self, x: i32, y: i32, width: i32, height: i32) {
        let width = width.max(2);
        let height = height.max(2);
        if (width, height) != self.size {
            self.size = (width, height);
            // The watermark is positioned in video pixels, so a resize has to
            // put it back inside the new rectangle instead of waiting for the
            // next period.
            self.moved_at = -WATERMARK_PERIOD;
        }
        self.child.move_to(x, y, width, height);
    }

    /// Move the watermark if its period has come round. Cheap when it has not.
    pub fn tick(&mut self, now: f64) {
        if now - self.moved_at < WATERMARK_PERIOD {
            return;
        }
        self.moved_at = now;
        self.move_watermark();
    }

    /// Pause or resume without giving up the picture.
    pub fn set_paused(&self, paused: bool) -> Result<(), Am72Error> {
        self.engine.command(&["set", "pause", if paused { "yes" } else { "no" }])
    }

    /// Whether mpv is currently paused.
    pub fn paused(&self) -> bool {
        self.engine.property("pause").is_some_and(|value| value == "yes")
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

    /// Draw the watermark through mpv, at a new place inside the picture.
    fn move_watermark(&mut self) {
        if self.watermark.is_empty() {
            return;
        }
        let (width, height) = self.size;
        let mut next = (self.at.0 + self.step.0, self.at.1 + self.step.1);
        // Bounce off the edges, keeping room for the text itself.
        if next.0 < 8 || next.0 > width - 260 {
            self.step.0 = -self.step.0;
            next.0 = (self.at.0 + self.step.0).clamp(8, (width - 260).max(8));
        }
        if next.1 < 8 || next.1 > height - 48 {
            self.step.1 = -self.step.1;
            next.1 = (self.at.1 + self.step.1).clamp(8, (height - 48).max(8));
        }
        self.at = next;

        let text = escape_ass(&self.watermark);
        let data = format!("{{\\an7\\pos({},{})\\alpha&H66&\\fs26}}{text}", self.at.0, self.at.1);
        let res_x = width.to_string();
        let res_y = height.to_string();
        let placed = self.engine.command(&[
            "osd-overlay", "am72-watermark", "ass-events", &data, "0", "0", &res_x, &res_y, "0",
        ]);
        if placed.is_err() {
            // Older mpv builds have no `osd-overlay`; `show-text` still draws
            // the text, just without an exact position.
            let _ = self.engine.command(&["show-text", &self.watermark, "5000"]);
        }
    }
}

/// A child window of the player, owned by this value.
struct ChildWindow {
    hwnd: HWND,
}

impl ChildWindow {
    fn create(parent: isize) -> Result<Self, Am72Error> {
        let class = wide("STATIC");
        let title = wide("");
        let style = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS;
        // SAFETY: `STATIC` is a system window class, so no registration is
        // needed; the parent handle comes from eframe and is alive for as long
        // as the player window is.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                style,
                0,
                0,
                16,
                16,
                parent as HWND,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null::<c_void>(),
            )
        };
        if hwnd.is_null() {
            return Err(Am72Error::error(Code::RuntimeUnavailable)
                .with_detail("CreateWindowExW returned no window"));
        }
        Ok(Self { hwnd })
    }

    fn handle(&self) -> isize {
        self.hwnd as isize
    }

    fn move_to(&self, x: i32, y: i32, width: i32, height: i32) {
        // SAFETY: the handle belongs to this value and stays alive until Drop.
        unsafe {
            MoveWindow(self.hwnd, x, y, width, height, 1);
        }
    }
}

impl Drop for ChildWindow {
    fn drop(&mut self) {
        // SAFETY: the handle was created here and is destroyed exactly once.
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

/// A NUL-terminated UTF-16 string, which is what the Win32 entry points want.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// ASS/OSD text is a mini language: braces open override blocks and a backslash
/// starts a tag, so the watermark's own characters have to be escaped or the
/// text after them is read as styling.
fn escape_ass(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => out.push('∕'),
            '{' => out.push('('),
            '}' => out.push(')'),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ASS treats braces and backslashes as styling, so a watermark containing
    /// them would be read as a tag instead of text.
    #[test]
    fn the_watermark_text_cannot_break_out_of_its_ass_tag() {
        assert_eq!(escape_ass("plain text"), "plain text");
        assert_eq!(escape_ass("{\\pos(0,0)}Afraim"), "(∕pos(0,0))Afraim");
        assert_eq!(escape_ass("ممنوع النسخ"), "ممنوع النسخ");
    }
}
