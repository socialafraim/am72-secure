# DEPENDENCIES AND LICENSING

Phase 0 research. Versions are the current releases at the time of writing (December 2026) and must be re-checked when the workspace is created; the report records what was verified, not what is remembered.

---

## 1. Rust crates (proposed direct dependencies)

| Crate | Version verified | License | MSRV | Role | Note |
|---|---|---|---|---|---|
| `aes-gcm` | 0.11.1 | Apache-2.0 OR MIT | 1.85 | content AEAD | RustCrypto; 239M downloads; actively released 2026-08 |
| `p256` | 0.14.0 | Apache-2.0 OR MIT | 1.85 | ECDSA/ECDH | RustCrypto; supports RFC 6979 deterministic signing |
| `hpke` | 0.15.2 | MIT OR Apache-2.0 | 1.87 | RFC 9180 | feature `nistp` for DHKEM(P-256); implements RFC test vectors |
| `hkdf` | 0.13.0 | MIT OR Apache-2.0 | 1.85 | key separation | RustCrypto |
| `sha2` | 0.11.3 | MIT OR Apache-2.0 | 1.88 | hashing | RustCrypto |
| `argon2` | 0.6.0 | MIT OR Apache-2.0 | 1.85 | keystore KDF | RustCrypto |
| `getrandom` | 0.4.4 | MIT OR Apache-2.0 | 1.85 | CSPRNG | BCryptGenRandom on Windows |
| `zeroize` | 1.9.2 | MIT OR Apache-2.0 | — | secret wiping | RustCrypto |
| `subtle` | 2.x | BSD-3-Clause | — | constant-time compare | — |
| `rusqlite` | 0.43.0 | MIT | 1.89 | SQLite/SQLCipher | features `bundled-sqlcipher-vendored-openssl` |
| `eframe`/`egui` | 0.38.0 | MIT OR Apache-2.0 | 1.95 | UI | harfrust shaping ≥ 0.35, font fallback ≥ 0.37, bidi layout still open upstream |
| `windows` | 0.101.0 | MIT OR Apache-2.0 | 1.85 | CNG, DPAPI, TPM, shell | Microsoft-maintained bindings |
| `ffmpeg-next` | 9.1.0 | WTFPL | — | FFmpeg bindings | the *linked* FFmpeg library's licence governs, see §3 |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 | 1.77 | errors | — |
| `tracing` + `tracing-subscriber` | 0.1.x / 0.3.x | MIT | — | logging | with a redaction layer |
| `serde` + `serde_json` | 1.x | MIT OR Apache-2.0 | — | manifest, settings | — |
| `unicode-bidi` | 0.3.x | MIT OR Apache-2.0 | — | RTL text runs | — |
| `clap` | 4.x | MIT OR Apache-2.0 | — | player CLI (`--open`) | — |
| `single-instance` or a named mutex wrapper | — | MIT/Apache | — | player single instance | prefer a 20-line named-mutex wrapper, no dependency |

Dev-only: `proptest`/`quickcheck`, `criterion`, `cargo-fuzz`, `insta` (snapshot tests), `hex`, `tempfile`.

