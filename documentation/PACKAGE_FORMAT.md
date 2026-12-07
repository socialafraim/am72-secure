# PACKAGE_FORMAT

Version 1. Container that carries the standalone player plus protected content.

---

## 1. Goals and non-goals

**Goals.** One file the recipient can double-click on a clean Windows 10/11 x64 machine; no installation, no runtime dependency, no license file; the content inside is unreadable without a Playback Password; any modification of the package is detected; creation is streaming so a 10 GB file does not need 10 GB of RAM.

**Non-goals.** The format does not hide that the file contains encrypted data, does not make extraction of the player binary hard, and does not prevent an authorized recipient from capturing decrypted frames. Those are stated in SECURITY_MODEL.md.

---

## 2. Delivery modes

| Mode | Artifact(s) | When | Signing |
|---|---|---|---|
| **A. Single executable** (default) | one `.exe` = player ‖ payload ‖ manifest ‖ footer | normal delivery | the **owner** signs the finished file with his code-signing certificate |
| **B. Player + data file** | `AM72 Player.exe` (signed once by the publisher) + `content.am72pkg` | content too large for chat delivery, or when the owner has no signing certificate | player is signed once; the data file is not an executable and needs no signature |

Mode A is what the spec asks for and what the recipient expects: one file, double-click. Mode B exists because of two hard constraints documented in §9 and §10 (code signing and the 2 GB chat limit), and the player accepts a `.am72pkg` opened from the command line or by drag-and-drop onto the player window.

The player detects which mode it is in by looking for its own footer: if the running executable has a valid footer, it is a package (mode A); otherwise it is a bare player and asks for a data file.

---

## 3. Container layout (mode A)

```
+--------------------------------------------------+  offset 0
|  player PE image (the AM72 player binary)        |
+--------------------------------------------------+  pkg_info_offset
|  package info block (plaintext, see below)        |
+--------------------------------------------------+  payload_offset
|  encrypted payload (all files, chunk by chunk)   |
+--------------------------------------------------+  manifest_offset
|  encrypted manifest (one AEAD stream)            |
+--------------------------------------------------+  manifest_offset + manifest_len
|  footer (128 bytes, plaintext, authenticated)    |
+--------------------------------------------------+  EOF
```

The player locates the footer by reading the last 128 bytes of its own file, so the layout can grow without a header at the front and without rewriting the PE.

### Package info block (plaintext)

The only part of the package that is readable without a password, and it holds nothing secret:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | magic `AM72INFO` |
| 4 | 2 | info_version = 1 |
| 6 | 2 | key_count (1…4) |
| 8 | 8 | `owner_id` |
| 16 | 16 | `content_id` |
| 32 | 91 × key_count | owner verification keys, SPKI DER (P-256: 91 bytes each) |
| … | 2 | `key_id` of the primary signing key |
| … | 32 | SHA-256 of the block |

The block exists so that the player verifies tokens with a key that travels with the package instead of one compiled into a generic binary. Replacing it does not help an attacker: a token signed by a substituted key still cannot unwrap a CEK that only the owner holds, so the substitution buys nothing.

### Footer (128 bytes, plaintext)

| Offset | Size | Field |
|---|---|---|
| 0 | 8 | magic `41 4D 37 32 50 4B 47 01` ("AM72PKG" + format 1) |
| 8 | 2 | format_version = 1 |
| 10 | 2 | flags (bit 0: manifest encrypted, bit 1: mode B data file) |
| 12 | 16 | `content_id` |
| 28 | 8 | `payload_offset` u64 BE |
| 36 | 8 | `payload_len` u64 BE |
| 44 | 8 | `manifest_offset` u64 BE |
| 52 | 8 | `manifest_len` u64 BE |
| 60 | 8 | `package_created_at` unix seconds u64 BE |
| 68 | 4 | `min_player_version` u32 BE |
| 72 | 4 | `chunk_size_log2` = 16 (64 KiB) |
| 76 | 8 | `owner_id` |
| 84 | 8 | `pkg_info_offset` u64 BE |
| 92 | 4 | `pkg_info_len` u32 BE |
| 96 | 32 | `footer_check` = SHA-256(footer[0..96]) |
| 128 |

`content_id` is the only content-related value visible without a token; it is random and reveals nothing.

