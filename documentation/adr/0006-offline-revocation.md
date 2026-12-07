# ADR-0006 — Offline-only authorization; revocation by expiry, not by server

* Status: **accepted** (Phase 0)
* Date: 2026-12-07

## Context

The product must work with no server, no account and no connectivity. The specification also asks for revocation and acknowledges that offline revocation cannot be immediate.

Options: (a) offline only, revocation by expiry; (b) a periodic online check against a signed revocation list; (c) a full online licensing service.

## Decision

(a) for v1. Every token carries a signed `not_after`; the default is 30 days and the owner can choose 1–365. The owner's registry tracks every `auth_id` and can mark it revoked, which stops **renewal** immediately and stops playback at expiry. Renewal is a new token with a new `auth_id`.

The player's code is structured so that (b) can be added later without a token-format change: a revocation list is a signed blob keyed by `auth_id`, cached locally with its own expiry.

## Consequences

* Positive: no outage, no privacy liability, no hosting cost, matches the product promise.
* Positive: expiry is enforced cryptographically and offline, so it cannot be silently ignored by the honest player.
* Negative: a revoked customer keeps playing until `not_after` (up to 30 days by default). This must be said plainly in the owner's terms and in the tool.
* Negative: renewal is a manual exchange; the owner must plan for it in the sales flow (R-05).
* Rejected: (c) a licensing server for v1 — large scope, availability risk, and a privacy story the product does not need.
