#!/usr/bin/env bash
# Build the pinned native nplayer_serve decision service and check the Python adapter imports.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
UPSTREAM="${CFR_UPSTREAM_DIR:-$HOME/poker-external/CFR-NLHE-6max}"
UPSTREAM="${UPSTREAM/#\~/$HOME}"
PYTHON="${CFR_PYTHON:-$UPSTREAM/.venv/bin/python}"

if [[ ! -d "$UPSTREAM" ]]; then
  echo "Upstream checkout missing; fetching pinned source..."
  "$HERE/fetch-upstream.sh"
fi
if [[ ! -x "$PYTHON" ]]; then
  echo "ERROR: Python 3.11 venv missing at $PYTHON" >&2
  exit 1
fi

cargo build --release --locked --manifest-path "$UPSTREAM/native/hu20-trainer/Cargo.toml" --example nplayer_serve
BINARY="$UPSTREAM/native/hu20-trainer/target/release/examples/nplayer_serve"
if [[ ! -x "$BINARY" ]]; then
  echo "ERROR: nplayer_serve was not built at $BINARY" >&2
  exit 1
fi
PYTHONPATH="$ROOT/adapter:$UPSTREAM" "$PYTHON" - <<'PY'
from cfr_adapter import backends, engine, main, protocol
print("adapter imports ready")
PY
sha256sum "$BINARY"
