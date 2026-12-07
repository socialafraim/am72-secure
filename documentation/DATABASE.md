# DATABASE

Phase 0. Owner-side registry. The player has no database.

---

## 1. Engine and encryption

| Item | Decision |
|---|---|
| Engine | SQLite via `rusqlite` 0.43 (`bundled-sqlcipher-vendored-openssl`) |
| Encryption | SQLCipher (Community Edition, BSD-style licence) with AES-256-CBC + HMAC-SHA512 per page, `PRAGMA cipher_memory_security = ON` |
| Key | 32 bytes derived from `MK` (`AM72/v1 db-key`), supplied with `PRAGMA key = "x'<hex>'"`; never written to disk, never in a connection string that reaches a log |
| File | `%LOCALAPPDATA%\AM72Secure\data\am72.db` |
| Journal | WAL, `synchronous=FULL`, `foreign_keys=ON` |
| Temp store | `PRAGMA temp_store=MEMORY` so plaintext never lands in a temp file |
| Backup | SQLite online backup API to `backup/am72-<date>.db`, itself encrypted; key changes with `MK` rotation |
| Migrations | `user_version` pragma; each migration is a numbered SQL script in `crates/am72-store/migrations/`, applied in one transaction, forward-only, with a pre-migration backup |

Why SQLCipher and not "SQLite plus encrypted columns": the registry is a list of the owner's customers, the content they received and when. That whole table set is sensitive (A6/A7 in SECURITY_MODEL.md). Encrypting the file is one decision instead of a rule that every future column must remember.

---

## 2. Schema (v1)

```sql
-- content the owner protected; one row per source item (file, folder, video)
CREATE TABLE contents (
  content_id      BLOB PRIMARY KEY,        -- 16 bytes, also in the package footer
  title           TEXT NOT NULL,
  kind            TEXT NOT NULL CHECK (kind IN ('file','folder','video')),
  source_path     TEXT,                    -- last known owner-side path (informational)
  size_bytes      INTEGER NOT NULL,
  file_count      INTEGER NOT NULL DEFAULT 1,
  cek_wrapped     BLOB NOT NULL,           -- AES-256-GCM(K_wrap, CEK)
  cek_nonce       BLOB NOT NULL,           -- 12 bytes
  created_at      INTEGER NOT NULL,
  notes           TEXT
);

-- one row per produced package file
CREATE TABLE packages (
  package_id      INTEGER PRIMARY KEY,
  content_id      BLOB NOT NULL REFERENCES contents(content_id) ON DELETE CASCADE,
  file_path       TEXT NOT NULL,
  file_size       INTEGER NOT NULL,
  sha256          TEXT NOT NULL,
  format_version  INTEGER NOT NULL,
  player_version  TEXT NOT NULL,
  created_at      INTEGER NOT NULL,
  signed          INTEGER NOT NULL DEFAULT 0,   -- Authenticode present
  delivery_mode   TEXT NOT NULL DEFAULT 'single' CHECK (delivery_mode IN ('single','data'))
);

-- a device is a Machine ID the owner has seen
CREATE TABLE devices (
  device_id       INTEGER PRIMARY KEY,
  machine_id      TEXT NOT NULL UNIQUE,     -- canonical grouped form
  pubkey          BLOB NOT NULL,            -- 65-byte uncompressed
  device_tag      BLOB NOT NULL,            -- 8 bytes
  recipient_name  TEXT,
  first_seen_at   INTEGER NOT NULL,
  last_seen_at    INTEGER NOT NULL,
  note            TEXT
);

-- every issued Playback Password
CREATE TABLE authorizations (
  auth_id         BLOB PRIMARY KEY,         -- 16 bytes, inside the token
  device_id       INTEGER NOT NULL REFERENCES devices(device_id),
  content_id      BLOB NOT NULL REFERENCES contents(content_id),
  issued_at       INTEGER NOT NULL,
  not_before      INTEGER NOT NULL,
  not_after       INTEGER NOT NULL,         -- 0 = no expiry
  max_plays       INTEGER NOT NULL DEFAULT 0,
  play_window     INTEGER NOT NULL DEFAULT 0,
  flags           INTEGER NOT NULL DEFAULT 0,
  status          TEXT NOT NULL DEFAULT 'active'
                    CHECK (status IN ('active','revoked','expired','replaced')),
  replaced_by     BLOB REFERENCES authorizations(auth_id),
  channel         TEXT,                     -- 'whatsapp' | 'usb' | 'email' | 'other'
  note            TEXT
);

-- tamper-evident audit trail (each row MACed with K_audit over the previous MAC)
CREATE TABLE audit_events (
  id              INTEGER PRIMARY KEY,
  at              INTEGER NOT NULL,
  kind            TEXT NOT NULL,            -- 'keystore.unlock','package.create','token.issue', ...
  subject_id      TEXT,                     -- content_id / auth_id / device_id as hex
  detail          TEXT NOT NULL,            -- JSON, allowlisted fields only
  prev_mac        BLOB,
  mac             BLOB NOT NULL
);

CREATE TABLE settings (
  key             TEXT PRIMARY KEY,
  value           TEXT NOT NULL
);

CREATE INDEX idx_auth_device  ON authorizations(device_id, status);
CREATE INDEX idx_auth_content ON authorizations(content_id, status);
CREATE INDEX idx_pkg_content  ON packages(content_id);
```

