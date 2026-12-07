# SECURITY_MODEL

Phase 0. Threat model, guarantees, and the exact words that may and may not be used with customers.

---

## 1. Assets, in order of value

| # | Asset | Where it lives | Loss means |
|---|---|---|---|
| A1 | Owner master key (and its signing/wrapping children) | Owner keystore, protected by password + DPAPI/TPM | Every past and future package can be decrypted and every token forged |
| A2 | Content Encryption Keys (CEKs) | Wrapped in the owner DB, and inside each Playback Password | That package is decryptable by whoever holds the key |
| A3 | Plaintext content | Owner's disk before packaging; recipient's memory after unlock | The product's whole purpose is gone |
| A4 | Recipient device private key | TPM or DPAPI-protected file on the recipient machine | One device's authorizations can be replayed elsewhere |
| A5 | Owner signing key | Owner keystore | Tokens can be forged, revocation lists faked |
| A6 | Authorization registry (who got what, when) | Owner DB | Cannot answer "who has this file", cannot revoke, cannot bill |
| A7 | Recipient identity (name, phone) | Owner DB, optional | Privacy exposure for the owner's customers |

---

## 2. Actors

| Actor | Capability | Motive |
|---|---|---|
| **Owner** (the user) | Full control of keys, packages, registry | Wants content to reach paying recipients only |
| **Authorized recipient** | Has the package, a valid token, runs as a normal user | Wants the content; may want to share it |
| **Unauthorized holder** | Has the package file (forwarded, leaked, downloaded) | Wants the content without paying |
| **Determined attacker** | Reverse engineering, debugging, patching, memory dumping, GPU cracking | Wants to break one package, or every package |
| **Administrator / kernel-level attacker** | Can read process memory, patch the player, roll back the clock, snapshot state | Out of scope for prevention; in scope for detection |
| **Network attacker** | Intercepts the Machine ID / Playback Password in transit | Wants a working token; learns nothing useful (see §4) |
| **Impersonator** | Poses as a customer to obtain a token | Wants free authorization |

---

## 3. Trust boundaries

1. **Owner keystore** — everything inside is trusted; nothing outside may influence it except the master password and the Machine ID being validated.
2. **Package file** — untrusted input. Parsed with total functions, size bounds and a single AEAD-verified path.
3. **Playback Password** — untrusted input. Nothing derived from it is used before the signature verifies.
4. **Recipient machine** — untrusted environment. The player defends against accidental corruption and casual tampering, not against its own administrator.
5. **The humans** — the only authentication in the system. See §5.

---

## 4. Threat table

Legend: **P** prevented · **D** detected · **H** made harder · **N** not preventable (documented).

| # | Threat | Outcome | Mechanism / note |
|---|---|---|---|
| T1 | Package opened without a token | **P** | Content is AES-256-GCM under a CEK that exists only inside a valid token |
| T2 | Guessing the Playback Password | **P** | 261 bytes of cryptographically structured data; no secret to guess. Brute force is not a search over a password space |
| T3 | Editing the token (extend expiry, raise play count, change content) | **P** | ECDSA over the whole policy + AEAD AAD; one flipped bit fails |
| T4 | Editing the package (swap payload, drop chunks, reorder) | **P** | Per-chunk AAD includes content_id, file index, chunk index, final flag, length |
| T5 | Using one recipient's token on another machine | **P** | HPKE encapsulation to that device's public key; unwrap needs the private key |
| T6 | Substituting the device public key (fake Machine ID) | **P** (by construction) | A fake key pair yields a token only that fake device can open; it does not help with the real package. The owner is the gate (§5) |
| T7 | Forging a token | **P** | ECDSA P-256 with a key that exists only in the owner keystore |
| T8 | Recovering the CEK from the package | **P** | The CEK is never stored in the package |
| T9 | Nonce reuse / two-time pad | **P** | Counter-based nonces per chunk + per-file random nonce; asserted at runtime |
| T10 | Replay of a token on the same device | **H** | By design the token is reusable until expiry/plays; bounded by `not_after` and `max_plays` |
| T11 | Truncated or malformed package | **P** | Footer hash, manifest AEAD, final-chunk flag, declared chunk counts |
| T12 | Memory/temp-file leakage of plaintext | **H** | No plaintext on disk by design; zeroizing buffers; WER dumps disabled; pagefile exposure remains (**N**) |
| T13 | Clock rollback to defeat expiry | **D/H** | Last-known-good time in an AEAD-protected state file, dual location; determined attacker with admin wins (**N**) |
| T14 | Restoring a VM snapshot to regain plays | **D/H** | Same counter store; a snapshot taken before the plays restores the counter — **N** against a VM-level attacker |
| T15 | Revocation while offline | **N** | Expiry windows only; documented. Immediate revocation needs connectivity |
| T16 | Debugging / patching the player to skip policy checks | **H** | Debugger detection, integrity self-check of the loaded image, no symbols in release; a determined attacker still succeeds. Content confidentiality still holds: a patched player has no CEK without a valid token |
| T17 | Extracting the owner's signing key from the app | **H/P** | The key never exists outside the keystore, which needs the master password; the player links no keystore code |
| T18 | Extracting a shared secret from the player to mint tokens | **P** | No such secret exists; the player holds only a public verification key |
| T19 | Screen recording / camera capture of authorized playback | **N** | Watermark deters and traces; nothing prevents capture of decrypted pixels |
| T20 | Authorized recipient forwards the decrypted file | **N** | Once plaintext exists, it can be copied. Watermark + registry identify the source |
| T21 | Authorized recipient forwards the package + their token | **P** (other devices) / **N** (same device) | The token is device-bound, so it is useless elsewhere; the recipient's own machine still plays it |
| T22 | Administrator reverses the player | **N** | Stated plainly; no DRM claim |
| T23 | Supply-chain compromise of a dependency | **H/D** | Lockfile, `cargo deny`/`audit`, pinned FFmpeg source, SBOM, review of new deps |
| T24 | Malicious package crafted to exploit the parser | **P/H** | Bounded parsers, fuzzing in CI, no `unsafe` in parsers, size caps |
| T25 | Token intercepted in transit (WhatsApp) | **N** (harm) | The token is useless without the device; it also reveals nothing about the content. Interception is a nuisance, not a breach |

