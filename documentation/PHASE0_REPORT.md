# AM72 SECURE — PHASE 0 REPORT

Research, architecture, security model and feasibility proof.
Date: 2026-12-07. Author: Phase 0 engineering. Status: **awaiting owner approval — no implementation code has been written.**

---

## 1. Executive summary

**The mandatory workflow is feasible and has been demonstrated end to end**, in an independent implementation, with real cryptographic operations and real byte sizes. The three pieces the specification worried about all hold:

| Question the specification asked | Answer |
|---|---|
| Can a Machine ID alone give the owner the recipient's public key? | **Yes.** 37 bytes (version, algorithm, compressed P-256 public key, 2-byte check) → 74 displayed characters. The owner decodes it, verifies the check, and has a usable HPKE recipient key. |
| Can one Playback Password carry a signed policy, the device-bound key encapsulation and the content key? | **Yes.** 261 bytes → 522 characters, of which 76 bytes are policy, 65 the encapsulation, 48 the wrapped content key and 64 the signature. |
| Does the device private key stay local? | **Yes.** It is generated on the device (TPM where available, DPAPI otherwise), is never transmitted, and the token can only be opened with it. The player holds only a public verification key. |

**The price is length.** 522 characters, not the 10–20 the competing product shows. That is the unavoidable arithmetic of putting a device-bound key and a signature into one string with no secret inside the program; it is analysed in CRYPTOGRAPHY.md §7 and the alternative (a short code with a shared secret in the player) is rejected because one leak would let anyone mint passwords for every package.

**Two decisions are blocking and belong to the owner**, not to engineering: the project's open-source licence (it decides how FFmpeg is linked — ADR-0005, O-1) and whether he buys a code-signing certificate (without one, recipients see a Windows SmartScreen warning — R-03, O-4). Everything else can proceed.

No repository existed (`github.com/Afraim72/am72-secure` returns 404 as of today; the account exists). This is a greenfield design, so nothing had to be preserved or migrated.

---

## 2. What Phase 0 delivered

| Deliverable | File |
|---|---|
| Product definition, scope decisions, acceptance criteria | `documentation/PRODUCT_SPEC.md` |
| Component, crate and process architecture | `documentation/ARCHITECTURE.md` |
| Threat model, guarantees, allowed and forbidden claims | `documentation/SECURITY_MODEL.md` |
| Algorithms, parameters, byte formats, verification order | `documentation/CRYPTOGRAPHY.md` |
| Owner key hierarchy, keystore, rotation, recovery, device keys | `documentation/KEY_MANAGEMENT.md` |
| Machine ID format and lifecycle | `documentation/MACHINE_ID_SPEC.md` |
| Playback Password format, policy, UX, error states | `documentation/PLAYBACK_PASSWORD_SPEC.md` |
| Package container, integrity chain, signing constraint, sizes | `documentation/PACKAGE_FORMAT.md` |
| Registry schema, encryption, migrations, recovery | `documentation/DATABASE.md` |
| Test plan with IDs, gates and recording rules | `documentation/TEST_PLAN.md` |
| Dependency inventory and licence analysis | `documentation/DEPENDENCIES_AND_LICENSES.md` |
| Risk register with owners and decisions | `documentation/RISK_REGISTER.md` |
| Seven architecture decision records | `documentation/adr/0001…0007` |
| Feasibility spike (throwaway) + recorded output | `documentation/feasibility/spike.py`, `feasibility-output.txt` |
| Handoff state | `handoff/Handoff.md` |

---

## 3. Feasibility proof

### 3.1 What was actually run

A standalone Python reference implementation (`documentation/feasibility/spike.py`, ~450 lines) of the exact formats specified in this document set: Crockford Base32, RFC 9180 HPKE base mode with DHKEM(P-256)/HKDF-SHA256/AES-256-GCM, ECDSA P-256 signing with raw `r‖s`, chunked AES-256-GCM, and the Machine ID and token layouts. It uses the Python `cryptography` library (OpenSSL) for the primitives — **not** the Rust crates that the product will use — because the Phase 0 environment has no Rust toolchain.

What that proves: the *design* (sizes, formats, bindings, failure modes) is sound and unambiguous. What it does not prove: that the Rust implementation is correct. That is Phase 2, with the RFC test vectors and the golden vectors in TEST_PLAN.md §3.

### 3.2 Measured results

