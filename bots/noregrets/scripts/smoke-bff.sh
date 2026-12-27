#!/usr/bin/env bash
# Run a real called-down 6-max match through Admin BFF + ADMIN_BOT_REGISTRY.
# Default preset: 6-max, 50/100 blinds, 10,000 chips, one NoRegrets seat vs five calling-station seats.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
REPO="$(cd "$ROOT/../.." && pwd)"
BFF_PORT="${SMOKE_PORT:-18084}"
HANDS="${SMOKE_HANDS:-10}"
INITIAL_STACK="${SMOKE_INITIAL_STACK:-10000}"
SMALL_BLIND="${SMOKE_SMALL_BLIND:-50}"
BIG_BLIND="${SMOKE_BIG_BLIND:-100}"

cargo build --quiet --locked --manifest-path "$REPO/Cargo.toml" -p admin-bff -p calling-station -p aggressive-70

ASSETS_DIR="${NOREGRETS_ASSETS_DIR:-$HOME/poker-external/noregrets-assets}"
ASSETS_DIR="${ASSETS_DIR/#\~/$HOME}"
if [[ -n "${NOREGRETS_BLUEPRINT:-}" ]]; then
  BLUEPRINT="${NOREGRETS_BLUEPRINT/#\~/$HOME}"
elif [[ -f "$ASSETS_DIR/blueprint_200m.bin" ]]; then
  BLUEPRINT="$ASSETS_DIR/blueprint_200m.bin"
else
  BLUEPRINT="$ASSETS_DIR/blueprint_30m.bin"
fi
if [[ ! -f "$BLUEPRINT" ]]; then
  echo "ERROR: NoRegrets blueprint not found at $BLUEPRINT (run scripts/train-blueprint.sh or set NOREGRETS_BLUEPRINT)." >&2
  exit 1
fi

TMP_DB="$(mktemp /tmp/noregrets-smoke-XXXXXX.sqlite)"
TMP_LOG="$(mktemp /tmp/noregrets-smoke-bff-XXXXXX.log)"
rm -f "$TMP_DB"
BFF_PID=""
cleanup() {
  if [[ -n "$BFF_PID" ]]; then
    kill "$BFF_PID" 2>/dev/null || true
    wait "$BFF_PID" 2>/dev/null || true
  fi
  rm -f "$TMP_DB" "$TMP_DB-wal" "$TMP_DB-shm" "$TMP_LOG"
}
trap cleanup EXIT

REGISTRY="[{\"id\":\"noregrets-a\",\"name\":\"NoRegrets A\",\"player_id\":301,\"program\":\"$ROOT/run.sh\",\"args\":[]}"
for seat in 1 2 3 4 5; do
  REGISTRY+=",{\"id\":\"cs-$seat\",\"name\":\"Calling Station $seat\",\"player_id\":$((100 + seat)),\"program\":\"$REPO/target/debug/calling-station\",\"args\":[]}"
done
REGISTRY+="]"

ADMIN_DB="$TMP_DB" \
ADMIN_BIND="127.0.0.1:$BFF_PORT" \
ADMIN_BOT_REGISTRY="$REGISTRY" \
ADMIN_BOT_STARTUP_TIMEOUT_MS="${ADMIN_BOT_STARTUP_TIMEOUT_MS:-600000}" \
ADMIN_BOT_DECISION_TIMEOUT_MS="${ADMIN_BOT_DECISION_TIMEOUT_MS:-30000}" \
NOREGRETS_BLUEPRINT="$BLUEPRINT" \
NOREGRETS_ASSETS_DIR="$ASSETS_DIR" \
NOREGRETS_UPSTREAM_DIR="${NOREGRETS_UPSTREAM_DIR:-$HOME/poker-external/noregrets}" \
NOREGRETS_ADAPTER_DEBUG="${NOREGRETS_ADAPTER_DEBUG:-0}" \
  "$REPO/target/debug/admin-bff" >"$TMP_LOG" 2>&1 &
BFF_PID=$!

for _ in $(seq 1 100); do
  if grep -q "admin-bff listening" "$TMP_LOG" 2>/dev/null; then
    break
  fi
  if ! kill -0 "$BFF_PID" 2>/dev/null; then
    echo "ERROR: admin-bff exited during startup." >&2
    cat "$TMP_LOG" >&2
    exit 1
  fi
  sleep 0.1
done

SMOKE_WS_URL="ws://127.0.0.1:$BFF_PORT/ws" \
SMOKE_HANDS="$HANDS" \
SMOKE_BOT_IDS="noregrets-a,cs-1,cs-2,cs-3,cs-4,cs-5" \
SMOKE_INITIAL_STACK="$INITIAL_STACK" \
SMOKE_SMALL_BLIND="$SMALL_BLIND" \
SMOKE_BIG_BLIND="$BIG_BLIND" \
SMOKE_TIMEOUT_MS="${SMOKE_TIMEOUT_MS:-300000}" \
  node "$HERE/smoke-bff.mjs"
STATUS=$?
if [[ $STATUS -ne 0 ]]; then
  echo "--- BFF log ---" >&2
  tail -100 "$TMP_LOG" >&2
fi
if [[ "${SMOKE_SHOW_LOG:-0}" == "1" ]]; then
  cat "$TMP_LOG"
fi
exit $STATUS
