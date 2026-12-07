# Handoff

## State - 2026-12-07, blueprint direction adopted

The owner sent his own technical blueprint (Rust edition) and chose Rust after seeing the
trade-offs. The product shape now follows it: a small native stub player, an owner studio GUI,
packages that append the encrypted content to the stub, an in-memory HTTP server for video, RAM-only
document viewing, Win32 capture and process shields, anti-clock-rollback state, `obfstr` and
constant-time comparison. The licensing scheme is **his**: two secrets derived from one master
password with HMAC-SHA256, masked inside the package metadata, codes in `EXPIRY-SIG` form. He chose
that model knowingly, with its limitation stated in writing. See ADR-0010 and ADR-0011.

CI on windows-latest is green at `ab75300`; 52 tests pass. The engine is built and tested; no window
has been drawn and no real package has been produced yet, so the application does not run today.

A Rust toolchain (stable 1.100.1, rustfmt, clippy, `x86_64-pc-windows-msvc` target) is installed in
the build environment. Run the whole gate locally before pushing:

```bash
export PATH=$HOME/.cargo/bin:$PATH
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo check --target x86_64-pc-windows-msvc --workspace
```

CI stays the proof: never report a test as passed unless the Windows run shows it.

## Owner decisions in force

| ID | Decision |
|---|---|
| O-1 | GPL-3.0 project licence, static GPL FFmpeg, single executable (ADR-0005) |
| O-4 | No code-signing certificate for now; signing stage kept in the build (ADR-0008) |
| O-8 | No master-password recovery; forced encrypted backup at setup |
| O-13 | Fully standalone product: nothing shared with the inventory program (ADR-0009) |
| O-14 | Follow the blueprint exactly, including its crypto; licensing is the master-password scheme (ADR-0011), superseding the 522-character token of O-2 |
| O-3, O-5, O-6, O-7, O-9, O-10, O-11, O-12 | Follow the recommendations in PHASE0_REPORT.md §6 |

## What exists

| Crate | State |
|---|---|
| `am72-core` | error codes, redacted `Secret`, version, minimal log sink |
| `am72-i18n` | ar/en catalogue, direction, the nine player status strings |
| `am72-crypto` | **built**: secret derivation, `EXPIRY-SIG` codes, AES-256-GCM content, XOR key masking, signed clock records, `LicenceScheme` trait |
| `am72-machine-id` | **built**: `HWID-XXXX-XXXX-XXXX-XXXX` from MachineGuid + volume serial |
| `am72-package` | **built**: EOF overlay, footer `UDRM_PKG_V2`, metadata block with `format_version` |
| `am72-packager` | **built**: `build_package` / `open_package`, the end-to-end flow the studio and player share |
| `am72-state` | **built**: signed anti-clock-rollback watermark in registry and file |
| `am72-shield` | **built**: `WDA_EXCLUDEFROMCAPTURE` shield and `CreateToolhelp32Snapshot` watcher |
| `am72-stream` | **built**: loopback HTTP server with `Range`/206 for video from RAM |
| `am72-token`, `am72-keystore`, `am72-store`, `am72-media`, `am72-ui`, `am72-app`, `am72-player` | scaffolded, entry points return `NotImplemented`; they predate the blueprint direction and need review against it |

## Windows applications

| Binary | State |
|---|---|
| `am72-studio` (`crates/am72-app`) | egui window: stub + file pickers, master password, binding, watermark text, prompt; **ENCRYPT AND PACKAGE** writes `<file>_protected.exe`; mints `EXPIRY-SIG` codes for a recipient HWID and copies them |
| `am72-player` (`crates/am72-player`) | reads the package it is running as, applies the capture shield, watches for recorders, asks for the code (or reuses the cached one under `%LOCALAPPDATA%\AM72\licences`), runs the clock guard, then shows images, text and video from memory; the watermark drifts over the content |

Both are Windows-only: the GUI dependencies are declared under
`[target.'cfg(windows)'.dependencies]`, so the rest of the workspace still builds and tests
anywhere. Neither window has been rendered on a real desktop yet - the CI machine is headless -
so the first visual check has to come from the owner.

## Next work, in order

1. **Run both windows on a real Windows desktop** and fix what only shows up there: layout, DPI,
   the capture shield on a real HWND, the recorder watcher, and the Arabic question below.
2. **Release template**: `cargo build --release -p am72-player`, copy `am72-player.exe` next to the
   studio as `stub_player.exe`, record its size and hash, and produce one real package end to end.
3. **Arabic text** (ADR-0012): the shaping core is done and tested in `am72-i18n::shape` -
   presentation forms via the `arabic` crate, visual ordering via `unicode-bidi`, and Amiri 1.003
   bundled with its OFL licence. What is left is wiring it into the two windows: install the font
   in egui and pass every label, prompt, watermark and document through `visual(...)`.
4. **PDF inside the window** (ADR-0012): `pdfium-render` with `load_pdf_from_byte_vec`, the DLL
   embedded in the player and unpacked once to `%LOCALAPPDATA%\AM72\runtime\`, SHA-256 checked,
   never a temporary document file.
5. **Video inside the window** (ADR-0012): the mpv render API through `libmpv2`, drawing into an
   offscreen framebuffer we own and painting it as an egui texture; `mpv-2.dll` bundled the same
   way. The system-player path is removed.
6. **Public release**: a tag-driven CI step that attaches the studio, the player and a real package
   to a GitHub release, so the owner can download them without signing in.
7. Then Phase 2 items that survive the direction change: the golden-vector harness and `tracing`
   with redaction.

## Next decision point

Before the first real package is produced: confirm with the owner the exact domain-separation labels
(AM72's own today, one line to change to the blueprint's `UDRM_*` strings) and whether the studio's
window design matches what he expects to see.
