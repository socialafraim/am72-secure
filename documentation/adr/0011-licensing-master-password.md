# ADR-0011: licensing is the owner's master-password scheme

* Status: accepted (owner decision, 2026-12-07)
* Related: ADR-0010 (blueprint architecture), ADR-0009 (standalone product)
* Supersedes: the signed-token licensing recorded in ADR-0001 and O-2

## Context

The owner's blueprint derives two 32-byte secrets from one master password with HMAC-SHA256 - one that authenticates activation codes, one that encrypts content - and stores both inside the package metadata, each XOR-masked with a random mask that sits beside it. The player therefore contains the verification secret, and every package contains the content key.

Engineering raised the consequence plainly: anyone who unpacks a player and recovers the derived auth secret can mint activation codes for any machine, and anyone who unpacks a package recovers the content key. The alternative offered was the signed-token design from Phase 0: a public verification key in the player, the signing key only in the owner tool, and the content key delivered inside a signed token wrapped for one device.

**The owner chose his scheme, knowingly, with that limitation stated.** He was told twice, first when the design was compared and again when the deviation was proposed, and he confirmed that the blueprint's crypto is what he wants.

## Decision

1. The owner's master password derives both secrets: `auth_secret = HMAC-SHA256(master, AUTH_LABEL)` and `content_key = HMAC-SHA256(master, CONTENT_KEY_LABEL)`. Two labels, two independent secrets, one password to remember.
2. A package carries both secrets masked: `mask` is 32 random bytes, and `masked_auth` / `masked_aes` are the secrets XOR that mask. The player unmasks them to work offline.
3. An activation code is `EXPIRY-SIG`, where `EXPIRY` is `YYYYMMDD` or `LIFE` and `SIG` is the first 24 hex characters of `HMAC-SHA256(auth_secret, "MACHINE|EXPIRY")`, grouped in fours. A `non_pc_binding` package verifies against `ALL_DEVICES` instead of the machine tag; an `exe_only` package needs no code.
4. Every secret comparison is constant time (`subtle::ConstantTimeEq`): code signatures, clock-guard records and key checks.
5. Content is encrypted with AES-256-GCM under the derived content key with a random 12-byte nonce per package.
6. **Recorded limitation.** Recovering the derived auth secret from a player - or reading it out of any package - is enough to mint a working code for any machine, and the content key in a package decrypts that package's content. This is inherent to the model, not a bug to be fixed later, and the owner accepted it in exchange for a scheme he can operate and understand.
7. **The licensing layer sits behind a trait** (`am72_crypto::LicenceScheme`). A stronger model - public verification key in the player, signing key only in the owner tool, content key wrapped per device - can be added later without touching the player's call sites. It is not implemented now; the master-password scheme is the only shipped mode, as instructed.

## Differences from the blueprint, kept deliberately

* Domain-separation labels are AM72's own (`AM72_AUTH_SECRET_V1`, `AM72_CONTENT_KEY_V1`) instead of `UDRM_AUTH_SECRET_V2` / `UDRM_AES256_KEY_V2`, because AM72 is its own product with its own formats (ADR-0009). The construction, the key sizes, the code shape and the masking are exactly as the blueprint describes. Changing the labels back is a one-line edit in `am72-crypto` if the owner wants the blueprint's exact bytes.
* The machine identity used in codes is the blueprint's `HWID-XXXX-XXXX-XXXX-XXXX` tag (ADR-0010).

## Consequences

* Positive: one master password to remember, offline verification, no licence server, no per-device key wrapping, and a code the owner can read out over the phone.
* Positive: the studio is simple - paste the master password, pick files, mint codes.
* Negative: as recorded in point 6, a recovered secret mints codes for any machine and a package yields its content key. Mitigations that remain: `obfstr` string hiding, constant-time comparisons, process and capture shields, and the anti-clock-rollback guard. None of them stops a determined reverse engineer, and the documentation says so rather than implying otherwise.
