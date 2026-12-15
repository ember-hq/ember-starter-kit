#!/usr/bin/env bash
# Install the WASI SDK that web builds of scripted games need (ADR-068):
# Luau's C++ is compiled with it (crates/ember-script/web/wasi-env.sh).
#
# Usage: scripts/setup-wasi.sh        (or: make setup-wasi)
#
# Unpacks wasi-sdk-$WASI_SDK_VERSION for this machine into ~/.local, where
# wasi-env.sh looks. Does nothing if that version is there already.

set -euo pipefail

VERSION="${WASI_SDK_VERSION:-34}"
case "$(uname -s)-$(uname -m)" in
    Darwin-arm64)              HOST=arm64-macos ;;
    Darwin-x86_64)             HOST=x86_64-macos ;;
    Linux-x86_64)              HOST=x86_64-linux ;;
    Linux-aarch64|Linux-arm64) HOST=arm64-linux ;;
    *) echo "ERROR: no WASI SDK build for $(uname -s) $(uname -m)"; exit 1 ;;
esac

NAME="wasi-sdk-${VERSION}.0-${HOST}"
DEST="$HOME/.local/$NAME"
if [ -x "$DEST/bin/clang" ]; then
    echo "✅ WASI SDK $VERSION already in $DEST"
    exit 0
fi

URL="https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-${VERSION}/${NAME}.tar.gz"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
echo "→ Downloading $URL"
curl -L --fail --silent --show-error -o "$TMP/sdk.tar.gz" "$URL"
mkdir -p "$HOME/.local"
tar -xzf "$TMP/sdk.tar.gz" -C "$HOME/.local"
[ -x "$DEST/bin/clang" ] || { echo "ERROR: $DEST/bin/clang missing after unpacking"; exit 1; }
echo "✅ WASI SDK $VERSION in $DEST"
