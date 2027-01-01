#!/usr/bin/env bash
# Build a single-file AppImage of asr24live.
#
#   ./scripts/build-appimage.sh
#   ./dist/asr24live-<version>-x86_64.AppImage
#
# The package installs nothing: the AppImage mounts itself (FUSE2 — `libfuse2` on
# Ubuntu 23.04+/Mint 21.3+, or run with --appimage-extract-and-run) and
# starts the GUI. Settings, transcripts and models live in the user's
# XDG directories.
#
# Runtime libraries come from the host (X11, Wayland, xkbcommon,
# libpulse, glibc), so the image stays small and works on any
# Debian/Ubuntu/Mint desktop. Building
# needs cargo, cmake, a C++ toolchain, pkg-config, libpulse-dev and
# libwayland-dev (the Ubuntu fonts are vendored in assets/fonts/), plus
# appimagetool: the script downloads it once into target/ when it is
# not on PATH.
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO"

NAME="asr24live"
APP_ID="io.github.bayu242.asr24live"
APPDIR="$REPO/target/AppDir"
DIST="$REPO/dist"

fail() { echo "error: $*" >&2; exit 1; }

command -v cargo >/dev/null || fail "cargo not found — install Rust first (https://rustup.rs)"
[ -d "$REPO/.iced-patch" ] || fail "$REPO/.iced-patch is missing — it is required to build"

VERSION="$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -1)"
[ -n "$VERSION" ] || fail "cannot read the workspace version from Cargo.toml"
case "$(uname -m)" in
    x86_64 | aarch64) ARCH="$(uname -m)" ;;
    *) fail "unsupported architecture: $(uname -m) (the AppImage runtime ships x86_64/aarch64)" ;;
esac

# transcribe-cpp-sys defaults to GGML_NATIVE=ON on Linux, tuning ggml's
# CPU kernels to the build machine. The GitHub runner has AVX-512, so a
# native build SIGILLs on machines without it, while disabling every SIMD
# tier is unnecessarily slow. Pin the common desktop floor instead:
# SSE4.2/AVX/AVX2/FMA/F16C/BMI2 (Haswell 2013+ / Zen 2015+), no AVX-VNNI
# and no AVX-512. Explicit -D flags also override any stale CMake cache.
if [ -z "${TRANSCRIBE_CMAKE_ARGS:-}" ]; then
    export TRANSCRIBE_CMAKE_ARGS="\
-DGGML_NATIVE=OFF \
-DGGML_SSE42=ON \
-DGGML_AVX=ON \
-DGGML_AVX2=ON \
-DGGML_FMA=ON \
-DGGML_F16C=ON \
-DGGML_BMI2=ON \
-DGGML_AVX_VNNI=OFF \
-DGGML_AVX512=OFF \
-DGGML_AVX512_VBMI=OFF \
-DGGML_AVX512_VNNI=OFF \
-DGGML_AVX512_BF16=OFF"
fi

echo "==> release build ($NAME $VERSION, $ARCH)"
cargo build --release --locked
[ -x target/release/$NAME ] || fail "target/release/$NAME was not built"

echo "==> assembling AppDir"
rm -rf "$APPDIR"
install -Dm755 target/release/$NAME "$APPDIR/usr/bin/$NAME"
if command -v strip >/dev/null 2>&1; then
    strip --strip-unneeded "$APPDIR/usr/bin/$NAME"
fi

# Libraries the app (or winit's dlopen'd X11 backend) needs that are not
# installed on every system. libxkbcommon-x11.so.0 is loaded with dlopen,
# so it never shows up in ldd; without it the app panics on X11 startup.
# libxcb.so.1 itself must stay on the host (it is on the exclude list):
# libxcb-xkb only calls into the host's libxcb.
for LIB in libxkbcommon-x11.so.0 libxkbcommon.so.0 libxcb-xkb.so.1; do
    # (No early exit in awk — under `pipefail`, that would SIGPIPE ldconfig.)
    SRC="$(ldconfig -p | awk -v lib="$LIB" '$1 == lib && !found { print $NF; found = 1 }')"
    [ -n "$SRC" ] || fail "cannot find $LIB — install libxkbcommon-x11-0 and libxcb-xkb1"
    install -Dm755 "$(readlink -f "$SRC")" "$APPDIR/usr/lib/$LIB"
done

# Icon: top-level <name>.png + .DirIcon (appimagetool requires both).
install -Dm644 assets/icon-256.png "$APPDIR/$NAME.png"
ln -sf "$NAME.png" "$APPDIR/.DirIcon"
install -Dm644 assets/icon.svg "$APPDIR/$NAME.svg"

# Desktop entry (Exec = the bare name: the AppRun wrapper resolves it).
# The file must be named after the AppStream component id so that
# appstreamcli validate-tree can pair it with the metainfo file; the same
# file also goes into usr/share/applications where AppStream looks for it.
sed "s|@ASR@|$NAME|g" packaging/asr24live.desktop.in \
    > "$APPDIR/$APP_ID.desktop"
if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate "$APPDIR/$APP_ID.desktop" \
        || fail "generated desktop file is invalid"
fi
install -Dm644 "$APPDIR/$APP_ID.desktop" \
    "$APPDIR/usr/share/applications/$APP_ID.desktop"

install -Dm644 packaging/asr24live.metainfo.xml \
    "$APPDIR/usr/share/metainfo/$APP_ID.metainfo.xml"

# AppRun: set the same environment a normal install gets, then exec.
# usr/lib carries the bundled dlopen'd libraries (libxkbcommon-x11 etc.).
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
# AppImage entry point for asr24live.
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="$HERE/usr/bin:$PATH"
export LD_LIBRARY_PATH="$HERE/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$HERE/usr/bin/asr24live" "$@"
EOF
chmod +x "$APPDIR/AppRun"

echo "==> locating appimagetool"
TOOL="${APPIMAGETOOL:-}"
if [ -z "$TOOL" ]; then
    if command -v appimagetool >/dev/null 2>&1; then
        TOOL="$(command -v appimagetool)"
    else
        TOOL="$REPO/target/appimagetool-$ARCH.AppImage"
        if [ ! -x "$TOOL" ]; then
            echo "    downloading appimagetool ($ARCH) into target/"
            curl -fL --retry 3 -o "$TOOL" \
                "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$ARCH.AppImage" \
                || fail "cannot download appimagetool — install it or set APPIMAGETOOL=/path/to/appimagetool"
            chmod +x "$TOOL"
        fi
    fi
fi

mkdir -p "$DIST"
OUT="$DIST/${NAME}-${VERSION}-${ARCH}.AppImage"
echo "==> packing $OUT"
# --appimage-extract-and-run keeps this working without FUSE (CI, containers).
ARCH="$ARCH" "$TOOL" --appimage-extract-and-run --no-appstream "$APPDIR" "$OUT" \
    >/dev/null \
    || fail "appimagetool failed"

ls -lh "$OUT"
echo
echo "run it:        ./${OUT#$REPO/}"
echo "no install:    delete the file to uninstall (data stays in XDG dirs)"
echo "extract it:    ./${OUT#$REPO/} --appimage-extract"
