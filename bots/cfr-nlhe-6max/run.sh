#!/usr/bin/env bash
# Launch the CFR-NLHE-6max Protocol v1 adapter. stdout is protocol JSON Lines only.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
UPSTREAM="${CFR_UPSTREAM_DIR:-$HOME/poker-external/CFR-NLHE-6max}"
UPSTREAM="${UPSTREAM/#\~/$HOME}"
PY="${CFR_PYTHON:-$UPSTREAM/.venv/bin/python}"
if [[ ! -x "$PY" ]]; then
  echo "CFR-NLHE-6max adapter Python 3.11 venv not found at $PY. Run bots/cfr-nlhe-6max/scripts/fetch-upstream.sh." >&2
  exit 127
fi
export PYTHONPATH="$HERE/adapter:$UPSTREAM${PYTHONPATH:+:$PYTHONPATH}"
exec "$PY" -m cfr_adapter "$@"