### Encrypted payload

The payload is the concatenation of every file's chunk stream, in manifest order, with no per-file headers:

```
file 0: chunk 0, chunk 1, … chunk n0-1
file 1: chunk 0, chunk 1, … chunk n1-1
…
```

Chunk encryption, nonces and AAD are specified in CRYPTOGRAPHY.md §3.2. A chunk's absolute offset is computable from the manifest (per-file `chunk_count`), so seeking to a timestamp in a video is an arithmetic operation, not a scan.

### Encrypted manifest

A single chunked AEAD stream under the same CEK with `file_index = 0xFFFF` and its own `file_nonce`. Plaintext is UTF-8 JSON (schema below), padded to a multiple of 64 KiB so its length does not leak the file count. JSON is used because the manifest is small, is decrypted in full before use, and being readable in a debug build is worth more than 200 saved bytes.

```json
{
  "manifest_version": 1,
  "title": "Lecture 3 - protected",
  "created_at": 1765000000,
  "owner_id": "base64:8bytes",
  "content_id": "base64:16bytes",
  "watermark": { "enabled": true, "text": "AM72 · {auth_id}", "position": "moving", "opacity": 0.35 },
  "files": [
    { "index": 0, "path": "lecture3.mp4", "size": 2147483648,
      "chunk_count": 32768, "file_nonce": "base64:8bytes",
      "sha256": "hex", "kind": "video", "duration_ms": 5400000,
      "subtitles": [{ "path": "lecture3.srt", "file_index": 1, "lang": "ar" }] }
  ],
  "notes": "optional owner note shown in the player's About panel"
}
```

The manifest is the authority for file names, sizes and chunk counts. A mismatch between manifest and footer (e.g. `payload_len` smaller than the sum of chunks) is a hard failure before any decryption.

---

## 4. Integrity chain

| Layer | Protects against | Checked |
|---|---|---|
| Per-chunk AES-GCM tag + AAD (content_id, file_index, chunk index, final flag, length) | modification, reordering, truncation, cross-package splicing | during streaming |
| Manifest AEAD | modification of names/sizes/chunk counts | on unlock, before playback |
| Manifest SHA-256 per file | silent corruption of a decrypted file's bytes (belt and braces; AEAD already covers it) | optional, full-file verification mode |
| Footer SHA-256 | corruption of offsets/lengths | on open, before any read |
| Signature in the Playback Password | token forgery | before unwrap |
| Authenticode on the whole file (mode A, owner-signed) | modification of the player binary itself | by Windows |

What this chain does **not** do: it cannot stop a patched player. A player binary modified to skip policy checks will still fail to decrypt without a valid token, but it can ignore expiry, play counts and watermarks. That is inherent to running code on the recipient's machine and is stated in SECURITY_MODEL.md.

---

## 5. Versioning and compatibility

* `format_version` in the footer and `manifest_version` are independent of `token_version`. A reader must reject any version it does not know, with a message naming the minimum player version from the footer.
* `min_player_version` lets a future package refuse to run on an old player rather than misbehave.
* Forward compatibility rule: unknown *flags* bits cause rejection, not ignoring. Silent tolerance of unknown semantics is how formats rot.
* The player ships knowing exactly one crypto suite; a new suite means a new player, and the owner tool always writes the newest suite it supports.

---

## 6. Creation pipeline (owner side)

```
1  read source(s), compute sha256 and size, decide chunk counts
2  generate CEK (32 random bytes) and per-file nonces
3  write player bytes to <out>.tmp          (copy of the current player)
4  stream-encrypt each file to <out>.tmp    (constant memory, progress bar, cancellable)
5  build + encrypt manifest, append
6  append footer with offsets and hashes
7  verify: reopen <out>.tmp, parse footer, decrypt manifest, decrypt-and-hash
   every chunk with the CEK held in memory, compare per-file sha256
8  only if step 7 passes: fsync, close, rename to the final name
9  record the package in the database (content_id, CEK wrapped, sizes, hashes)
10 optionally Authenticode-sign the final file (mode A)
11 delete originals only if the owner explicitly chose that cleanup policy
```

Rules:

