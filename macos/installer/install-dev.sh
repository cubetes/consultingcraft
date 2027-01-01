#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

INSTALL_ROOT="$HOME/Library/Application Support/Microsoft/ConsultingCraft"
PLUGIN_DIR="$INSTALL_ROOT/ConsultingCraft.plugin"
MACOS_DIR="$PLUGIN_DIR/Contents/MacOS"
RES_DIR="$PLUGIN_DIR/Contents/Resources"
DYLIB_DEST="$MACOS_DIR/libcc_host.dylib"
OVERLAY_DEST="$MACOS_DIR/libCCOverlayUI.dylib"
PPAM_DEST="$RES_DIR/ConsultingCraft.ppam"

# The small program that searches for icons. PowerPoint may start what is in this folder, and cannot write it.
SEARCH_DEST="$HOME/Library/Application Scripts/com.microsoft.Powerpoint/CCIconSearch"
OFFICE_GROUP="$HOME/Library/Group Containers/UBF8T346G9.Office"
LOG_DIR="$OFFICE_GROUP/ConsultingCraft"
LOG_FILE="$LOG_DIR/boot.log"
REG_LINK="$OFFICE_GROUP/MicrosoftRegistrationDB.reg"
STALE_PPAM="$OFFICE_GROUP/User Content.localized/Add-Ins.localized/ConsultingCraft.ppam"
# Excel loads every add-in in its startup folder by itself, so the file there is the whole registration.
EXCEL_STARTUP="$OFFICE_GROUP/User Content.localized/Startup.localized/Excel"
XLAM_DEST="$EXCEL_STARTUP/ConsultingCraft.xlam"

echo "[install-dev] Building release artifacts (offline)..."
cd "$REPO_ROOT"
cargo build --release -p cc-mac-host --offline
cargo build --release -p ovba-packager --offline

echo "[install-dev] Building Swift OverlayUI (release)..."
(cd "$REPO_ROOT/macos/OverlayUI" && swift build -c release)

DYLIB_SRC="$REPO_ROOT/target/release/libcc_host.dylib"
OVERLAY_SRC="$REPO_ROOT/macos/OverlayUI/.build/release/libCCOverlayUI.dylib"
PACKAGER_BIN="$REPO_ROOT/target/release/ovba-packager"

echo "[install-dev] Verifying exported Mach-O symbols..."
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

if pgrep -x "Microsoft PowerPoint" >/dev/null 2>&1; then
  echo "[install-dev] Quitting running Microsoft PowerPoint..."
  osascript -e 'tell application "Microsoft PowerPoint" to quit' || true
  for _ in 1 2 3 4 5; do
    if ! pgrep -x "Microsoft PowerPoint" >/dev/null 2>&1; then
      break
    fi
    sleep 1
  done
  if pgrep -x "Microsoft PowerPoint" >/dev/null 2>&1; then
    echo "ERROR: Microsoft PowerPoint did not exit within 5 seconds; aborting before installing." >&2
    exit 1
  fi
fi

echo "[install-dev] Generating deterministic Ribbon PNG icons..."
node "$REPO_ROOT/scripts/generate-icons.mjs" --out-dir "$REPO_ROOT/artifacts/icons"

echo "[install-dev] Installing plugin bundle to $PLUGIN_DIR..."
mkdir -p "$MACOS_DIR" "$RES_DIR"

CARGO_VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$REPO_ROOT/Cargo.toml" | head -n 1)"

