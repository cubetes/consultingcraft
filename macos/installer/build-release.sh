#!/usr/bin/env bash
# Reproducible macOS arm64 release build, optional Apple Developer ID signing & notarization,
# stapled .pkg + .dmg installer, notice/SBOM bundle, and SHA256SUMS.txt.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

CARGO_VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$REPO_ROOT/Cargo.toml" | head -n 1)"
VERSION="${CARGO_VERSION}"
OUT_DIR="$REPO_ROOT/dist/release"
OFFLINE_FLAG=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version)
      VERSION="$2"
      shift 2
      ;;
    --out-dir)
      OUT_DIR="$2"
      shift 2
      ;;
    --offline)
      OFFLINE_FLAG="--offline"
      shift
      ;;
    -h|--help)
      cat <<'USAGE'
Usage: build-release.sh [--version X.Y.Z] [--out-dir DIR] [--offline]

Optional environment variables for Apple Developer ID signing & notarization:
  APPLE_DEVELOPER_ID_APP         Developer ID Application signing identity
  APPLE_DEVELOPER_ID_INSTALLER   Developer ID Installer signing identity
  APPLE_NOTARY_KEYCHAIN_PROFILE  notarytool keychain profile name
    OR
  APPLE_ID + APPLE_TEAM_ID + APPLE_APP_SPECIFIC_PASSWORD
    OR
  APPLE_API_KEY_PATH + APPLE_API_KEY_ID + APPLE_API_ISSUER_ID
USAGE
      exit 0
      ;;
    *)
      echo "ERROR: Unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
  echo "ERROR: Invalid version '$VERSION' (expected semver like 0.1.0)" >&2
  exit 2
fi

if [[ "$VERSION" != "$CARGO_VERSION" ]]; then
  echo "ERROR: Requested version ($VERSION) does not match Cargo.toml workspace version ($CARGO_VERSION)." >&2
  echo "Update [workspace.package] version in Cargo.toml first so binary and package versions stay aligned." >&2
  exit 2
fi

if [[ "$(uname -s)" != "Darwin" || "$(uname -m)" != "arm64" ]]; then
  echo "ERROR: ConsultingCraft release builds require an Apple Silicon (arm64) Mac." >&2
  exit 1
fi

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/consultingcraft-release.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

PKG_INSTALL_ROOT="/Library/Application Support/Microsoft/ConsultingCraft"
PKG_PLUGIN_DIR="$PKG_INSTALL_ROOT/ConsultingCraft.plugin"
PKG_DYLIB_PATH="$PKG_PLUGIN_DIR/Contents/MacOS/libcc_host.dylib"

STAGE_ROOT="$WORK_DIR/pkgroot"
STAGE_INSTALL="$STAGE_ROOT$PKG_INSTALL_ROOT"
STAGE_PLUGIN="$STAGE_INSTALL/ConsultingCraft.plugin"
STAGE_MACOS="$STAGE_PLUGIN/Contents/MacOS"
STAGE_RES="$STAGE_PLUGIN/Contents/Resources"
STAGE_HELPERS="$STAGE_PLUGIN/Contents/Helpers"
STAGE_SCRIPTS="$WORK_DIR/pkgscripts"
ICONS_DIR="$WORK_DIR/icons"

mkdir -p "$OUT_DIR" "$STAGE_MACOS" "$STAGE_RES" "$STAGE_HELPERS" "$STAGE_SCRIPTS" "$ICONS_DIR"

echo "[build-release] Version: $VERSION (arm64)"
echo "[build-release] Building Rust release binaries with remapped source paths..."
cd "$REPO_ROOT"

# Remap build machine paths so no local username or workspace path enters binaries.
REMAP_FLAGS="--remap-path-prefix=${REPO_ROOT}=/consultingcraft --remap-path-prefix=${HOME}=/builder"
RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }${REMAP_FLAGS}" \
  cargo build --release --locked ${OFFLINE_FLAG} -p cc-mac-host -p ovba-packager

