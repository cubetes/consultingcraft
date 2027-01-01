#!/usr/bin/env bash
# Clean uninstaller for ConsultingCraft (both system-wide .pkg and local dev installs).
# Never deletes or modifies user presentations or workbooks.
set -euo pipefail

FORCE_CLOSE="false"
if [[ "${1:-}" == "--force-close" ]]; then
  FORCE_CLOSE="true"
elif [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
  echo "Usage: uninstall.sh [--force-close]"
  exit 0
fi

for app in "Microsoft PowerPoint" "Microsoft Excel"; do
  if pgrep -x "$app" >/dev/null 2>&1; then
    if [[ "$FORCE_CLOSE" == "true" ]]; then
      echo "[uninstall] Asking $app to quit..."
      osascript -e "tell application \"$app\" to quit" || true
      sleep 2
    else
      echo "ERROR: $app is currently running. Save your work, quit $app, and run uninstall.sh again." >&2
      exit 1
    fi
  fi
done

OFFICE_GROUP="$HOME/Library/Group Containers/UBF8T346G9.Office"
REG_LINK="$OFFICE_GROUP/MicrosoftRegistrationDB.reg"
LOG_DIR="$OFFICE_GROUP/ConsultingCraft"
EXCEL_XLAM="$OFFICE_GROUP/User Content.localized/Startup.localized/Excel/ConsultingCraft.xlam"
STALE_PPAM="$OFFICE_GROUP/User Content.localized/Add-Ins.localized/ConsultingCraft.ppam"
SEARCH_HELPER="$HOME/Library/Application Scripts/com.microsoft.Powerpoint/CCIconSearch"
USER_INSTALL="$HOME/Library/Application Support/Microsoft/ConsultingCraft"
SYSTEM_INSTALL="/Library/Application Support/Microsoft/ConsultingCraft"

echo "[uninstall] Removing per-user add-in files..."
rm -rf "$USER_INSTALL" "$LOG_DIR"
rm -f "$EXCEL_XLAM" "$STALE_PPAM" "$SEARCH_HELPER"

if [[ -d "$SYSTEM_INSTALL" ]]; then
  echo "[uninstall] Removing system-wide bundle ($SYSTEM_INSTALL)..."
  if [[ -w "$(dirname "$SYSTEM_INSTALL")" ]]; then
    rm -rf "$SYSTEM_INSTALL"
  else
    echo "[uninstall] Administrator permission is needed to remove $SYSTEM_INSTALL."
    sudo rm -rf "$SYSTEM_INSTALL"
  fi
fi

if [[ -e "$REG_LINK" ]]; then
  REAL_DB="$(/usr/bin/python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$REG_LINK")"
  BACKUP_DB="${REAL_DB}.bak.uninstall.$(date +%Y%m%d-%H%M%S)"
  if command -v sqlite3 >/dev/null 2>&1; then
    sqlite3 "$REAL_DB" ".timeout 5000" ".backup '$BACKUP_DB'" || cp -p "$REAL_DB" "$BACKUP_DB"
  else
    cp -p "$REAL_DB" "$BACKUP_DB"
  fi
  echo "[uninstall] Backed up Office registry to $BACKUP_DB"

  /usr/bin/python3 - "$REAL_DB" <<'PY'
import sqlite3, sys

db_path = sys.argv[1]
conn = sqlite3.connect(db_path, timeout=5.0)
try:
    cur = conn.cursor()
    tables = {r[0] for r in cur.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    if "HKEY_CURRENT_USER" not in tables or "HKEY_CURRENT_USER_values" not in tables:
        sys.exit(0)

    conn.execute("BEGIN IMMEDIATE;")
    parent_id = -1
    found = True
    for seg in ["Software", "Microsoft", "Office", "16.0", "PowerPoint", "AddIns", "ConsultingCraft"]:
        row = cur.execute(
            "SELECT node_id FROM HKEY_CURRENT_USER WHERE parent_id = ? AND name = ? COLLATE NOCASE",
            (parent_id, seg),
        ).fetchone()
        if row is None:
            found = False
            break
        parent_id = row[0]

    if found:
        cur.execute("DELETE FROM HKEY_CURRENT_USER_values WHERE node_id = ?", (parent_id,))
        cur.execute("DELETE FROM HKEY_CURRENT_USER WHERE node_id = ?", (parent_id,))
        print("[uninstall] Removed ConsultingCraft PowerPoint autoload entry.")
    else:
        print("[uninstall] No PowerPoint autoload entry found (already clean).")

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

# Forget installer receipt if installed via .pkg.
if pkgutil --pkg-info com.consultingcraft.addin >/dev/null 2>&1; then
  sudo pkgutil --forget com.consultingcraft.addin >/dev/null 2>&1 || true
fi

echo "[uninstall] ConsultingCraft has been removed. Your slides and workbooks were not touched."
