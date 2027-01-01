<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./site/img/readme-banner-dark.png">
    <img alt="ConsultingCraft — Consulting slides, built inside PowerPoint for the Mac" src="./site/img/readme-banner-light.png" width="100%">
  </picture>
</p>

<p align="center">
  <strong>Local-first, zero-cloud native add-in for Microsoft PowerPoint and Excel on Apple Silicon Macs — charts, maps, live Excel links, Deck Checks, and private export in your own ribbon tab.</strong>
</p>

<p align="center">
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-GPLv3-blue.svg" alt="License: GPL-3.0-only"></a>
  <a href="./macos/OverlayUI/Package.swift"><img src="https://img.shields.io/badge/macOS-15%2B_Apple_Silicon-000000.svg" alt="macOS 15+ Apple Silicon"></a>
  <a href="./SECURITY.md"><img src="https://img.shields.io/badge/Network-Zero--Cloud_Core-1b7f5a.svg" alt="Zero-Cloud Core"></a>
  <a href="./packages/validator-cli"><img src="https://img.shields.io/badge/OOXML-.NET_10_OpenXmlValidator-512BD4.svg" alt="OpenXML Validated"></a>
</p>

---

## Why ConsultingCraft

Built in Rust and Swift (`AppKit` / `SwiftUI` / `Metal`), ConsultingCraft runs directly inside Microsoft PowerPoint and Excel for Mac without a browser taskpane, cloud account, or external server. Your decks stay standard `.pptx` files on your Mac.

<p align="center">
  <img src="./site/img/waterfall.webp" alt="Waterfall chart in PowerPoint with embedded formula datasheet open beside it (synthetic data)" width="100%">
  <br>
  <em>Editable waterfall chart with its embedded <code>.xlsx</code> formula datasheet open beside the slide (synthetic demo data).</em>
</p>

### Visual Tour

| Data-driven Maps | Live Excel Links |
| :---: | :---: |
| <img src="./site/img/map-spain.png" alt="Choropleth map of Spain with synthetic regional sales data and floating map toolbar" width="100%"> | <img src="./site/img/excel-link.png" alt="Stacked column chart linked directly to an Excel workbook range" width="100%"> |
| *World, Europe, Spain, Germany, and US maps from public-domain Natural Earth borders.* | *Create and refresh PowerPoint charts straight from Excel ranges, plus <code>=TCROUND()</code> in Excel.* |

| 19-Rule Deck Checks | Clean Up & Private Export |
| :---: | :---: |
| <img src="./site/img/deck-checks.png" alt="Checks side panel flagging off-theme fonts, colors, spacing, and missing source lines with Fix Safe Ones" width="100%"> | <picture><source media="(prefers-color-scheme: dark)" srcset="./site/img/private-export-dark.png"><img src="./site/img/private-export-light.png" alt="Send Slides bar with Clean Up checked to strip notes, comments, author names, and embedded chart data" width="100%"></picture><br><br><img src="./site/img/chart-toolbar.webp" alt="Stacked column chart with CAGR arrows, target line, and floating toolbar" width="100%"> |
| *Consulting & Pharma MLR checks with one-click safe fixes and local Zotero citation lookup.* | *Strip speaker notes, comments, metadata, sticky notes, and file paths before exporting private PDFs or mail drafts.* |

---

## Privacy & Offline Guarantees

**No cloud. No telemetry. No analytics. Your slides never leave your Mac.**

- **Zero-network core libraries:** Neither `libcc_host.dylib` nor `libCCOverlayUI.dylib` links networking frameworks or imports socket/HTTP/process-spawn APIs. This invariant is verified automatically in CI on every build via [`crates/cc-mac-host/tests/no_network.rs`](./crates/cc-mac-host/tests/no_network.rs) (`otool -L` + `nm -u`).
- **Loopback-only Zotero helper:** The optional out-of-process `CCIconSearch` helper only talks to local Zotero at `http://127.0.0.1:23119`, blocks proxies and redirects, caps responses at 512 KB, and honors the managed-device `InternetForbidden` preference.
- **Sanitized sharing:** Clean Up and Private PDF Export strip speaker notes, comments, author/company metadata, `TitlesOfParts`, `CC_STICKY_*` shapes and media, `CC_SOURCE` paths, `file://` hyperlinks, and unused themes from a sanitized copy before sharing.

See [SECURITY.md](./SECURITY.md) for the full threat model and vulnerability reporting policy.

---

## System Requirements

| Requirement | Supported Today |
| :--- | :--- |
| **Mac** | Apple Silicon (`arm64`) — M1 / M2 / M3 / M4 |
| **macOS** | macOS 15 (Sequoia) or newer |
| **Microsoft Office** | Microsoft 365 PowerPoint for Mac (and optionally Microsoft 365 Excel for Mac) |
| **Intel Macs / Windows** | Not supported in `v0.1.0` |

---

## Install

### Option 1 — Release Installer (`.pkg` / `.dmg`)

1. Download the latest `ConsultingCraft-<version>-arm64.dmg` (or `.pkg`) and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/cubetes/consultingcraft/releases).
2. Verify the download checksum:
   ```bash
   shasum -a 256 -c SHA256SUMS.txt --ignore-missing
   ```
3. Save and close any open PowerPoint work, open the installer, and follow the prompts.
4. Reopen PowerPoint (and Excel) — the **ConsultingCraft** tab appears in the Ribbon.

> **Preview / unsigned builds:** If a preview release is not yet signed with an Apple Developer ID certificate, macOS Gatekeeper will warn on first launch. Signed and notarized installers carry an Apple Developer ID signature and stapled notarization ticket.

### Option 2 — Build & Install From Source

