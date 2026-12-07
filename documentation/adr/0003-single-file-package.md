# ADR-0003 — Single executable with an appended container; signing happens after packaging

* Status: **accepted** (Phase 0)
* Date: 2026-12-07

## Context

The recipient must get one file, double-click it, and run it with no installation. Windows will not execute an unknown extension (`.am72pkg`) without an installed file association, which would mean installing something.

The payload must be readable by the player at run time, seekable for video, and must not require rewriting the PE image.

## Decision

The package is a copy of the player binary followed by the encrypted payload, the encrypted manifest and a fixed 128-byte footer. The player finds the footer at the end of its own file. Default output extension is `.exe`. A two-file mode (`player.exe` + `content.am72pkg`) exists for very large content or for owners without a signing certificate.

## Consequences

* Positive: no PE editing, no installer, no association, streaming reads via a seekable adapter over the payload range.
* Positive: the format can evolve by appending fields inside the footer with a version byte.
* Negative: **Authenticode must be applied to each finished package by the owner.** Signing the player once and appending later invalidates the signature (the hash covers the appended bytes). This forces the code-signing decision (R-03/O-4) and is the main reason Mode B exists.
* Negative: some antivirus heuristics dislike self-contained decrypting executables; mitigated by signing and by not using packers.
* Rejected alternative: payload in a PE resource/section — same signing problem, more PE surgery, no benefit.
* Rejected alternative: `.am72pkg` only — requires installation or a drag-and-drop ritual the recipient will get wrong.
* Rejected alternative: two files always — fails the "one distributable package" requirement for the common case.
