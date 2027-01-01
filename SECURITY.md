# Security Policy

**ConsultingCraft** is a local-first, zero-cloud native macOS add-in for Microsoft PowerPoint and Excel. All chart rendering, map layout, formula calculation, deck checks, and OOXML processing run locally on your Mac.

## 1. Zero-Network Core Binaries

Neither shipped in-process library (`libcc_host.dylib` or `libCCOverlayUI.dylib`) may link to networking frameworks or import socket/HTTP/process-spawn APIs.

This invariant is enforced automatically in CI by [`crates/cc-mac-host/tests/no_network.rs`](./crates/cc-mac-host/tests/no_network.rs), which inspects both compiled libraries with `otool -L` and `nm -u` and rejects:
- Disallowed frameworks or Swift networking libraries (`Network`, `WebKit`, `CloudKit`, `Multipeer`).
- Socket and process-spawn symbols (`socket`, `connect`, `getaddrinfo`, `posix_spawn`, `exec*`, `system`, `popen`, `fork`).
- HTTP/URL framework prefixes and classes (`URLSession`, `URLConnection`, `URLDownload`, `WKWebView`, `AsyncImage`, `NSTask`, `MatchFontDescriptorsWithProgressHandler`).

External icon search (`ICONIFY`) is compiled off (`const ICONIFY: bool = false;` in [`crates/cc-mac-host/src/icons.rs`](./crates/cc-mac-host/src/icons.rs)).

## 2. Loopback-Only Local Helper (`CCIconSearch`)

The out-of-process helper ([`macos/OverlayUI/Sources/CCIconSearch/main.swift`](./macos/OverlayUI/Sources/CCIconSearch/main.swift)) is installed into `~/Library/Application Scripts/com.microsoft.Powerpoint/CCIconSearch` and only communicates over loopback with a local Zotero instance:
- Default endpoint: `http://127.0.0.1:23119`.
- Proxies disabled (`connectionProxyDictionary = [:]`); cookies, cache, and credentials disabled (`URLSessionConfiguration.ephemeral`).
- HTTP redirects blocked (`StaysThere` delegate returns `nil`).
- Response size capped at **512 KB** (`512 * 1024` bytes).
- Test overrides (`CC_ZOTERO_SERVICE`, `CC_ICON_SERVICE`) are restricted strictly to `http://127.0.0.1:<port>` with no credentials and an empty path.
- Managed-device kill switch: honors the `InternetForbidden` preference under `com.consultingcraft.addin`.

## 3. Untrusted File & Path Hardening

- **CFB (`.bin` / compound files):** Rejects out-of-bounds FAT/MiniFAT indices, detects FAT/MiniFAT chain loops, enforces maximum byte budgets, and rejects duplicate FAT sectors in header DIFAT ([`crates/cc-ooxml/src/cfb.rs`](./crates/cc-ooxml/src/cfb.rs)).
- **ZIP / OOXML archives:** Enforces entry count (`MAX_ZIP_ENTRIES = 256`), per-file byte (`16 MB`), cumulative byte (`32 MB`), and compression-ratio (`100×`) caps ([`crates/cc-ooxml/src/xlsx.rs`](./crates/cc-ooxml/src/xlsx.rs)), plus recursion-depth limits.
- **XML hardening:** Rejects XXE / dangerous declarations including UTF-16 `customXml` payloads.
- **AppleScript escaping:** Escapes file paths before passing them to PowerPoint scripts.
- **Security-scoped bookmarks:** `cc_overlay_open_access` refuses unchosen file paths referenced from external decks until the user explicitly grants access.

## 4. Client Confidentiality (Clean Up & Private Export)

Clean Up and Private Slide / PDF Export sanitize outgoing copies before sharing:
- Strips speaker notes, comments, author/company metadata, and `TitlesOfParts`.
- Removes `CC_STICKY_*` shapes along with their associated media and relationships.
- Strips `CC_SOURCE` file paths and `file://` hyperlinks.
- Drops unused client themes.
- Renders private PDFs from a sanitized temporary copy rather than the working deck.

The **About** panel's **Copy** text ([`crates/cc-mac-host/src/about.rs`](./crates/cc-mac-host/src/about.rs)) intentionally omits file paths, client names, and people's names.

## 5. Build Integrity & Signing

- **Local development installs:** [`macos/installer/install-dev.sh`](./macos/installer/install-dev.sh) applies ad-hoc signing (`codesign --force --sign -`) for local builds on your own Mac.
- **Release packages:** [`macos/installer/build-release.sh`](./macos/installer/build-release.sh) builds reproducible release binaries with remapped source paths, supports Apple Developer ID signing + `xcrun notarytool` notarization + stapled `.pkg`/`.dmg` installers, and publishes `SHA256SUMS.txt` alongside every release.

## 6. Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.1.x` | Yes |

## 7. Reporting Vulnerabilities

**GitHub Private Vulnerability Reporting** is enabled on this repository.

1. **Do not open a public GitHub issue** for unpatched security vulnerabilities.
2. Report privately via [GitHub Security Advisories](https://github.com/cubetes/consultingcraft/security/advisories/new).
3. Include the affected crate/file path, minimal reproduction steps using **synthetic data only** (never real client, company, or confidential decks), and expected vs. actual behavior.
4. Maintainers aim to acknowledge reports within **5 business days** and coordinate a fix before public disclosure.
