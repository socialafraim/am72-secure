# KEY_MANAGEMENT

Phase 0. Owner-side keys, device-side keys, and the operational rules that keep them apart.

---

## 1. Key inventory

| Key | Algorithm | Size | Lives in | Lifetime | Purpose |
|---|---|---|---|---|---|
| `MK` master secret | random | 32 B | owner keystore, encrypted | forever (rotatable) | root of the owner hierarchy |
| `K_sign` owner signing key | ECDSA P-256 | 32 B seed + pub | derived from `MK`, used in memory | rotate every 24 months | signs Playback Passwords and revocation lists |
| `K_wrap` CEK wrapping key | AES-256-GCM | 32 B | derived from `MK` | rotate with `MK` | encrypts CEKs at rest in the DB |
| `K_db` database key | SQLCipher | 32 B | derived from `MK` | rotate with `MK` | SQLCipher passphrase |
| `K_audit` audit MAC key | HMAC-SHA256 | 32 B | derived from `MK` | rotate with `MK` | tamper-evident audit log and local state files |
| `K_kek` keystore KEK | Argon2id(master password) | 32 B | never stored | per unlock | decrypts the keystore file |
| `CEK` content key | AES-256-GCM | 32 B | DB (wrapped), token (wrapped) | per package | content encryption |
| `K_dev` device key | ECDH+ECDSA P-256 | TPM or 32 B | recipient machine | until reset | device binding; unwraps tokens |

Derivation (all HKDF-SHA256, labels in CRYPTOGRAPHY.md §8):

```
master password ──Argon2id(m=64MiB,t=3,p=1,salt)──> K_kek
keystore file = header ‖ AES-256-GCM(K_kek, MK ‖ K_sign_seed ‖ metadata)
MK ──HKDF("AM72/v1 cek-wrap-key")──> K_wrap
MK ──HKDF("AM72/v1 owner-sign-seed")──> K_sign   (seed → P-256 keypair)
MK ──HKDF("AM72/v1 db-key")───────> K_db
MK ──HKDF("AM72/v1 audit-mac")────> K_audit
```

Separation is by derivation label, not by storing five independent secrets: one thing to back up, five keys that cannot be confused, and rotation of `MK` re-derives all of them in one atomic operation.

---

## 2. Keystore file

`%LOCALAPPDATA%\AM72Secure\owner\keystore.am72ks`

```
offset  size  field
0       8     magic "AM72KS01"
8       2     keystore_version = 1
10      2     kdf_id = 1 (Argon2id)
12      4     argon2 memory_kib   (u32 BE, default 65536)
16      4     argon2 iterations   (u32 BE, default 3)
20      4     argon2 parallelism  (u32 BE, default 1)
24      16    salt
40      12    nonce for the keystore AEAD
52      4     sealed_len (u32 BE)
56      ...   sealed blob: AES-256-GCM(K_kek, MK‖K_sign_seed‖owner_id‖created_at‖key_ids)
        ...   AES-256-GCM tag (last 16 bytes of the blob)
```

Rules:

* The file is written atomically (temp + rename), and a `.bak` copy of the previous version is kept.
* On load, Argon2 parameters are validated against hard bounds (memory 8 MiB…1 GiB, iterations 1…10) to prevent a malicious file from causing a memory-exhaustion DoS.
* A wrong password is reported as "wrong master password" after a fixed ~0.5 s delay; five failures in a row lock the tool for 60 s with exponential backoff. This is a local, easily bypassed control — it exists to stop a shoulder-surfer with a script, not a determined attacker with the file.
* `MK` and children live in `Zeroizing<[u8;32]>` and are wiped on lock, on idle timeout (default 15 min) and on app exit.

---

## 3. Unlock convenience vs. portability

Two wrappers around the same keystore, deliberately:

1. **Password wrapper (primary).** Portable: the file plus the master password opens on any machine. This is the only backup path.
2. **TPM/DPAPI convenience wrapper (optional).** After a successful password unlock, the tool may seal `K_kek` to the machine (TPM via CNG `NCryptCreatePersistedKey` + `NCryptEncrypt`, or DPAPI `CryptProtectData` user scope) so the owner can reopen without retyping. It stores no new secret: it is a second lock on the same box.

Disabling the convenience wrapper requires only the password. Losing the machine loses only the convenience.

---

## 4. Where keys must never appear

Enforced by construction and by CI:

