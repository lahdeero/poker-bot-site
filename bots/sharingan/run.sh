#!/usr/bin/env bash
# Launch the built Sharingan Protocol v1 bridge.
# Configure SHARINGAN_API_URL (default http://127.0.0.1:8080) and SHARINGAN_API_TOKEN
# in the environment; never pass tokens as arguments. stdout is protocol JSON Lines only.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="${SHARINGAN_BRIDGE_BIN:-$HERE/dist/sharingan-bridge}"
if [[ ! -x "$BIN" ]]; then
  echo "Sharingan bridge is not built at $BIN. Run bots/sharingan/scripts/build.sh first." >&2
  exit 127
fi
exec "$BIN" "$@"
