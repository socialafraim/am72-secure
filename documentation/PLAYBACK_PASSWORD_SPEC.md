# PLAYBACK_PASSWORD_SPEC

Version 1. The only authorization artifact that travels from owner to recipient.

---

## 1. What it is

A **Playback Password** is a self-contained, signed, device-bound authorization token, encoded as a long Base32 string. It is not a password in the human-memory sense: it is a message. It carries:

* the signed authorization policy (who, what content, which device, until when, how many plays),
* the HPKE encapsulation that lets exactly one device unwrap the content key,
* the content key (CEK) wrapped to that device.

It carries no owner master key, no unwrapped CEK, no device private key, no content.

---

## 2. Binary layout

Total: **261 bytes**.

```
offset  size  field
0       1     token_version  = 0x01
1       1     suite_id       = 0x01   (HPKE: DHKEM(P-256) / HKDF-SHA256 / AES-256-GCM)
2       1     flags          bit 0.. reserved, 0x00 in v1
3       1     key_id         owner signing-key identifier, 0 in v1
4       4     policy_len     = 76, u32 BE
8       76    policy         see CRYPTOGRAPHY.md §6
84      65    enc            HPKE encapsulated key, uncompressed P-256
149     48    wrapped_cek    AES-256-GCM(CEK) under the HPKE key, tag included
197     64    signature      ECDSA P-256 / SHA-256 over bytes 0..197, raw r‖s, low-S
261
```

`enc` and `wrapped_cek` are the HPKE output for `aad = bytes 0..84` (header ‖ policy), `info = "AM72-Secure/v1 PlaybackToken"`, `pt = CEK`.

### Encoding

| Property | Value |
|---|---|
| Alphabet | Crockford Base32 (`0-9`, `A-Z` minus `I L O U`) |
| Encoded length | 418 characters (5 padding bits in the last character, zero) |
| Display | grouped in 4s with `-`: **522 characters**, 105 groups |
| Case | case-insensitive on input, upper case on output |
| Input tolerance | `-`, space, `_`, tabs and line breaks ignored; `O`→`0`, `I`→`1`, `L`→`1` |
| Padding | none |

Why Base32 and not Base64: the token is pasted through chat apps and occasionally read aloud or typed; Base32 avoids case sensitivity and `+/=` entirely, and the typo folding removes the three classic confusions.

**522 characters is the design.** It is one copy and one paste. The alternative (a short code) is analysed and rejected in CRYPTOGRAPHY.md §7. The player's field must accept a 600-character paste, strip whitespace, and show a character count so a truncated paste is obvious before the user hits Unlock.

---

## 3. Policy fields and semantics

| Field | Type | Semantics | Default |
|---|---|---|---|
| `auth_id` | 16 B random | Unique authorization identifier. Printed by the owner tool, stored in the registry, used for revocation and audit. | random |
| `content_id` | 16 B | Identifier of the package content; must equal the package footer's `content_id`. | from package |
| `device_tag` | 8 B | `SHA-256(device public key)[0..8]`; produces the "wrong device" message. | from Machine ID |
| `not_before` | u64 | Unix seconds. Token invalid before this. | now − 300 s |
| `not_after` | u64 | Unix seconds, 0 = no expiry. **This is the offline revocation lever.** | now + 30 d |
| `max_plays` | u32 | 0 = unlimited. Counted locally, best effort. | 0 |
| `play_window_secs` | u32 | 0 = unlimited. Per-play session cap (e.g. 3600 = one hour per play). | 0 |
| `owner_id` | 8 B | Owner installation identifier, lets one player recognize several owners. | keystore |
| `flags` | u32 | bit 0: offline access allowed (always 1 in v1); bit 1: watermark on; bit 2: moving watermark; bits 3-31 reserved, must be 0 | 0 |

`not_after = 0` (permanent) is allowed but the owner tool must warn: a permanent token cannot be revoked offline.

---

## 4. Player validation and user-visible outcomes

Internal codes are logged; the user sees one of these strings (Arabic / English), never a crypto detail.

| # | Check | Internal code | User message (EN) | Arabic |
|---|---|---|---|---|
| 1 | decoded size in [8, 4096] | `E_TOKEN_SIZE` | "This password is incomplete. Copy it again." | «الباسورد ناقص. انسخه تاني.» |
| 2 | version/suite/policy_len | `E_TOKEN_VERSION` | "This password was made by a newer version of the player." | «الباسورد ده من إصدار أحدث.» |
| 3 | signature | `E_TOKEN_SIG` | "This password is not valid." | «الباسورد ده غير صحيح.» |
| 4 | device_tag | `E_TOKEN_DEVICE` | "This password was issued for a different device. Send this Machine ID to the owner." | «الباسورد ده اتعمل لجهاز تاني. ابعت الـMachine ID للمالك.» |
| 5 | content_id | `E_TOKEN_CONTENT` | "This password belongs to a different package." | «الباسورد ده لملف تاني.» |
| 6 | time window | `E_TOKEN_EXPIRED` | "This password has expired. Ask the owner for a new one." | «الباسورد انتهت صلاحيته. اطلب واحد جديد.» |
| 7 | plays | `E_TOKEN_PLAYS` | "The allowed number of plays is used up." | «عدد مرات التشغيل خلص.» |
| 8 | HPKE open | `E_TOKEN_UNWRAP` | "This password cannot be used on this device." | «الباسورد مش شغال على الجهاز ده.» |
| 9 | manifest/chunks | `E_PACKAGE_*` | "The package is damaged." | «الملف فيه تلف.» |

