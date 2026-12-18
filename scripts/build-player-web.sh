#!/usr/bin/env bash
# Builds a project folder for the web with ember-player (ADR-067): the
# player's wasm and page (through scripts/build-web.sh), the project's
# files next to them, and project.files, the list the player fetches
# first (the web cannot list a folder).
#
# Usage:
#     scripts/build-player-web.sh <project-folder> [--out <dir>] [--no-opt]
#
#   --out <dir>   output folder (default: target/player-web/<folder name>)
#   --no-opt      skip wasm-opt
#
# Serve <dir> over HTTP (make player-serve, or any static server):
# opening index.html as a file cannot fetch the project.

set -euo pipefail

WORKSPACE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

usage() {
    sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//'
    exit "${1:-0}"
}

[ $# -ge 1 ] || usage 1
case "$1" in -h|--help) usage 0 ;; -*) echo "ERROR: the project folder comes first"; usage 1 ;; esac
PROJECT="$(cd "$1" && pwd)"
shift
[ -f "$PROJECT/game.eproject" ] || { echo "ERROR: no game.eproject in $PROJECT"; exit 1; }

OUT="$WORKSPACE_DIR/target/player-web/$(basename "$PROJECT")"
PASS=()
while [ $# -gt 0 ]; do
    case "$1" in
        --out)    OUT="$2"; shift 2 ;;
        --no-opt) PASS+=(--no-opt); shift ;;
        -h|--help) usage 0 ;;
        *) echo "ERROR: unknown option '$1'"; usage 1 ;;
    esac
done

# The player and its page.
"$WORKSPACE_DIR/scripts/build-web.sh" ember-player \
    --crate-dir "$WORKSPACE_DIR/crates/ember-player" --out "$OUT" ${PASS[@]+"${PASS[@]}"}

# The project's files, as the index lists them: what an export ships (no
# hidden files, no export/, dist/, tools/, nothing `leave_out` names).
# The index runs natively: `LUAU_CXXFLAGS` from `wasi-env.sh` targets
# the web and would break the native Luau build, so it is dropped here.
echo "→ Copying the project…"
(cd "$WORKSPACE_DIR" && env -u LUAU_CXXFLAGS cargo run -q -p ember-player -- --index "$PROJECT") \
    > "$OUT/project.files"
while IFS= read -r file; do
    mkdir -p "$OUT/$(dirname "$file")"
    cp "$PROJECT/$file" "$OUT/$file"
done < "$OUT/project.files"

echo ""
echo "✅ $(wc -l < "$OUT/project.files" | tr -d ' ') project files in $OUT"
