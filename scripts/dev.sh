#!/usr/bin/env bash
set -euo pipefail

repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_dir"

cargo build -p calling-station -p aggressive-70 -p pbs-1 -p admin-bff
if [[ ! -d "$repo_dir/admin-ui/node_modules" ]]; then
  npm ci --prefix "$repo_dir/admin-ui"
fi

export ADMIN_DB="${ADMIN_DB:-$repo_dir/poker.sqlite}"
export ADMIN_BIND="${ADMIN_BIND:-127.0.0.1:8080}"
export ADMIN_BOT_STARTUP_TIMEOUT_MS="${ADMIN_BOT_STARTUP_TIMEOUT_MS:-180000}"
export ADMIN_BOT_DECISION_TIMEOUT_MS="${ADMIN_BOT_DECISION_TIMEOUT_MS:-30000}"
export ADMIN_BOT_PREVIOUS_HANDS="${ADMIN_BOT_PREVIOUS_HANDS:-10}"

bff_host="${ADMIN_BIND%:*}"
bff_port="${ADMIN_BIND##*:}"
ui_host="127.0.0.1"
ui_port="${ADMIN_UI_PORT:-5173}"
ws_host="$bff_host"
if [[ "$ws_host" == "0.0.0.0" || "$ws_host" == "::" ]]; then
  ws_host="127.0.0.1"
fi
export VITE_ADMIN_WS="${VITE_ADMIN_WS:-ws://$ws_host:$bff_port/ws}"

port_open() {
  (exec 9<>"/dev/tcp/$1/$2") 2>/dev/null
}

wait_for_port() {
  local name="$1" host="$2" port="$3" pid="$4" deadline=$((SECONDS + 30))
  while (( SECONDS < deadline )); do
    if ! kill -0 "$pid" 2>/dev/null; then
      printf '%s exited before becoming ready.\n' "$name" >&2
      return 1
    fi
    if port_open "$host" "$port"; then
      return 0
    fi
    sleep 0.2
  done
  printf '%s did not become ready on %s:%s within 30 seconds.\n' "$name" "$host" "$port" >&2
  return 1
}

if port_open "$bff_host" "$bff_port"; then
  printf 'Admin BFF port %s is already in use. Stop the process using it or set ADMIN_BIND.\n' "$bff_port" >&2
  exit 1
fi
if port_open "$ui_host" "$ui_port"; then
  printf 'Admin UI port %s is already in use. Stop the process using it or set ADMIN_UI_PORT.\n' "$ui_port" >&2
  exit 1
fi