* In the package (the package contains only `K_sign`'s **public** key).
* In a Playback Password (only a CEK wrapped to a device).
* In logs (secret types print `<redacted>`; a grep-based CI check fails the build if a `Cek`/`MasterKey` value is formatted with `{}`).
* In the database as plaintext (CEKs are wrapped with `K_wrap`; the DB key itself is never stored).
* In a crash dump (WER disabled for both binaries).
* In the repository (`.gitignore` for `*.am72ks`, `*.db`, `*.am72pkg`, `*.exe`; a pre-commit hook scans for base32 strings of token length and for PEM headers).
* In a support bundle: the diagnostics export contains versions, sizes, error codes and log tail only, with a fixed allowlist of fields.

---

## 5. Rotation

| Key | Trigger | Procedure | Effect |
|---|---|---|---|
| `K_sign` | 24 months, or suspicion | keystore stores a list of signing keys with `key_id`; the tool creates a new one, keeps old public keys for verification; every package embeds the full verification set it needs | old tokens still verify; new tokens use the new key |
| `MK` | 12 months, or suspicion | re-derive children; re-wrap every CEK in the DB inside one transaction; re-encrypt the DB with the new `K_db`; new packages get a new `owner_id` suffix | existing packages remain playable (their CEKs are unchanged); existing tokens remain valid until expiry |
| Master password | on demand | new Argon2id salt, re-encrypt keystore only | nothing else changes |
| `CEK` | per package | — | — |
| `K_dev` | device reset | player generates a new key, shows a new Machine ID | old tokens stop working; owner reissues |

Rotation is a UI action with a confirmation that states exactly what changes, and it writes an audit record. `key_id` (one byte at token header offset 3) names the signing key; v1 writes `0`. The player accepts a set of verification keys carried in the package's plaintext info block (PACKAGE_FORMAT.md §3), so an owner can hold several signing keys and retire one without a token-format break. Swapping that block does not help an attacker: without the CEK, a token signed by a substituted key decrypts nothing. See **O-9** in PHASE0_REPORT.md.

---

## 6. Loss, backup, recovery

| Event | Consequence | Recovery |
|---|---|---|
| Master password forgotten | Keystore unreadable | None without the backup passphrase. **This is by design.** The tool must say so at setup, in plain words, twice |
| Keystore file lost, password known | Keystore unreadable | Restore from the encrypted backup (same file) |
| Machine lost | Only convenience unlock lost | Open the backup on a new machine with the password |
| `MK` lost entirely | Cannot issue tokens for **existing** packages (CEKs unrecoverable); cannot decrypt old packages | Previously issued tokens keep working until expiry. New packages can be made with a new `MK` |
| `K_sign` lost but `MK` intact | — | Re-derive from `MK` |

**Backup design.** "Export backup" writes the same `keystore.am72ks` file (password-protected, no plaintext) and tells the owner to keep it somewhere separate from the machine. There is deliberately **no** recovery code, no escrow, no "reset master password" and no export of `MK` in plaintext: a recovery path that silently exports the master key is a backdoor with a friendly name, which the spec forbids.

The setup wizard requires the owner to type the master password twice, show it once, and confirm a checkbox that reads (AR/EN): "If I lose this password, I cannot issue new passwords for existing files. There is no reset."

---

## 7. Device keys (recipient side)

| Aspect | Decision |
|---|---|
| Generation | first run of any package's player on that machine |
| Storage tier | TPM 2.0 (CNG Platform Crypto Provider) → DPAPI user scope → DPAPI machine scope |
| Exportability | TPM key: never exportable. DPAPI tiers: the blob is exportable but useless without the user's DPAPI master key |
| Signing/agreement | ECDH for HPKE; no device signature needed in v1 |
| Rotation | implicit on TPM clear / profile reset / data deletion → new Machine ID |
| Deletion | "Reset this device" in the player deletes the key and the state file after confirmation, and warns that a new Machine ID and a new password will be needed |
| Backup | none, on purpose: a backed-up device key would let a token be replayed on another machine |

The player must never offer to export the device key, and no support script may ask for it.

---

## 8. Operational rules for the owner (what the tool enforces)

1. The master password is typed only into the AM72 tool, never sent to anyone. The tool refuses to accept a password pasted from the clipboard into the setup screen (a paste-block on the setup field only) and never emails or transmits it.
2. Every token issuance writes an audit row **before** the token is displayed.
3. The tool locks after 15 minutes idle and on session lock (`WTS_SESSION_LOCK`).
4. Diagnostic exports are allowlisted; a "show key" button does not exist anywhere in the UI.
5. The owner's keystore and database are excluded from OneDrive/Known Folder backup by default, with a warning if the folder is redirected.