```
owner verification key embedded in every package (SPKI DER)   91 bytes
Machine ID                                                    74 chars (60 payload + 14 separators)
owner recovers device public key from the Machine ID           65 bytes uncompressed
Playback Password                                            522 chars (261 bytes)
  header 8 · policy 76 · HPKE enc 65 · wrapped CEK 48 · signature 64
encrypt 3 MiB (49 chunks)                                     5.0 ms, +784 bytes overhead
owner issues one token                                        6.14 ms
player validates token + unwraps CEK                          0.59 ms
decrypt 3 MiB                                                 4.2 ms, plaintext identical
encrypt 64 MiB                                                655 MiB/s
decrypt 64 MiB                                                739 MiB/s
```

### 3.3 The workflow, step by step, with the mechanism at each step

**Recipient side, first run.** The player generates a P-256 key pair — in the TPM through the CNG Platform Crypto Provider when available, otherwise as a CNG software key whose private blob is stored DPAPI-protected. It builds the Machine ID from the **public** half only:

```
0x01 (format) ‖ 0x01 (P-256) ‖ compressed public key (33) ‖ SHA-256(body)[0..2]
→ 37 bytes → 60 Crockford Base32 characters → 040G-726H-EG3C-…-BJXG
```

The private key is never exported, never leaves the process boundary except into TPM/DPAPI storage, and is not derivable from anything in the Machine ID.

**Recipient → owner.** One string. It is public information; sending it over WhatsApp reveals nothing and lets nobody decrypt anything.

**Owner side.** The tool decodes the Machine ID, verifies the 2-byte check, validates the version and the curve point, and now holds the recipient's public key. It:

1. selects the content record and unwraps that content's CEK from the registry with `K_wrap`;
2. builds a 76-byte policy (authorization id, content id, device tag, validity window, play limits, owner id, flags);
3. performs HPKE `single_shot_seal` with a **fresh ephemeral key** to the recipient's public key, `info = "AM72-Secure/v1 PlaybackToken"`, `aad = header‖policy`, plaintext = the CEK → 65-byte encapsulation + 48-byte wrapped CEK;
4. signs `header‖policy‖enc‖wrapped` with the owner's ECDSA key → 64 bytes;
5. encodes 261 bytes as 522 characters and shows it with a Copy button;
6. writes the registry and audit rows **before** showing the password.

**Owner → recipient.** One string. It is useless to anyone else: the wrapped CEK can only be opened with the private key that matches the public key inside the Machine ID, and the policy inside it is bound to that same device and to that one package.

**Recipient side, unlock.** The player parses the token with total functions, verifies the signature **first** (so a forged or malformed token never touches TPM or DPAPI code), then compares the device tag and the content id, then checks the time window and play count, and only then performs HPKE `open` with the local private key. On success it holds a 32-byte CEK for the session, decrypts the manifest, and streams the content chunk by chunk. Measured: 0.59 ms from paste to CEK.

**Why the private key cannot be substituted.** The token contains no key and no secret that could be extracted from the player. The only value that opens it is a private key that never left the recipient's machine. A copy of the token on another machine fails at the HPKE step; a copy of the package fails because there is no key inside it.

### 3.4 Negative tests, all rejected

| Attack | Result |
|---|---|
| Same token on a different device | rejected — "issued for another device" |
| One bit flipped inside the token | rejected — signature |
| Token used with another package | rejected — content binding |
| Token presented after expiry | rejected — time window |
| Token signed by a different owner key | rejected — signature |
| Chunks reordered | rejected — AEAD |
| Payload truncated | rejected — AEAD |
| Payload modified | rejected — AEAD |

---

## 4. Limitations found before implementation

These are stated now, not discovered in production.

1. **The password is long.** 522 characters, one copy and one paste. It cannot be shortened without either removing the signature (394 characters) or putting a shared secret in the player (short, and broken by one leak). Owner confirmation needed (O-2).
2. **Offline revocation is not immediate.** Expiry is the only lever: default 30 days. A revoked customer keeps playing until then (ADR-0006).
3. **An open-source player can be patched.** Content stays encrypted (a patched player has no CEK without a token), but expiry, play counts and watermarks can be bypassed by a determined attacker. This is true of any local player, closed or open; with open source it is simply easier.
4. **Signing must happen per package.** Appending the payload invalidates an Authenticode signature, so the owner signs each finished package with his own certificate. Without a certificate, Windows SmartScreen will warn on a file received over chat (PACKAGE_FORMAT.md §9).
5. **2 GB practical delivery cap** over WhatsApp; longer videos need the two-file mode, splitting, or a link.
6. **TPM availability varies.** On VMs and some older machines the device key falls back to DPAPI, and clearing the TPM or reinstalling Windows changes the Machine ID and requires a new password.
7. **Plaintext exists in RAM** during playback; an administrator or kernel-level attacker can read it. Pagefile exposure remains.
8. **Arabic RTL is not free in any Rust UI toolkit.** egui needs a custom bidi/layout layer; the alternative (Slint) has the same gap. A one-week gate in Phase 1 decides (ADR-0004).