* The original file is never deleted, moved or truncated before step 7 passes **and** the owner confirms.
* An interrupted creation leaves `<out>.tmp` plus a `.tmp.json` journal; on next launch the tool offers to resume or delete. Resume restarts from the last completed file boundary, never mid-chunk.
* Disk-full, permission-denied and I/O errors abort with the temp file left in place and the original untouched.
* The database row is written before the final rename, in one transaction, so a crash cannot leave a package whose CEK is not recorded (an unrecorded CEK means the package is undecryptable forever). If the rename fails, the row is rolled back.

---

## 7. Reading and playback

* The player opens its own executable with `FILE_SHARE_READ|FILE_SHARE_DELETE` so Windows does not lock out an update or a move, and reads through a seekable `Read+Seek` adapter over the payload range.
* Decryption produces one 64 KiB chunk at a time into a bounded ring buffer (default 8 chunks = 512 KiB) that the video decoder pulls from. No whole-file decryption, ever.
* Seeking: map time → byte offset via the container index (FFmpeg's `av_seek_frame` on the decrypted stream), then chunk index → file offset; decrypt from the containing chunk.
* A chunk that fails its tag aborts playback with `E_PACKAGE_CHUNK` and stops; it is never skipped silently.

---

## 8. Plaintext exposure and temporary files

| Exposure | Handling |
|---|---|
| Decrypted frames in memory | unavoidable; buffers are zeroized on free where the decoder allows |
| Windows media frameworks | FFmpeg decodes in-process (statically linked), so no plaintext is handed to a system service and no temp file is created |
| Subtitles | decrypted to memory, handed to the renderer as a string |
| "Open in external player" | **not offered**. Exporting plaintext defeats the product |
| Crash dumps | Windows Error Reporting could capture plaintext buffers; the player disables WER local dumps for itself and documents that a kernel-level compromise is out of scope |
| Pagefile | plaintext may be paged; a "lock pages" mitigation is not viable for a normal user process. Documented residual risk |

If a future codec path ever needs a real file, it must be created with `FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE` in `%LOCALAPPDATA%\AM72Secure\spill\`, and the exposure must be documented in the release notes. v1 does not need it.

---

## 9. Authenticode and SmartScreen (constraint, not an afterthought)

Appending the payload changes the file, and an Authenticode signature covers the whole file except the certificate table. Therefore:

* A package produced in **mode A must be signed after it is built**, by whoever publishes it — the owner, with his own code-signing certificate. There is no way to sign the player once and append content later without invalidating the signature.
* Without a signature, a freshly downloaded `.exe` from WhatsApp or a browser will usually show SmartScreen's "Windows protected your PC" and require "More info → Run anyway", and some antivirus engines flag self-contained decrypting executables heuristically. This is the single biggest adoption risk in the whole design and it is a **business decision** (buy a certificate, or accept the warning), recorded in RISK_REGISTER.md R-07.
* Mode B keeps the player signed once and delivers content as an inert data file, at the cost of two files.
* Signing must use SHA-256 and a timestamp server; the release checklist includes verifying the signature on a clean machine.

---

## 10. Size and performance budget

| Item | Value |
|---|---|
| Player overhead (no FFmpeg) | ≈ 4–8 MB |
| Player overhead with static FFmpeg | ≈ 25–40 MB (codec set dependent) |
| Encryption overhead | 16 B per 64 KiB = 0.024 % (a 4 GB video adds ≈ 1 MB) |
| Manifest | < 64 KiB for a 1,000-file folder |
| Creation throughput target | ≥ 300 MiB/s on a modern CPU with AES-NI (spike measured 655 MiB/s in Python with AES-NI, so the target is not ambitious) |
| Playback CPU | one core for AES-GCM at 4K bitrates; measured headroom is large |
| Practical delivery cap | WhatsApp documents are capped at 2 GB, so mode A over chat tops out around a 1.9 GB video; anything larger needs mode B, a cloud link, or splitting |

---

## 11. Test obligations

TEST_PLAN.md §5. Additions specific to this file: footer at every truncation length from 0 to 200 bytes past the payload; a package whose payload was replaced with another package's payload; `payload_len` larger than the file; a manifest that decrypts but whose `chunk_count` disagrees with `payload_len`; a package where the last chunk was cut by 1 byte; a 10 GB sparse-file package created and played back (streaming memory ceiling asserted at < 64 MiB RSS); creation interrupted by a simulated disk-full at 50 %.