cat > "$PLUGIN_DIR/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>com.consultingcraft.addin</string>
  <key>CFBundleName</key>
  <string>ConsultingCraft</string>
  <key>CFBundlePackageType</key>
  <string>BNDL</string>
  <key>CFBundleExecutable</key>
  <string>libcc_host.dylib</string>
  <key>CFBundleShortVersionString</key>
  <string>${CARGO_VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${CARGO_VERSION}</string>
</dict>
</plist>
PLIST

# As new files: an app that runs keeps the old ones, and writing into them could make it crash.
rm -f "$OVERLAY_DEST" "$DYLIB_DEST"
cp -f "$OVERLAY_SRC" "$OVERLAY_DEST"
cp -f "$DYLIB_SRC" "$DYLIB_DEST"
xattr -dr com.apple.quarantine "$PLUGIN_DIR" 2>/dev/null || true
codesign --force --sign - "$OVERLAY_DEST"
codesign --force --sign - "$DYLIB_DEST"
codesign --verify --strict "$OVERLAY_DEST"
codesign --verify --strict "$DYLIB_DEST"
mkdir -p "$(dirname "$SEARCH_DEST")"
rm -f "$SEARCH_DEST"
cp -f "$REPO_ROOT/macos/OverlayUI/.build/release/CCIconSearch" "$SEARCH_DEST"
xattr -d com.apple.quarantine "$SEARCH_DEST" 2>/dev/null || true
codesign --force --sign - "$SEARCH_DEST"
codesign --verify --strict "$SEARCH_DEST"

echo "[install-dev] Packaging ConsultingCraft.ppam..."
"$PACKAGER_BIN" \
  --target ppt \
  --custom-ui "$REPO_ROOT/macos/ribbon/customUI14.xml" \
  --icons "$REPO_ROOT/artifacts/icons" \
  --vba "$REPO_ROOT/macos/ribbon/CCBootstrap.bas" \
  --dylib-path "$DYLIB_DEST" \
  --out "$PPAM_DEST"
xattr -d com.apple.quarantine "$PPAM_DEST" 2>/dev/null || true

echo "[install-dev] Installing ConsultingCraft.xlam into Excel's startup folder..."
mkdir -p "$EXCEL_STARTUP"
rm -f "$XLAM_DEST"
"$PACKAGER_BIN" \
  --target xl \
  --custom-ui "$REPO_ROOT/macos/ribbon/customUI14.excel.xml" \
  --icons "$REPO_ROOT/artifacts/icons" \
  --vba "$REPO_ROOT/macos/ribbon/CCExcel.bas" \
  --workbook "$REPO_ROOT/macos/ribbon/CCThisWorkbook.cls" \
  --dylib-path "$DYLIB_DEST" \
  --out "$XLAM_DEST"
xattr -d com.apple.quarantine "$XLAM_DEST" 2>/dev/null || true
# Never quit Excel from here: it may have work that is not saved.
if pgrep -x "Microsoft Excel" >/dev/null 2>&1; then
  echo "[install-dev] Excel is open. Quit it and open it again to use this version."
fi

if [[ -f "$STALE_PPAM" ]]; then
  echo "[install-dev] Removing stale pre-M0 add-in: $STALE_PPAM"
  rm -f "$STALE_PPAM"
fi

echo "[install-dev] Preparing sandbox-writable boot.log + symlink..."
mkdir -p "$LOG_DIR"
touch "$LOG_FILE"
ln -sfn "$LOG_FILE" "$INSTALL_ROOT/boot.log"

OPEN_OFFICE=()
for app in "Microsoft Excel" "Microsoft Word" "Microsoft Outlook" "Microsoft OneNote"; do
  if pgrep -x "$app" >/dev/null 2>&1; then
    OPEN_OFFICE+=("$app")
  fi
done
if [[ ${#OPEN_OFFICE[@]} -gt 0 ]]; then
  echo "[install-dev] WARNING: Office app(s) running (${OPEN_OFFICE[*]}) share MicrosoftRegistrationDB.reg; using 5s SQLite timeout." >&2
fi

if [[ ! -e "$REG_LINK" ]]; then
  echo "ERROR: Office SQLite registry not found at $REG_LINK" >&2
  exit 1
fi

REAL_DB="$(python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$REG_LINK")"
BACKUP_DB="${REAL_DB}.bak.$(date +%Y%m%d-%H%M%S)"
if command -v sqlite3 >/dev/null 2>&1 && sqlite3 "$REAL_DB" ".timeout 5000" ".backup '$BACKUP_DB'"; then
  :
else
  echo "[install-dev] WARNING: sqlite3 backup unavailable or failed; falling back to cp -p." >&2
  cp -p "$REAL_DB" "$BACKUP_DB"
fi
if [[ ! -s "$BACKUP_DB" ]]; then
  echo "ERROR: Registry backup failed or is empty: $BACKUP_DB" >&2
  exit 1
fi
echo "[install-dev] Backed up registry to $BACKUP_DB"

echo "[install-dev] Registering ConsultingCraft.ppam for PowerPoint autoload..."
python3 - "$REAL_DB" "$PPAM_DEST" <<'PY'
import sqlite3
import struct
import sys
import time

db_path, ppam_path = sys.argv[1], sys.argv[2]

# Windows FILETIME: 100ns intervals since 1601-01-01 UTC.
filetime = int((time.time() + 11644473600) * 10_000_000)
write_time_blob = struct.pack("<Q", filetime)

conn = sqlite3.connect(db_path, timeout=5.0)
try:
    cur = conn.cursor()
    cur.execute("PRAGMA busy_timeout = 5000;")

    # Verify schema exists before mutating.
    tables = {row[0] for row in cur.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    if "HKEY_CURRENT_USER" not in tables or "HKEY_CURRENT_USER_values" not in tables:
        raise RuntimeError(f"Unexpected registry schema tables: {sorted(tables)}")

    conn.execute("BEGIN IMMEDIATE;")
    segments = ["Software", "Microsoft", "Office", "16.0", "PowerPoint", "AddIns", "ConsultingCraft"]
    parent_id = -1
    for seg in segments:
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

    integrity = cur.execute("PRAGMA integrity_check;").fetchone()[0]
    print(f"[install-dev] SQLite integrity_check: {integrity}")
    if integrity != "ok":
        raise RuntimeError(f"SQLite integrity check failed: {integrity}")

    rows = cur.execute(
        "SELECT node_id, name, type, value FROM HKEY_CURRENT_USER_values WHERE node_id = ?",
        (addin_node_id,),
    ).fetchall()
    for row in rows:
        print(f"[install-dev] Registered value: {row}")
except Exception:
    conn.rollback()
    raise
finally:
    conn.close()
PY

echo "[install-dev] Done."
