# Handoff

## State — 2026-12-07, Phase 1 started

Phase 0 approved. Phase 1 (Rust foundation) scaffold is in the repository.

**Not yet compiled.** The environment that produced this scaffold has no Rust toolchain, so
`cargo build` / `cargo test` have **not** run and no test result may be reported as passed.
First action on a Windows machine (or CI): `cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny check`. Expect small compile
fixes on the first run; that is normal for a hand-written scaffold and must not be hidden.

## Owner decisions in force

| ID | Decision |
|---|---|
| O-1 | GPL-3.0 project licence, static GPL FFmpeg, single executable (ADR-0005) |
| O-2 | 522-character signed Playback Password, no shared secret in the player |
| O-4 | No code-signing certificate for now; signing stage kept in the build (ADR-0008) |
| O-8 | No master-password recovery; forced encrypted backup at setup |
| O-13 | Fully standalone product: no licensing, Machine ID, token format or keygen shared with the inventory program (ADR-0009) |
| O-3, O-5, O-6, O-7, O-9, O-10, O-11, O-12 | Follow the recommendations in PHASE0_REPORT.md §6 |

## What exists

```
Cargo.toml              workspace, 12 crates, shared version/edition/MSRV/licence
rust-toolchain.toml     stable, rustfmt + clippy, windows-msvc target
LICENSE                 GPL-3.0 (full text)
deny.toml               licence allowlist, openssl banned outside SQLCipher's build
.github/workflows/ci.yml windows-latest: fmt, clippy -D warnings, test, graph guard, cargo-deny
crates/am72-core        error codes + redacted Secret + version + minimal log sink (tested by unit tests)
crates/am72-i18n        ar/en catalogue, direction, the nine player status strings
crates/am72-*           eight remaining crates scaffolded, entry points return NotImplemented
crates/am72-app|player  binaries that print the version
tests/vectors           empty, waiting for RFC 9180 and AM72 golden vectors in Phase 2
documentation/          the approved Phase 0 set, with the four decisions recorded
```

## Phase 1 remaining work

1. Compile on Windows and fix what the compiler finds; record the first green run in
   `handoff/test-results/`.
2. The RTL gate (T-UI-001…006): four screens (table, form, dialog, wizard) in `am72-ui`,
   Arabic and English, screenshots at 100/125/150 %. **This decides egui vs Slint** (ADR-0004)
   and must be done before any real screen is built.
3. Golden-vector harness: the loader and the failure reporting, with the vectors arriving in
   Phase 2.
4. Logging: the minimal sink in `am72-core` is a placeholder; `tracing` arrives with its first
   real consumer, and the redaction wrapper must exist before any key material is handled.

## Next decision point

End of Phase 1 week 1: report the RTL gate result (pass → continue with egui; fail → switch to
Slint and record it in ADR-0004). Then Phase 2: crypto and key management with the RFC 9180
vectors passing.