**Dependency rules.** Every direct dependency is pinned in `Cargo.lock`; `cargo deny` enforces an allowlist of licences (MIT, Apache-2.0, BSD-2/3, ISC, Zlib, Unicode-3.0, OFL-1.1 for fonts, WTFPL for `ffmpeg-next`, and GPL-3.0 only for the project's own code and FFmpeg); a new direct dependency requires a paragraph in this document. No crate that implements a primitive outside the approved table (no second AES implementation, no second ECDSA implementation) — duplicated crypto means duplicated bugs and an ambiguous audit surface.

---

## 2. Why these and not the obvious alternatives

| Alternative | Why not |
|---|---|
| `ring` | Fewer platforms/features, no HPKE, awkward for P-256 ECDH+ECDSA mix; also an extra C/asm toolchain surface |
| `rustls`/`openssl` | We are not doing TLS; OpenSSL appears only inside SQLCipher's build |
| `dalek` (Ed25519/X25519) | TPM key storage on Windows does not uniformly support Ed25519/X25519 (see CRYPTOGRAPHY.md §2) |
| `age`/`rage` | File-encryption CLI design, no device-bound authorization model |
| `libsodium` bindings | Additional native dependency; P-256/HPKE path already covered by RustCrypto |
| `bincode` for the manifest | Versioning and forward compatibility are easier with self-describing JSON inside an AEAD; manifest size is irrelevant |
| `tauri` | WebView for the app would fix RTL, but the player cannot stream decrypted media through it without plaintext exposure (ADR-0004) |

---

## 3. FFmpeg

* **Licence.** FFmpeg is LGPL-2.1-or-later by default; enabling `--enable-gpl` pulls GPL-2.0-or-later parts (and `--enable-version3` upgrades to GPL-3). `--enable-nonfree` output is not redistributable. Source: <https://ffmpeg.org/legal.html>.
* **What we need.** Demux/decode for MP4, MKV, AVI, MOV, WMV, WebM; subtitle (SRT/ASS) parsing; audio track selection. All of that is available in an LGPL build.
* **Static linking and the LGPL.** The LGPL's relinking requirement makes static linking awkward for a proprietary binary: the distributor must let the recipient relink the work with a modified FFmpeg. Options are (a) ship object files, (b) dynamic link, (c) accept the GPL for the whole work.
* **Recommendation (needs the owner's decision, O-1).** The specification already says the project is open source. If the project is **GPL-3.0**, static linking FFmpeg built with `--enable-gpl --enable-version3` is straightforward, the player stays a single self-contained file, no child process is spawned, and no plaintext is handed to an external program. That is the cleanest technical outcome and the recommended path.
* **Alternative if the player must stay closed.** Keep the project's own crates MIT/Apache and ship FFmpeg as dynamically linked LGPL DLLs inside the package, extracted to `%LOCALAPPDATA%` at first run. This keeps the LGPL satisfied (user can replace the DLLs) at the cost of a temp extraction step and a slightly larger package; the extraction is of FFmpeg binaries, not content, so it does not expose plaintext.
* **Not recommended.** `ffmpeg.exe` as a sidecar child process: plaintext would flow through a pipe to an external program, and the "no external dependency" promise weakens.
* **Build discipline.** Build from a pinned source tarball with a recorded `configure` line, no third-party prebuilt binaries, `--disable-network --disable-doc --disable-debug`, and record the exact configure flags and source SHA-256 in the SBOM and BUILD_GUIDE. Redistribute the corresponding source (or a written offer) with the release.

---

## 4. SQLCipher

* Community Edition is BSD-style and free to redistribute; commercial editions and support are separate. Source: <https://www.zetetic.net/sqlcipher/license/>.
* `rusqlite`'s `bundled-sqlcipher-vendored-openssl` feature compiles SQLCipher and OpenSSL from source, so the build needs a C compiler (MSVC) and NASM on the build machine — a documented toolchain requirement, not a runtime one.
* OpenSSL (Apache-2.0 since 3.0) is linked statically into the app; the OpenSSL licence requires attribution in the About box, which the app must include (along with FFmpeg, the fonts and every crate licence). A generated `THIRD_PARTY_LICENSES.txt` ships with every release.

---

## 5. Fonts and assets

| Asset | Licence | Use |
|---|---|---|
| IBM Plex Sans Arabic | SIL OFL 1.1 | Arabic UI text |
| Inter | SIL OFL 1.1 | Latin UI text |
| Lucide icons (or equivalent) | ISC | icons |

OFL requires the licence text to ship and forbids selling the fonts on their own; both are satisfied by bundling the text in `THIRD_PARTY_LICENSES.txt`. Fonts are embedded in the binary, so the UI never depends on what is installed on the machine.

---

## 6. Toolchain and build dependencies

| Tool | Version | Licence | Notes |
|---|---|---|---|
| Rust (MSVC) | pinned in `rust-toolchain.toml` (≥ 1.95 to satisfy eframe 0.38) | MIT/Apache-2.0 | MSRV is driven by the newest crate in the graph |
| MSVC build tools | 2022 | Microsoft EULA | needed for the C parts (SQLCipher, OpenSSL, FFmpeg) |
| NASM | 2.16+ | BSD-2 | OpenSSL asm on x64 |
| WiX or MSIX packaging | current | MS-RL / MIT | owner app installer only |
| `signtool` | Windows SDK | Microsoft EULA | package signing |
| `cargo-deny`, `cargo-audit`, `cargo-fuzz`, `cargo-sbom` | current | MIT/Apache | CI security tooling |

---

## 7. Supply-chain controls

1. `Cargo.lock` committed; `--locked` in CI and release builds.
2. `cargo deny check licenses advisories bans sources` on every push; `cargo audit` nightly; both block release.
3. Vendored sources for FFmpeg, SQLCipher and OpenSSL with recorded SHA-256; the release checklist verifies them.
4. SBOM (CycloneDX) generated per release and published with the artifacts.
5. No dependency updated inside a feature branch without a changelog entry in `handoff/`.
6. Two-person review for changes touching `am72-crypto`, `am72-token`, `am72-keystore` (or, while the project is single-developer, a mandatory self-review checklist and a recorded diff read-through — stated honestly rather than pretending to have a second reviewer).

---

## 8. Licence compatibility summary

| Combination | Status |
|---|---|
| Project GPL-3.0 + FFmpeg (GPL build, static) + SQLCipher (BSD) + OpenSSL (Apache-2.0) + MIT/Apache crates + OFL fonts | **Compatible**; recommended |
| Project MIT/Apache + FFmpeg (LGPL build, dynamic DLLs) + rest as above | **Compatible**; alternative if the player must stay closed |
| Project MIT/Apache + FFmpeg (GPL build, static) | **Incompatible** — the GPL would force the whole binary to be GPL |
| Bundling a third-party prebuilt `ffmpeg.exe` of unknown configure flags | **Rejected** — unknowable licence state |

The choice between the first two rows is a business decision for the owner (**O-1**), and it determines the repository's `LICENSE` file before the first commit.
