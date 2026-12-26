#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
UPSTREAM="${CFR_UPSTREAM_DIR:-$HOME/poker-external/CFR-NLHE-6max}"
UPSTREAM="${UPSTREAM/#\~/$HOME}"
PYTHON="${CFR_PYTHON:-$UPSTREAM/.venv/bin/python}"
PYTHONPATH="$ROOT/adapter:$UPSTREAM${PYTHONPATH:+:$PYTHONPATH}" exec "$PYTHON" "$HERE/benchmark_hands.py" "$@"
