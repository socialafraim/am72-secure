# CRYPTOGRAPHY

Status: Phase 0 design, approved primitives, nothing implemented yet.
Applies to: `am72-crypto` crate, `am72-token` crate, the owner tool and the standalone player.

---

## 1. Principles

1. **No custom primitives.** Every primitive is a standard algorithm from a maintained library. Where a construction is composed (envelope encryption, token), the composition is specified byte-exactly here and reviewed against a published standard where one exists (RFC 9180 for the key encapsulation, RFC 5116/NIST SP 800-38D for the AEAD).
2. **One suite, versioned.** v1 supports exactly one cryptographic suite. Adding a suite is a new token version, never a negotiation between endpoints.
3. **Fail closed.** Any parse error, unknown version, unknown suite, missing field or failed authentication is a hard rejection with a user-level message and no partial decryption.
4. **Only ciphertext at rest.** No plaintext content, unwrapped CEK, or private key is ever written to disk by AM72 code.
5. **Keys are named and separated.** Each key has one job; see [KEY_MANAGEMENT.md](KEY_MANAGEMENT.md).

---

## 2. Primitive selection

| Purpose | Primitive | Parameters | Rust crate (version at Phase 0) | License |
|---|---|---|---|---|
| Content encryption | AES-256-GCM (AEAD) | 256-bit key, 96-bit nonce, 128-bit tag | `aes-gcm` 0.11.1 (RustCrypto) | Apache-2.0 OR MIT |
| Key encapsulation | HPKE, RFC 9180, mode_base | DHKEM(P-256, HKDF-SHA256), HKDF-SHA256, AES-256-GCM | `hpke` 0.15.2 (`nistp` feature) | MIT/Apache-2.0 |
| Device key | ECDSA P-256 / SHA-256, ECDH P-256 | secp256r1 | `p256` 0.14.0 (RustCrypto) | Apache-2.0 OR MIT |
| Token signature | ECDSA P-256 / SHA-256 | raw `r‖s`, low-S required | `p256` 0.14.0 | Apache-2.0 OR MIT |
| KDF / key separation | HKDF-SHA256 (RFC 5869) | per-label `info` | `hkdf` 0.13 (RustCrypto) | Apache-2.0 OR MIT |
| Owner keystore password | Argon2id | m = 64 MiB, t = 3, p = 1, 16-byte salt, 32-byte output | `argon2` 0.6.0 | MIT OR Apache-2.0 |
| Randomness | OS CSPRNG | — | `getrandom` (BCryptGenRandom on Windows) | MIT OR Apache-2.0 |
| Hashing | SHA-256 | — | `sha2` 0.11 | Apache-2.0 OR MIT |

**Why P-256 and not Ed25519/X25519.** Device keys live in the Windows TPM through the CNG Platform Crypto Provider, whose well-supported key types on Windows 10 and 11 are RSA and NIST curves (P-256, P-384). Ed25519/X25519 key storage is not uniformly available there, so choosing them would push device keys back into software storage on many machines. One curve for signature and ECDH also means one dependency and one public-key encoding. This is the same reasoning used for the license-code signing in the user's inventory product, so both products share one signing scheme.

**Why HPKE and not hand-rolled ECDH+AES.** RFC 9180 defines the exact KDF labelling, context binding and nonce derivation. `hpke` implements it and is validated against the RFC's published test vectors. Hand-assembling ECDH + HKDF + AES-GCM is where most home-grown schemes fail.

---

## 3. Content encryption (envelope)

### 3.1 Envelope

```
CEK       32 random bytes, unique per protected content item (per package)
KEK       derived, never stored: HPKE shared secret, per authorization token
Storage   content ciphertext in the package is always AES-256-GCM under the CEK
Token     carries the CEK wrapped to the recipient device key (48 bytes)
```

A new CEK is generated for every package creation, including re-protection of the same file. A CEK is never reused across packages, and never re-wrapped into a token for a second device without the owner issuing a separate token (each token carries its own HPKE encapsulation, so two devices with the same content get two independent 48-byte wrapped copies of the same CEK).

### 3.2 Chunked authenticated encryption

Large files are encrypted in fixed 64 KiB plaintext chunks so that neither creation nor playback needs the whole file in memory, and so that playback can seek.

| Property | Value |
|---|---|
| Plaintext chunk size | 65,536 bytes (last chunk 0…65,536) |
| Ciphertext chunk size | 65,552 bytes (plaintext + 16-byte tag) |
| Nonce (12 bytes) | `chunk_index` (u32 big-endian) ‖ `file_nonce` (8 random bytes, unique per file within a package) |
| AAD | `content_id` (16) ‖ `file_index` (u16 BE) ‖ `final_flag` (u8) ‖ `plaintext_len` (u32 BE) |
| Max chunks per file | 2³² − 1 (≈ 256 TiB) |
| Overhead | 16 B per 64 KiB = 0.024 % |

