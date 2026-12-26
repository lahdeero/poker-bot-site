#!/usr/bin/env bash
# Run a real 6-max smoke match through Admin BFF + ADMIN_BOT_REGISTRY:
# one G5 seat against five calling-station seats at the 50/100, 20,000-chip preset.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
G5_ROOT="$(cd "$HERE/.." && pwd)"
REPO="$(cd "$G5_ROOT/../.." && pwd)"
PORT="${SMOKE_PORT:-18081}"
HANDS="${SMOKE_HANDS:-2}"

if [[ ! -x "$G5_ROOT/dist/G5.ProtocolAdapter" ]]; then
  echo "Building G5 adapter first..."
  "$HERE/build.sh"
fi

cargo build --quiet -p admin-bff -p calling-station

TMP_DB="$(mktemp /tmp/g5-smoke-XXXXXX.sqlite)"
TMP_LOG="$(mktemp /tmp/g5-smoke-bff-XXXXXX.log)"
rm -f "$TMP_DB"

REGISTRY="[{\"id\":\"g5-a\",\"name\":\"G5 A\",\"player_id\":301,\"program\":\"$G5_ROOT/run.sh\",\"args\":[]}"
for seat in 1 2 3 4 5; do
  REGISTRY+=",{\"id\":\"cs-$seat\",\"name\":\"Calling Station $seat\",\"player_id\":$((100 + seat)),\"program\":\"$REPO/target/debug/calling-station\",\"args\":[]}"
done
REGISTRY+="]"

ADMIN_DB="$TMP_DB" \
ADMIN_BIND="127.0.0.1:$PORT" \
ADMIN_BOT_PREVIOUS_HANDS="${ADMIN_BOT_PREVIOUS_HANDS:-10}" \
ADMIN_BOT_REGISTRY="$REGISTRY" \
  "$REPO/target/debug/admin-bff" >"$TMP_LOG" 2>&1 &
BFF_PID=$!
cleanup() {
  kill "$BFF_PID" 2>/dev/null || true
  wait "$BFF_PID" 2>/dev/null || true
  rm -f "$TMP_DB" "$TMP_DB-wal" "$TMP_DB-shm"
}
trap cleanup EXIT

# Wait until the BFF is accepting WebSocket connections.
for _ in $(seq 1 50); do
  if grep -q "admin-bff listening" "$TMP_LOG" 2>/dev/null; then
    break
  fi
  sleep 0.1
done

SMOKE_WS_URL="ws://127.0.0.1:$PORT/ws" \
SMOKE_HANDS="$HANDS" \
SMOKE_BOT_IDS="g5-a,cs-1,cs-2,cs-3,cs-4,cs-5" \
  node "$HERE/smoke-bff.mjs"
STATUS=$?
if [[ $STATUS -ne 0 ]]; then
  echo "--- BFF log ---" >&2
  cat "$TMP_LOG" >&2
fi
rm -f "$TMP_LOG"
exit $STATUS