---

## 5. The human boundary: social engineering

Nothing in the cryptography stops this: an attacker asks the owner for a Playback Password while pretending to be a customer, or a real customer asks for "a password for my second laptop" and forwards the content.

Controls, all procedural and built into the tool:

* The Machine ID is unauthenticated by design (anyone can generate one). The owner must decide **who** is asking. The owner tool therefore records, for every token: the Machine ID, an optional recipient name, a note, and the channel ("asked on WhatsApp"), and shows that history before issuing.
* Second-device requests are a distinct action in the UI ("Authorize an additional device") and are counted; the registry shows "device 2 of N for recipient X".
* The owner tool warns when the same Machine ID requests a token for a second package within minutes, or when one Machine ID appears under two recipient names.
* The product documentation must tell the owner, in plain language: "The password is the product. Anyone who receives it can open the file on that device."

---

## 6. What may be claimed, and what may not

**May be claimed (and is true):**

* The file cannot be opened without a Playback Password issued for that device.
* The content inside the package is encrypted with AES-256-GCM; without a valid authorization there is no key in the file to decrypt it.
* A Playback Password works only on the device whose Machine ID it was issued for.
* Any modification of the package or the password is detected and refused.
* The owner's master key never leaves the owner's machine and is never inside a package.
* Watermarking identifies the authorized recipient in recordings.
* Authorization expires, and expiry is enforced offline.

**May not be claimed:**

* "Impossible to crack / unbreakable / unhackable."
* "The video cannot be recorded or copied."
* "Revocation is instant" (offline: it is not).
* "The player cannot be reverse engineered."
* "An administrator cannot get the file."
* "One password, unlimited devices."
* "Play count cannot be reset."

The competitor's UI in the reference screenshots ("PC Binding, One Computer, One Password" with a 13-character ID) is a weaker design: a short code plus a shared secret in the program. The honest comparison is that AM72's protection is real but its passwords are long, and its copy protection stops at the point where plaintext reaches the screen.

---

## 7. Residual risks accepted in v1

1. Plaintext in RAM can be captured by an administrator or a kernel attacker.
2. Pagefile may hold decrypted frames.
3. A VM snapshot can restore play counters.
4. Offline revocation is limited to expiry.
5. The player binary can be patched; policy enforcement is best effort, content confidentiality is not.
6. The recipient can always copy what they can watch.
7. An owner who loses the master password loses the ability to authorize existing packages (see KEY_MANAGEMENT.md §6).
8. Unsigned packages trigger SmartScreen warnings (see PACKAGE_FORMAT.md §9).

---

## 8. Security engineering practice

* Threat model reviewed at every phase gate; this table is the checklist for the Phase 10 review.
* Fuzzing targets: token parser, footer parser, manifest parser, chunk stream reader (cargo-fuzz, ≥ 10⁷ executions each before release).
* Constant-time comparisons for tags and identifiers (`subtle`).
* `cargo deny` bans: no `openssl-sys` outside the SQLCipher build, no crypto crates outside the approved list, no `unsafe`-heavy parsers.
* Dependency review: every new direct dependency needs a one-paragraph justification in the dependency report, and a license check.
* Release checklist includes: signature verification on a clean VM, Defender scan, SmartScreen behaviour, and a fresh-machine playback test with no AM72 software installed.
* Disclosure policy and `SECURITY.md` in the repository before the first public release (Phase 11).
