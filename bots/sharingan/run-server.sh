#!/usr/bin/env bash
# Launch the built sharingan-serve on loopback for the light B-local-2e10 blueprint.
#
# Blueprint-only (--no-search) is the default; set SHARINGAN_SERVER_SEARCH=1 to enable
# the upstream turn/river search defaults. Auth uses SHARINGAN_API_TOKEN via the
# process environment (never command-line arguments); SHARINGAN_ALLOW_NO_AUTH=1 permits
# an open loopback server for isolated local trials.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SHARINGAN_ROOT="$HERE"
ASSETS_DIR="${SHARINGAN_ASSETS_DIR:-$HOME/poker-external/sharingan-assets}"
ASSETS_DIR="${ASSETS_DIR/#\~/$HOME}"
BLUEPRINT="${SHARINGAN_BLUEPRINT:-$ASSETS_DIR/weights/B-local-2e10.plcp}"
BUCKETS="${SHARINGAN_BUCKETS:-$ASSETS_DIR/buckets-200}"
BIN="${SHARINGAN_SERVE_BIN:-$SHARINGAN_ROOT/dist/sharingan-serve}"
SIZING="${SHARINGAN_SIZING:-local}"
BIND="${SHARINGAN_BIND:-127.0.0.1:${SHARINGAN_PORT:-8080}}"

if [[ ! -x "$BIN" ]]; then
  echo "ERROR: sharingan-serve is not built at $BIN. Run bots/sharingan/scripts/build.sh first." >&2
  exit 127
fi
if [[ ! -f "$BLUEPRINT" ]]; then
  echo "ERROR: blueprint not found at $BLUEPRINT. Run bots/sharingan/scripts/fetch-weights.sh first." >&2
  exit 1
fi
if [[ ! -d "$BUCKETS" ]]; then
  echo "ERROR: bucket tables not found at $BUCKETS. Run bots/sharingan/scripts/fetch-weights.sh first." >&2
  exit 1
fi

args=(
  --blueprint "$BLUEPRINT"
  --buckets "$BUCKETS"
  --sizing "$SIZING"
  --bind "$BIND"
)
if [[ "${SHARINGAN_SERVER_SEARCH:-0}" != "1" ]]; then
  args+=(--no-search)
fi

if [[ -n "${SHARINGAN_API_TOKEN:-}" ]]; then
  export SHARINGAN_API_KEYS="adapter=$SHARINGAN_API_TOKEN"
elif [[ "${SHARINGAN_ALLOW_NO_AUTH:-0}" == "1" ]]; then
  args+=(--no-auth)
else
  echo "ERROR: set SHARINGAN_API_TOKEN (recommended) or SHARINGAN_ALLOW_NO_AUTH=1 for an isolated loopback server." >&2
  exit 1
fi
export SHARINGAN_MODEL_ID="${SHARINGAN_MODEL_ID:-B-local-2e10}"
exec "$BIN" "${args[@]}" "$@"
