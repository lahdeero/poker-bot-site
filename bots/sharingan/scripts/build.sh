#!/usr/bin/env bash
# Build the pinned sharingan-serve binary and the Protocol v1 bridge into bots/sharingan/dist/.
#
# Prerequisites: Rust/Cargo, git/curl for the one-time fetch, and the light weights only at run time.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SHARINGAN_ROOT="$(cd "$HERE/.." && pwd)"
REPO="$(cd "$SHARINGAN_ROOT/../.." && pwd)"

"$HERE/fetch-upstream.sh" --source-only
UPSTREAM="${SHARINGAN_UPSTREAM_DIR:-$HOME/poker-external/poker-sharingan}"
UPSTREAM="${UPSTREAM/#\~/$HOME}"

if ! command -v cargo >/dev/null 2>&1; then
  echo "ERROR: cargo not found." >&2
  exit 1
fi

echo "==> Building sharingan-serve (pinned upstream, release unwind)"
(
  cd "$UPSTREAM"
  RUSTFLAGS="${RUSTFLAGS:--C target-cpu=native}" cargo build --release --locked \
    -p sharingan-serve --config 'profile.release.panic="unwind"'
)

echo "==> Building sharingan-bridge (Protocol v1 JSON Lines)"
cargo build --release --locked --manifest-path "$REPO/Cargo.toml" -p sharingan-bridge

mkdir -p "$SHARINGAN_ROOT/dist"
install_binary() {
  local source="$1"
  local destination="$2"
  local temporary="${destination}.tmp-$$"
  cp "$source" "$temporary"
  chmod +x "$temporary"
  mv -f "$temporary" "$destination"
}
install_binary "$UPSTREAM/target/release/sharingan-serve" "$SHARINGAN_ROOT/dist/sharingan-serve"
install_binary "$REPO/target/release/sharingan-bridge" "$SHARINGAN_ROOT/dist/sharingan-bridge"
cp "$UPSTREAM/LICENSE" "$SHARINGAN_ROOT/dist/SHARINGAN-LICENSE.txt"
cp "$UPSTREAM/NOTICE" "$SHARINGAN_ROOT/dist/SHARINGAN-NOTICE.txt"
cp "$UPSTREAM/MODEL_CARD.md" "$SHARINGAN_ROOT/dist/SHARINGAN-MODEL_CARD.md"

echo "==> Built $SHARINGAN_ROOT/dist"
ls -lh "$SHARINGAN_ROOT/dist/sharingan-serve" "$SHARINGAN_ROOT/dist/sharingan-bridge"
