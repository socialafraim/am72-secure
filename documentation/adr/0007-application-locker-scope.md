# ADR-0007 — Application Locker is a policy assistant, not a security boundary

* Status: **proposed — owner decision required (O-7)**
* Date: 2026-12-07

## Context

The specification lists an "Application Locker" and warns, correctly, that a standalone package cannot stop an administrator and that a password dialog or process monitor is not a security implementation.

What actually enforces application control on Windows: WDAC (App Control for Business) and AppLocker, both policy-based, both requiring administrator rights to deploy, both bypassable by an administrator, and both edition-dependent (AppLocker's edition checks were removed in 2023, WDAC ships on Pro and Enterprise).

A "lock this .exe with a password" feature that works by intercepting process creation is a user-mode shim: any user can rename the binary, copy it elsewhere, or kill the watcher.

## Decision

Do not ship a fake locker. Ship:

1. A **policy assistant** that generates a WDAC or AppLocker policy from a selection of applications, explains what each policy does and does not prevent, and can apply it on the owner's own machine with an explicit administrator confirmation and a documented rollback.
2. A short document, in Arabic and English, "What application control can and cannot do on Windows".

Phase 9 implements this and nothing more.

## Consequences

* Positive: no false security claim, no feature that would be trivially bypassed and embarrass the product.
* Positive: genuinely useful to the owner for his own machines.
* Negative: the feature list loses a headline item; the specification's own warnings justify the reduction.
* Rejected: a user-mode "password protect any program" shim (bypassable, and antivirus-hostile).
* Rejected: a kernel minifilter/driver (signing requirements, stability risk, and still beatable by an administrator).
