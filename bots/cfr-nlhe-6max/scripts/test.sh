#!/usr/bin/env bash
# Build the native decision service and run the CFR-NLHE-6max adapter test suite.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
UPSTREAM="${CFR_UPSTREAM_DIR:-$HOME/poker-external/CFR-NLHE-6max}"
UPSTREAM="${UPSTREAM/#\~/$HOME}"
PYTHON="${CFR_PYTHON:-$UPSTREAM/.venv/bin/python}"

"$HERE/build.sh"
PYTHONPATH="$ROOT/adapter:$UPSTREAM" "$PYTHON" -m unittest discover -s "$ROOT/tests" -p 'test_*.py' -v
