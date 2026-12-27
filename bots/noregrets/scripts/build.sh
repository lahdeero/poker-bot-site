#!/usr/bin/env bash
# Build the patched NoRegrets binary into bots/noregrets/dist/.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BOT_ROOT="$(cd "$HERE/.." && pwd)"
UPSTREAM="${NOREGRETS_UPSTREAM_DIR:-$HOME/poker-external/noregrets}"
UPSTREAM="${UPSTREAM/#\~/$HOME}"

NOREGRETS_UPSTREAM_DIR="$UPSTREAM" "$HERE/fetch-upstream.sh"

echo "==> Building NoRegrets release binary"
cargo build --release --locked --manifest-path "$UPSTREAM/Cargo.toml"

mkdir -p "$BOT_ROOT/dist"
cp "$UPSTREAM/target/release/pluribus" "$BOT_ROOT/dist/pluribus"
cp "$UPSTREAM/LICENSE" "$BOT_ROOT/dist/NOREGRETS-LICENSE.txt"
chmod +x "$BOT_ROOT/dist/pluribus"

echo "==> Built $BOT_ROOT/dist/pluribus"
ls -lh "$BOT_ROOT/dist/pluribus" "$BOT_ROOT/dist/NOREGRETS-LICENSE.txt"
