# ADR-0001 — The Playback Password is a signed, device-bound token (not a short code)

* Status: **accepted** (Phase 0)
* Date: 2026-12-07
* Deciders: owner (product intent), architecture (Phase 0)

## Context

The owner sends the recipient exactly one thing: the Playback Password. The recipient receives nothing else. The package therefore must not contain the key that decrypts it, or the package alone would be enough. The key must travel inside that one string, bound to the recipient's device, authenticated, and carrying the policy.

The competing product in the reference screenshots uses a 13-character Machine ID and a short password, which implies a shared secret inside the program (extractable) or a derivation the vendor can compute for any machine (a generator).

## Decision

The Playback Password is a 261-byte binary structure — version, suite, signed policy, HPKE encapsulation, wrapped CEK, signature — encoded as 522 characters of Crockford Base32 with separators.

## Consequences

* Positive: no secret in the player; one leak cannot forge tokens; device binding is cryptographic; the owner's key never travels.
* Positive: the token is self-describing and versioned; revocation and audit are possible through the signed `auth_id`.
* Negative: 522 characters must be copied, not typed. UX must be paste-first (R-01).
* Negative: the recipient cannot get a password without contacting the owner, by design.
* Rejected alternative: a short code plus a shared secret in the player (extractable → one leak breaks every package, and the code cannot carry a device-bound key).
* Rejected alternative: a short code plus a server lookup (breaks the offline promise and creates an outage and privacy liability).
* Rejected alternative: the 197-byte no-signature token (394 chars) — smaller, but the specification requires a signed token and revocation lists need a signing key.
