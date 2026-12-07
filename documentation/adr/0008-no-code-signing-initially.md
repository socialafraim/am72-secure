# ADR-0008 — Ship without a code-signing certificate first, keep the signing step in the build

* Status: **accepted 2026-12-07** (owner decision O-4)
* Date: 2026-12-07

## Context

Appending the payload invalidates an Authenticode signature, so every finished package must be
signed by whoever publishes it. A certificate costs money, needs identity validation, and its
reputation only builds over time.

The owner decided to start without one.

## Decision

The build pipeline keeps a `sign` stage and the release checklist keeps a `verify signature`
step, but both are no-ops when no certificate is configured. The package footer and the owner
tool record `signed = false`. The app warns, once per package, that an unsigned package will
show a Windows SmartScreen prompt on the recipient's machine, and offers the exact sentence to
send the recipient ("More info → Run anyway") instead of pretending the prompt is a bug.

## Consequences

* Positive: nothing blocks delivery today, and adding a certificate later changes configuration,
  not architecture — no format change, no code change.
* Negative: recipients see "Windows protected your PC" and some antivirus engines may flag a
  self-contained decrypting executable (R-03, R-17). Support load will be higher until a
  certificate exists.
* Negative: no publisher identity in the file, so a recipient cannot verify who made it except
  by the channel it arrived through.
* Mitigation to keep ready: Mode B (signed player once + inert data file) is fully supported by
  the format and is the fallback if a customer's antivirus blocks an unsigned package.
* Revisit: as soon as the first paying customer is onboarded, or the first false positive occurs.
