# Changelog

All notable changes to **ConsultingCraft** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] — Unreleased

First public native macOS release (`arm64` / Apple Silicon) for Microsoft 365 PowerPoint and Excel.

### Added
- **Native macOS Host & Overlay (`crates/cc-mac-host`, `macos/OverlayUI`):**
  - Pure-Rust in-process PowerPoint and Excel host (`libcc_host.dylib`) paired with a Swift/AppKit/SwiftUI/Metal overlay (`libCCOverlayUI.dylib`), custom Ribbon tab (`ConsultingCraft`), floating MiniToolbar, and panic-safe FFI guards (`panic = "unwind"`).
  - Clean-room MS-OVBA packager (`tools/ovba-packager`) emitting `ConsultingCraft.ppam` and `ConsultingCraft.xlam` with deterministic Ribbon PNGs (`scripts/generate-icons.mjs`).
- **Charts & Embedded Formula Datasheet (`crates/cc-charts`, `crates/cc-datasheet`):**
  - Sequence (stacked, 100%, clustered bar & column, line, area, combo), Waterfall / Bridge, Marimekko, Scatter & Bubble, Pie / Doughnut, Gantt / Timeline, and Clinical Forest & Kaplan-Meier plots.
  - Growth (CAGR) arrows, difference arrows, value/target lines, brackets, and axis breaks.
  - Embedded `.xlsx` formula datasheet (`=SUM`, `=AVERAGE`, `=TCROUND`, A1 references, clipboard paste, transpose, undo/redo).
- **Data-Driven Maps (`crates/cc-charts/src/maps/`):**
  - World, Europe, Spain, Germany, and United States maps (choropleth, tile, and proportional layouts) built from public-domain Natural Earth 5.1.1 boundaries.
- **Excel Integration (`ConsultingCraft.xlam`):**
  - Live Excel-to-PowerPoint range links with slide-level change detection and one-click refresh, plus the `=TCROUND()` worksheet UDF.
- **Diagrams, Themes, Library & Layout:**
  - 14 editable dynamic diagrams (wheels, routes, layers, boards, honeycombs, meters) using MIT-licensed Fluent UI System Icons.
  - 6 built-in themes + custom theme support, 70-slide local Library with automatic theme recoloring, Storyline SCR outline editor, auto-synced Agendas, Smart Grid, snap guides, connectors, Smart Tables, Smart Painter, and font/decimal/language tools.
- **Deck Checks, Local Citations & think-cell Interoperability:**
  - 19-rule Consulting & Pharma MLR Deck Checks panel with one-click safe fixes.
  - Local Zotero citation lookup via out-of-process loopback-only helper (`CCIconSearch` → `127.0.0.1:23119`).
  - Clean-room converter for supported think-cell charts and clipboard datasheet copy.
- **Security, Privacy & Clean Up (`crates/cc-ooxml`):**
  - Automated Mach-O symbol check (`no_network` test) proving zero networking frameworks or socket/process-spawn APIs in `libcc_host.dylib` and `libCCOverlayUI.dylib`.
  - Hardened CFB, ZIP/OOXML, and XML parsers (entry-count, byte-size, compression-ratio, loop, and XXE protections).
  - Clean Up and Private PDF / mail draft export stripping speaker notes, comments, author/company metadata, `TitlesOfParts`, `CC_STICKY_*` shapes/media, `CC_SOURCE` paths, `file://` links, and unused themes.
- **Release Packaging & Uninstall (`macos/installer/`):**
  - Reproducible release script (`build-release.sh`) supporting ad-hoc dev install, Apple Developer ID signing, `notarytool` notarization, stapled `.pkg` / `.dmg` bundles, `SHA256SUMS.txt`, and notice/SBOM bundle.
  - Clean uninstaller (`uninstall.sh`) that removes add-in files and Office registry entries without modifying user decks.
