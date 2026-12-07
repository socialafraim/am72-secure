# ADR-0011: licensing stays a signed token, not a shared master secret

* Status: accepted (owner decision, 2026-12-07)
* Related: ADR-0001 (the Playback Password is a token), ADR-0002 (HPKE P-256), ADR-0010

## Context

The owner's blueprint derives two secrets from a master password - one to authenticate activation codes, one to encrypt content - and stores both inside the package metadata, masked with a random XOR mask that sits next to them. Masking is reversible by anyone who reads the metadata, so the blueprint's player necessarily contains the verification secret, and every package contains the content key.

The owner was told this and chose to keep the signed-token licensing from the Phase 0 design while taking the rest of the blueprint.

## Decision

1. The **signing key is private to the owner tool** (studio). It is generated there, protected by the owner's keystore password, and never written into a package or into the player.
2. The **verification key is public** and ships inside the player. It can only verify.
3. The **content key** is generated per package, wrapped for the recipient's device with HPKE (ADR-0002) and carried inside the signed token. A package without a valid token for that device yields nothing.
4. Activation codes are the 522-character signed tokens frozen under O-2, not the blueprint's `EXPIRY-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX` HMAC string. The owner tool displays the token; the player accepts it in the activation window.
5. Constant-time comparison applies to every secret comparison (signature check, key unwrap, clock-state record), as the blueprint requires.

## Consequences

* Positive: unpacking a player or a package reveals no secret that can mint a licence or decrypt content for another machine.
* Positive: revocation, key rotation (`key_id` in the token header) and per-device content keys remain possible.
* Negative: the recipient must paste a long token instead of a short code. This was accepted in O-2 and is why the activation window offers copy/paste and file import.
* Negative: the owner tool must keep the private key safe; losing it means issuing a new signing key and re-issuing tokens. Documented in KEY_MANAGEMENT.md.