bff_pid=""
web_pid=""
sharingan_pid=""
sharingan_log=""
cleanup() {
  local pid
  for pid in "$bff_pid" "$web_pid" "$sharingan_pid"; do
    if [[ -n "$pid" ]]; then
      kill "$pid" 2>/dev/null || true
    fi
  done
  for pid in "$bff_pid" "$web_pid" "$sharingan_pid"; do
    if [[ -n "$pid" ]]; then
      wait "$pid" 2>/dev/null || true
    fi
  done
  if [[ -n "$sharingan_log" ]]; then
    rm -f "$sharingan_log"
  fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

if [[ -z "${ADMIN_BOT_REGISTRY:-}" ]]; then
  registry="["
  add_bot() {
    local id="$1" name="$2" player_id="$3" program="$4" description="$5"
    if [[ "$registry" != "[" ]]; then
      registry+=","
    fi
    registry+="{\"id\":\"$id\",\"name\":\"$name\",\"player_id\":$player_id,\"program\":\"$program\",\"args\":[],\"description\":\"$description\"}"
  }

  add_bot calling-station-a "Calling Station A" 101 "$repo_dir/target/debug/calling-station" "Checks or calls with every hand and never raises."
  add_bot calling-station-b "Calling Station B" 102 "$repo_dir/target/debug/calling-station" "Checks or calls with every hand and never raises."
  add_bot aggressive-70-a "Aggressive 70 A" 201 "$repo_dir/target/debug/aggressive-70" "Loose-aggressive profile targeting about 70% preflop entry with value raises."
  add_bot aggressive-70-b "Aggressive 70 B" 202 "$repo_dir/target/debug/aggressive-70" "Loose-aggressive profile targeting about 70% preflop entry with value raises."
  add_bot pbs-1-a "PBS-1 A" 401 "$repo_dir/target/debug/pbs-1" "Mixed preflop blueprint, bounded postflop search, and opponent-adaptive Protocol v1 bot."

  g5_data="${G5_DATA_DIR:-$repo_dir/bots/g5/dist}"
  g5_data="${g5_data/#\~/$HOME}"
  if [[ -x "$repo_dir/bots/g5/run.sh" && -x "$repo_dir/bots/g5/dist/G5.ProtocolAdapter" && -f "$g5_data/full_stats_list_6max.bin" && -f "$g5_data/full_stats_list_hu.bin" ]]; then
    add_bot g5-a "G5 A" 301 "$repo_dir/bots/g5/run.sh" "G5 6-max bot using Bayesian opponent modeling and expectiminimax search."
  fi

  sharingan_ready=0
  if [[ -n "${SHARINGAN_API_URL:-}" ]]; then
    sharingan_ready=1
  elif [[ -x "$repo_dir/bots/sharingan/run.sh" && -x "$repo_dir/bots/sharingan/dist/sharingan-bridge" && -x "$repo_dir/bots/sharingan/dist/sharingan-serve" ]]; then
    sharingan_assets="${SHARINGAN_ASSETS_DIR:-$HOME/poker-external/sharingan-assets}"
    sharingan_assets="${sharingan_assets/#\~/$HOME}"
    sharingan_blueprint="${SHARINGAN_BLUEPRINT:-$sharingan_assets/weights/B-local-2e10.plcp}"
    sharingan_blueprint="${sharingan_blueprint/#\~/$HOME}"
    sharingan_buckets="${SHARINGAN_BUCKETS:-$sharingan_assets/buckets-200}"
    sharingan_buckets="${sharingan_buckets/#\~/$HOME}"
    sharingan_port="${SHARINGAN_DEV_PORT:-8090}"
    if [[ -f "$sharingan_blueprint" && -d "$sharingan_buckets" ]]; then
      if port_open 127.0.0.1 "$sharingan_port"; then
        printf 'Sharingan dev server port %s is already in use; skipping auto-start (set SHARINGAN_API_URL to use an existing server).\n' "$sharingan_port" >&2
      else
        if [[ -z "${SHARINGAN_API_TOKEN:-}" ]]; then
          export SHARINGAN_API_TOKEN="$(od -An -N24 -tx1 /dev/urandom | tr -d ' \n')"
        fi
        export SHARINGAN_API_URL="http://127.0.0.1:$sharingan_port"
        sharingan_log="${TMPDIR:-/tmp}/sharingan-dev-$$.log"
        SHARINGAN_PORT="$sharingan_port" "$repo_dir/bots/sharingan/run-server.sh" >"$sharingan_log" 2>&1 &
        sharingan_pid=$!
        health_deadline=$((SECONDS + 30))
        while (( SECONDS < health_deadline )); do
          if curl -fsS "$SHARINGAN_API_URL/v1/health" >/dev/null 2>&1; then
            sharingan_ready=1
            break
          fi
          if ! kill -0 "$sharingan_pid" 2>/dev/null; then
            break
          fi
          sleep 0.2
        done
        if [[ "$sharingan_ready" != "1" ]]; then
          printf 'Sharingan dev server did not become healthy; not registering it (log: %s).\n' "$sharingan_log" >&2
          kill "$sharingan_pid" 2>/dev/null || true
          wait "$sharingan_pid" 2>/dev/null || true
          sharingan_pid=""
          unset SHARINGAN_API_URL
        fi
      fi
    fi
  fi
  if [[ "$sharingan_ready" == "1" && -x "$repo_dir/bots/sharingan/run.sh" && -x "$repo_dir/bots/sharingan/dist/sharingan-bridge" ]]; then
    add_bot sharingan-a "Poker Sharingan A" 303 "$repo_dir/bots/sharingan/run.sh" "Poker Sharingan blueprint bridge with optional bounded search."
  fi

  cfr_upstream="${CFR_UPSTREAM_DIR:-$HOME/poker-external/CFR-NLHE-6max}"
  cfr_upstream="${cfr_upstream/#\~/$HOME}"
  cfr_python="${CFR_PYTHON:-$cfr_upstream/.venv/bin/python}"
  cfr_python="${cfr_python/#\~/$HOME}"
  cfr_assets="${CFR_ASSETS_DIR:-$HOME/poker-external/cfr-nlhe-6max-assets}"
  cfr_assets="${cfr_assets/#\~/$HOME}"
  cfr_model="${CFR_MODEL:-hu20}"
  cfr_ready=0
  if [[ -x "$repo_dir/bots/cfr-nlhe-6max/run.sh" && -x "$cfr_python" ]]; then
    if [[ "$cfr_model" == "hu20" && -d "$cfr_assets/hu20-v0.4.2" ]]; then
      cfr_ready=1
    elif [[ "$cfr_model" == "hu100" && -d "$cfr_assets/hu100-v0.5.3" ]]; then
      cfr_ready=1
    elif [[ "$cfr_model" == "native" && -n "${CFR_NATIVE_MODEL:-}" && -f "${CFR_NATIVE_MODEL/#\~/$HOME}" ]]; then
      cfr_ready=1
    fi
  fi
  if [[ "$cfr_ready" == "1" ]]; then
    add_bot cfr-a "CFR NLHE 6max A" 302 "$repo_dir/bots/cfr-nlhe-6max/run.sh" "CFR-NLHE-6max research policy adapter for heads-up play."
  fi

  noregrets_assets="${NOREGRETS_ASSETS_DIR:-$HOME/poker-external/noregrets-assets}"
  noregrets_assets="${noregrets_assets/#\~/$HOME}"
  noregrets_blueprint="${NOREGRETS_BLUEPRINT:-}"
  if [[ -n "$noregrets_blueprint" ]]; then
    noregrets_blueprint="${noregrets_blueprint/#\~/$HOME}"
  elif [[ -f "$noregrets_assets/blueprint_200m.bin" ]]; then
    noregrets_blueprint="$noregrets_assets/blueprint_200m.bin"
  else
    noregrets_blueprint="$noregrets_assets/blueprint_30m.bin"
  fi
  if [[ -x "$repo_dir/bots/noregrets/run.sh" && -x "$repo_dir/bots/noregrets/dist/pluribus" && -f "$noregrets_blueprint" ]]; then
    add_bot noregrets-a "NoRegrets A" 304 "$repo_dir/bots/noregrets/run.sh" "NoRegrets Pluribus-style blueprint bot for 2-6 player tables."
  fi

  registry+="]"
  export ADMIN_BOT_REGISTRY="$registry"
fi

"$repo_dir/target/debug/admin-bff" &
bff_pid=$!
if ! wait_for_port "Admin BFF" "$bff_host" "$bff_port" "$bff_pid"; then
  exit 1
fi

(cd "$repo_dir/admin-ui" && exec ./node_modules/.bin/vite --host "$ui_host" --port "$ui_port" --strictPort) &
web_pid=$!
if ! wait_for_port "Admin UI" "$ui_host" "$ui_port" "$web_pid"; then
  exit 1
fi

printf 'Poker for bots UI: http://%s:%s\nAdmin BFF WebSocket: %s\n' "$ui_host" "$ui_port" "$VITE_ADMIN_WS"
wait -n "$bff_pid" "$web_pid"
