# mpv (libmpv)

The video engine the player draws inside its own window, taken unmodified from
the `mpv-dev-x86_64` build of 2026-11-08 (`git-55d3feb45c`) published by
shinchiro at `sourceforge.net/projects/mpv-player-windows`, licensed GPLv2+.

| file | size | sha256 |
| --- | --- | --- |
| `libmpv-2-20261108.7z` (the whole dev package) | 31 MB | recorded below |
| `libmpv-2.dll` inside it | 116 MB | `cd99c0f06abd0090a4d216f24755aefa2d7cc594b623959dce961dc52333cd46` |

The archive is stored rather than the DLL: 116 MB of DLL inside every protected
video would be a poor trade, while the same DLL is 31 MB compressed. The player
unpacks it once into `%LOCALAPPDATA%\UDRM_Runtime\`, checks the SHA-256 of the
DLL it wrote, and loads it from there (ADR-0012). Nothing is ever written next to
a document.

A video package therefore carries about 31 MB of engine on top of the 7.6 MB
pdfium already embedded, which is the size cost the owner accepted when he chose
one embedded template.
7c147cb7ceaba717414e782ef4398de728f679db6e86daaa8aeb175670cb7994  vendor/mpv/libmpv-2-20261108.7z