echo "[build-release] Building Swift OverlayUI and CCIconSearch (release)..."
(
  cd "$REPO_ROOT/macos/OverlayUI"
  swift build -c release ${SWIFT_BUILD_FLAGS:-} \
    -Xswiftc -debug-prefix-map -Xswiftc "${REPO_ROOT}=/consultingcraft" \
    -Xswiftc -debug-prefix-map -Xswiftc "${HOME}=/builder"
)

DYLIB_SRC="$REPO_ROOT/target/release/libcc_host.dylib"
OVERLAY_SRC="$REPO_ROOT/macos/OverlayUI/.build/release/libCCOverlayUI.dylib"
SEARCH_SRC="$REPO_ROOT/macos/OverlayUI/.build/release/CCIconSearch"
PACKAGER_BIN="$REPO_ROOT/target/release/ovba-packager"

echo "[build-release] Verifying exported Mach-O symbols..."
SYMS="$(nm -gU "$DYLIB_SRC")"
for sym in _cc_ppt_auto_open _cc_ppt_auto_close _cc_host_version _cc_ppt_ribbon_load _cc_ppt_ribbon_enabled _cc_ppt_ribbon_pressed _cc_ppt_ribbon_visible _cc_ppt_ribbon_label _cc_ppt_ribbon_action _cc_ppt_command_repurpose _cc_ppt_context_menu_action \
  _cc_xl_auto_open _cc_xl_auto_close _cc_xl_ribbon_action _cc_xl_workbook_changed _cc_xl_workbook_closing _cc_xl_tcround; do
  if ! printf '%s\n' "$SYMS" | grep -q " $sym\$"; then
    echo "ERROR: Missing exported symbol $sym in $DYLIB_SRC" >&2
    exit 1
  fi
done

OV_SYMS="$(nm -gU "$OVERLAY_SRC")"
for sym in _cc_overlay_init _cc_overlay_shutdown _cc_overlay_refresh _cc_overlay_set_mode _cc_overlay_open_datasheet _cc_overlay_open_figure _cc_overlay_show_panel _cc_overlay_show_dialog _cc_overlay_show_note _cc_overlay_job_step _cc_overlay_export_pdf _cc_overlay_open_file _cc_overlay_open_access; do
  if ! printf '%s\n' "$OV_SYMS" | grep -q " $sym\$"; then
    echo "ERROR: Missing exported symbol $sym in $OVERLAY_SRC" >&2
    exit 1
  fi
done

echo "[build-release] Generating deterministic Ribbon PNG icons..."
node "$REPO_ROOT/scripts/generate-icons.mjs" --out-dir "$ICONS_DIR"

echo "[build-release] Staging ConsultingCraft.plugin bundle..."
cat > "$STAGE_PLUGIN/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>com.consultingcraft.addin</string>
  <key>CFBundleName</key>
  <string>ConsultingCraft</string>
  <key>CFBundleDisplayName</key>
  <string>ConsultingCraft</string>
  <key>CFBundlePackageType</key>
  <string>BNDL</string>
  <key>CFBundleExecutable</key>
  <string>libcc_host.dylib</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>15.0</string>
</dict>
</plist>
PLIST

cp -f "$DYLIB_SRC" "$STAGE_MACOS/libcc_host.dylib"
cp -f "$OVERLAY_SRC" "$STAGE_MACOS/libCCOverlayUI.dylib"
cp -f "$SEARCH_SRC" "$STAGE_HELPERS/CCIconSearch"
chmod 755 "$STAGE_MACOS/libcc_host.dylib" "$STAGE_MACOS/libCCOverlayUI.dylib" "$STAGE_HELPERS/CCIconSearch"

# Strip local debug symbols from Mach-O binaries before signing.
strip -x "$STAGE_MACOS/libcc_host.dylib" 2>/dev/null || true
strip -x "$STAGE_MACOS/libCCOverlayUI.dylib" 2>/dev/null || true
strip -x "$STAGE_HELPERS/CCIconSearch" 2>/dev/null || true

