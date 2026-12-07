# ADR-0004 — egui with an in-house RTL layer; Slint as the fallback, decided in Phase 1 week 1

* Status: **proposed — gate in Phase 1**
* Date: 2026-12-07

## Context

The specification asks for a professional Windows UI with full Arabic RTL, and asks to evaluate egui/eframe first with Slint as a fallback.

Verified state of the art (December 2026):

* egui shapes Arabic since 0.35 (harfrust) and has font fallback since 0.37, but bidirectional **layout** — paragraph direction, widget mirroring, mixed-direction runs — is an open upstream issue (emilk/egui #1016, still open as of October 2026).
* Slint's RTL layout support is also an open RFC (slint-ui/slint #2294), so switching does not remove the work, it moves it.
* A WebView-based shell (Tauri) would get correct bidi for free, but the player cannot stream decrypted video through a WebView without either copying plaintext through JavaScript or running a local HTTP server — both unacceptable for this product.

## Decision

Use egui/eframe for both the owner app and the player, with `am72-ui` providing: direction-aware layout helpers, bidi run reordering (`unicode-bidi`), mirroring rules for directional icons, bundled IBM Plex Sans Arabic + Inter, and Latin digits/dates in both locales.

**Gate:** in the first week of Phase 1, a clickable prototype of four representative screens (a table, a form, a dialog, a wizard) must pass T-UI-001…006 (screenshot diff in both directions at 100/125/150 %). If it fails, the decision switches to Slint for the app shell and the player, and the reason is recorded here.

## Consequences

* Positive: one framework, one visual language, smallest binary, no runtime dependency, and a player that can share widgets with the app.
* Positive: the RTL work is bounded and testable rather than hoped for.
* Negative: the RTL layer is our code to maintain; every screen must use the helpers (enforced by a lint/CI check for raw `ui.horizontal`).
* Negative: if the gate fails, up to two weeks are lost switching.
* Rejected: WebView for both surfaces (plaintext exposure, extra runtime).
* Rejected: Win32/DirectWrite hand-written UI (correct RTL and best performance, but weeks of extra work for ten screens and a player).
* Rejected: Qt (not Rust; large runtime; licensing complexity).
