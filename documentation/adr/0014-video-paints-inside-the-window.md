# ADR-0014: video is painted inside the player window, not in a child window

- Status: superseded by ADR-0015 (the owner decided on a native child window)
- Date: 2026-12-08
- Deciders: owner (route choice delegated), implementation
- Related: ADR-0012 (viewer decisions), ADR-0004 (capture shield)

## Context

Preview 6 showed a moving watermark over an empty video area with the message
"This window has no drawing surface for video". The player created its mpv
engine and unlocked the package inside `Player::new`, which runs before the
first frame: eframe hands out the OpenGL context only inside `update`, so mpv
was asked to render with no context and refused.

The owner allowed either route to fix it:

1. give mpv a native child window (HWND) of its own, or
2. keep mpv rendering through OpenGL and paint its frames inside the egui
   window.

## Decision

Route 2: mpv renders into a framebuffer object we own, using the OpenGL
context eframe gives us in `update`; the frame is read back and uploaded as an
egui texture that the player paints, with the watermark drawn above it.

## Why not a child HWND

- A child window is a second native surface. Windows composites it above the
  egui canvas, so the moving watermark and the capture shield (ADR-0004,
  ADR-0012) would no longer cover the picture, and a screen recorder aimed at
  the child window would capture clean video.
- The window is the thing the player controls; a child HWND would need its own
  message pump, its own DPI handling and its own lifetime rules on top of
  eframe's, for no gain in picture quality.
- The GL route keeps one surface, one input path and one place where the
  watermark is drawn, so "the watermark is always above the video" stays true
  by construction instead of by z-order luck.

## Consequences

- The player must be built with the glow backend (`eframe` features
  `["glow"]`, no wgpu). `frame.gl()` returning `None` is treated as a real
  failure and reported as such, not ignored.
- Every frame costs a read-back (GPU to CPU) and a texture upload. Frames are
  capped at 1280 px wide, which is enough for a lecture recording and keeps the
  cost well under a frame budget on integrated graphics.
- The unlock and the surface creation now happen in the frame loop, where a GL
  context exists. `Player::new` only records what to do.
- The honest limit: the frame path itself can only be proven on a real Windows
  desktop with a real video. CI proves it compiles, that the studio layout
  holds and that the package round-trips; it cannot decode and paint a frame
  headlessly. If it still fails for the owner, the message now says which step
  failed (engine, render context, or framebuffer read-back) so the next report
  is actionable.