**Nonce discipline.** `chunk_index` is strictly increasing from 0 within a file and is never reused, so `(CEK, nonce)` pairs are unique by construction; `file_nonce` separates files that share a CEK (folder packages). The encryptor must assert `chunk_index` monotonicity and abort on overflow. Nonce generation is never random and never derived from data content.

**Truncation and reordering.** `final_flag` marks the last chunk, `plaintext_len` is authenticated, and the manifest records `chunk_count` per file, so: a dropped tail fails the manifest check, a dropped middle chunk fails the next chunk's index, a swapped pair fails because the index is in the nonce and AAD, and a shortened chunk fails the length field.

**Streaming API contract** (`am72-crypto::chunked`):

```rust
fn seal_stream(r: &mut impl Read, w: &mut impl Write, cek: &Cek,
               content_id: &ContentId, file_index: u16, file_nonce: [u8;8])
    -> Result<ChunkStats>;              // constant memory: one 64 KiB buffer

fn open_stream(r: &mut impl Read, w: &mut impl Write, cek: &Cek,
               content_id: &ContentId, file_index: u16, file_nonce: [u8;8],
               chunk_count: u32, start_chunk: u32) -> Result<()>;
```

`start_chunk` exists for playback seeking. The player verifies the final chunk before reporting a file as complete.

---

## 4. Key encapsulation for the Playback Password

The owner must wrap the CEK to a device whose only information is a public key recovered from the Machine ID. HPKE base mode does exactly this in one standard step.

```
suite:  mode_base
        KEM  = DHKEM(P-256, HKDF-SHA256)   kem_id  0x0010   Nenc = 65
        KDF  = HKDF-SHA256                 kdf_id  0x0001
        AEAD = AES-256-GCM                 aead_id 0x0002
info:   "AM72-Secure/v1 PlaybackToken"      (constant, binds the use)
aad:    token_header ‖ policy                (8 + 76 bytes, see PLAYBACK_PASSWORD_SPEC)
pt:     CEK (32 bytes)  ->  ct 48 bytes
enc:    65-byte uncompressed P-256 ephemeral public key
```

The owner tool generates a fresh ephemeral key per token (`hpke::single_shot_seal`), so a leak of the owner's keystore does **not** decrypt tokens already issued: the ephemeral private key is discarded immediately. This is the reason for preferring HPKE's ephemeral-static form over a static-static ECDH that would have saved 65 bytes per token.

The device private key never leaves the device; the player performs `single_shot_open` with a key handle that is either a TPM handle or a DPAPI-unwrapped key blob. On success it holds a 32-byte CEK in memory for the session only.

---

## 5. Token signature

```
algorithm  ECDSA over P-256 with SHA-256
encoding   raw r‖s, 64 bytes, big-endian, s normalized to the low half of the order
input      header (8) ‖ policy (76) ‖ enc (65) ‖ wrapped_cek (48)   = 197 bytes
output     64 bytes appended to the token body
```

* The signature is verified **before** the device key is touched, so a malformed or forged token never reaches TPM/DPAPI code.
* Low-S is required on verify; a high-S signature is rejected. This removes signature malleability (the same authorization must not have two valid encodings, which would matter for revocation lists and audit records).
* Signing may use RFC 6979 deterministic nonces (`p256` supports it) to make test vectors reproducible. Deterministic or randomized nonces are both acceptable for production; the verifier does not care.
* The signature does not cover the base32 encoding, separators or letter case: those are presentation.

---

## 6. Policy encoding

The policy is a fixed-width struct, not CBOR/JSON. Fixed widths make parsing total (no ambiguity, no nesting, no length attacks) and keep the token small.

| Offset | Size | Field |
|---|---|---|
| 0 | 16 | `auth_id` random, unique per issuance |
| 16 | 16 | `content_id` |
| 32 | 8 | `device_tag` = SHA-256(device public key, uncompressed)[0..8] |
| 40 | 8 | `not_before` unix seconds (u64 BE) |
| 48 | 8 | `not_after` unix seconds (u64 BE, 0 = no expiry) |
| 56 | 4 | `max_plays` (u32 BE, 0 = unlimited) |
| 60 | 4 | `play_window_secs` (u32 BE, 0 = unlimited) |
| 64 | 8 | `owner_id` |
| 72 | 4 | `flags` (bit 0 offline allowed, bit 1 watermark, bit 2 watermark moving, bit 3 = reserved…) |

`device_tag` is a *binding check*, not a security boundary: the real binding is that only the device private key can open the HPKE ciphertext. The tag lets the player print "this password was issued for a different device" instead of a generic failure, without storing the full public key twice.

---

## 7. Why the Playback Password cannot be short

The owner sends only the Playback Password and the recipient receives nothing else. Therefore the token must carry, inside itself: the signed policy, the HPKE encapsulation, and the wrapped CEK. That is 261 bytes of information, which cannot be compressed below roughly 190 bytes without dropping either the signature or the encapsulation.