echo "[build-release] Packaging ConsultingCraft.ppam and ConsultingCraft.xlam (system path: $PKG_DYLIB_PATH)..."
"$PACKAGER_BIN" \
  --target ppt \
  --custom-ui "$REPO_ROOT/macos/ribbon/customUI14.xml" \
  --icons "$ICONS_DIR" \
  --vba "$REPO_ROOT/macos/ribbon/CCBootstrap.bas" \
  --dylib-path "$PKG_DYLIB_PATH" \
  --out "$STAGE_RES/ConsultingCraft.ppam"

"$PACKAGER_BIN" \
  --target xl \
  --custom-ui "$REPO_ROOT/macos/ribbon/customUI14.excel.xml" \
  --icons "$ICONS_DIR" \
  --vba "$REPO_ROOT/macos/ribbon/CCExcel.bas" \
  --workbook "$REPO_ROOT/macos/ribbon/CCThisWorkbook.cls" \
  --dylib-path "$PKG_DYLIB_PATH" \
  --out "$STAGE_RES/ConsultingCraft.xlam"

cp -f "$REPO_ROOT/LICENSE" "$STAGE_RES/LICENSE"
cp -f "$REPO_ROOT/LICENSE-EXCEPTIONS.md" "$STAGE_RES/LICENSE-EXCEPTIONS.md"
cp -f "$REPO_ROOT/THIRD-PARTY-NOTICES.md" "$STAGE_RES/THIRD-PARTY-NOTICES.md"
cp -f "$REPO_ROOT/SECURITY.md" "$STAGE_RES/SECURITY.md"
cp -f "$REPO_ROOT/macos/installer/uninstall.sh" "$STAGE_INSTALL/uninstall.sh"
chmod 755 "$STAGE_INSTALL/uninstall.sh"

echo "[build-release] Checking staged binaries and add-ins for local machine path leaks..."
for f in \
  "$STAGE_MACOS/libcc_host.dylib" \
  "$STAGE_MACOS/libCCOverlayUI.dylib" \
  "$STAGE_HELPERS/CCIconSearch" \
  "$STAGE_RES/ConsultingCraft.ppam" \
  "$STAGE_RES/ConsultingCraft.xlam"; do
  if strings "$f" | grep -Fq "$HOME"; then
    echo "ERROR: Local HOME path leaked into $(basename "$f")" >&2
    exit 1
  fi
  if strings "$f" | grep -Fq "$REPO_ROOT"; then
    echo "ERROR: Local REPO_ROOT path leaked into $(basename "$f")" >&2
    exit 1
  fi
done

SIGNED_MODE="unsigned-preview"
if [[ -n "${APPLE_DEVELOPER_ID_APP:-}" ]]; then
  echo "[build-release] Signing bundle inside-out with Developer ID Application..."
  codesign --force --options runtime --timestamp --sign "$APPLE_DEVELOPER_ID_APP" "$STAGE_MACOS/libCCOverlayUI.dylib"
  codesign --force --options runtime --timestamp --sign "$APPLE_DEVELOPER_ID_APP" "$STAGE_HELPERS/CCIconSearch"
  codesign --force --options runtime --timestamp --sign "$APPLE_DEVELOPER_ID_APP" "$STAGE_PLUGIN"
  SIGNED_MODE="developer-id"
else
  echo "[build-release] APPLE_DEVELOPER_ID_APP not set; applying inside-out ad-hoc signatures (preview build)."
  codesign --force --sign - "$STAGE_MACOS/libCCOverlayUI.dylib"
  codesign --force --sign - "$STAGE_HELPERS/CCIconSearch"
  codesign --force --sign - "$STAGE_PLUGIN"
fi

codesign --verify --deep --strict "$STAGE_PLUGIN"
codesign --verify --strict "$STAGE_MACOS/libCCOverlayUI.dylib"
codesign --verify --strict "$STAGE_HELPERS/CCIconSearch"

# Postinstall script registers add-ins for the console user without force-quitting Office apps.
cat > "$STAGE_SCRIPTS/postinstall" <<'POSTINSTALL'
#!/usr/bin/env bash
set -euo pipefail

