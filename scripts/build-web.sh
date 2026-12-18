#!/usr/bin/env bash
# Shared web (wasm32) build for any Ember game (ADR-058).
#
# Usage:
#     scripts/build-web.sh <crate> [options]
#
#   <crate>            the game's package name; its folder is games/<crate>
#                      and its wasm file <crate>.wasm (bin name = crate name)
#
# Options:
#   --crate-dir <dir>  the crate's folder       (default: games/<crate>)
#   --out <dir>        output folder            (default: <crate-dir>/dist/web)
#   --assets <dir>     copy <dir> to <out>/assets (repeatable: merged)
#   --exclude <name>   delete <out>/assets/<name> after copying (repeatable)
#   --copy <file>      copy one more file next to index.html (repeatable)
#   --no-opt           skip wasm-opt even if it is installed
#
# Output (<out>/):
#   index.html         games/<crate>/web/index.html
#   mq_js_bundle.js    the macroquad JS glue for the version in Cargo.lock
#   ember_storage.js   crates/ember-assets/web/ember_storage.js (localStorage plugin)
#   ember_platform.js  crates/ember-render/macroquad/web/ember_platform.js
#                      (fullscreen and the clipboard, ADR-093). A shell that
#                      does not load it gets the line added after
#                      ember_storage.js in the copy: pages from v0.3 keep working.
#   wasi_shim.js       crates/ember-script/web/wasi_shim.js, for a crate that
#                      runs Luau scripts (ADR-068): it is then built with the
#                      WASI SDK (crates/ember-script/web/wasi-env.sh;
#                      `make setup-wasi` installs it)
#   <crate>.wasm       release build, wasm-opt -Oz when available
#   assets/            only with --assets
#
# Each game's tools/build-web.sh is a thin wrapper around this script, so
# `make web GAME=<crate>` keeps working.

set -euo pipefail

usage() {
    sed -n '2,31p' "$0" | sed 's/^# \{0,1\}//'
    exit "${1:-0}"
}

WORKSPACE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET=wasm32-unknown-unknown

[ $# -ge 1 ] || usage 1
case "$1" in -h|--help) usage 0 ;; -*) echo "ERROR: the crate comes first"; usage 1 ;; esac
CRATE="$1"
shift

CRATE_DIR="$WORKSPACE_DIR/games/$CRATE"
OUT=""
ASSETS=()
EXCLUDES=()
COPIES=()
OPT=1

while [ $# -gt 0 ]; do
    case "$1" in
        --crate-dir) CRATE_DIR="$(cd "$2" && pwd)"; shift 2 ;;
        --out)     OUT="$2"; shift 2 ;;
        --assets)  ASSETS+=("$2"); shift 2 ;;
        --exclude) EXCLUDES+=("$2"); shift 2 ;;
        --copy)    COPIES+=("$2"); shift 2 ;;
        --no-opt)  OPT=0; shift ;;
        -h|--help) usage 0 ;;
        *) echo "ERROR: unknown option '$1'"; usage 1 ;;
    esac
done

[ -n "$OUT" ] || OUT="$CRATE_DIR/dist/web"
SHELL_HTML="$CRATE_DIR/web/index.html"
PLUGIN="$WORKSPACE_DIR/crates/ember-assets/web/ember_storage.js"
PLATFORM="$WORKSPACE_DIR/crates/ember-render/macroquad/web/ember_platform.js"
WASM_SRC="$WORKSPACE_DIR/target/$TARGET/release/$CRATE.wasm"

[ -f "$CRATE_DIR/Cargo.toml" ] || { echo "ERROR: no crate at $CRATE_DIR"; exit 1; }
[ -f "$SHELL_HTML" ] || { echo "ERROR: missing HTML shell $SHELL_HTML"; exit 1; }

