# ADR-0012 - The owner's decisions on PDF, video and Arabic

- Status: accepted, 2026-12-07
- Decider: the owner, in his own words on WhatsApp, 2026-12-07 23:41

## Decision

1. **PDF: pdfium, rendered inside the protected window, straight from RAM, with no temporary
   document file.** The pdfium library must be embedded, unpacked in memory, or shipped next to
   the player, so it works on the student's machine immediately with no missing-file errors.
2. **Video: inside the window only.** The system player must never be used, because it exposes the
   loopback URL and takes the picture outside `SetWindowDisplayAffinity` and the moving watermark.
   Use libmpv or libvlc embedded in the window, with its runtime files bundled.
3. **Arabic: yes.** A proper Arabic font with shaping and BiDi, because the activation message, the
   watermark and text documents are in Arabic.

## What was checked before accepting

- `pdfium-render` 0.9.7 loads a document with `load_pdf_from_byte_vec`, so the decrypted bytes can
  go from memory into pdfium without ever touching disk. That part of the requirement is met
  exactly as stated.
- The library itself cannot be loaded from memory in any supported way. `pdfium-render` binds
  either to a statically linked library or through `LoadLibrary` on a file path; a DLL mapped by
  hand from a buffer breaks on TLS and exception handling and is flagged by antivirus. Static
  linking needs a pdfium static build, and the usual prebuilt source (bblanchon/pdfium-binaries)
  publishes DLLs only, so static linking means building Chromium's pdfium locally.
- `libmpv2` exposes the mpv render API: mpv draws into an offscreen framebuffer we own, we copy it
  into a texture, and egui paints that texture inside our own window. Because our window draws the
  picture, the capture shield and the watermark apply to it.
- egui still has no bidi or shaping of its own (emilk/egui#1016 is open).

## Consequences

- pdfium ships as `pdfium.dll` (about 12 MB) embedded in the player template and unpacked once to
  `%LOCALAPPDATA%\AM72\runtime\` at first use, with its SHA-256 checked before it is loaded. The
  owner's words allow this ("embedded or unpacked ... or next to the player"). No PDF is ever
  written to disk.
- mpv ships the same way (`mpv-2.dll`, about 45-50 MB). Combined, each protected exe grows by
  roughly 60 MB. The alternative - shipping the DLLs beside the player instead of embedding them -
  is a one-line change in the build if package size turns out to matter more than a single file.
- The system-player path in `crates/am72-player/src/player.rs` is removed, not kept as a fallback.
- Arabic shaping is done in this workspace: presentation forms via the `arabic` crate, mixed
  direction ordering via `unicode-bidi`, and a bundled Arabic font that contains the presentation
  forms (Amiri, OFL). Activation message, watermark and text documents all go through it.
- Licensing: pdfium is BSD-3-Clause, mpv is GPLv2+/LGPL. Both are compatible with this product's
  GPL-3.0-only licence.
- Audio and smooth playback cannot be proven on the headless CI machine. CI can prove the
  libraries load, a package still builds, and a page or a frame renders; the owner is the first to
  hear sound.

## Owner's follow-up, 2026-12-07 23:46

- **أدمج** - embed. One standalone exe the student double-clicks, even straight out of WinRAR or
  Telegram, with nothing to unpack by hand.
- **The DLLs unpack once into `%LOCALAPPDATA%\UDRM_Runtime\`**, never next to the video and never
  in the current folder, and are loaded from there through `SetDllDirectoryW`. His reason: a student
  who keeps a lesson on the desktop must not find `pdfium.dll` and `mpv.dll` appearing there.
- **Size split is optional and must not delay a working build**: pdfium only in PDF packages (+12 MB)
  and mpv only in video packages (+50 MB) if it is easy; otherwise one template with both, first.
  The first build therefore carries one template; the split is a later optimisation.
