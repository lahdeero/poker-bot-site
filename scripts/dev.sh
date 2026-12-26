#!/usr/bin/env bash
set -euo pipefail

repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_dir"

cargo build -p calling-station -p aggressive-70
if [[ ! -d "$repo_dir/admin-ui/node_modules" ]]; then
  npm ci --prefix "$repo_dir/admin-ui"
fi

export ADMIN_DB="$repo_dir/poker.sqlite"
export ADMIN_BOT_REGISTRY="[{\"id\":\"calling-station-a\",\"name\":\"Calling Station A\",\"player_id\":101,\"program\":\"$repo_dir/target/debug/calling-station\",\"args\":[]},{\"id\":\"calling-station-b\",\"name\":\"Calling Station B\",\"player_id\":102,\"program\":\"$repo_dir/target/debug/calling-station\",\"args\":[]},{\"id\":\"aggressive-70-a\",\"name\":\"Aggressive 70 A\",\"player_id\":201,\"program\":\"$repo_dir/target/debug/aggressive-70\",\"args\":[]},{\"id\":\"aggressive-70-b\",\"name\":\"Aggressive 70 B\",\"player_id\":202,\"program\":\"$repo_dir/target/debug/aggressive-70\",\"args\":[]}]"

cargo run -p admin-bff &
bff_pid=$!
(cd "$repo_dir/admin-ui" && ./node_modules/.bin/vite --host 127.0.0.1) &
web_pid=$!

cleanup() {
  kill "$bff_pid" "$web_pid" 2>/dev/null || true
  wait "$bff_pid" 2>/dev/null || true
  wait "$web_pid" 2>/dev/null || true
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

printf 'Poker Admin UI: http://127.0.0.1:5173\nAdmin BFF WebSocket: ws://127.0.0.1:8080/ws\n'
wait -n "$bff_pid" "$web_pid"
