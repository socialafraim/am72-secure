# pdfium

The PDF engine the player renders documents with, taken unmodified from
`bblanchon/pdfium-binaries` (release `chromium/8193`, published 2026-11-30) and
licensed BSD-3-Clause, see `LICENSE`.

| file | size | sha256 |
| --- | --- | --- |
| `pdfium.dll` (win x64) | 7.6 MB | `c77f05e64e9f096bf2f1259cb0223510463c895232e4aa4eca210a4f5c972341` |

The player embeds these bytes in its own executable and unpacks them once into
`%LOCALAPPDATA%\UDRM_Runtime\`, then loads them from there through
`SetDllDirectoryW` (ADR-0012). It is never written next to a document, so a
student who keeps a lesson on the desktop sees no stray DLLs.
