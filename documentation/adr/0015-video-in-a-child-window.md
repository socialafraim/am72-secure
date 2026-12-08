# ADR-0015: mpv draws into a child window, and the watermark is mpv's own OSD

- Status: accepted
- Date: 2026-12-08
- Deciders: owner
- Supersedes: ADR-0014

## Context

Preview 7 painted mpv's frames through the OpenGL context eframe owns and
uploaded them as an egui texture. On the owner's desktop the player still
showed "This window has no drawing surface for video." The owner has decided
the video must draw through a native child window, the way the reference
program he is matching does, and supplied the specification.

## Decision

1. The player creates a child window of its own window with `CreateWindowExW`,
   class `STATIC`, style `WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS`, and passes
   its handle to mpv as `wid`. Every frame it covers the picture area with
   `MoveWindow`, in physical pixels derived from the egui rectangle and the
   display scale.
2. The bytes still come from the in-memory loopback server
   (`http://127.0.0.1:<port>/<token>/stream`), so nothing is written to disk.
3. Because the child window paints over the egui canvas, the moving watermark
   cannot be an egui shape. mpv draws it through an `osd-overlay` command with
   ASS positioning, moved every four seconds, falling back to `show-text` on
   builds without `osd-overlay`.
4. The child window gets its own `SetWindowDisplayAffinity`, because the
   affinity set on the top-level window does not cover a second HWND.
5. The control bar is an egui bottom panel, 48 points tall, and the child
   window is never placed over it.

## Consequences

- The picture is drawn by mpv's own video output, so there is no read-back, no
  texture upload and no dependence on `frame.gl()`.
- The watermark is inside the video surface: it survives fullscreen and window
  resizes, but it is drawn by mpv, so its styling is ASS rather than egui.
- The child window is a second HWND to keep in step. It is created when the
  video opens, moved every frame, shielded once, and destroyed with the
  surface.
- The honest limit stays: whether a frame appears can only be confirmed on a
  real Windows desktop with a real video. CI proves it compiles, the dialog
  layout holds and the package round-trips.
