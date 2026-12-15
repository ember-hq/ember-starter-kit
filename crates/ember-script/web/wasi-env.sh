# crates/ember-script/web/wasi-env.sh — source it before a web build of a
# crate that uses ember-script (ADR-068):
#
#     source crates/ember-script/web/wasi-env.sh
#     cargo build --release --target wasm32-unknown-unknown -p <crate>
#
# Luau is C++: on wasm32-unknown-unknown it is compiled and linked with the
# WASI SDK's C/C++ runtime (WASI Preview 1), with Wasm exceptions for Luau's
# error handling. The page needs web/wasi_shim.js. Adapted from mlua's
# tests/wasm/setup.sh (mlua 0.12, docs/wasm32.md).
#
# WASI_SDK_PATH defaults to the newest ~/.local/wasi-sdk-* folder. Install:
#   https://github.com/WebAssembly/wasi-sdk/releases (wasi-sdk-34 or newer)

if [ -z "${WASI_SDK_PATH:-}" ]; then
    WASI_SDK_PATH="$(ls -d "$HOME"/.local/wasi-sdk-* 2>/dev/null | sort -V | tail -n 1)"
fi
if [ ! -x "${WASI_SDK_PATH:-}/bin/clang" ]; then
    echo "ERROR: the WASI SDK is needed to build Luau for the web." >&2
    echo "  Unpack https://github.com/WebAssembly/wasi-sdk/releases into ~/.local," >&2
    echo "  or set WASI_SDK_PATH." >&2
    return 1 2>/dev/null || exit 1
fi
export WASI_SDK_PATH

_wasi_lib="$WASI_SDK_PATH/share/wasi-sysroot/lib/wasm32-wasip1"
export CC_wasm32_unknown_unknown="$WASI_SDK_PATH/bin/clang"
export CXX_wasm32_unknown_unknown="$WASI_SDK_PATH/bin/clang++"
export AR_wasm32_unknown_unknown="$WASI_SDK_PATH/bin/llvm-ar"
export CXXSTDLIB_wasm32_unknown_unknown="c++"
export CFLAGS_wasm32_unknown_unknown="--target=wasm32-wasip1"
# Luau's C++ uses the SDK's standard Wasm exception ABI.
export LUAU_CXXFLAGS="--target=wasm32-wasip1 -fexceptions -fwasm-exceptions -mllvm -wasm-use-legacy-eh=false"
# Link the SDK's C/C++ runtime statically, and export the static constructors
# so wasi_shim.js runs them once (wasm-ld would otherwise run them on every
# call into the module).
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="-Lnative=$_wasi_lib/eh -Lnative=$_wasi_lib \
-lstatic=c++abi -lstatic=unwind -lstatic=wasi-emulated-process-clocks -lstatic=c \
-Clink-arg=--export=__wasm_call_ctors"
unset _wasi_lib
