#!/usr/bin/env bash
# Build a native Debian/Ubuntu/Mint package (.deb) from the release binary.
#
#   ./scripts/build-deb.sh
#   sudo apt install ./dist/asr24live_<version>_<arch>.deb
#
# The package installs /usr/bin/asr24live plus the desktop entry, icons
# and AppStream metadata (system-wide). Settings, transcripts and
# downloaded models stay in the user's XDG directories — the package
# writes nothing at install time.
#
# Build requirements: cargo (Rust 1.85+), cmake, a C++ toolchain,
# pkg-config, libpulse-dev and the Ubuntu fonts the binary embeds
# (fonts-ubuntu). The dependency list is computed from the built binary,
# so packages built on an older distro also run on newer ones.
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO"

NAME="asr24live"
DIST="$REPO/dist"
TARGET_DIR="$REPO/target/deb"

fail() { echo "error: $*" >&2; exit 1; }

command -v cargo >/dev/null || fail "cargo not found — install Rust first (https://rustup.rs)"
command -v dpkg-deb >/dev/null || fail "dpkg-deb not found — this script builds Debian packages"
[ -d "$REPO/.iced-patch" ] || fail "$REPO/.iced-patch is missing — it is required to build"

VERSION="$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -1)"
[ -n "$VERSION" ] || fail "cannot read the workspace version from Cargo.toml"
ARCH="$(dpkg --print-architecture)"

STAGE="$TARGET_DIR/${NAME}_${VERSION}_${ARCH}"
DEB="$DIST/${NAME}_${VERSION}_${ARCH}.deb"

echo "==> release build ($NAME $VERSION, $ARCH)"
cargo build --release --locked
[ -x target/release/$NAME ] || fail "target/release/$NAME was not built"

echo "==> staging $STAGE"
rm -rf "$STAGE"
install -d "$STAGE/DEBIAN"

# ---------------------------------------------------------------- binary
install -Dm755 target/release/$NAME "$STAGE/usr/bin/$NAME"
if command -v strip >/dev/null 2>&1; then
    strip --strip-unneeded "$STAGE/usr/bin/$NAME"
fi

# ------------------------------------------------- desktop + app metadata
install -d "$STAGE/usr/share/applications"
sed "s|@ASR@|/usr/bin/$NAME|g" packaging/asr24live.desktop.in \
    > "$STAGE/usr/share/applications/$NAME.desktop"
chmod 644 "$STAGE/usr/share/applications/$NAME.desktop"
if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate "$STAGE/usr/share/applications/$NAME.desktop" \
        || fail "generated desktop file is invalid"
fi

install -Dm644 packaging/asr24live.metainfo.xml \
    "$STAGE/usr/share/metainfo/$NAME.metainfo.xml"
if command -v appstreamcli >/dev/null 2>&1; then
    if ! appstreamcli validate --no-net "$STAGE/usr/share/metainfo/$NAME.metainfo.xml" >/dev/null 2>&1; then
        echo "note: appstreamcli only flags the missing homepage URL (no public one yet)"
    fi
fi

# ----------------------------------------------------------------- icons
install -Dm644 assets/icon.svg "$STAGE/usr/share/icons/hicolor/scalable/apps/$NAME.svg"
for size in 16 32 64 128 256; do
    install -Dm644 "assets/icon-$size.png" \
        "$STAGE/usr/share/icons/hicolor/${size}x${size}/apps/$NAME.png"
done

install -Dm644 packaging/copyright "$STAGE/usr/share/doc/$NAME/copyright"

# ------------------------------------------------------------ dependencies
# dpkg-shlibdeps finds the ELF-linked libraries (libc, libstdc++, libpulse,
# …); iced/winit additionally dlopen their X11 / xkbcommon libraries at
# start-up, so those never show up in `ldd` and are listed by hand.
shlibs_depends() {
    local tmp out
    tmp="$(mktemp -d)"
    mkdir -p "$tmp/debian"
    printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$NAME" "$NAME" \
        > "$tmp/debian/control"
    if out="$(cd "$tmp" && dpkg-shlibdeps -O "$STAGE/usr/bin/$NAME" 2>/dev/null)"; then
        printf '%s' "${out#shlibs:Depends=}"
    else
        printf 'libc6, libgcc-s1, libpulse0, libstdc++6'
    fi
    rm -rf "$tmp"
}

SHLIBS="$(shlibs_depends)"
DEPS="$SHLIBS, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0"

INSTALLED_KB="$(du -sk --exclude=DEBIAN "$STAGE" | cut -f1)"

cat > "$STAGE/DEBIAN/control" <<EOF
Package: $NAME
Version: $VERSION
Section: sound
Priority: optional
Architecture: $ARCH
Maintainer: asr24live maintainers <asr24live@localhost>
Installed-Size: $INSTALLED_KB
Depends: $DEPS
Recommends: pipewire-pulse | pulseaudio
Description: push-to-talk speech to text with a global hotkey
 asr24live transcribes speech on-device: press the global hotkey, talk,
 and the transcript is typed into whatever input field has focus. The
 GUI, tray icon, hotkey service and the overlay HUD all run in one
 process; quitting from the tray exits everything.
 .
 Models are downloaded from the built-in library into
 ~/.local/share/asr24live/models; settings and transcripts stay in the
 user's XDG directories.
EOF
install -m755 packaging/deb-postinst "$STAGE/DEBIAN/postinst"

# ------------------------------------------------------------------ build
mkdir -p "$DIST"
echo "==> packing $DEB"
dpkg-deb --build --root-owner-group "$STAGE" "$DEB" >/dev/null
dpkg-deb --info "$DEB"
echo
echo "package ready: $DEB"
echo "install with:  sudo apt install ./${DEB#$REPO/}"
echo
echo "note: a leftover per-user install ($HOME/.local/bin/$NAME) shadows"
echo "      /usr/bin — remove it (the repo's ./uninstall.sh) if you have one."
