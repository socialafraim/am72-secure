# RISK REGISTER

Phase 0. Likelihood and impact are judged for the first year of the product. "Owner" means the decision or the cost sits with the owner, not with the implementation.

| ID | Risk | Likelihood | Impact | Mitigation | Owner decision |
|---|---|---|---|---|---|
| R-01 | **Users cannot enter the 522-character Playback Password comfortably**; support load and drop-off | Medium | High | Paste-first UX, Clipboard button, character counter, tolerant parsing, grouped display; owner may choose the shorter 394-character no-signature variant (rejected by default) | Confirm after the first real delivery (O-2) |
| R-02 | **Arabic RTL in egui needs a custom layer** and may not reach a professional standard | Medium | High | `am72-ui` RTL layer + bundled Arabic font + screenshot acceptance test as the Phase 1 gate; Slint fallback decided in week 1 | Framework risk accepted for now (O-3) |
| R-03 | **SmartScreen / antivirus warnings** on self-contained decrypting executables | High (unsigned) | High | Code-signing certificate, sign every package, submit for reputation, no packers, clean build; Mode B as a fallback delivery | Buy a certificate? (O-4) |
| R-04 | **Package size vs chat limits**: a 2 GB+ video cannot be sent over WhatsApp | High for long videos | Medium | Mode B (player + data file), split-by-chapter workflow, or a cloud link; the player must handle a data file cleanly | Delivery policy (O-5) |
| R-05 | **Offline revocation is not immediate**; a revoked customer keeps playing until expiry | Certain | Medium | Default 30-day validity, renewal workflow, registry-driven expiry, documented limitation; optional online check later | Accept or fund an online check (O-6) |
| R-06 | **Owner loses the master password** and cannot issue passwords for existing packages | Medium over years | High | Forced backup at setup, plain-language warning twice, encrypted backup file, no fake recovery | Accept the no-recovery rule (O-8) |
| R-07 | **Video engine licensing**: GPL FFmpeg forces the project to be GPL, or the closed-player path needs dynamic LGPL DLLs | Certain (must choose) | Medium | Decision recorded in ADR-0005; both paths costed | Choose the licence (O-1) |
| R-08 | **Reverse engineering of the player** defeats expiry/play-count/watermark enforcement | High (determined attacker) | Medium | Accept and state honestly; content confidentiality still holds (no CEK without a token); anti-debug as a speed bump only | Marketing language discipline |
| R-09 | **Play counter rollback** (VM snapshot, file restore) | Medium | Low | Dual-location AEAD state, last-known-good time, stricter-value-wins; documented as best effort | Optional strict mode (O-11) |
| R-10 | **Social engineering**: someone asks for a password for content they are not entitled to | Medium | High | Registry with recipient names and per-device history, "additional device" as an explicit action, warnings on anomalies, plain-language guidance | Process discipline |
| R-11 | **TPM not available or unstable** on some machines (VMs, older laptops, TPM cleared by BIOS update) → Machine ID changes → support requests | Medium | Medium | DPAPI fallback, plain explanation next to the Machine ID, one-click "re-bind device" in the owner tool | — |
| R-12 | **A dependency breaks or is abandoned** (egui churn, hpke maintenance) | Medium | Medium | Lockfile, vendor critical crates if needed, no direct dependency on unstable APIs in the crypto path; `hpke` is small and replaceable by a documented profile if abandoned | — |
| R-13 | **Scope creep into DRM promises** that the product cannot keep | Medium | High | SECURITY_MODEL.md §6 allowed/forbidden claims; every marketing string reviewed against it | Enforce in copy |
| R-14 | **Video playback quality/compatibility regressions** (HEVC, HDR, 10-bit, subtitles) | Medium | Medium | FFmpeg-based decode, explicit format matrix in TEST_PLAN, test corpus of real files from the owner's own catalogue | Provide test files (O-10) |
| R-15 | **Single-developer bus factor** and no second reviewer for crypto code | High | Medium | Documentation-first design (this set), golden vectors, automated gates, external review budgeted before a public release | Consider paid review (O-12) |
| R-16 | **Windows 10 end of support** (October 2025) shrinks the target audience and changes security assumptions | Certain | Low | Support Win10 as specified but test primarily on Win11; state the support matrix in the README | — |
| R-17 | **Antivirus false positive on a legitimate package** blocks a paying customer | Medium | Medium | Signing, no packing, submit samples to Microsoft, provide an MD5/SHA-256 to the customer for a whitelist request, documented support script | — |

## Severity summary

* Must be settled before Phase 1 starts: **R-02** (UI framework gate), **R-07/O-1** (licence), **R-03/O-4** (signing), **R-06/O-8** (recovery rule).
* Must be settled before the first customer delivery: **R-01/O-2** (password length acceptance), **R-04/O-5** (delivery of large files).
* Accepted and documented, no action: **R-05, R-08, R-09, R-16**.
