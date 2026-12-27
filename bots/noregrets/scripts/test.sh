#!/usr/bin/env bash
# Build the patched NoRegrets binary and run the Protocol v1 serve-mode tests.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BOT_ROOT="$(cd "$HERE/.." && pwd)"
ASSETS_DIR="${NOREGRETS_ASSETS_DIR:-$HOME/poker-external/noregrets-assets}"
ASSETS_DIR="${ASSETS_DIR/#\~/$HOME}"

"$HERE/build.sh"

if [[ -z "${NOREGRETS_TEST_BLUEPRINT:-}" && -z "${NOREGRETS_BLUEPRINT:-}" ]]; then
  for candidate in "$ASSETS_DIR/blueprint_200m.bin" "$ASSETS_DIR/blueprint_30m.bin"; do
    if [[ -f "$candidate" ]]; then
      export NOREGRETS_TEST_BLUEPRINT="$candidate"
      break
    fi
  done
fi
BLUEPRINT="${NOREGRETS_TEST_BLUEPRINT:-${NOREGRETS_BLUEPRINT:-$ASSETS_DIR/blueprint_200m.bin}}"
BLUEPRINT="${BLUEPRINT/#\~/$HOME}"
if [[ ! -f "$BLUEPRINT" ]]; then
  echo "ERROR: no trained blueprint found at $BLUEPRINT." >&2
  echo "Run bots/noregrets/scripts/train-blueprint.sh first or set NOREGRETS_TEST_BLUEPRINT." >&2
  exit 1
fi

NOREGRETS_TEST_BIN="$BOT_ROOT/dist/pluribus" \
NOREGRETS_TEST_BLUEPRINT="$BLUEPRINT" \
NOREGRETS_ASSETS_DIR="$ASSETS_DIR" \
  python3 -m unittest discover -s "$BOT_ROOT/tests" -p 'test_*.py' -v