Entropy argument for a "short code" alternative: a 6-character Crockford code is 32⁶ = 2³⁰ ≈ 1.07 × 10⁹ possibilities. The package sits on the attacker's own disk, so verification is offline and unthrottled; a single GPU tests billions of AES-GCM tags per second. Any short code that *is* the key is therefore brute-forced in seconds, and any short code that is *not* the key requires a shared secret inside the player, which is extractable from the binary and turns one leak into a generator for every customer. This is exactly the weakness of the commercial product in the reference screenshots, whose passwords are short because the secret lives in the program.

A 522-character string is long to read but trivial to copy: the owner copies from the tool, the recipient pastes into the player. See [PLAYBACK_PASSWORD_SPEC.md](PLAYBACK_PASSWORD_SPEC.md) §6 for the paste and typo-tolerance rules.

---

## 8. Key derivation and domain separation

All HKDF uses are labelled, and no two purposes share a label:

| Label | Input | Output |
|---|---|---|
| `AM72/v1 owner-keystore-kek` | Argon2id(master password) | 32-byte KEK for the keystore AEAD |
| `AM72/v1 owner-sign-seed` | MK | 32-byte seed for the owner signing key |
| `AM72/v1 cek-wrap-key` | MK | 32-byte key that wraps CEKs at rest |
| `AM72/v1 audit-mac` | MK | 32-byte HMAC key for the audit log |
| `AM72-Secure/v1 PlaybackToken` | HPKE `info` | (HPKE context) |

The owner keystore is encrypted with AES-256-GCM under the Argon2id-derived KEK; the Argon2id parameters are stored in the keystore header and must be validated on load against a hard ceiling (reject absurd memory cost to avoid a DoS-by-file).

---

## 9. Verification order in the player

Strict order, each step a distinct internal error code, one generic user message:

1. Size bounds: 8 ≤ decoded length ≤ 4,096 bytes.
2. Header: `version == 1`, `suite == 1`, `policy_len == 76`.
3. Signature: ECDSA verify over the 197-byte body, low-S enforced.
4. `device_tag` compare (constant time).
5. `content_id` compare (constant time).
6. Time window: `not_before ≤ now ≤ not_after`, with clock-skew tolerance of ±300 s.
7. Policy gates: play count, offline window (see §10).
8. HPKE open → CEK. Failure here is reported as "device mismatch", not as a crypto error.
9. Manifest open with the CEK, then chunk streaming.

Nothing derived from the token is trusted before step 3. Internal errors carry a code (`E_TOKEN_SIG`, `E_TOKEN_DEVICE`, …) that is written to the local audit log and never shown as text to the recipient.

---

## 10. Time, counters, rollback

Offline enforcement of expiry and play counts is best effort; the design limits the damage rather than pretending to prevent it.

* `not_after` is a *signed* maximum offline validity chosen by the owner (default 30 days). Short windows are the only reliable revocation lever offline.
* Play counter: an AEAD-protected (HMAC-SHA256 under `audit-mac`-equivalent local key) state file in `%LOCALAPPDATA%\AM72Secure\state\`, plus a mirrored value in `HKCU\Software\AM72Secure\state`. The two must agree; a mismatch is treated as rollback and the stricter value wins, with a warning.
* `issued_at` sanity: if the system clock is earlier than the package build time recorded in the manifest, the player warns and applies the last known good time stored in the state file.
* The player never writes the plaintext content or the CEK to the state file.

---

## 11. Test vectors and validation

Phase 2 must ship, in `tests/vectors/`:

1. RFC 9180 Appendix A test vectors for `DHKEM(P-256, HKDF-SHA256), HKDF-SHA256, AES-256-GCM` — must pass unmodified through `hpke`.
2. NIST AES-256-GCM known-answer vectors.
3. AM72 golden vectors: fixed device key, fixed owner key, fixed CEK, fixed policy, deterministic signature; the full 261-byte token and its 522-character encoding are compared byte for byte.
4. Chunk-level vectors: a 200 KiB file (4 chunks) with expected nonces, AADs and tags.
5. Negative vectors for every row of [TEST_PLAN.md](TEST_PLAN.md) §3.

The Phase 0 spike in `feasibility/spike.py` implements the same formats independently in Python (RFC 9180 labelled KDF, same byte layouts) and is the cross-check: a Rust implementation that produces the same sizes and interoperates with the Python encoder is a strong sign the spec is unambiguous. Its recorded output is in `feasibility/feasibility-output.txt`.

---

## 12. What is deliberately not used

| Rejected | Reason |
|---|---|
| AES-CBC / AES-CTR without a MAC | Unauthenticated; padding oracles; no chunk authentication |
| ChaCha20-Poly1305 | Fine algorithm, but AES-GCM is hardware-accelerated on every x64 target and one AEAD keeps the suite table small |
| Ed25519 / X25519 | Poor TPM key-storage support on Windows (see §2) |
| RSA-2048 | Large signatures (256 B), slow generation, no benefit here |
| Password-derived keys for content | Content keys must not depend on human-entropy secrets |
| A "player password" checked in code | Security theatre; the CEK is what must be protected |
| Obfuscation / packing as the protection | Detection only; explicitly out of scope as a security mechanism (see SECURITY_MODEL.md §6) |
| Static shared secret in the player | One leak compromises every package ever made |
