#!/usr/bin/env bash
# Launch the built G5 Protocol v1 adapter (stderr diagnostics only; stdout is protocol JSON Lines).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="$HERE/dist/G5.ProtocolAdapter"
if [[ ! -x "$BIN" ]]; then
  echo "G5 adapter is not built at $BIN. Run bots/g5/scripts/build.sh first." >&2
  exit 127
fi
exec "$BIN" "$@"