Notes:

* No plaintext password, token, CEK or master key is stored anywhere. The token itself is not stored either — only its `auth_id` and policy, which is enough to identify and revoke it, and avoids a second copy of a decryption capability sitting in a database.
* `audit_events.mac` = HMAC-SHA256(`K_audit`, row fields ‖ prev_mac), forming a hash chain. A deleted or edited row breaks the chain; the tool reports "audit log integrity broken" and refuses to issue new tokens until the owner acknowledges.
* Search support required by the spec (Machine ID, content, authorization id) maps to `devices.machine_id`, `contents.title` (LIKE + FTS5 on title/notes), `authorizations.auth_id`.

---

## 3. Query patterns that must stay fast

| Query | Index |
|---|---|
| "which devices have content X" | `idx_auth_content` |
| "what has device D received" | `idx_auth_device` |
| "authorizations expiring in 7 days" | `idx_auth_device` + range on `not_after` |
| "find by Machine ID prefix" | `devices.machine_id` (normalized, grouped form) |

At the expected scale (thousands of contents, tens of thousands of authorizations) no further tuning is needed. The UI must page at 100 rows and never load a whole table into memory.

---

## 4. Integrity, recovery, retention

* **Integrity:** `PRAGMA integrity_check` on every open, in the background; a failure opens the database read-only and offers restore-from-backup.
* **Crash safety:** WAL + `synchronous=FULL`; every mutation in one transaction; the audit MAC is computed inside the same transaction as the row it covers.
* **Recovery:** automatic pre-migration backup; daily rolling backup (7 kept) to `backup/`; restore is a UI action that first backs up the current file.
* **Retention:** audit rows are kept forever (they are small and are the owner's evidence). Revoked/expired authorizations are kept; only a "purge device" action deletes, and it requires typing the device's short form to confirm.
* **Portability:** the database is useless without the keystore; moving to a new machine means copying `keystore.am72ks` + `am72.db` and knowing the master password.

---

## 5. Player-side state (not a database)

| File | Content | Protection |
|---|---|---|
| `device\device.key` | device private key (tier 2/3) or a pointer to the TPM key name (tier 1) | DPAPI / TPM |
| `state\counters.bin` | per-`auth_id` play counts, last-known-good time, package ids seen | AES-256-GCM with a key derived from the device key (HKDF label `AM72/v1 player-state`) |
| `logs\player.log` | error codes, versions, timings | plain text, allowlisted fields, no secrets |

A missing or corrupt `counters.bin` is treated as "counts unknown": the player falls back to the token's `max_plays` with the counter at 0 but records a warning and (if the owner set `strict_counts`) refuses to play. `strict_counts` is a policy flag reserved for v1.1 — **open item O-11**.