# The storage plugin must load after mq_js_bundle.js (it calls
# miniquad_add_plugin) and before load("<crate>.wasm").
bundle_line="$(grep -n 'src="mq_js_bundle.js"' "$SHELL_HTML" | head -n 1 | cut -d: -f1 || true)"
plugin_line="$(grep -n 'src="ember_storage.js"' "$SHELL_HTML" | head -n 1 | cut -d: -f1 || true)"
if [ -z "$bundle_line" ] || [ -z "$plugin_line" ] || [ "$plugin_line" -le "$bundle_line" ]; then
    echo "ERROR: $SHELL_HTML must load mq_js_bundle.js, then ember_storage.js:"
    echo '    <script src="mq_js_bundle.js"></script>'
    echo '    <script src="ember_storage.js"></script>'
    exit 1
fi

# A crate that runs Luau (mlua in its wasm dependencies) builds Luau's C++
# with the WASI SDK, and its page needs the WASI shim after the bundle.
SCRIPTED=0
if (cd "$WORKSPACE_DIR" && cargo tree -p "$CRATE" --target "$TARGET" -e normal --prefix none 2>/dev/null) \
    | grep -q '^mlua '; then
    SCRIPTED=1
    shim_line="$(grep -n 'src="wasi_shim.js"' "$SHELL_HTML" | head -n 1 | cut -d: -f1 || true)"
    if [ -z "$shim_line" ] || [ "$shim_line" -le "$bundle_line" ]; then
        echo "ERROR: $CRATE runs Luau scripts: $SHELL_HTML must load wasi_shim.js"
        echo "  after mq_js_bundle.js:"
        echo '    <script src="wasi_shim.js"></script>'
        exit 1
    fi
    # shellcheck source=/dev/null
    if ! source "$WORKSPACE_DIR/crates/ember-script/web/wasi-env.sh"; then
        echo "  (make setup-wasi installs it)"
        exit 1
    fi
    echo "→ Luau scripts: building with the WASI SDK at $WASI_SDK_PATH"
fi

# ─── 1. The wasm32 target ───
if ! rustup target list --installed | grep -q "$TARGET"; then
    echo "→ Installing the $TARGET target…"
    rustup target add "$TARGET"
fi

# ─── 2. Release build ───
echo "→ Building ${CRATE} for ${TARGET}…"
(cd "$WORKSPACE_DIR" && cargo build --release --target "$TARGET" -p "$CRATE")
[ -f "$WASM_SRC" ] || { echo "ERROR: wasm binary not found at $WASM_SRC"; exit 1; }

# ─── 3. Fresh output folder ───
rm -rf "$OUT"
mkdir -p "$OUT"
cp "$WASM_SRC" "$OUT/$CRATE.wasm"

# ─── 4. mq_js_bundle.js for the EXACT locked macroquad version ───
#
# The JS glue must match the compiled macroquad. The version comes from
# Cargo.lock (never hardcoded), and the file from, in order:
#   1. the cargo registry (canonical source),
#   2. a version-keyed cache in target/web-cache/ (cannot go stale),
#   3. a CDN download of that exact version (then cached).
MQ_VERSION="$(awk '/^name = "macroquad"$/{getline; gsub(/[^0-9.]/,"",$3); print $3; exit}' \
    "$WORKSPACE_DIR/Cargo.lock")"
[ -n "$MQ_VERSION" ] || { echo "ERROR: could not read the macroquad version from Cargo.lock"; exit 1; }

CACHE_DIR="$WORKSPACE_DIR/target/web-cache"
CACHE="$CACHE_DIR/mq_js_bundle-${MQ_VERSION}.js"
REGISTRY_BUNDLE="$(find "${CARGO_HOME:-$HOME/.cargo}/registry/src" \
    -path "*macroquad-${MQ_VERSION}/js/mq_js_bundle.js" -type f 2>/dev/null | head -n 1 || true)"

if [ -n "$REGISTRY_BUNDLE" ] && [ -f "$REGISTRY_BUNDLE" ]; then
    echo "→ mq_js_bundle.js ← cargo registry (macroquad $MQ_VERSION)"
    cp "$REGISTRY_BUNDLE" "$OUT/mq_js_bundle.js"
