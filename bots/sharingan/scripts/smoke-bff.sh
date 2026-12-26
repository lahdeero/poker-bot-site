#!/usr/bin/env bash
# Run a real 6-max smoke match through Admin BFF + ADMIN_BOT_REGISTRY:
# one Sharingan seat against five calling-station seats at the 50/100, 10,000-chip preset.
# Starts a loopback sharingan-serve with a per-run bearer token in the process environment.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SHARINGAN_ROOT="$(cd "$HERE/.." && pwd)"
REPO="$(cd "$SHARINGAN_ROOT/../.." && pwd)"
BFF_PORT="${SMOKE_PORT:-18081}"
SERVER_PORT="${SMOKE_SERVER_PORT:-18082}"
HANDS="${SMOKE_HANDS:-2}"

if [[ ! -x "$SHARINGAN_ROOT/dist/sharingan-bridge" || ! -x "$SHARINGAN_ROOT/dist/sharingan-serve" ]]; then
  echo "Building Sharingan server and bridge first..."
  "$HERE/build.sh"
fi

cargo build --quiet --locked --manifest-path "$REPO/Cargo.toml" -p admin-bff -p calling-station

TOKEN="$(od -An -N24 -tx1 /dev/urandom | tr -d ' \n')"
SERVER_LOG="$(mktemp /tmp/sharingan-smoke-server-XXXXXX.log)"
TMP_DB="$(mktemp /tmp/sharingan-smoke-XXXXXX.sqlite)"
TMP_LOG="$(mktemp /tmp/sharingan-smoke-bff-XXXXXX.log)"
rm -f "$TMP_DB"

SHARINGAN_API_TOKEN="$TOKEN" \
SHARINGAN_PORT="$SERVER_PORT" \
  "$SHARINGAN_ROOT/run-server.sh" >"$SERVER_LOG" 2>&1 &
SERVER_PID=$!
cleanup() {
  kill "$BFF_PID" 2>/dev/null || true
  wait "$BFF_PID" 2>/dev/null || true
  kill "$SERVER_PID" 2>/dev/null || true
  wait "$SERVER_PID" 2>/dev/null || true
  rm -f "$TMP_DB" "$TMP_DB-wal" "$TMP_DB-shm" "$SERVER_LOG" "$TMP_LOG"
}
BFF_PID=""
trap cleanup EXIT

READY=0
for _ in $(seq 1 600); do
  if curl -fsS "http://127.0.0.1:$SERVER_PORT/v1/health" >/dev/null 2>&1; then
    READY=1
    break
  fi
  if ! kill -0 "$SERVER_PID" 2>/dev/null; then
    break
  fi
  sleep 0.1
done
if [[ "$READY" != "1" ]]; then
  echo "ERROR: sharingan-serve did not become healthy." >&2
  cat "$SERVER_LOG" >&2
  exit 1
fi

REGISTRY="[{\"id\":\"sharingan-a\",\"name\":\"Sharingan A\",\"player_id\":301,\"program\":\"$SHARINGAN_ROOT/run.sh\",\"args\":[]}"
for seat in 1 2 3 4 5; do
  REGISTRY+=",{\"id\":\"cs-$seat\",\"name\":\"Calling Station $seat\",\"player_id\":$((100 + seat)),\"program\":\"$REPO/target/debug/calling-station\",\"args\":[]}"
done
REGISTRY+="]"

ADMIN_DB="$TMP_DB" \
ADMIN_BIND="127.0.0.1:$BFF_PORT" \
ADMIN_BOT_REGISTRY="$REGISTRY" \
ADMIN_BOT_STARTUP_TIMEOUT_MS="${ADMIN_BOT_STARTUP_TIMEOUT_MS:-30000}" \
ADMIN_BOT_DECISION_TIMEOUT_MS="${ADMIN_BOT_DECISION_TIMEOUT_MS:-10000}" \
SHARINGAN_API_URL="http://127.0.0.1:$SERVER_PORT" \
SHARINGAN_API_TOKEN="$TOKEN" \
  "$REPO/target/debug/admin-bff" >"$TMP_LOG" 2>&1 &
BFF_PID=$!

for _ in $(seq 1 50); do
  if grep -q "admin-bff listening" "$TMP_LOG" 2>/dev/null; then
    break
  fi
  sleep 0.1
done

SMOKE_WS_URL="ws://127.0.0.1:$BFF_PORT/ws" \
SMOKE_HANDS="$HANDS" \
SMOKE_BOT_IDS="sharingan-a,cs-1,cs-2,cs-3,cs-4,cs-5" \
  node "$HERE/smoke-bff.mjs"
STATUS=$?
if [[ $STATUS -ne 0 ]]; then
  echo "--- BFF log ---" >&2
  cat "$TMP_LOG" >&2
  echo "--- sharingan-serve log (tail) ---" >&2
  tail -40 "$SERVER_LOG" >&2
fi
exit $STATUS