---

## 5. Research findings

| Area | Finding | Consequence |
|---|---|---|
| Rust crypto libraries | RustCrypto covers AES-GCM, P-256, HKDF, SHA-2, Argon2; `hpke` 0.15.2 implements RFC 9180 with a `nistp` feature for P-256. All are actively released in 2026 and permissively licensed. | Approved stack; no proprietary crypto needed. |
| Windows CNG / DPAPI / TPM | TPM-backed keys via `NCryptCreatePersistedKey` on the `MS_PLATFORM_CRYPTO_PROVIDER`; DPAPI (`CryptProtectData`) as the universal fallback; the `windows` crate 0.101 exposes both. | Device key tiering is practical; no kernel code needed. |
| Device identity | A hardware fingerprint cannot carry a public key and would force a shared secret. A 37-byte public-key identifier is the smallest honest design. | Machine ID spec fixed at 37 bytes / 74 characters. |
| Offline token authorization | HPKE + ECDSA gives a self-contained device-bound token with no server. Length is the only cost. | Proven by the spike. |
| Standalone packaging | Append-to-exe with a footer is simple and streaming-friendly, but conflicts with pre-signing the player. | ADR-0003; signing decision (O-4). |
| Large-file authenticated encryption | 64 KiB AES-GCM chunks with counter nonces give constant memory, seeking, and full tamper detection at 0.024 % overhead. | Proven at 655/739 MiB/s. |
| Video streaming | In-process FFmpeg decode is the only design that avoids plaintext in temp files or pipes; format coverage (MKV/AVI/WMV/WebM) rules out Media Foundation alone. | ADR-0005, licence decision (O-1). |
| FFmpeg licensing | LGPL-2.1+ by default, GPL-2.0+ with `--enable-gpl`, nonfree parts not redistributable. Static linking + LGPL is awkward; GPL-3 project + static GPL FFmpeg is clean. | O-1. |
| Windows application control | WDAC and AppLocker are the only real enforcement; both need administrator rights and both are bypassable by an administrator. A user-mode "locker" is theatre. | ADR-0007, scope reduction (O-7). |
| Database encryption | SQLCipher Community Edition (BSD-style) through `rusqlite` gives whole-file encryption with one key derived from the master key. | Approved. |
| Dependency security | Lockfile + `cargo deny` + `cargo audit` + pinned vendored FFmpeg/SQLCipher/OpenSSL + SBOM. | CI gates defined. |
| Arabic UI | egui: Arabic shaping yes (harfrust ≥ 0.35), font fallback yes (≥ 0.37), bidi layout still an open upstream issue. Slint: RTL layout also an open RFC. | ADR-0004 with a one-week gate. |

---

## 6. Decisions the owner has to make