elif [ -f "$CACHE" ]; then
    echo "→ mq_js_bundle.js ← cache (macroquad $MQ_VERSION)"
    cp "$CACHE" "$OUT/mq_js_bundle.js"
else
    echo "→ mq_js_bundle.js ← download (macroquad $MQ_VERSION)"
    mkdir -p "$CACHE_DIR"
    if curl -L --fail --silent --show-error -o "$CACHE" \
        "https://cdn.jsdelivr.net/gh/not-fl3/macroquad@${MQ_VERSION}/js/mq_js_bundle.js"; then
        cp "$CACHE" "$OUT/mq_js_bundle.js"
    else
        rm -f "$CACHE"
        echo "ERROR: could not fetch mq_js_bundle.js for macroquad $MQ_VERSION."
        echo "  Save js/mq_js_bundle.js from github.com/not-fl3/macroquad at tag"
        echo "  v$MQ_VERSION to $CACHE, then re-run."
        exit 1
    fi
fi
# The bundle's quad_net plugin (macroquad 0.4.16 at least) assigns an
# undeclared `register_plugin` in strict mode, so every page logged
# "ReferenceError: register_plugin is not defined". Declaring it in the
# copy fixes that; a bundle without the line is left as it is.
sed -i.orig 's/}register_plugin=function(e){e\.env\.ws_connect/}var register_plugin;register_plugin=function(e){e.env.ws_connect/' \
    "$OUT/mq_js_bundle.js" && rm -f "$OUT/mq_js_bundle.js.orig"

# ─── 5. HTML shell, plugins, extra files ───
cp "$SHELL_HTML" "$OUT/index.html"
cp "$PLUGIN" "$OUT/ember_storage.js"
cp "$PLATFORM" "$OUT/ember_platform.js"
if ! grep -q 'src="ember_platform.js"' "$OUT/index.html"; then
    # Every game imports it now (ADR-093): a v0.3 shell gets the line.
    awk '{ print } /src="ember_storage.js"/ && !done {
        match($0, /^[ \t]*/); print substr($0, 1, RLENGTH) "<script src=\"ember_platform.js\"></script>"; done = 1 }' \
        "$OUT/index.html" > "$OUT/index.html.tmp" && mv "$OUT/index.html.tmp" "$OUT/index.html"
    echo "→ index.html: added ember_platform.js after ember_storage.js"
fi
if [ "$SCRIPTED" = 1 ]; then
    cp "$WORKSPACE_DIR/crates/ember-script/web/wasi_shim.js" "$OUT/wasi_shim.js"
fi
for f in ${COPIES[@]+"${COPIES[@]}"}; do
    [ -f "$f" ] || { echo "ERROR: --copy $f: no such file"; exit 1; }
    cp "$f" "$OUT/"
done

# ─── 6. Assets (optional) ───
for dir in ${ASSETS[@]+"${ASSETS[@]}"}; do
    [ -d "$dir" ] || { echo "ERROR: --assets $dir: no such folder"; exit 1; }
    mkdir -p "$OUT/assets"
    cp -R "$dir/." "$OUT/assets/"
done
for name in ${EXCLUDES[@]+"${EXCLUDES[@]}"}; do
    rm -rf "${OUT:?}/assets/$name"
done

# ─── 7. wasm-opt (optional) ───
if [ "$OPT" = 1 ] && command -v wasm-opt >/dev/null 2>&1; then
    echo "→ Running wasm-opt -Oz…"
    wasm-opt -Oz "$OUT/$CRATE.wasm" -o "$OUT/$CRATE.wasm"
elif [ "$OPT" = 1 ]; then
    echo "ℹ️  wasm-opt not found, skipping (brew install binaryen)."
fi

# ─── 8. Report ───
echo ""
echo "✅ Web bundle ready: $OUT"
du -sh "$OUT"
ls -la "$OUT"
