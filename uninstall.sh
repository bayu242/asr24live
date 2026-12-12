#!/usr/bin/env bash
# asr24live uninstaller. Use --purge to also remove settings, transcripts,
# downloaded models and the login autostart entry.
set -euo pipefail

DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN="$HOME/.local/bin/asr24live"
APPS="$DATA/applications/asr24live.desktop"
ICONS="$DATA/icons/hicolor"

echo "==> stopping asr24live"
# daemon, HUD and GUI are all the same binary now (Phase 10), so match
# by path — this also catches a running service thread's process.
pkill -f "$BIN" 2>/dev/null || true
sleep 1

echo "==> removing application files"
rm -f "$BIN"
rm -f "$APPS"
for s in scalable 256x256 128x128 64x64 32x32 16x16; do
    rm -f "$ICONS/$s/apps/asr24live.svg" "$ICONS/$s/apps/asr24live.png"
done
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$DATA/applications" 2>/dev/null || true
fi

if [ "${1:-}" = "--purge" ]; then
    echo "==> purging settings, data and downloaded models"
    rm -rf "${XDG_CONFIG_HOME:-$HOME/.config}/asr24live"
    rm -rf "${XDG_STATE_HOME:-$HOME/.local/state}/asr24live"
    rm -rf "$DATA/asr24live"   # XDG model library (~/.local/share/asr24live)
    rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/asr24live.desktop"
fi

echo "asr24live uninstalled$( [ "${1:-}" = "--purge" ] && echo " (purged)" )."
