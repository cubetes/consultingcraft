# Contributing to ConsultingCraft

Thank you for contributing to **ConsultingCraft**, a local-first, clean-room native macOS add-in for Microsoft PowerPoint and Excel. Please read our [Code of Conduct](./CODE_OF_CONDUCT.md) and [Security Policy](./SECURITY.md) before opening an issue or pull request.

## 1. Prerequisites

- **Rust toolchain** (edition 2021)
- **Xcode / Swift** on macOS 15+ Apple Silicon (for `macos/OverlayUI`)
- **Node.js 20+** (for `scripts/generate-icons.mjs` and `scripts/diagram-icons.mjs`; zero npm dependencies)
- **.NET 10 SDK** (optional, for OOXML schema validation via `packages/validator-cli`)

## 2. Repository Layout

- `crates/cc-core` — Pure Rust math (`TCROUND`, CAGR), themes, geometry, rules, storyline.
- `crates/cc-charts` — Chart engines (Sequence, Waterfall, Mekko, Scatter/Bubble, Pie, Gantt, Clinical, Maps, Diagrams).
- `crates/cc-datasheet` — Embedded formula engine (`=SUM`, `=AVERAGE`, `=TCROUND`, A1 refs) and link tracking.
- `crates/cc-ooxml` — Clean-room CFB/ZIP/OOXML persistence, `.xlsx` reader/writer, sanitization.
- `crates/cc-office-com` — Shared COM/host traits (`OfficeHost`, `SlideCanvasOverlay`) and `HostError`.
- `crates/cc-mac-host` — macOS `cdylib` (`libcc_host.dylib`), Ribbon/COM bindings, FFI guards, host logic.
- `tools/ovba-packager` — Clean-room MS-OVBA `vbaProject.bin` + `.ppam`/`.xlam` packager.
- `macos/OverlayUI` — Swift package (`CCOverlayUI`, `CCOverlayBridgeC`, `CCIconSearch`, `CCOverlayGallery`).
- `macos/ribbon` — `customUI14.xml` Ribbon definitions and VBA bootstrap shims.
- `macos/installer` — Dev installer (`install-dev.sh`), release packaging (`build-release.sh`), and uninstaller (`uninstall.sh`).
- `packages/validator-cli` — `.NET 10` `OpenXmlValidator` (`FileFormatVersions.Microsoft365`).
- `testdata/golden` — Golden regression test vectors.

## 3. Running Targeted Checks

Run the tests relevant to the crates and files you changed:

```bash
# Targeted Rust unit tests
cargo test --locked -p <crate> --lib <filter>

# Zero-network Mach-O symbol check for shipped dylibs
cargo test --locked -p cc-mac-host --test no_network

# Build the Swift overlay package (release)
swift build -c release --package-path macos/OverlayUI

# Build and install dev artifacts into local PowerPoint & Excel
./macos/installer/install-dev.sh
```

To validate generated or saved `.pptx` files against the Microsoft 365 OpenXML schema:

```bash
dotnet run --project packages/validator-cli -- <path-to-pptx-or-folder>
```

The validator must exit `0` with **0 schema errors**.

## 4. Engineering Guardrails

1. **Clean-room rule:** No proprietary names, GUIDs, XML schemas, assets, or binaries copied from reference products. Do not include reverse-engineered material or screenshots of proprietary products in issues, code, or PRs.
2. **Keep `panic = "unwind"` in `[profile.release]`:** Never set `panic = "abort"` in `Cargo.toml`. `cc-mac-host` relies on `catch_unwind` across its FFI guards so a Rust panic never crashes PowerPoint or Excel.
3. **Zero-network core:** Do not add networking APIs, frameworks, or process-spawn calls to `libcc_host.dylib` or `libCCOverlayUI.dylib`. `crates/cc-mac-host/tests/no_network.rs` enforces this on the built Mach-O binaries.
4. **User-facing messages:** Write clear sentences with no internal tool/ID names (checked by `texts_for_the_user_are_sentences_without_internal_names` in `crates/cc-mac-host/src/lib.rs`).
5. **Document intentional trade-offs:** Leave a short `lean:` comment naming the limit and the trigger to upgrade when taking a deliberate shortcut.
6. **OOXML schema validation:** Any change affecting emitted `.pptx` or `.xlsx` structure must pass `packages/validator-cli` with 0 errors under `FileFormatVersions.Microsoft365`.
7. **Synthetic test data only:** Never commit real client, clinical, or confidential presentation data in code, tests, fixtures, or screenshots.

## 5. License

Contributions are licensed under the repository's [GNU General Public License, version 3 only (GPL-3.0-only)](./LICENSE) together with its [Section 7 exceptions](./LICENSE-EXCEPTIONS.md). See [THIRD-PARTY-NOTICES.md](./THIRD-PARTY-NOTICES.md) for existing third-party material.
