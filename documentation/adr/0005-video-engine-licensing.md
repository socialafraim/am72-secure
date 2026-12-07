# ADR-0005 — Video engine: FFmpeg, statically linked, under a GPL-3.0 project

* Status: **accepted 2026-12-07 — the owner chose GPL-3.0 with statically linked GPL FFmpeg**
* Date: 2026-12-07

## Context

Required formats: MP4, MKV, AVI, MOV, WMV, WebM, plus SRT subtitles and audio-track selection, with no re-encoding and streaming decryption. Windows Media Foundation covers MP4/H.264/AAC well and the rest poorly (no MKV, weak WebM/VP9, WMV only through legacy paths). FFmpeg covers all of them.

FFmpeg is LGPL-2.1+ by default; `--enable-gpl` parts make the whole FFmpeg GPL-2.0+; `--enable-nonfree` output cannot be redistributed. The LGPL's relinking requirement makes static linking awkward for a proprietary work.

The specification states the project will be open source.

## Decision (recommended)

License the project **GPL-3.0**, build FFmpeg from a pinned source tarball with `--enable-gpl --enable-version3 --disable-network --disable-doc`, link it statically into the player, and decode in-process.

## Consequences

* Positive: one self-contained executable, no child process, no plaintext through pipes or temp files, all required formats.
* Positive: licence-clean with no relinking gymnastics.
* Negative: anyone can rebuild the player (they can reverse it anyway) and can patch out policy checks. Content confidentiality is unaffected: a patched player still has no CEK without a valid token. This must be stated in the marketing copy.
* Negative: the project cannot later be relicensed as closed-source without replacing the video path.
* Alternative if the player must stay closed: project MIT/Apache, FFmpeg built LGPL, shipped as DLLs extracted to `%LOCALAPPDATA%` at first run (satisfies relinking; extra files and an extraction step).
* Rejected: Media Foundation only (format gaps the owner's catalogue will hit).
* Rejected: `ffmpeg.exe` as a sidecar child process (plaintext through a pipe to an external program).
* Rejected: libmpv (GPL/LGPL mix, heavier integration, no benefit over direct FFmpeg for our needs).
