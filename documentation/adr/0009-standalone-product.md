# ADR-0009: AM72 Secure is a standalone product

* Status: accepted (owner decision, 2026-12-07)
* Corrects: the "consistent with the owner's inventory product" notes in ADR-0002 and `CRYPTOGRAPHY.md`

## Context

The owner also runs a separate inventory program. While writing the Phase 0 crypto rationale, one argument was borrowed from it: choosing P-256 would let that product's licence-code scheme match this one. That was engineering inference, not a requirement - the specification for AM72 Secure never asks for compatibility with any other program.

The owner has now decided the point directly: **AM72 Secure is fully independent**. No licensing scheme, Machine ID format, token format or key generation is shared with the inventory program. The product is built exactly as its own specification says, with its own owner tool and its own crypto core.

## Decision

1. AM72 Secure owns its crypto core - `am72-crypto`, `am72-token`, `am72-machine-id`, `am72-keystore`. Every format, label, domain-separation string and key is defined by this project's documentation alone.
2. No AM72 key, seed or keystore entry is reused, derived from, or interoperable with another product's keys. Each installation generates its own owner keystore, and the owner tool is AM72's own.
3. No AM72 binary depends on code outside this workspace. Enforced in CI: every `path = ...` dependency in a crate manifest must point at a workspace member.
4. Crypto primitives may be the same industry standards - P-256, HPKE, HKDF-SHA256, AES-GCM, Argon2id - because those are chosen for TPM support and published test vectors, not for compatibility with another program. Sharing a primitive is not sharing a format.
5. The Machine ID is AM72's own encoding. It is never exchanged with, parsed by, or compared against another product, and no other program is part of AM72's trust chain.

## Consequences

* Positive: the two products evolve, rotate keys and change formats independently; a format change here can never break the inventory program, or the reverse.
* Positive: a key compromise in one product says nothing about the other, and there is no shared secret to coordinate.
* Negative: some engineering is duplicated (a token builder, a keystore, a Machine ID encoder) that a shared library would have avoided. Accepted deliberately - the duplication is smaller than the coupling risk, and it keeps AM72's formats defined by AM72's specification.
* The token format frozen under O-2 and the Machine ID rules in `SECURITY_MODEL.md` stand unchanged; only the claimed relationship to another product is withdrawn.
