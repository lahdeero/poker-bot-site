#!/usr/bin/env bash
# Launch the built NoRegrets Protocol v1 decision server.
# stdout is protocol JSON Lines only; diagnostics go to stderr.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BOT_ROOT="$HERE"
BIN="${NOREGRETS_BIN:-$BOT_ROOT/dist/pluribus}"
ASSETS_DIR="${NOREGRETS_ASSETS_DIR:-$HOME/poker-external/noregrets-assets}"
ASSETS_DIR="${ASSETS_DIR/#\~/$HOME}"
if [[ -n "${NOREGRETS_BLUEPRINT:-}" ]]; then
  BLUEPRINT="${NOREGRETS_BLUEPRINT/#\~/$HOME}"
elif [[ -f "$ASSETS_DIR/blueprint_200m.bin" ]]; then
  BLUEPRINT="$ASSETS_DIR/blueprint_200m.bin"
else
  BLUEPRINT="$ASSETS_DIR/blueprint_30m.bin"
fi
SEED="${NOREGRETS_SEED:-42}"

if [[ ! -x "$BIN" ]]; then
  echo "noregrets-adapter: binary is not built at $BIN. Run bots/noregrets/scripts/build.sh first." >&2
  exit 127
fi
if [[ ! -f "$BLUEPRINT" ]]; then
  echo "noregrets-adapter: blueprint not found at $BLUEPRINT. Run bots/noregrets/scripts/train-blueprint.sh or set NOREGRETS_BLUEPRINT." >&2
  exit 127
fi

ARGS=(serve --blueprint "$BLUEPRINT" --seed "$SEED")
if [[ "${NOREGRETS_SERVE_SEARCH:-0}" != "1" ]]; then
  ARGS+=(--no-search)
else
  ARGS+=(--search-ms "${NOREGRETS_SEARCH_MS:-2000}")
  if [[ "${NOREGRETS_SAFE_RESOLVE:-0}" == "1" ]]; then
    ARGS+=(--safe-resolve)
  fi
  if [[ "${NOREGRETS_ADAPTIVE_SEARCH:-0}" == "1" ]]; then
    ARGS+=(--adaptive-search)
  fi
  if [[ -n "${NOREGRETS_QRE_LAMBDA:-}" ]]; then
    ARGS+=(--qre-lambda "$NOREGRETS_QRE_LAMBDA")
  fi
fi
if [[ -n "${NOREGRETS_VALUE_NET:-}" ]]; then
  ARGS+=(--value-net "${NOREGRETS_VALUE_NET/#\~/$HOME}")
fi
if [[ "${NOREGRETS_ADAPTER_SAMPLE:-0}" == "1" ]]; then
  ARGS+=(--sample)
fi

exec "$BIN" "${ARGS[@]}" "$@"