CONSOLE_USER="$(stat -f '%Su' /dev/console 2>/dev/null || echo "${USER:-}")"
if [[ -z "$CONSOLE_USER" || "$CONSOLE_USER" == "root" ]]; then
  echo "[ConsultingCraft] No non-root console user detected; skipping per-user Office registration."
  exit 0
fi

USER_HOME="$(dscl . -read "/Users/$CONSOLE_USER" NFSHomeDirectory 2>/dev/null | awk '{print $2}')"
if [[ -z "$USER_HOME" || ! -d "$USER_HOME" ]]; then
  echo "[ConsultingCraft] Could not resolve home directory for $CONSOLE_USER." >&2
  exit 0
fi

PLUGIN_RES="/Library/Application Support/Microsoft/ConsultingCraft/ConsultingCraft.plugin/Contents/Resources"
PLUGIN_HELPERS="/Library/Application Support/Microsoft/ConsultingCraft/ConsultingCraft.plugin/Contents/Helpers"
PPAM_PATH="$PLUGIN_RES/ConsultingCraft.ppam"
XLAM_SRC="$PLUGIN_RES/ConsultingCraft.xlam"
SEARCH_SRC="$PLUGIN_HELPERS/CCIconSearch"

OFFICE_GROUP="$USER_HOME/Library/Group Containers/UBF8T346G9.Office"
REG_LINK="$OFFICE_GROUP/MicrosoftRegistrationDB.reg"
LOG_DIR="$OFFICE_GROUP/ConsultingCraft"
LOG_FILE="$LOG_DIR/boot.log"
EXCEL_STARTUP="$OFFICE_GROUP/User Content.localized/Startup.localized/Excel"
XLAM_DEST="$EXCEL_STARTUP/ConsultingCraft.xlam"
SEARCH_DIR="$USER_HOME/Library/Application Scripts/com.microsoft.Powerpoint"
SEARCH_DEST="$SEARCH_DIR/CCIconSearch"

# Install loopback-only Zotero helper into PowerPoint's Application Scripts folder.
mkdir -p "$SEARCH_DIR"
rm -f "$SEARCH_DEST"
cp -f "$SEARCH_SRC" "$SEARCH_DEST"
chown "$CONSOLE_USER":staff "$SEARCH_DIR" "$SEARCH_DEST"
chmod 755 "$SEARCH_DEST"

# Install Excel add-in into Excel's Startup folder if Office group container exists.
if [[ -d "$OFFICE_GROUP" ]]; then
  mkdir -p "$EXCEL_STARTUP" "$LOG_DIR"
  rm -f "$XLAM_DEST"
  cp -f "$XLAM_SRC" "$XLAM_DEST"
  touch "$LOG_FILE"
  chown -R "$CONSOLE_USER":staff "$EXCEL_STARTUP" "$LOG_DIR"

  if [[ -e "$REG_LINK" ]]; then
    REAL_DB="$(/usr/bin/python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$REG_LINK")"
    BACKUP_DB="${REAL_DB}.bak.cc.$(date +%Y%m%d-%H%M%S)"
    if command -v sqlite3 >/dev/null 2>&1; then
      sqlite3 "$REAL_DB" ".timeout 5000" ".backup '$BACKUP_DB'" || cp -p "$REAL_DB" "$BACKUP_DB"
    else
      cp -p "$REAL_DB" "$BACKUP_DB"
    fi
    chown "$CONSOLE_USER":staff "$BACKUP_DB" 2>/dev/null || true

    /usr/bin/python3 - "$REAL_DB" "$PPAM_PATH" <<'PY'
import sqlite3, sys

db_path, ppam_path = sys.argv[1], sys.argv[2]
write_time_blob = bytes([0] * 8)

