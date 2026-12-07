# PRODUCT_SPEC

Phase 0 consolidation of the owner's specification into a buildable product definition. Where this document and the owner's original text differ, the difference is called out and the reason is given; nothing has been silently dropped.

Source: the owner's specification `AM72 Secure — Standalone Protected Package` (received 2026-12-07), plus four reference screenshots of a competing product (Password Protect Video Master) showing: the encrypt tab with "Non PC Binding / PC Binding / Convert to exe" modes, the "Create Playback Password" tab with play limits, expiry, encryption key and Machine ID inputs, the About/registration tab, and the recipient-side authentication dialog with Machine ID and Playback Password fields.

---

## 1. Identity

| Item | Value |
|---|---|
| Product | AM72 Secure |
| Platform | Windows 10 and 11, x64 only |
| Language | Rust (MSVC toolchain) |
| UI | egui/eframe, Midnight Navy theme, dark + light, Arabic RTL + English LTR |
| Distribution | open source, GitHub `Afraim72/am72-secure` |
| Binaries | `am72-secure.exe` (owner app) and the standalone player embedded into each package |
| Languages in UI | Arabic (default) and English, switchable, stored per profile |

---

## 2. The two mandatory flows

### 2.1 Owner creates a package

1. Choose File / Folder / Video.
2. Review the detected items and sizes.
3. Set watermark (optional) and a default authorization policy.
4. Choose output name and delivery mode (single `.exe` or player + `.am72pkg`).
5. Create. Progress per file, cancellable, verification pass at the end.
6. Result screen: package path, size, SHA-256, "Sign now" (if a certificate is configured), "Send" hint.
7. The original file is untouched unless the owner explicitly chose a cleanup policy, and cleanup runs only after verification.

### 2.2 Owner issues a Playback Password

1. Recipient sends a Machine ID.
2. Owner pastes it into **Owner Mode → Issue password**.
3. The tool validates it and shows: short form, first seen date, existing authorizations for this device.
4. Owner selects the content, sets expiry / plays / watermark, adds a recipient name and note.
5. Owner clicks **Create**.
6. The tool shows the 522-character password with **Copy**, plus a summary line.
7. The registry row and audit entry exist before the password is displayed.

### 2.3 Recipient plays

1. Double-click the package.
2. The player shows the Machine ID with **Copy**, an empty masked Playback Password field, and one line of instruction ("Send this ID to the person who sent you the file").
3. Recipient pastes the password and clicks **Unlock**.
4. Validation happens in the order in PLAYBACK_PASSWORD_SPEC.md §4, with one specific message per failure.
5. On success the content opens: video plays, a single file opens in the built-in viewer, a folder shows its tree.
6. No install, no admin prompt, no network.

---

## 3. Module scope and phase

| Module | Scope in v1 | Phase |
|---|---|---|
| File Protector | single file, batch, any extension, large files, streaming, integrity check, safe cleanup | 6 |
| Folder Vault | folder import, nested tree preserved, encrypted names, export/recovery | 6 |
| Video Protector | MP4, MKV, AVI, MOV, WMV, WebM; no re-encode; streaming decrypt; SRT subtitles; audio track choice; watermark | 7 |
| Player | embedded, Machine ID, password, unlock, playback controls, status | 4 |
| Owner Mode | content registry, devices, issue password, history, revoke/replace | 5 |
| License Manager | authorization list, search, expiry, plays, revocation, replacement | 8 |
| Device Manager | device list, per-device history, re-bind, notes | 8 |
| Security Center | keystore state, backup, rotation, audit log view, integrity check | 5 |
| Application Locker | **scope reduced**: WDAC/AppLocker policy helper + documentation, not a security boundary | 9 |
| Dashboard | counts, recent activity, warnings (unsigned packages, tokens expiring) | 5 |
| Settings | language, theme, paths, defaults, password policy | 1 |

**Application Locker, restated.** The specification says to treat it as a separate Windows security subsystem and not to claim that a package can stop an administrator. Phase 0 confirms that: the only mechanisms that actually enforce application control on Windows are WDAC and AppLocker (both policy-based, both requiring administrator rights, both bypassable by an administrator), and a password dialog or process monitor is not enforcement. v1 therefore ships a **policy assistant** that generates and explains a WDAC/AppLocker policy for the owner's own machine, plus a clear document of what it cannot do. It does not pretend to lock third-party applications on a recipient's machine. This is a scope decision for the owner to approve (**O-7**).

