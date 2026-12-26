#!/usr/bin/env bash
# Run a real called-down match through Admin BFF + ADMIN_BOT_REGISTRY.
# Default preset is HU20 (2 players, 2000 chips, 50/100 blinds), CFR seat vs calling-station.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
REPO="$(cd "$ROOT/../.." && pwd)"
BFF_PORT="${SMOKE_PORT:-18083}"
MODEL="${CFR_MODEL:-hu20}"
HANDS="${SMOKE_HANDS:-5}"
OPPONENT="${SMOKE_OPPONENT:-calling-station}"
if [[ "$MODEL" == "hu100" ]]; then
  INITIAL_STACK="${SMOKE_INITIAL_STACK:-10000}"
  DEFAULT_STARTUP_TIMEOUT=1800000
else
  INITIAL_STACK="${SMOKE_INITIAL_STACK:-2000}"
  DEFAULT_STARTUP_TIMEOUT=180000
fi
SMALL_BLIND="${SMOKE_SMALL_BLIND:-50}"
BIG_BLIND="${SMOKE_BIG_BLIND:-100}"

cargo build --quiet --locked --manifest-path "$REPO/Cargo.toml" -p admin-bff -p calling-station -p aggressive-70
if [[ "$OPPONENT" == "aggressive-70" ]]; then
  OPPONENT_PROGRAM="$REPO/target/debug/aggressive-70"
  OPPONENT_ID="agg-1"
  OPPONENT_NAME="Aggressive 70 1"
  OPPONENT_PLAYER_ID=101
else
  OPPONENT_PROGRAM="$REPO/target/debug/calling-station"
  OPPONENT_ID="cs-1"
  OPPONENT_NAME="Calling Station 1"
  OPPONENT_PLAYER_ID=101
fi

TMP_DB="$(mktemp /tmp/cfr-smoke-XXXXXX.sqlite)"
TMP_LOG="$(mktemp /tmp/cfr-smoke-bff-XXXXXX.log)"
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

REGISTRY="[{\"id\":\"cfr-a\",\"name\":\"CFR NLHE 6max A\",\"player_id\":301,\"program\":\"$ROOT/run.sh\",\"args\":[]},{\"id\":\"$OPPONENT_ID\",\"name\":\"$OPPONENT_NAME\",\"player_id\":$OPPONENT_PLAYER_ID,\"program\":\"$OPPONENT_PROGRAM\",\"args\":[]}]"

ADMIN_DB="$TMP_DB" \
ADMIN_BIND="127.0.0.1:$BFF_PORT" \
ADMIN_BOT_REGISTRY="$REGISTRY" \
ADMIN_BOT_STARTUP_TIMEOUT_MS="${ADMIN_BOT_STARTUP_TIMEOUT_MS:-$DEFAULT_STARTUP_TIMEOUT}" \
ADMIN_BOT_DECISION_TIMEOUT_MS="${ADMIN_BOT_DECISION_TIMEOUT_MS:-30000}" \
CFR_MODEL="$MODEL" \
CFR_ASSETS_DIR="${CFR_ASSETS_DIR:-$HOME/poker-external/cfr-nlhe-6max-assets}" \
CFR_UPSTREAM_DIR="${CFR_UPSTREAM_DIR:-$HOME/poker-external/CFR-NLHE-6max}" \
CFR_ADAPTER_DEBUG=1 \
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
SMOKE_BOT_IDS="cfr-a,$OPPONENT_ID" \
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
