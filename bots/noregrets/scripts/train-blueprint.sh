#!/usr/bin/env bash
# Train a local NoRegrets blueprint (and its bucket table) outside version control.
#
# Defaults: 6-max, 50/100 blinds, 10,000 chips, 12 buckets, pluribus menu,
# train seed 0, 200M iterations -> ~4 GB blueprint in ~/poker-external/noregrets-assets.
# Both the bucket table (~3 min) and the training run use all cores unless
# NOREGRETS_THREADS is set.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BOT_ROOT="$(cd "$HERE/.." && pwd)"
UPSTREAM="${NOREGRETS_UPSTREAM_DIR:-$HOME/poker-external/noregrets}"
UPSTREAM="${UPSTREAM/#\~/$HOME}"
ASSETS_DIR="${NOREGRETS_ASSETS_DIR:-$HOME/poker-external/noregrets-assets}"
ASSETS_DIR="${ASSETS_DIR/#\~/$HOME}"
ITERS="${NOREGRETS_TRAIN_ITERS:-200000000}"
PLAYERS="${NOREGRETS_PLAYERS:-6}"
STACK="${NOREGRETS_STACK:-10000}"
BUCKETS="${NOREGRETS_BUCKETS:-12}"
MENU="${NOREGRETS_MENU:-pluribus}"
TRAIN_SEED="${NOREGRETS_TRAIN_SEED:-0}"
THREADS="${NOREGRETS_THREADS:-}"
FORCE=0
if [[ "${1:-}" == "--force" ]]; then
  FORCE=1
fi

BUCKET_TABLE="${NOREGRETS_BUCKET_TABLE:-$ASSETS_DIR/buckets.bin}"
if [[ "$ITERS" == "200000000" ]]; then
  DEFAULT_BLUEPRINT="$ASSETS_DIR/blueprint_200m.bin"
elif [[ "$ITERS" == "30000000" ]]; then
  DEFAULT_BLUEPRINT="$ASSETS_DIR/blueprint_30m.bin"
else
  DEFAULT_BLUEPRINT="$ASSETS_DIR/blueprint_${ITERS}.bin"
fi
BLUEPRINT="${NOREGRETS_BLUEPRINT:-$DEFAULT_BLUEPRINT}"

if [[ ! -x "$BOT_ROOT/dist/pluribus" ]]; then
  "$HERE/build.sh"
fi
if [[ ! -x "$BOT_ROOT/dist/pluribus" ]]; then
  echo "ERROR: NoRegrets binary is not built at $BOT_ROOT/dist/pluribus" >&2
  exit 1
fi
BIN="$BOT_ROOT/dist/pluribus"
mkdir -p "$(dirname "$BLUEPRINT")" "$(dirname "$BUCKET_TABLE")"

THREAD_ARGS=()
if [[ -n "$THREADS" ]]; then
  THREAD_ARGS=(--threads "$THREADS")
fi

if [[ ! -f "$BUCKET_TABLE" || "$FORCE" == "1" ]]; then
  echo "==> Building bucket table $BUCKET_TABLE (buckets=$BUCKETS, 200 rollouts, 24 runouts)"
  "$BIN" bucket-table \
    --out "$BUCKET_TABLE" \
    --buckets "$BUCKETS" \
    --rollouts 200 \
    --runouts 24 \
    --kmeans-samples 30000 \
    "${THREAD_ARGS[@]}"
else
  echo "==> Reusing bucket table $BUCKET_TABLE"
fi

if [[ -f "$BLUEPRINT" && "$FORCE" != "1" ]]; then
  echo "==> Blueprint already exists at $BLUEPRINT (use --force or remove it to retrain)"
else
  echo "==> Training $ITERS iterations ($PLAYERS-max, stack=$STACK, menu=$MENU, buckets=$BUCKETS, seed=$TRAIN_SEED)"
  "$BIN" train \
    --iters "$ITERS" \
    --out "$BLUEPRINT" \
    --players "$PLAYERS" \
    --stack "$STACK" \
    --buckets "$BUCKETS" \
    --menu "$MENU" \
    --train-seed "$TRAIN_SEED" \
    --bucket-table "$BUCKET_TABLE" \
    "${THREAD_ARGS[@]}"
fi

SHA="$(sha256sum "$BLUEPRINT" | awk '{print $1}')"
SIZE="$(stat -c %s "$BLUEPRINT")"
printf '%s  %s\n' "$SHA" "$(basename "$BLUEPRINT")" > "$BLUEPRINT.sha256"
cat > "$BLUEPRINT.meta.txt" <<EOF
upstream_commit=757f7692738069522195d2b486eec60a8b010c0c
serve_patch_sha256=$(sha256sum "$BOT_ROOT/patches/serve-mode.patch" | awk '{print $1}')
blueprint_file=$(basename "$BLUEPRINT")
blueprint_sha256=$SHA
blueprint_bytes=$SIZE
bucket_table_file=$(basename "$BUCKET_TABLE")
bucket_table_sha256=$(sha256sum "$BUCKET_TABLE" | awk '{print $1}')
bucket_table_bytes=$(stat -c %s "$BUCKET_TABLE")
iterations=$ITERS
players=$PLAYERS
stack=$STACK
small_blind=50
big_blind=100
buckets=$BUCKETS
menu=$MENU
train_seed=$TRAIN_SEED
EOF

echo "==> Blueprint ready: $BLUEPRINT"
echo "    size=$SIZE bytes sha256=$SHA"
echo "    metadata=$BLUEPRINT.meta.txt"
