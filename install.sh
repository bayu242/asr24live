#!/usr/bin/env bash
# asr24live installer — user-level (~/.local), no sudo required.
# Builds the single Rust binary (cargo build --release) and installs it
# with the menu entry and the logo icons, so it behaves like any normal
# desktop application. There is no Python, no venv and no launcher
# wrapper: the binary itself opens the GUI when run bare.
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN="$HOME/.local/bin"
APPS="$DATA/applications"
ICONS="$DATA/icons/hicolor"

if ! command -v cargo >/dev/null 2>&1; then
    echo "error: cargo not found — install Rust first (https://rustup.rs)" >&2
    exit 1
fi
if [ ! -d "$REPO/.iced-patch" ]; then
    echo "error: $REPO/.iced-patch is missing — it is required to build" >&2
    echo "       (vendored iced_tiny_skia fix wired via [patch.crates-io];" >&2
    echo "       see the comment in Cargo.toml)" >&2
    exit 1
fi

echo "==> building the release binary (first build compiles transcribe.cpp's C++ tree)"
(cd "$REPO" && cargo build --release --locked)

EXE="$REPO/target/release/asr24live"
if [ ! -x "$EXE" ]; then
    echo "error: $EXE was not built" >&2
    exit 1
fi

# Stop a previous install (the old Python launcher understood `stop`
# too) so the daemon is not left running from the replaced file.
if [ -x "$BIN/asr24live" ]; then
    echo "==> stopping any running instance"
    pkill -f "$BIN/asr24live" 2>/dev/null || true
    sleep 1
fi

echo "==> installing the binary to $BIN/asr24live"
mkdir -p "$BIN" "$APPS"
install -m 755 "$EXE" "$BIN/asr24live"

echo "==> icons (logo B, assets/)"
mkdir -p "$ICONS/scalable/apps" \
         "$ICONS/256x256/apps" "$ICONS/128x128/apps" \
         "$ICONS/64x64/apps" "$ICONS/32x32/apps" "$ICONS/16x16/apps"
cp "$REPO/assets/icon.svg" "$ICONS/scalable/apps/asr24live.svg"
for s in 256 128 64 32 16; do
    cp "$REPO/assets/icon-$s.png" "$ICONS/${s}x${s}/apps/asr24live.png"
done

# Make the user hicolor a proper icon theme: index.theme (same file the
# system hicolor ships) + a refresh of the icon cache. GTK only re-reads
# an icon directory when these change — without them a running desktop
# can keep serving a stale "missing icon" (the gear) even though the
# files above are already in place.
if [ ! -f "$ICONS/index.theme" ] && [ -f /usr/share/icons/hicolor/index.theme ]; then
    cp /usr/share/icons/hicolor/index.theme "$ICONS/index.theme"
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f "$ICONS" >/dev/null 2>&1 \
        || echo "warning: could not refresh the icon cache (icon may appear after re-login)"
fi

echo "==> menu entry"
# Atomic write: a reader (the desktop's app cache) must never see a
# half-written .desktop — an empty/truncated read is what makes the
# menu fall back to the generic gear icon. The temp name is hidden
# (dot-prefixed, so GIO ignores it) and still ends in ".desktop" so
# desktop-file-validate accepts it.
TMPCFG="$APPS/.tmp-$$.desktop"
sed "s|@ASR@|$BIN/asr24live|g" \
    "$REPO/packaging/asr24live.desktop.in" > "$TMPCFG"
if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate "$TMPCFG" \
        || { rm -f "$TMPCFG"; echo "error: generated desktop file is invalid" >&2; exit 1; }
fi
mv -f "$TMPCFG" "$APPS/asr24live.desktop"
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APPS" 2>/dev/null || true
fi

echo
echo "asr24live installed."
echo "  app menu   : search for \"asr24live\" (logo included)"
echo "  launcher   : $BIN/asr24live        (bare = GUI; right-click tray to quit)"
echo
if ! echo "$PATH" | grep -q "$BIN"; then
    echo "note: $BIN is not in your PATH — add this to ~/.profile:"
    echo "  export PATH=\"\$HOME/.local/bin:\$PATH\""
fi
