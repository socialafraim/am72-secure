# ADR-0013: the activation code carries its student encrypted

Status: accepted (owner, 2026-12-08)

## Context

A code has to say three things: when it expires, who it is for, and how many
times it may be opened. The owner's encyclopedia put the student's name in the
code as hex text next to a 20-character signature:

    EXPIRY-MAXPLAYS-NAMEINHEX-SIGNATURE

Hex is an encoding, not a secret: anyone holding the code could read the student's
name out of it in a second. The owner's decision, in his words: keep it encrypted
("سيبه مشفّر").

## Decision

The code stays as preview 4 minted it:

    EXPIRY-SIGNATURE24-CIPHERTEXT

- `EXPIRY` is `YYYYMMDD` or `LIFE`.
- `SIGNATURE24` is HMAC-SHA256 over `target|expiry|ciphertext`, truncated to 24 hex
  characters, grouped in fours.
- `CIPHERTEXT` is AES-256-GCM over `student<US>max_plays` under a key derived from
  the same auth secret with the label `AM72_CODE_CLAIMS_V1`, prefixed by its
  12-byte nonce. Empty claims mean no ciphertext field at all, which is exactly
  the code shape this product shipped before the field existed.

## Consequences

- The student's name is not readable from the code, and the payload cannot be
  edited without breaking the signature or the GCM tag.
- Every code minted by preview 4 keeps working; so does every code minted before
  it, which simply carries no student and no play limit.
- A code cannot be shortened to the encyclopedia's shape without breaking those
  codes. The documentation records this as the format, not a deviation.
- The play limit is counted on the student's machine, so it is a speed bump: the
  real limits are the expiry date and the machine binding.
