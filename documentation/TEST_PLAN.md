# TEST_PLAN

Phase 0. Nothing in this document has been executed except where explicitly marked. **No result may be reported as passed until it was actually run on the recorded build.**

---

## 1. How results are recorded

Every test has a stable ID (`T-CRYPTO-003`). `handoff/test-results/` holds one file per run:

```
run: 2026-12-XX  build: <git sha>  machine: <Win10 22H2 x64 VM>  executor: <name>
T-CRYPTO-003  PASS  (assert: tag mismatch rejected, code E_PACKAGE_CHUNK)
T-TOKEN-011   FAIL  (see log line 412; expected device message, got signature message)
```

Rules: a test without a recorded build SHA and machine description counts as not run; a flaky test is a bug, not a retry; fuzz findings become regression tests before the fix is merged.

---

## 2. Test levels

| Level | Where | Gate |
|---|---|---|
| Unit | per crate, `cargo test` | every push |
| Golden vectors | `tests/vectors` | every push; blocks merge if changed without an ADR |
| Integration | `tests/` against real files and real keys | every push |
| Fuzz | `cargo fuzz`, 4 targets | nightly; ≥ 10⁷ runs per target before release |
| UI/visual | screenshot diff, both directions, three scalings | before each phase gate |
| Clean-machine | fresh Win10 + Win11 VMs, no AM72 installed | before each release |
| Performance | scripted benchmarks | before each release |

---

## 3. Cryptography (T-CRYPTO)

| ID | Test | Expected |
|---|---|---|
| 001 | RFC 9180 Appendix A vectors, DHKEM(P-256)/HKDF-SHA256/AES-256-GCM | exact match |
| 002 | NIST AES-256-GCM KATs | exact match |
| 003 | Encrypt/decrypt 1 B, 64 KiB−1, 64 KiB, 64 KiB+1, 10 MiB | round-trip identical |
| 004 | Wrong CEK | AEAD failure, no plaintext emitted |
| 005 | One bit flipped in ciphertext, tag, AAD, or nonce | failure at that chunk |
| 006 | Chunk reordering (swap 2 and 3) | failure at chunk 3 |
| 007 | Chunk duplication (2 twice) | failure |
| 008 | Truncation at every chunk boundary | failure; no partial file reported as complete |
| 009 | Extra bytes appended | failure (trailing data) |
| 010 | Nonce uniqueness: encrypt 10⁶ chunks, assert no duplicate (key, nonce) | none |
| 011 | Chunk index overflow at u32 max (synthetic) | clean error, not a panic |
| 012 | Zeroization: buffers wiped after use (`zeroize` semantics) | unit assertion |
| 013 | HPKE open with a mismatched `info` string | failure |
| 014 | HPKE open with tampered AAD | failure |
| 015 | Signature: high-S rejected, low-S accepted | as specified |
| 016 | Signature over a 197-byte body with every single bit flipped (1,576 cases) | all rejected |

---

## 4. Device identity (T-DEV)

| ID | Test | Expected |
|---|---|---|
| 001 | 10,000 random keys: encode → decode → same public key | exact |
| 002 | Single-character substitution in all 60 positions × 31 wrong chars | rejected (checksum) |
| 003 | `O`/`I`/`L` substitution accepted as 0/1/1 | accepted |
| 004 | Lowercase input | accepted |
| 005 | Separators `-`, space, `_`, newlines anywhere | accepted |
| 006 | 36/38-byte payloads, empty, 1,000 chars | rejected, bounded |
| 007 | Point not on curve | rejected |
| 008 | `format_version = 2` | "newer player" message |
| 009 | TPM present: key created, non-exportable, survives reboot, Machine ID stable | as specified |
| 010 | TPM absent (VM): falls back to DPAPI, Machine ID stable across reboots | as specified |
| 011 | DPAPI blob copied to another user profile | key unusable → new Machine ID |
| 012 | TPM cleared | new Machine ID, old token rejected with "different device" |
| 013 | Two Windows users on one machine | different Machine IDs |
| 014 | Corrupt device key file | clear error, offer reset, never a silent new ID |
| 015 | Player data folder deleted | new Machine ID after re-init, old token rejected |

---

## 5. Authorization and token (T-TOKEN)

| ID | Test | Expected |
|---|---|---|
| 001 | Correct device, valid token | CEK unwrapped, content plays |
| 002 | Different device | `E_TOKEN_DEVICE`, no TPM/DPAPI call for unwrap |
| 003 | Token for another package | `E_TOKEN_CONTENT` |
| 004 | Expired token | `E_TOKEN_EXPIRED` |
| 005 | `not_before` in the future beyond skew | "not yet valid" |
| 006 | Clock skew +250 s / −250 s | accepted |
| 007 | Clock skew +400 s | rejected |
| 008 | `max_plays = 3`: plays 1-3 succeed, 4 fails | `E_TOKEN_PLAYS` |
| 009 | Play counter file deleted | falls back per policy, warning recorded |
| 010 | Play counter rolled back (restore older copy) | mismatch detected, stricter value used |
| 011 | Malformed base32 (invalid char) | `E_TOKEN_SIZE`/parse error, no panic |
| 012 | 600-char paste with newlines | accepted |
| 013 | Every truncation length 8…261 | rejected, bounded time |
| 014 | Unknown `flags` bit | rejected |
| 015 | Unknown version/suite | "newer version" message |
| 016 | Token signed by a different owner key | `E_TOKEN_SIG` |
| 017 | Token with the CEK replaced by random bytes | signature fails first |
| 018 | 10,000 random byte strings of length 261 | no panic, all rejected |
| 019 | Fuzz target `token_parse`, 10⁷ runs | no panic, no OOM, no long loop |
| 020 | Owner tool: Machine ID typo | rejected with "looks mistyped", no token |

