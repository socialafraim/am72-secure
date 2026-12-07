# MACHINE_ID_SPEC

Version 1. Applies to the standalone player (producer) and the owner tool (consumer).

---

## 1. Purpose

The Machine ID is the **only** information the recipient sends to the owner. It must therefore be enough for the owner to obtain the recipient's device public key, with no file, no code and no second message.

It is **public information**. It contains no secret, and publishing it is harmless: it is a public key plus a version and a check value.

---

## 2. Design

| Property | Decision |
|---|---|
| Payload | format id (1) ‖ key algorithm (1) ‖ compressed P-256 public key (33) ‖ check (2) = **37 bytes** |
| Encoding | Crockford Base32 (alphabet `0-9A-Z` without `I`, `L`, `O`, `U`) |
| Encoded length | 60 characters (last character carries 4 padding bits, always zero) |
| Display | grouped in 4s with `-`: `XXXX-XXXX-…` = **74 characters**, 15 groups |
| Case | case-insensitive; the player displays upper case |
| Typo tolerance | `O`→`0`, `I`→`1`, `L`→`1`; separators `-`, space, `_` ignored |
| Check value | first 2 bytes of `SHA-256(payload[0..35])` |
| Secret content | none |

### Byte layout

```
offset  size  field
0       1     format_version = 0x01
1       1     key_alg        = 0x01  (P-256, SEC1 compressed, ECDH+ECDSA capable)
2       33    device_public_key  (0x02/0x03 prefix + 32-byte X)
35      2     check = SHA-256(bytes[0..35])[0..2]
37
```

### Example (produced by the Phase 0 spike)

```
040G-726H-EG3C-XMA0-831X-KYW4-VN72-M462-GNH3-9BPK-5ZFY-XWZM-J2YP-5V7Q-BJXG
```

37 bytes → 60 base32 characters → 74 displayed characters. The owner tool decodes, verifies the check, rejects unknown `format_version`/`key_alg`, decompresses the point to the 65-byte uncompressed form used by HPKE, and rejects points not on the curve.

### Why 37 bytes and not a hardware fingerprint

The spec forbids deriving security from hardware serial numbers, and a fingerprint cannot carry a public key. A hardware-derived ID would make the owner's token symmetric (shared secret in the player) and would let a copied disk image run on another machine. A public key recovered from the ID gives an asymmetric wrap: only that device can open the token, and the player needs no secret at all.

37 bytes is the smallest size that still carries a real P-256 key. It is longer than the competitor's 13-character ID in the reference screenshot, and that length is the visible price of the security property; it is one copy-paste either way.

---

## 3. Generation on the device

The player creates the device key on first run and stores it, in this order of preference:

| Tier | Mechanism | Where the private key lives | Notes |
|---|---|---|---|
| 1 | TPM 2.0 via CNG **Microsoft Platform Crypto Provider** (`MS_PLATFORM_CRYPTO_PROVIDER`): `NCryptCreatePersistedKey` with `NCRYPT_ECDH_P256_ALGORITHM`, `NCRYPT_UI_PROTECT` off, key name `AM72-Device-v1` | Non-exportable inside the TPM | Best case: the key cannot be copied off the machine. Requires TPM 2.0 present and enabled. |
| 2 | CNG software key (`MS_KEY_STORAGE_PROVIDER`), private blob exported once and stored as a **DPAPI**-protected file (`CryptProtectData`, current-user scope) in `%LOCALAPPDATA%\AM72Secure\device\device.key` | DPAPI-protected file | Works on every Windows 10/11 x64 machine, including VMs without a usable TPM |
| 3 | Same as tier 2 but machine scope (`CRYPTPROTECT_LOCAL_MACHINE`) | DPAPI machine-protected file | Only when the player must work for all users of a machine; documented as weaker |

The tier in use is recorded in the device record and shown in the player's "About" panel as a single word (TPM / DPAPI / DPAPI-machine). The Machine ID itself does **not** encode the tier, so a device that upgrades from DPAPI to TPM gets a new Machine ID and needs a new token; the player must therefore never silently migrate a key. Migration is an explicit owner-visible action ("Re-bind this device"), and it changes the Machine ID.

Generation must be atomic and idempotent: create the key, write it, read it back, verify that a known-answer ECDH with a fixed test public key reproduces, and only then persist the "device initialized" flag. A crash during first run must not leave a half-created key that produces a different Machine ID on every launch.

---

## 4. Stability

| Event | Machine ID |
|---|---|
| Reboot, Windows Update, player update, package change | unchanged |
| Windows user profile recreated | **changes** (DPAPI user scope) |
| Player data folder deleted | **changes** |
| TPM cleared (`tpm.msc` clear, some BIOS updates, Windows reset keeping files off) | **changes** |
| Windows reinstalled / formatted | **changes** |
| Disk imaged to different hardware | unchanged with tier 1 (TPM differs → new key, so effectively changes); unchanged with tier 2 if the DPAPI blob and the user's master key migrate |
| Same machine, second Windows user | **different Machine ID** (by design: the key belongs to the user) |

The player must state this plainly next to the Machine ID: "This ID stays the same unless Windows is reinstalled, the TPM is cleared, or the player's data is deleted. If it changes, you need a new Playback Password."

That sentence is the honest version of the competitor's "PC binding" and prevents the support conversation that would otherwise happen on the first Windows reset.

---

## 5. Validation on the owner side

The owner tool must, in this order, and all before any key is used:

1. Strip separators, fold case, map `O`/`I`/`L`.
2. Reject characters outside the alphabet (report "not a Machine ID").
3. Decode; require exactly 37 bytes.
4. Verify the 2-byte check; report "the ID looks mistyped" (a single-character typo is caught with probability 1 − 2⁻¹⁶).
5. Require `format_version == 1`, `key_alg == 1`; otherwise "this ID comes from a newer player".
6. Decompress the point; reject if the point is not on the curve or is the point at infinity.
7. Show a human confirmation: the grouped ID, its short form (first 8 and last 4 characters, e.g. `040G-726H…BJXG`), and the date it was first seen if known.

Validation failures never produce a token. The owner tool must never "guess" a corrected ID.

---

## 6. What the Machine ID does not do

* It does not authenticate the person. Anyone can generate a key pair and produce a Machine ID. The security boundary is the owner's decision to issue a token to a given customer — see SECURITY_MODEL.md §5 (social engineering).
* It does not identify the hardware model. There is no machine name, no serial, no Windows version, no user name inside it.
* It does not enable revocation. Revocation is by token expiry and by the owner's registry, not by the ID.

---

## 7. Test obligations

See TEST_PLAN.md §4. Minimum set for this document: encode/decode round-trip on 10,000 random keys; single-character substitution in every position must be rejected (all 60 positions × 31 wrong characters); `O`/`I`/`L` folding accepted; truncation, extension, and 36/38-byte payloads rejected; point-not-on-curve rejected; a Machine ID from a player with `format_version = 2` rejected with the right message.
