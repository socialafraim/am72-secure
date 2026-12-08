# BLUEPRINT_MAPPING

Where each part of the owner's blueprint lives in this repository, and its state.

| Blueprint part | Here | State |
|---|---|---|
| `core.rs` - `derive_secrets` | `am72-crypto::derive_secrets` | done, tested |
| `core.rs` - `generate_student_password` / `verify_student_password` | `am72-crypto::MasterPasswordScheme` (`generate_code_for`, `verify_code`) | done, tested |
| `core.rs` - `check_and_update_clock_integrity` | `am72-state::check_and_advance` + `RegistryStore` + `FileStore` | done, tested |
| `core.rs` - `xor_mask`, masked secrets | `am72-crypto::xor_mask`, `am72-packager` | done, tested |
| `core.rs` - `package_protected_executable` | `am72-packager::build_package` + `am72-package::build` | done, tested |
| `core.rs` - `extract_embedded_package`, `decrypt_in_memory` | `am72-package::parse` + `am72-packager::open_package` | done, tested |
| `core.rs` - `restore_original_file` | not built yet (studio action, needs the master password check only) | to do |
| `core.rs` - `get_machine_id` | `am72-machine-id::tag` | done, tested |
| `shield.rs` - `apply_screen_capture_shield` | `am72-shield::exclude_from_capture` | done |
| `shield.rs` - `detect_blacklisted_process` | `am72-shield::blocked_process_running` | done |
| `mem_server.rs` - `start_in_memory_stream` | `am72-stream::serve` | done, tested over real TCP |
| `studio_gui.rs` | `crates/am72-ui` (to be rebuilt on egui for this direction) | to do |
| `stub_player.rs` | `crates/am72-player` (to be rebuilt for this direction) | to do |
| Watermark overlay | `crates/am72-media` | to do |
| Release profile (`lto`, `panic = "abort"`, `strip`, `opt-level = "z"`) | `Cargo.toml` release profile | to do, with the release template |

## Known differences from the blueprint, and why

1. **Domain-separation labels** are `AM72_AUTH_SECRET_V1` / `AM72_CONTENT_KEY_V1` instead of
   `UDRM_AUTH_SECRET_V2` / `UDRM_AES256_KEY_V2`, because AM72 is its own product (ADR-0009). One
   line to change if the owner wants the blueprint's exact bytes.
2. **Two compile errors in the blueprint were fixed**: `GetVolumeInformationW` is called with five
   arguments there and takes eight, and `Hmac::new_from_slice` needs `<HmacSha256 as Mac>` or the
   compiler picks the wrong trait. The logic is unchanged.
3. **`format_version` added to the package metadata**, so a future layout can be refused instead of
   misread. Everything else in the footer and the metadata block is as drawn.
4. **Win32 code is behind `cfg(windows)`** with one scoped `allow(unsafe_code)` per function and a
   SAFETY note, so the rest of the workspace still builds and tests on any host.

## Activation code payload (2026-12-08)

The blueprint's code is `expiry + HMAC(target|expiry)` and carries nothing else.
The owner asked for a per-student watermark and a max play count inside the code,
so a code can now carry them: the claims (student label, play limit) are encrypted
with AES-256-GCM under a key derived from the same auth secret, appended as a
third field, and the signature covers `target|expiry|blob`. A code minted with no
claims is byte-identical in shape to the blueprint's, so codes already issued to
students keep working and simply carry no student and no play limit.

## Aligning with the owner's encyclopedia (2026-12-08)

Where the encyclopedia and this build differed and nothing the owner decided later
was at stake, the build follows the encyclopedia: the activation window is titled
"Playback password authentication" with a scrollable prompt box, Machine ID and
Playback Password fields, a "Remember playback password" box (off by default) and
OK/Cancel; the studio's tabs are Encrypt Files / Advance Setting / Create Playback
Password / Restore Encrypted Files, with the watermark, the recorder block and the
prompt message moved to Advance Setting; the watermark text understands
{MACHINE_ID}; the licence state lives in %LOCALAPPDATA%\UDRM_Licenses; the release
profile is opt-level=z, LTO, one codegen unit, panic=abort, stripped; and the
player's own paths go through obfstr.

Still deliberately different: the activation code payload (the encyclopedia puts the
student name in the clear in the code; this build encrypts it), and the player is
45 MB because libmpv is embedded, against the encyclopedia's 3-6 MB stub - that is
the owner's in-window video decision, not a drift.

## The code format, settled (2026-12-08)

The owner chose to keep the activation code fully encrypted rather than take the
encyclopedia's clear-hex form; ADR-0013 records the format, the reason and what it
means for codes already issued. Nothing in the product changed for this decision:
preview 4 already minted codes this way, and they keep working.

## Video rendering route (preview 8)

The blueprint left the video surface open. Preview 7 painted mpv's frames
through the OpenGL context eframe owns; the owner decided instead on a native
child window that mpv draws into (`wid`), with the moving watermark drawn by
mpv's own OSD so it stays over the picture. See
`documentation/adr/0015-video-in-a-child-window.md`.

## One language per line

The blueprint's window mixed an English and an Arabic label on the same line.
The owner's instruction for preview 7: one language per line, English in the
interface, with a language toggle in the top bar if Arabic is wanted back.
