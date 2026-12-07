# ARCHITECTURE

Status: Phase 0. Target: Windows 10/11 x64, Rust, one workspace, two binaries.

---

## 1. System context

```
        ┌──────────────────────────── owner machine ────────────────────────────┐
        │  AM72 Secure (GUI, admin)                                             │
        │    Dashboard · File Protector · Folder Vault · Video Protector        │
        │    Application Locker · Owner Mode · License Manager · Devices        │
        │  ┌────────────┐  ┌──────────────┐  ┌────────────┐  ┌───────────────┐  │
        │  │  content   │  │  package     │  │  owner     │  │  registry     │  │
        │  │  intake    │→ │  builder     │  │  keystore  │  │  (SQLCipher)  │  │
        │  └────────────┘  └──────────────┘  └────────────┘  └───────────────┘  │
        │        am72-crypto · am72-token · am72-keystore · am72-store          │
        └───────────────┬───────────────────────────────────────────────────────┘
                        │  builds one file
                        ▼
                 package.exe  ──── WhatsApp / USB / cloud ────┐
                                                            ▼
        ┌────────────────────── recipient machine ──────────────────────────────┐
        │  package.exe = AM72 player + encrypted payload + manifest             │
        │    Machine ID (device key in TPM or DPAPI)                            │
        │    Playback Password field → am72-token verify → HPKE open → CEK      │
        │    am72-crypto chunk reader → FFmpeg decode → window                  │
        └───────────────────────────────────────────────────────────────────────┘
             no install · no service · no network · no admin rights
```

There is no server, no account, no telemetry and no network call in v1. The only channel between owner and recipient is the two strings (Machine ID, Playback Password) that the people themselves send each other.

---

## 2. Workspace layout

```
AM72-Secure/
├── Cargo.toml                workspace
├── main/                     stable accepted baseline (protected branch, never edited in place)
├── work/                     active changes, one directory per task
├── handoff/                  Handoff.md, reports/, test-results/, release-checklists/
├── documentation/            this document set
├── crates/
│   ├── am72-crypto/          AES-256-GCM chunking, HPKE, HKDF, RNG, zeroizing buffers
│   ├── am72-token/           token build/parse/verify, policy struct, base32
│   ├── am72-machine-id/      device key (TPM/DPAPI), Machine ID encode/parse
│   ├── am72-package/         container writer/reader, footer, manifest
│   ├── am72-keystore/        owner master key, Argon2id, key hierarchy, rotation
│   ├── am72-store/           SQLCipher schema, repositories, migrations
│   ├── am72-media/           FFmpeg decode, subtitle, audio track, watermark overlay
│   ├── am72-ui/              egui theme, widgets, i18n (ar/en), RTL layer
│   ├── am72-i18n/            string catalogue, pluralization, locale files
│   ├── am72-app/             the owner application binary (am72-secure.exe)
│   └── am72-player/          the standalone player binary (embedded in packages)
├── tests/                    cross-crate integration, golden vectors, fuzz corpus
├── installer/                WiX/MSIX for the owner app only (the player is never installed)
├── scripts/                  build, sign, verify, sbom, package-sample
└── .github/                  CI, security policy, release workflow
```

**Dependency direction is strictly one-way:** `ui → app → {package, store, keystore, media} → {token, crypto, machine-id}`. No crypto crate depends on UI, storage or Windows GUI. `am72-player` depends on `package, token, machine-id, crypto, media, ui` and **never** on `keystore, store` — the player must not even link the code that could mint a token. A CI check enforces this with `cargo tree` assertions, because "the player doesn't contain the signing key" must be a property of the build graph, not a promise.

---

## 3. Process model

* Owner app: one process, no elevation by default. Elevation is requested only for Application Locker policy work, through a separate helper that performs one documented action and exits.
* Player: one process, `asInvoker` manifest, no service, no driver, no scheduled task, no autostart entry. It writes only under `%LOCALAPPDATA%\AM72Secure\` (device key, state) and never into the package directory.
* No IPC between app and player; they communicate only through files a human moves.
* Single instance per package file is enforced by a named mutex on `content_id`, so two windows cannot fight over the play counter.

---

## 4. Threading

| Work | Where |
|---|---|
| UI | main thread, egui immediate mode at display rate |
| Package creation | worker thread pool, one file at a time, progress via channel |
| Playback decrypt | one dedicated thread per stream, bounded ring buffer (8 × 64 KiB) |
| Decode | FFmpeg on its own thread(s), frames handed to the renderer via a small frame queue |
| Token verify / HPKE open | caller thread; measured 0.6 ms in the spike, no need for a pool |
| DB | one connection per thread, WAL mode, short transactions |

Cancellation is cooperative through an `AtomicBool` + `CancellationToken` in every long loop (chunk encrypt/decrypt, verify). No blocking I/O on the UI thread; a progress dialog is always cancellable.

---

## 5. Error handling

* One error enum per crate (`thiserror`), converted into a single `Am72Error` at the boundary, carrying: user-facing key (i18n), internal code (`E_TOKEN_SIG`), severity, and an optional technical detail that is logged but never shown.
* The player maps every crypto failure to one of nine user strings (PLAYBACK_PASSWORD_SPEC.md §4). Panics are caught at the top of the player and reported as "the package could not be opened", with a log line.
* `#![deny(unsafe_op_in_unsafe_fn)]`, `#![forbid(unsafe_code)]` in every crypto/token/package crate; `unsafe` is allowed only in `am72-machine-id` (CNG/DPAPI FFI) and `am72-media` (FFmpeg FFI), each with a `// SAFETY:` comment on every block.

