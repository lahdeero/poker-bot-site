#!/usr/bin/env bash
# Build and run the Sharingan bridge conformance tests.
#
#   scripts/test.sh          # mock-server tests + real sharingan-serve conformance (requires weights)
#   scripts/test.sh --mock   # mock-server tests only (no weights required)
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SHARINGAN_ROOT="$(cd "$HERE/.." && pwd)"
REPO="$(cd "$SHARINGAN_ROOT/../.." && pwd)"
MODE="${1:-all}"

"$HERE/build.sh"
cargo test --locked --manifest-path "$REPO/Cargo.toml" -p sharingan-bridge

if [[ "$MODE" == "--mock" ]]; then
  exit 0
fi

ASSETS_DIR="${SHARINGAN_ASSETS_DIR:-$HOME/poker-external/sharingan-assets}"
ASSETS_DIR="${ASSETS_DIR/#\~/$HOME}"
BLUEPRINT="${SHARINGAN_BLUEPRINT:-$ASSETS_DIR/weights/B-local-2e10.plcp}"
BUCKETS="${SHARINGAN_BUCKETS:-$ASSETS_DIR/buckets-200}"
if [[ ! -f "$BLUEPRINT" || ! -d "$BUCKETS" ]]; then
  echo "ERROR: real-server conformance needs $BLUEPRINT and $BUCKETS (run scripts/fetch-upstream.sh or use --mock)." >&2
  exit 1
fi

PORT="${SHARINGAN_TEST_PORT:-18090}"
TOKEN="$(od -An -N24 -tx1 /dev/urandom | tr -d ' \n')"
LOG="$(mktemp /tmp/sharingan-test-server-XXXXXX.log)"
SHARINGAN_API_TOKEN="$TOKEN" SHARINGAN_PORT="$PORT" "$SHARINGAN_ROOT/run-server.sh" >"$LOG" 2>&1 &
SERVER_PID=$!
cleanup() {
  kill "$SERVER_PID" 2>/dev/null || true
  wait "$SERVER_PID" 2>/dev/null || true
  rm -f "$LOG"
}
trap cleanup EXIT

READY=0
for _ in $(seq 1 600); do
  if curl -fsS "http://127.0.0.1:$PORT/v1/health" >/dev/null 2>&1; then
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
  cat "$LOG" >&2
  exit 1
fi

SHARINGAN_TEST_URL="http://127.0.0.1:$PORT" \
SHARINGAN_TEST_TOKEN="$TOKEN" \
  cargo test --locked --manifest-path "$REPO/Cargo.toml" -p sharingan-bridge --test conformance \
  real_sharingan_server_conformance -- --nocapture