conn = sqlite3.connect(db_path, timeout=5.0)
try:
    cur = conn.cursor()
    tables = {r[0] for r in cur.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    if "HKEY_CURRENT_USER" not in tables or "HKEY_CURRENT_USER_values" not in tables:
        sys.exit(0)

    conn.execute("BEGIN IMMEDIATE;")
    parent_id = -1
    for seg in ["Software", "Microsoft", "Office", "16.0", "PowerPoint", "AddIns", "ConsultingCraft"]:
        row = cur.execute(
            "SELECT node_id FROM HKEY_CURRENT_USER WHERE parent_id = ? AND name = ? COLLATE NOCASE",
            (parent_id, seg),
        ).fetchone()
        if row is not None:
            parent_id = row[0]
        else:
            cur.execute(
                "INSERT INTO HKEY_CURRENT_USER (parent_id, name, write_time) VALUES (?, ?, ?)",
                (parent_id, seg, write_time_blob),
            )
            parent_id = cur.lastrowid

    addin_node_id = parent_id
    for val_name, val_type, val_data in [("Path", 1, ppam_path), ("AutoLoad", 4, 1)]:
        existing = cur.execute(
            "SELECT 1 FROM HKEY_CURRENT_USER_values WHERE node_id = ? AND name = ? COLLATE NOCASE",
            (addin_node_id, val_name),
        ).fetchone()
        if existing:
            cur.execute(
                "UPDATE HKEY_CURRENT_USER_values SET type = ?, value = ? WHERE node_id = ? AND name = ? COLLATE NOCASE",
                (val_type, val_data, addin_node_id, val_name),
            )
        else:
            cur.execute(
                "INSERT INTO HKEY_CURRENT_USER_values (node_id, name, type, value) VALUES (?, ?, ?, ?)",
                (addin_node_id, val_name, val_type, val_data),
            )
    conn.commit()
    if cur.execute("PRAGMA integrity_check;").fetchone()[0] != "ok":
        raise RuntimeError("Office registry SQLite integrity check failed")
except Exception:
    conn.rollback()
    raise
finally:
    conn.close()
PY
  fi
fi
exit 0
POSTINSTALL
chmod 755 "$STAGE_SCRIPTS/postinstall"

COMPONENT_PKG="$WORK_DIR/ConsultingCraft-component.pkg"
RAW_PKG="$WORK_DIR/ConsultingCraft-${VERSION}-arm64-unsigned.pkg"
FINAL_PKG="$OUT_DIR/ConsultingCraft-${VERSION}-arm64.pkg"
FINAL_DMG="$OUT_DIR/ConsultingCraft-${VERSION}-arm64.dmg"
NOTICES_TGZ="$OUT_DIR/ConsultingCraft-${VERSION}-notices.tar.gz"

echo "[build-release] Building installer package (.pkg)..."
pkgbuild \
  --root "$STAGE_ROOT" \
  --scripts "$STAGE_SCRIPTS" \
  --identifier "com.consultingcraft.addin" \
  --version "$VERSION" \
  --install-location "/" \
  "$COMPONENT_PKG"

cat > "$WORK_DIR/distribution.xml" <<DIST
<?xml version="1.0" encoding="utf-8"?>
<installer-gui-script minSpecVersion="2">
  <title>ConsultingCraft ${VERSION}</title>
  <organization>com.consultingcraft</organization>
  <domains enable_localSystem="true"/>
  <options customize="never" require-scripts="false" hostArchitectures="arm64"/>
  <volume-check>
    <allowed-os-versions>
      <os-version min="15.0"/>
    </allowed-os-versions>
  </volume-check>
  <choices-outline>
    <line choice="default">
      <line choice="com.consultingcraft.addin"/>
    </line>
  </choices-outline>
  <choice id="default"/>
  <choice id="com.consultingcraft.addin" visible="false">
    <pkg-ref id="com.consultingcraft.addin"/>
  </choice>
  <pkg-ref id="com.consultingcraft.addin" version="${VERSION}" onConclusion="none">ConsultingCraft-component.pkg</pkg-ref>
</installer-gui-script>
DIST

productbuild \
  --distribution "$WORK_DIR/distribution.xml" \
  --package-path "$WORK_DIR" \
  "$RAW_PKG"

if [[ -n "${APPLE_DEVELOPER_ID_INSTALLER:-}" ]]; then
  echo "[build-release] Signing .pkg with Developer ID Installer..."
  productsign --timestamp --sign "$APPLE_DEVELOPER_ID_INSTALLER" "$RAW_PKG" "$FINAL_PKG"
  pkgutil --check-signature "$FINAL_PKG"
else
  cp -f "$RAW_PKG" "$FINAL_PKG"
fi

echo "[build-release] Building disk image (.dmg)..."
DMG_STAGE="$WORK_DIR/dmg"
mkdir -p "$DMG_STAGE"
cp -f "$FINAL_PKG" "$DMG_STAGE/Install ConsultingCraft ${VERSION}.pkg"
cp -f "$REPO_ROOT/LICENSE" "$DMG_STAGE/LICENSE.txt"
cp -f "$REPO_ROOT/LICENSE-EXCEPTIONS.md" "$DMG_STAGE/LICENSE-EXCEPTIONS.md"
cp -f "$REPO_ROOT/THIRD-PARTY-NOTICES.md" "$DMG_STAGE/THIRD-PARTY-NOTICES.md"
cp -f "$REPO_ROOT/SECURITY.md" "$DMG_STAGE/SECURITY.md"
cp -f "$REPO_ROOT/macos/installer/uninstall.sh" "$DMG_STAGE/Uninstall ConsultingCraft.command"
chmod 755 "$DMG_STAGE/Uninstall ConsultingCraft.command"

cat > "$DMG_STAGE/README-INSTALL.txt" <<README_TXT
ConsultingCraft ${VERSION} (macOS 15+ Apple Silicon)
=====================================================

Install:
  1. Save and quit Microsoft PowerPoint and Microsoft Excel if they are open.
  2. Double-click "Install ConsultingCraft ${VERSION}.pkg".
  3. Reopen PowerPoint (and Excel) to see the ConsultingCraft tab in the Ribbon.

Uninstall:
  Double-click "Uninstall ConsultingCraft.command" (or run
  /Library/Application Support/Microsoft/ConsultingCraft/uninstall.sh in Terminal).
  Your presentations and workbooks are never modified.

Privacy:
  No cloud, no telemetry, no analytics. Your slides never leave your Mac.
  See SECURITY.md for full details.
README_TXT

rm -f "$FINAL_DMG"
hdiutil create \
  -volname "ConsultingCraft ${VERSION}" \
  -srcfolder "$DMG_STAGE" \
  -ov \
  -format UDZO \
  "$FINAL_DMG" >/dev/null

if [[ -n "${APPLE_DEVELOPER_ID_APP:-}" ]]; then
  echo "[build-release] Signing .dmg with Developer ID Application..."
  codesign --force --timestamp --sign "$APPLE_DEVELOPER_ID_APP" "$FINAL_DMG"
  codesign --verify --strict "$FINAL_DMG"
fi

# Optional Apple notarization + stapling when credentials are provided.
notarize_artifact() {
  local target="$1"
  if [[ -n "${APPLE_NOTARY_KEYCHAIN_PROFILE:-}" ]]; then
    xcrun notarytool submit "$target" --keychain-profile "$APPLE_NOTARY_KEYCHAIN_PROFILE" --wait
  elif [[ -n "${APPLE_API_KEY_PATH:-}" && -n "${APPLE_API_KEY_ID:-}" && -n "${APPLE_API_ISSUER_ID:-}" ]]; then
    xcrun notarytool submit "$target" \
      --key "$APPLE_API_KEY_PATH" \
      --key-id "$APPLE_API_KEY_ID" \
      --issuer "$APPLE_API_ISSUER_ID" \
      --wait
  elif [[ -n "${APPLE_ID:-}" && -n "${APPLE_TEAM_ID:-}" && -n "${APPLE_APP_SPECIFIC_PASSWORD:-}" ]]; then
    xcrun notarytool submit "$target" \
      --apple-id "$APPLE_ID" \
      --team-id "$APPLE_TEAM_ID" \
      --password "$APPLE_APP_SPECIFIC_PASSWORD" \
      --wait
  else
    return 1
  fi
  xcrun stapler staple "$target"
  xcrun stapler validate "$target"
}

NOTARIZED="false"
if [[ "$SIGNED_MODE" == "developer-id" ]] && {
  [[ -n "${APPLE_NOTARY_KEYCHAIN_PROFILE:-}" ]] ||
  [[ -n "${APPLE_API_KEY_PATH:-}" && -n "${APPLE_API_KEY_ID:-}" && -n "${APPLE_API_ISSUER_ID:-}" ]] ||
  [[ -n "${APPLE_ID:-}" && -n "${APPLE_TEAM_ID:-}" && -n "${APPLE_APP_SPECIFIC_PASSWORD:-}" ]];
}; then
  echo "[build-release] Submitting .pkg and .dmg for Apple notarization..."
  notarize_artifact "$FINAL_PKG"
  notarize_artifact "$FINAL_DMG"
  NOTARIZED="true"
else
  echo "[build-release] Skipping Apple notarization (signing/notary credentials not configured)."
fi

echo "[build-release] Generating SBOM & notice bundle..."
NOTICE_STAGE="$WORK_DIR/notices"
mkdir -p "$NOTICE_STAGE"
cp -f "$REPO_ROOT/LICENSE" "$NOTICE_STAGE/LICENSE"
cp -f "$REPO_ROOT/LICENSE-EXCEPTIONS.md" "$NOTICE_STAGE/LICENSE-EXCEPTIONS.md"
cp -f "$REPO_ROOT/THIRD-PARTY-NOTICES.md" "$NOTICE_STAGE/THIRD-PARTY-NOTICES.md"
cp -f "$REPO_ROOT/SECURITY.md" "$NOTICE_STAGE/SECURITY.md"

/usr/bin/python3 - "$REPO_ROOT/Cargo.lock" "$VERSION" "$SIGNED_MODE" "$NOTARIZED" "$NOTICE_STAGE/sbom-v${VERSION}.cdx.json" <<'PY'
import json, re, sys
from pathlib import Path

lock_path, version, signed_mode, notarized, out_path = sys.argv[1:6]
text = Path(lock_path).read_text(encoding="utf-8")
pkgs = re.findall(r'\[\[package\]\]\nname = "([^"]+)"\nversion = "([^"]+)"(?:\nsource = "([^"]+)")?', text)

components = []
for name, ver, src in sorted(pkgs):
    if not src:
        continue
    components.append({
        "type": "library",
        "name": name,
        "version": ver,
        "purl": f"pkg:cargo/{name}@{ver}",
    })

components.extend([
    {
        "type": "data",
        "name": "natural-earth-vector",
        "version": "5.1.1",
        "licenses": [{"license": {"id": "CC0-1.0"}}],
    },
    {
        "type": "library",
        "name": "@fluentui/react-icons",
        "version": "2.0.348",
        "licenses": [{"license": {"id": "MIT"}}],
    },
])

bom = {
    "bomFormat": "CycloneDX",
    "specVersion": "1.5",
    "version": 1,
    "metadata": {
        "component": {
            "type": "application",
            "name": "ConsultingCraft",
            "version": version,
            "licenses": [{"license": {"id": "GPL-3.0-only"}}],
        },
        "properties": [
            {"name": "consultingcraft:arch", "value": "arm64"},
            {"name": "consultingcraft:signing", "value": signed_mode},
            {"name": "consultingcraft:notarized", "value": notarized},
        ],
    },
    "components": components,
}
Path(out_path).write_text(json.dumps(bom, indent=2) + "\n", encoding="utf-8")
PY

COPYFILE_DISABLE=1 tar -czf "$NOTICES_TGZ" -C "$NOTICE_STAGE" .

echo "[build-release] Writing SHA256SUMS.txt..."
(
  cd "$OUT_DIR"
  shasum -a 256 \
    "$(basename "$FINAL_PKG")" \
    "$(basename "$FINAL_DMG")" \
    "$(basename "$NOTICES_TGZ")" \
    > SHA256SUMS.txt
)

echo "[build-release] Done ($SIGNED_MODE, notarized=$NOTARIZED). Artifacts in $OUT_DIR:"
ls -lh "$OUT_DIR"
cat "$OUT_DIR/SHA256SUMS.txt"
