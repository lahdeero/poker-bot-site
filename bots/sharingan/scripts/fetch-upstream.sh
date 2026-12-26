#!/usr/bin/env bash
# Fetch and pin the Poker Sharingan upstream checkout used by the bridge.
#
# Default checkout: ~/poker-external/poker-sharingan (outside the repository).
# Override with SHARINGAN_UPSTREAM_DIR=/path/to/poker-sharingan.
# Unless --source-only is passed, also fetch/verify the B-local-2e10 blueprint and buckets.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
UPSTREAM="${SHARINGAN_UPSTREAM_DIR:-$HOME/poker-external/poker-sharingan}"
UPSTREAM="${UPSTREAM/#\~/$HOME}"
PINNED_COMMIT="6a11d9b4e44e4819ed5eacb53552118ed1374f1b"
REPO_URL="https://github.com/markokraemer/poker-sharingan.git"
SOURCE_ONLY=0
if [[ "${1:-}" == "--source-only" ]]; then
  SOURCE_ONLY=1
fi

if [[ ! -d "$UPSTREAM/.git" ]]; then
  if [[ -e "$UPSTREAM" ]]; then
    echo "ERROR: $UPSTREAM exists but is not a git checkout." >&2
    exit 1
  fi
  mkdir -p "$(dirname "$UPSTREAM")"
  git clone "$REPO_URL" "$UPSTREAM"
fi

if ! git -C "$UPSTREAM" cat-file -e "${PINNED_COMMIT}^{commit}" 2>/dev/null; then
  git -C "$UPSTREAM" fetch origin "$PINNED_COMMIT"
fi
git -C "$UPSTREAM" checkout --detach --quiet "$PINNED_COMMIT"
ACTUAL_COMMIT="$(git -C "$UPSTREAM" rev-parse HEAD)"
if [[ "$ACTUAL_COMMIT" != "$PINNED_COMMIT" ]]; then
  echo "ERROR: expected pinned Poker Sharingan commit $PINNED_COMMIT, found $ACTUAL_COMMIT" >&2
  exit 1
fi
for required in LICENSE NOTICE sharingan-1/serve/Cargo.toml; do
  if [[ ! -e "$UPSTREAM/$required" ]]; then
    echo "ERROR: pinned upstream is missing $required" >&2
    exit 1
  fi
done
echo "Poker Sharingan upstream ready at $UPSTREAM ($ACTUAL_COMMIT)"

if [[ "$SOURCE_ONLY" == "0" ]]; then
  "$HERE/fetch-weights.sh"
fi
