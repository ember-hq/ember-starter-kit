#!/usr/bin/env bash
# Builds games/moon-gate/dist/web/ through the shared scripts/build-web.sh
# (ADR-058): index.html, mq_js_bundle.js, ember_storage.js, moon-gate.wasm.
# Extra options are passed through (e.g. --no-opt, --out <dir>).
#
# No assets: levels, scenes and input are embedded (include_str!), and the
# art and sounds are made in code at start-up, so the page fetches nothing
# else. Progress saves to localStorage.
#
# Usage: ./tools/build-web.sh   (or `make web GAME=moon-gate`)

set -euo pipefail

WORKSPACE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
exec "$WORKSPACE_DIR/scripts/build-web.sh" moon-gate "$@"
