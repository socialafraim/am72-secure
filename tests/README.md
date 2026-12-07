# Cross-crate tests

- `vectors/` holds golden vectors: RFC 9180 (DHKEM P-256), NIST AES-256-GCM, and the
  AM72 token and Machine ID vectors. Phase 2 fills them; nothing may be added by hand
  that was not produced by a verified generator.
- Integration tests that touch real files, real keys or real packages live here, not in
  the crate unit tests.