---

## 6. Package (T-PKG)

| ID | Test | Expected |
|---|---|---|
| 001 | Create → verify → play a 1 MiB file | identical bytes |
| 002 | 10 GB sparse file, create and play | RSS < 64 MiB, throughput ≥ 300 MiB/s |
| 003 | Interrupted creation (kill at 50 %) | temp + journal, original intact, resume works |
| 004 | Disk full during creation | clean abort, original intact |
| 005 | Footer truncated by 1…200 bytes | rejected |
| 006 | Footer hash wrong | rejected before any read |
| 007 | `payload_len` beyond EOF | rejected |
| 008 | Payload replaced with another package's payload | chunk AAD failure |
| 009 | Manifest decrypts but `chunk_count` disagrees | rejected |
| 010 | Manifest missing a file | rejected |
| 011 | Package renamed, moved, opened from a network share | works / clear error for share without read-share |
| 012 | Package opened twice | second instance focuses the first |
| 013 | Package on a read-only medium | plays, no state write failure crash |
| 014 | `min_player_version` newer than the player | "newer version" message |
| 015 | Fuzz target `footer_parse`, `manifest_parse`, 10⁷ runs | no panic |

---

## 7. UI, language and RTL (T-UI)

| ID | Test | Expected |
|---|---|---|
| 001 | Every screen rendered in `ar` and `en` at 100/125/150 % | screenshot diff against approved baseline |
| 002 | Arabic labels: no clipping, no reversed order, correct joining | visual |
| 003 | Mixed strings ("Machine ID: 040G-726H…", "07/12/2026", "AM72 Secure") in an Arabic screen | LTR fragments keep order inside RTL text |
| 004 | Machine ID and Playback Password fields in Arabic UI | LTR, monospace, no bidi reordering of characters |
| 005 | Widget order mirrored (close button, chevrons, table columns) | mirrored where meaningful, not where not |
| 006 | Switching language at runtime | full flip, no restart, no lost input |
| 007 | Long Arabic error message in a dialog | wraps, no truncation, no horizontal scrollbar |
| 008 | Keyboard-only operation of the player (Tab, Enter, Esc) | complete |
| 009 | High contrast / dark + light | readable, contrast ≥ 4.5:1 for text |
| 010 | Screen reader: control names exposed | accessible names present (egui `accesskit`) |

T-UI-001 is the **Phase 1 gate**: if the egui RTL layer cannot pass 001-006 in the first week, the framework decision (ADR-0004) switches to the fallback before screens are built.

---

## 8. Windows compatibility (T-WIN)

| ID | Test | Expected |
|---|---|---|
| 001 | Clean Windows 10 22H2 x64 VM, no AM72, standard user | package plays |
| 002 | Clean Windows 11 24H2 x64 VM, no AM72, standard user | package plays |
| 003 | Windows 11 with TPM 2.0 | tier 1 device key, Machine ID stable |
| 004 | Windows 10 VM without TPM | tier 2 fallback |
| 005 | Non-admin user, no UAC prompt at any point | none |
| 006 | Path with Arabic characters and spaces (`D:\كورسات\محاضرة 1.exe`) | works |
| 007 | Non-Latin Windows username | works (DPAPI path) |
| 008 | Defender full scan on package + player | no detection (must be re-checked at each release) |
| 009 | SmartScreen behaviour of an unsigned vs signed package | documented behaviour, not a surprise |
| 010 | Windows 10 32-bit, Windows 7, ARM64 | refused with a clear message (x64 only) |
| 011 | Remote Desktop session | playback works |
| 012 | Machine with 2 GB RAM | plays a 720p file |

---

## 9. Performance budgets

| Metric | Budget | Measured (Phase 0 spike, Python, not the target) |
|---|---|---|
| Package creation throughput | ≥ 300 MiB/s | 655 MiB/s |
| Playback decrypt CPU at 4K30 H.264 | < 5 % of one core | 739 MiB/s decrypt ≈ 3 % at 60 Mbit/s |
| Player cold start to Machine ID displayed | < 1.5 s | — |
| Token validate + unwrap | < 50 ms | 0.6 ms |
| Package open → first frame | < 2 s for a local file | — |
| Peak RSS during 10 GB playback | < 64 MiB (excluding decoder) | — |
| Owner app cold start (unlocked) | < 2 s | — |

The spike numbers come from `documentation/feasibility/feasibility-output.txt`; they show the design has headroom, not that the product meets the budget. Rust must be measured on the target.

---

## 10. Security review gate (Phase 10)

Exit criteria before any release:

1. Every threat in SECURITY_MODEL.md §4 has a test or a documented acceptance.
2. No open critical or high finding.
3. Fuzz targets at ≥ 10⁷ runs with zero crashes.
4. `cargo deny` clean (licenses, advisories, bans, sources).
5. Dependency inventory and SBOM published with the release.
6. Clean-machine tests green on both Windows versions.
7. Release artifacts hashed (SHA-256) and the hashes published.
8. A written statement of what the release does **not** protect against, matching SECURITY_MODEL.md §6.