---

## 6. Logging and telemetry

* `tracing` with a rolling file sink under `%LOCALAPPDATA%\AM72Secure\logs\`, default level `info`, 5 files × 2 MB.
* A redaction layer wraps every log field through a type that can only be constructed for non-secret data; secrets (`Cek`, `MasterKey`, `DevicePrivateKey`, token bytes) implement `Debug` to print `<redacted>` and are never `Display`.
* Never logged: CEKs, master key, key material, full tokens, passwords, file contents. Allowed: IDs, sizes, timings, error codes, versions.
* No network telemetry in v1. A crash-report upload, if ever added, is opt-in and documented.

---

## 7. UI architecture and the Arabic requirement

Two surfaces, one visual language.

| Surface | Content | Framework |
|---|---|---|
| Owner app | 10 sections, tables, forms, dialogs, wizards | egui/eframe + `am72-ui` |
| Player | ~12 strings, one password field, video surface | egui/eframe + `am72-ui` |

**The RTL problem, stated honestly.** egui shapes Arabic correctly since 0.35 (harfrust) and has font fallback since 0.37, but bidirectional *layout* (paragraph direction, mirroring of widget order, mixed Arabic/Latin runs, alignment) is still an open upstream issue (emilk/egui #1016, open as of October 2026). Slint's RTL layout support is also an open RFC (#2294). No Rust-native UI toolkit currently gives Arabic RTL for free.

Therefore `am72-ui` owns a small, testable RTL layer:

1. **Direction-aware layout helpers.** `row()`, `row_rtl()`, `label()`, `field()` that place widgets in logical order and mirror for `rtl`. No screen may use raw `ui.horizontal()`.
2. **Bidi text.** Text runs are reordered with the `unicode-bidi` crate before being handed to egui, and numbers/Latin fragments keep their internal order (the "07/12/2026" and "AM72" cases).
3. **Mirroring rules.** Icons with direction (back/next, chevrons) are swapped; symmetric icons are not.
4. **Bundled fonts.** IBM Plex Sans Arabic (SIL OFL) + a Latin fallback, shipped inside the binary so text never depends on the machine's fonts.
5. **Numbers and dates.** Latin digits in both locales, `dd/MM/yyyy`, as the user's other products already do.
6. **A visual acceptance test** (TEST_PLAN.md §7) that renders every screen in both directions at 100 %/125 %/150 % scaling and diffs against approved baselines.

If that layer fails its acceptance test in Phase 1, the fallback is a documented switch to **Slint** for the app shell (it has real bidi text handling and a native renderer) while keeping the player in egui. That decision point is ADR-0004 and it must be settled in the first week of Phase 1, before any screen is built twice.

Why not WebView/Tauri: a browser would solve RTL for free, but the player has to decrypt a video stream and feed a decoder in-process; a WebView cannot consume a custom byte stream without copying through JavaScript or a local HTTP server, both of which create plaintext exposure and a whole extra attack surface. Splitting the stack (Tauri for the app, native for the player) would double the UI work and the visual language. Recorded as ADR-0004 with the alternatives.

---

## 8. Storage

SQLCipher-backed SQLite via `rusqlite` (`bundled-sqlcipher-vendored-openssl`), one database at `%LOCALAPPDATA%\AM72Secure\data\am72.db`. Key = 32 bytes derived from the owner master key, never stored in the file. Details and schema: DATABASE.md.

The player keeps no database. Its only persistent state is the device key and a small AEAD-protected state file for play counters.

---

## 9. Build and release

* `cargo build --release --target x86_64-pc-windows-msvc`; MSRV pinned in `rust-toolchain.toml`; `Cargo.lock` committed.
* `cargo deny check` (licenses + advisories + bans + sources), `cargo audit` in CI on every push and nightly.
* FFmpeg built from a pinned source tarball with a pinned configure line, recorded in `documentation/BUILD_GUIDE` and in the SBOM. No prebuilt binary from a third party.
* Reproducible-build effort: pinned toolchain, `--remap-path-prefix`, `SOURCE_DATE_EPOCH`; the release checklist records the resulting SHA-256 and whether two builds matched.
* The player binary is built once per release and embedded in every package; the owner app and the player share the same version number.

---

## 10. What the architecture deliberately avoids

| Avoided | Why |
|---|---|
| A licensing server | The product's promise is offline operation; a server adds an outage and a privacy liability |
| A service/driver for Application Locker | Kernel work for a feature that cannot beat an administrator; scope it to WDAC/AppLocker guidance |
| Shell-extension / file-association magic | Requires installation, which the recipient must not need |
| A shared secret in the player | Extract once, forge forever |
| Storing the CEK in the package | Then the package alone would be enough to decrypt |
| Electron/Tauri for the player | Plaintext through a web layer, plus a runtime dependency |