---

## 4. Feature decisions taken in Phase 0

| # | Decision | Reason |
|---|---|---|
| D1 | Package output is a `.exe` by default; `.am72pkg` only in two-file mode | Windows will not run an unknown extension without an installed association, and the recipient must not install anything |
| D2 | One package = one content item (a file, a folder, or a video). A package never mixes kinds | Keeps policy, manifest and playback simple; batch mode produces several packages |
| D3 | No "convert to exe" mode for the *content* itself (as in the competitor) | Content stays encrypted data inside a player; turning a video into its own exe multiplies the attack surface and the antivirus problem |
| D4 | "Remember playback password" exists but stores the token DPAPI-protected and re-checks policy every launch | The competitor's checkbox implies convenience; storing a token in plaintext would be a real leak |
| D5 | No "non-PC binding" mode | A token that works on any machine cannot carry a device-bound key; it would require a shared secret in the player. Offered only as an explicit, clearly-labelled "no device binding" policy that changes the token format (future, not v1) |
| D6 | Watermark is burned into the rendered frames at playback, not into the stored file | No re-encode, no quality loss, and the watermark can carry the authorization id |
| D7 | Expiry and play limits are enforced locally, best effort; the default expiry is 30 days | Honest offline behaviour; the only reliable offline revocation lever is short validity |
| D8 | No online service, no telemetry, no account | Matches the offline promise; removes an outage and a privacy liability |
| D9 | Arabic is the default UI language, English is a first-class equal | The owner's customers are Arabic-speaking; his other products already work this way |

---

## 5. UI: screens and states

Owner app sections: Dashboard · File Protector · Folder Vault · Video Protector · Application Locker · Owner Mode · License Manager · Device Manager · Security Center · Settings.

Required states for every screen: empty, loading, error, success, and locked (keystore locked → a single "Unlock" panel over a dimmed shell). Every destructive action has a confirmation that names the object (not "Are you sure?").

Player: a single window, three regions — identity (Machine ID + copy + instruction), authorization (password field + unlock + status line), content (video surface / file viewer / folder tree). Status strings are exactly the nine in PLAYBACK_PASSWORD_SPEC.md §4.

Design tokens: Midnight Navy `#0B1220`, surface `#111A2B`, accent `#3B82F6`, text `#E6EDF7`, muted `#93A4BE`, danger `#EF4444`, success `#22C55E`; 8 px spacing grid; one icon set (Lucide-style outline, 1.5 px stroke) with direction-aware mirroring; typography: IBM Plex Sans Arabic + Inter, 14 px base, 1.5 line height.

---

## 6. Localization rules

* All strings live in `am72-i18n` as keyed pairs (ar, en). No string literals in UI code; a CI test fails on Arabic characters in a `.rs` file outside the catalogue.
* Direction is a property of the locale: `ar` → RTL, `en` → LTR. The whole window flips, not just labels.
* Numbers: Latin digits in both locales. Dates: `dd/MM/yyyy`. Times: 24-hour. File sizes: binary units with Latin digits.
* Arabic strings are written in Modern Standard Arabic with Egyptian business vocabulary where the owner's other products already use it, and reviewed by the owner before the first release.
* The Playback Password and the Machine ID are always rendered LTR inside a bidi-isolated span, so an Arabic UI cannot reverse them.

---

## 7. Acceptance criteria for the product (not the phase)

1. A recipient with a clean Windows 10 or 11 x64 machine, no AM72 software, standard user account, can open a package and play after pasting one password.
2. The same package, with the same password, fails on a second machine with the "different device" message.
3. A package whose payload was modified by one byte refuses to play and says the package is damaged.
4. The owner can answer, for any content, "who has it, on which device, until when" from the registry.
5. Losing the database does not lose the ability to play already-delivered packages (tokens keep working), and losing the keystore is clearly explained before it happens.
6. The UI is fully usable in Arabic RTL and English LTR at 100 %, 125 % and 150 % scaling.
7. Every claim in the marketing copy appears in SECURITY_MODEL.md §6 as an allowed claim.

---

## 8. Explicit non-goals for v1

* Preventing screen recording or camera capture.
* Immediate revocation without connectivity.
* Protecting content from an administrator on the recipient's machine.
* Mobile players (Android/iOS).
* A web or cloud delivery service.
* Anti-tamper that survives a determined reverse engineer.
* Multi-owner packages (several owners' keys in one package).
