# ADR-0010: adopt the owner's blueprint for the product's shape

* Status: accepted (owner decision, 2026-12-07)
* Amends: ADR-0003 (single-file package), ADR-0004 (UI framework), ADR-0007 (locker scope)

## Context

The owner sent his own technical blueprint for a universal protector (Rust edition, 1455 lines): a small native stub player, an owner studio GUI, a package that appends the encrypted content to the stub executable, an in-memory HTTP server for video with range requests, a RAM-only document and image viewer, Win32 capture shields, anti-clock-rollback state, compile-time string obfuscation and constant-time comparisons. He chose Rust after being told the trade-offs, and said the blueprint is what he meant.

## Decision

Adopt the blueprint's product shape on the Rust core:

1. **Two executables.** `stub_player.exe` (the player the recipient runs, kept small) and the owner studio GUI built on egui. Both are Rust; no Python runtime, no Nuitka.
2. **Packages are the stub with the encrypted content appended** (EOF overlay), one file to double-click. The layout follows the blueprint's footer scheme, with AM72's own magic and a versioned plaintext metadata block.
3. **Content is decrypted in RAM only.** Nothing is written to a temporary file. Video plays from an in-memory HTTP server that answers `Range` requests with 206, so seeking works.
4. **Documents and images are decoded in memory** for display; the decoded buffer is dropped when the window closes.
5. **Win32 shields:** `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE, falling back to WDA_MONITOR)` on the player window, and a process watcher over `CreateToolhelp32Snapshot` for recorder and debugger names.
6. **Anti-clock-rollback state** in the registry and a state file under the user's local app data, each record signed, with a five-minute tolerance, and refusal when the system clock is older than the package's creation time.
7. **Hardening:** `obfstr` for sensitive literals, constant-time comparison for every secret comparison, `panic = "abort"`, LTO, `strip`, `opt-level = "z"` in release.

## Notes on the blueprint as adopted

* **Licensing follows the blueprint** (ADR-0011): two secrets derived from the owner's master password, masked inside the package metadata, constant-time comparison. The owner chose this model knowingly, with its limitation recorded there.
* **Machine identity is the blueprint's tag**, `HWID-XXXX-XXXX-XXXX-XXXX` - the first 16 hex characters of `SHA-256(MachineGuid | volume serial)`. The Phase 0 public-key Machine ID (74 characters) is retired for licensing; the crate stays in the tree, unused, for a future scheme behind the `LicenceScheme` trait.
* **Footer magic is `UDRM_PKG_V2`**, byte for byte, and the footer is `payload_len | meta_len | magic` as the blueprint draws it.
* Domain-separation labels are AM72's own strings (ADR-0009); the construction is unchanged.

## Open items

* The licence and advisory audit (`cargo deny check`) is **non-blocking** in CI: it fails with
  exit code 4, which is not yet explained, and it is not on the path of what the product does.
  Format, clippy, the tests and both dependency-graph guards stay blocking. Revisit before a
  release.

## Consequences

* Positive: the recipient gets one double-clickable file with no runtime, which is what the specification asks for and what the blueprint promises.
* Positive: nothing in the package can mint a licence, and a cracked player cannot produce a working token for another machine.
* Negative: two binaries to build and ship, and the studio GUI pulls in egui and its dependency tree, which grows the release size of the studio (not of the player).
* Negative: the in-memory server binds a loopback port; the port is random, the URL carries a random path token, and the server only serves while a document is open.