| ID | Decision | Recommendation | Why it blocks |
|---|---|---|---|
| **O-1** | Project licence: **GPL-3.0** (static GPL FFmpeg, single exe) or **MIT/Apache** (LGPL FFmpeg as DLLs, extra extraction step) | GPL-3.0 | Sets `LICENSE` before the first commit and decides how the video path is built |
| **O-2** | Accept the 522-character Playback Password (copy/paste), or choose the 394-character no-signature variant | Accept 522 | Changes the token format and every test vector |
| **O-3** | Accept the egui + custom RTL plan with the one-week gate | Accept | Determines the UI framework and the first two weeks of Phase 1 |
| **O-4** | Buy a code-signing certificate (~annual cost, identity verification) and sign every package? | Yes, if he sells to customers | Without it, every package triggers a Windows warning |
| **O-5** | Delivery policy for large content: two-file mode, split, or cloud link | Two-file mode as the fallback | Determines whether mode B must be polished in Phase 3 |
| **O-6** | Accept 30-day default validity (renewal by request) or a different window | 30 days, adjustable per package | Sets the real-world meaning of "revocation" |
| **O-7** | Approve the Application Locker reduction to a WDAC/AppLocker policy assistant | Approve | Removes a headline feature and a fake-security risk |
| **O-8** | Accept the "no master-password recovery" rule, with a forced encrypted backup at setup | Accept | It is a product promise to the owner about his own data |
| **O-9** | Signing-key rotation: use the token header's `key_id` byte and the package's verification-key block in v1, or keep one key and defer | Use it — the field already exists and costs nothing | Cheap now, a format break later |
| **O-10** | Provide a test corpus: 10–20 real files from his catalogue (each required format, Arabic subtitles, long videos, large folders) | Yes | Without real files, the video matrix in Phase 7 cannot be tested honestly |
| **O-11** | Strict play-count mode (refuse to play if the counter state is missing) | Offer as a per-package policy, default off | Affects the player's behaviour after a crash or cleanup |
| **O-12** | Budget for an external security review before the public release | Yes, if the product is sold | Single-developer crypto needs a second pair of eyes |

---

## 7. Phase 1 plan, once approved

Week 1 (the gate week):

1. Create the workspace, the crate skeleton, `rust-toolchain.toml`, CI with `cargo deny`/`cargo audit`, and the `main`/`work`/`handoff` structure.
2. Build the RTL prototype of four screens and run T-UI-001…006. **Decide egui vs Slint at the end of the week.**
3. Set up error handling, logging with redaction, and the secret types (`Cek`, `MasterKey`) that cannot be printed.
4. Land the golden-vector harness (empty vectors, structure ready).

Week 2: the first real code — `am72-crypto` chunking and `am72-token` parse/verify against the Phase 0 formats, with the RFC 9180 and AM72 golden vectors passing.

Estimated effort for the whole product, single developer with AI assistance, after approval:

| Phase | Estimate |
|---|---|
| 1 Rust foundation | 2 weeks |
| 2 Cryptography and key management | 3 weeks |
| 3 Package format | 2 weeks |
| 4 Standalone player | 3 weeks |
| 5 Owner Mode | 3 weeks |
| 6 File and folder protection | 2 weeks |
| 7 Video protection | 4 weeks |
| 8 Authorization management | 2 weeks |
| 9 Application Locker (policy assistant) | 1 week |
| 10 Security review, fuzzing, fixes | 3 weeks |
| 11 Open-source release | 1 week |
| **Total** | **≈ 26 weeks** |

The three riskiest items are the RTL layer (week 1 gate), video integration (Phase 7), and code signing plus SmartScreen reputation (which depends on O-4 and takes weeks of reputation-building after the first signed release, so it should start early).

---

## 8. What was not done, deliberately

* No application code, no repository, no installer, no build scripts, no production files. The only executable artifact is the throwaway Python spike, clearly marked as such, kept because it pins the byte formats and gives the Rust implementation a cross-check.
* No test was reported as passed. The spike's checks are recorded as spike output, not as product test results.
* No marketing claim was written. SECURITY_MODEL.md §6 lists what may be said and what may not, so that the sales copy cannot drift into a promise the design cannot keep.

---

## 9. Owner decisions, recorded 2026-12-07

| ID | Decision | Effect |
|---|---|---|
| O-1 | **GPL-3.0** project licence, GPL FFmpeg statically linked, single executable | `LICENSE` is GPL-3.0; ADR-0005 accepted; `deny.toml` allows GPL-3.0 |
| O-2 | **522-character signed token** accepted; no shared secret in the player | token format frozen; the 394-character variant is dropped, not deferred |
| O-4 | **No code-signing certificate for now**; keep the signing stage in the build so a certificate can be added without an architecture change | ADR-0008; `signed = false` recorded per package; the app warns and gives the recipient the right sentence |
| O-8 | **No master-password recovery**, forced encrypted backup at setup | KEY_MANAGEMENT.md §6 stands as written |
| O-13 | **AM72 Secure is fully independent**: no licensing, Machine ID format, token format or keygen shared with the inventory program | ADR-0009; own owner tool and own crypto core; CI fails on any dependency outside this workspace |

O-3, O-5, O-6, O-7, O-9, O-10, O-11 and O-12 follow the recommendations in §6 unless the owner says otherwise.
Phase 1 started on this basis.
