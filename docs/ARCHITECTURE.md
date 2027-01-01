# ConsultingCraft Architecture

ConsultingCraft is a **local-first, zero-cloud native macOS add-in** for Microsoft PowerPoint and Excel on Apple Silicon (`arm64`). All chart layout, map rendering, formula evaluation, deck checks, and OOXML processing run locally inside the host Mac.

## Process & Library Layout

```text
Microsoft PowerPoint / Excel (macOS Apple Silicon, Microsoft 365)
  └── ConsultingCraft.ppam / ConsultingCraft.xlam
        (Clean-room MS-OVBA vbaProject.bin + customUI14.xml Ribbon shim)
        └── libcc_host.dylib   (Rust workspace: cc-mac-host)
              ├── cc-core        Math (TCROUND, CAGR), themes, geometry, rules, storyline
              ├── cc-charts      Sequence, Waterfall, Mekko, Scatter/Bubble, Pie, Gantt,
              │                  Clinical (Forest, Kaplan-Meier), Maps, and 14 Diagrams
              ├── cc-datasheet   Embedded formula engine (=SUM, =AVERAGE, =TCROUND, A1 refs)
              ├── cc-ooxml       Hardened ZIP/OOXML & CFB parser/writer + deck sanitizer
              ├── cc-office-com  Public COM dispatch traits and coordinate conversion
              ├── libCCOverlayUI.dylib
              │     (Swift / AppKit / SwiftUI / Metal child-window overlay, floating toolbar,
              │      Datasheet UI, Checks, Library, Storyline, Maps, and Clean Up panels)
              └── CCIconSearch
                    (Out-of-process helper in PowerPoint's Application Scripts folder;
                     communicates strictly over loopback 127.0.0.1:23119 for local Zotero)
```

## Key Invariants

1. **Zero-network core libraries:** Neither `libcc_host.dylib` nor `libCCOverlayUI.dylib` links networking frameworks or imports socket/process-spawn APIs. `crates/cc-mac-host/tests/no_network.rs` verifies this with `otool -L` and `nm -u` on the compiled Mach-O binaries.
2. **Panic-safe FFI boundary:** `[profile.release]` keeps `panic = "unwind"` so `catch_unwind` across every exported C-ABI entry point prevents a Rust panic from terminating PowerPoint or Excel.
3. **Standard OOXML output:** Charts persist their underlying datasheet as a standard `.xlsx` inside the slide package and draw native PowerPoint shapes. Emitted `.pptx` files are validated with `packages/validator-cli` (`.NET 10` `DocumentFormat.OpenXml` `OpenXmlValidator` targeting `FileFormatVersions.Microsoft365`).
4. **Defense-in-depth file parsing:** `cc-ooxml` enforces entry-count, per-file byte, cumulative byte, compression-ratio, and CFB FAT/MiniFAT loop bounds when reading untrusted decks or workbooks.
5. **Client confidentiality:** Clean Up and Private Slide / PDF Export strip speaker notes, comments, author/company metadata, `TitlesOfParts`, `CC_STICKY_*` shapes and their media/relationships, `CC_SOURCE` paths, `file://` hyperlinks, and unused themes before sharing.

## Build Tooling

- **`tools/ovba-packager`:** Pure-Rust clean-room MS-OVBA + CFB v3 packager that builds `ConsultingCraft.ppam` and `ConsultingCraft.xlam` from `macos/ribbon/*.xml`, `macos/ribbon/*.bas`, `macos/ribbon/CCThisWorkbook.cls`, and deterministic PNG icons.
- **`scripts/generate-icons.mjs`:** Zero-dependency Node.js generator for deterministic Ribbon PNGs.
- **`scripts/diagram-icons.mjs`:** Converts MIT-licensed Fluent UI System Icons into single-outline paths in `crates/cc-charts/src/figure/icon_set.rs`.
- **`macos/installer/`:** Development install (`install-dev.sh`), reproducible release build & signing/notarization packaging (`build-release.sh`), and clean uninstallation (`uninstall.sh`).