Order matters: signature before device, device before time. A recipient who pasted a token for someone else must get the device message, not "expired", and a forged token must never reach TPM code.

Clock skew: `not_before` is set 300 s in the past by the owner and the player tolerates ±300 s, so a recipient whose clock is a few minutes off is not blocked.

---

## 5. Issuance on the owner side

```
input   Machine ID (text), content selection, policy form
steps   1 parse + validate Machine ID              -> device public key
        2 look up content record                    -> content_id, CEK (unwrap at rest)
        3 build policy (auth_id random, timestamps, limits, flags)
        4 HPKE seal CEK to device key               -> enc, wrapped_cek
        5 sign header‖policy‖enc‖wrapped_cek        -> signature
        6 encode Crockford Base32, group in 4s
output  522-character string + auth_id + a registry row
```

The owner tool shows the result in a read-only, auto-selected field with **Copy** and **Save as .txt**, plus a one-line summary: content name, device short form, expiry date, plays. The registry row is written **before** the token is displayed, so a token that was shown is always traceable.

Issuance must be a single transaction: if the registry write fails, no token is shown.

---

## 6. Recipient-side UX

* The Playback Password field is masked by default, with a show/hide toggle, and accepts paste of up to 600 characters.
* "Paste" button reads the clipboard directly (the most common failure is a partial paste on a phone; a button makes it one tap).
* Live validation feedback only after Unlock (no per-keystroke crypto), then the specific message from §4.
* After success: the content opens, and the field is cleared.
* "Remember playback password" (as in the reference product) is **not** implemented in v1 as a checkbox that stores the token in plaintext. If the owner enables it for a package, the token is stored DPAPI-protected in `%LOCALAPPDATA%`, and the player still re-validates expiry and play count on every launch. A stored token is a stored authorization; the checkbox label must say so.

---

## 7. Token sizes for policy variants

| Variant | Bytes | Encoded | Use |
|---|---|---|---|
| v1 standard (this spec) | 261 | 522 | default |
| v1 with 32-bit timestamps (future, if length is a complaint) | 253 | 506 | saves 16 chars; not worth a version bump |
| "compact" no-signature variant (rejected for v1) | 197 | 394 | would rely on HPKE AEAD over AAD only; rejected because the spec requires a signed token and because revocation lists need a signing key |

---

## 8. Revocation and renewal

* The owner's registry can mark an `auth_id` revoked; the **player cannot learn this offline**. The only offline lever is `not_after`.
* Practical model: short validity (default 30 days, configurable 1–365) and the owner reissues on request. A "renewal" is a new token with the same `content_id` and `device_tag` and a new `auth_id`; the old one keeps working until it expires.
* If immediate revocation is ever required, the design is a periodic online check (Phase 8+): the player fetches a signed revocation list and caches it. That is a separate architecture decision and is **not** claimed for v1.

---

## 9. Security properties

| Property | Mechanism |
|---|---|
| Confidentiality of the CEK in transit | HPKE to the device public key |
| Authenticity of the policy | ECDSA signature + AEAD AAD |
| Device binding | only the device private key can open the HPKE ciphertext; `device_tag` gives the message |
| Content binding | `content_id` in the signed policy and in every chunk AAD |
| Uniqueness | random `auth_id`, random ephemeral key, random CEK per package |
| Tamper detection | signature over all 197 body bytes; any bit change fails |
| Replay across devices | impossible without the other device's private key |
| Replay on the same device | **possible by design** (the same token can be re-entered); bounded by expiry and play count |
| Forward secrecy of past tokens | owner keystore leak does not decrypt already-issued tokens (ephemeral HPKE) |

---

## 10. Test obligations

See TEST_PLAN.md §3. In addition: every one of the 261 bytes flipped must be rejected (261 × 8 single-bit cases, automated); truncation at every length from 8 to 261; extra trailing bytes; base32 with separators in every position; lowercase; `O`/`I`/`L` substitutions; 600-character paste with newlines; a token for a device whose key was regenerated; a token issued with `not_after` in the past; a token whose `flags` has an unknown bit set.
