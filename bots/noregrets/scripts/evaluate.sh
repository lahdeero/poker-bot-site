#!/usr/bin/env bash
# Run a seeded 6-max, 50/100, 10,000-chip evaluation batch through the adapter.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BOT_ROOT="$(cd "$HERE/.." && pwd)"
REPO="$(cd "$BOT_ROOT/../.." && pwd)"
ASSETS_DIR="${NOREGRETS_ASSETS_DIR:-$HOME/poker-external/noregrets-assets}"
ASSETS_DIR="${ASSETS_DIR/#\~/$HOME}"
if [[ -z "${NOREGRETS_BLUEPRINT:-}" ]]; then
  if [[ -f "$ASSETS_DIR/blueprint_200m.bin" ]]; then
    export NOREGRETS_BLUEPRINT="$ASSETS_DIR/blueprint_200m.bin"
  else
    export NOREGRETS_BLUEPRINT="$ASSETS_DIR/blueprint_30m.bin"
  fi
fi
export NOREGRETS_ASSETS_DIR="$ASSETS_DIR"
VILLAIN="${EVAL_VILLAIN:-$REPO/target/release/calling-station}"

cargo build --release --locked --manifest-path "$REPO/Cargo.toml" -p calling-station -p aggressive-70
cargo run --release --locked --manifest-path "$REPO/Cargo.toml" -p matcher --example evaluate_bots -- \
  --hands "${EVAL_HANDS:-100}" \
  --game-hands "${EVAL_GAME_HANDS:-100}" \
  --table-size 6 \
  --seed "${EVAL_SEED:-42}" \
  --stack 10000 \
  --small-blind 50 \
  --big-blind 100 \
  --hero-seat 1 \
  --hero "$BOT_ROOT/run.sh" \
  --villain "$VILLAIN" \
  --previous-hands "${EVAL_PREVIOUS_HANDS:-0}"