Prerequisites: **Xcode Command Line Tools** (`swift`, `codesign`), **Rust** (edition 2021), and **Node.js 20+** (zero npm packages required).

```bash
git clone https://github.com/cubetes/consultingcraft.git
cd consultingcraft
./macos/installer/install-dev.sh
```

Save your open PowerPoint decks first. The dev installer builds `libcc_host.dylib`, `libCCOverlayUI.dylib`, `CCIconSearch`, `ConsultingCraft.ppam`, and `ConsultingCraft.xlam`, verifies exported Mach-O symbols, backs up Office's local `MicrosoftRegistrationDB.reg`, and registers the add-in in your home Library.

### Uninstall

Run the included uninstaller (also packaged inside release `.dmg` images):

```bash
./macos/installer/uninstall.sh
```

It removes the plugin bundle, `CCIconSearch`, Excel's `ConsultingCraft.xlam`, the PowerPoint autoload registry entry, and log files without touching any of your decks or workbooks.

---

## What Works Today / Known Limits

| Area | Works Today (`v0.1.0`) | Known Limits |
| :--- | :--- | :--- |
| **Charts** | Stacked, 100%, clustered bar/column, line, area, combo, waterfall/bridge, Marimekko, pie/doughnut, scatter/bubble, Gantt, clinical Forest & Kaplan-Meier, CAGR/difference arrows, value lines, axis breaks | Editing chart numbers without ConsultingCraft installed is not yet supported |
| **Maps** | World, Europe, Spain, Germany, and United States (choropleth, tile, and proportional views) | Sub-national regions outside ES/DE/US are not bundled yet |
| **Datasheet & Excel** | Embedded `.xlsx` formula datasheet (`=SUM`, `=AVERAGE`, `=TCROUND`, A1 refs, paste, transpose, undo/redo), live Excel range links, `ConsultingCraft.xlam` with `=TCROUND()` | Requires Microsoft Excel for Mac installed locally for live range refresh |
| **Diagrams & Library** | 14 editable diagrams, 70-slide Library with theme recoloring, Storyline SCR outline, 6 built-in themes + custom themes, auto-synced Agendas | Custom library packs must be stored locally |
| **Checks & Citations** | 19-rule Consulting & Pharma MLR Deck Checks with one-click safe fixes; local Zotero citation lookup | Checks help spot drafting mistakes and are not medical, legal, or regulatory advice |
| **Clean Up & Export** | Clean Up sanitization, Private PDF export, and local mail draft handoff | Mail draft handoff opens a local draft and leaves sending to you |
| **Compatibility & A11y** | Apple Silicon macOS 15+, Microsoft 365 PowerPoint & Excel, think-cell chart converter (supported chart types) | English UI only; no Intel Mac or Windows build yet; full keyboard-only and VoiceOver coverage still in progress; managed corporate Macs may block third-party Office add-ins |

---

## Build, Test & Release Packaging

```bash
# Run Rust workspace tests
cargo test --workspace --locked

# Run zero-network Mach-O binary verification
cargo test --locked -p cc-mac-host --test no_network

# Build Swift overlay and helper (release)
swift build -c release --package-path macos/OverlayUI

# Build reproducible release bundle (.pkg, .dmg, SHA256SUMS.txt, notices)
./macos/installer/build-release.sh

# Optional: validate emitted .pptx files with .NET 10 OpenXmlValidator
dotnet run --project packages/validator-cli -- <path-to-pptx-or-folder>
```

See [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md) for the crate and process architecture.

---

## Documentation & Community

- [Architecture Overview](./docs/ARCHITECTURE.md)
- [Changelog](./CHANGELOG.md)
- [Security Policy](./SECURITY.md) — includes Private Vulnerability Reporting instructions
- [Contributing Guide](./CONTRIBUTING.md)
- [Code of Conduct](./CODE_OF_CONDUCT.md)
- [License (GPL-3.0-only)](./LICENSE) & [GPLv3 Section 7 Exceptions](./LICENSE-EXCEPTIONS.md)
- [Third-Party Notices](./THIRD-PARTY-NOTICES.md)

---

## Support the Project

ConsultingCraft is free and open source. If it saves you time, you can support ongoing development:

- [GitHub Sponsors](https://github.com/sponsors/cubetes)
- [Ko-fi](https://ko-fi.com/cubetes)
- [Buy Me a Coffee](https://buymeacoffee.com/cubetes)

---

## License & Attributions

ConsultingCraft is licensed under the [GNU General Public License, version 3 only (GPL-3.0-only)](./LICENSE), with [Section 7 additional permissions](./LICENSE-EXCEPTIONS.md) for linking with Microsoft PowerPoint / Excel and keeping all slides, charts, maps, and workbooks you create completely yours (not covered by the GPL).

- **Microsoft Disclaimer:** ConsultingCraft is an independent open-source project and is not affiliated with, sponsored by, or endorsed by Microsoft Corporation. Microsoft, PowerPoint, Excel, and Microsoft 365 are trademarks of Microsoft Corporation.
- **think-cell Disclaimer:** "think-cell" is a trademark of think-cell Software GmbH. Mention of think-cell refers solely to clean-room interoperability (converting supported charts and copying datasheet values).
- **Map Data:** Bundled map boundaries in `crates/cc-charts/data/maps/` are derived from [Natural Earth 5.1.1](https://www.naturalearthdata.com) (**Public Domain**).
- **Diagram Icons:** Single-outline diagram icons in `crates/cc-charts/src/figure/icon_set.rs` are derived from [Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons) (**MIT License**, Copyright (c) 2020 Microsoft Corporation). See [THIRD-PARTY-NOTICES.md](./THIRD-PARTY-NOTICES.md) for full license texts and Rust crate attributions.
