#!/usr/bin/env bash
# Fetch and pin the NoRegrets upstream checkout and apply the Protocol v1 serve-mode patch.
#
# Default checkout: ~/poker-external/noregrets (outside the repository).
# Override with NOREGRETS_UPSTREAM_DIR=/path/to/noregrets to reuse another directory.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BOT_ROOT="$(cd "$HERE/.." && pwd)"
UPSTREAM="${NOREGRETS_UPSTREAM_DIR:-$HOME/poker-external/noregrets}"
UPSTREAM="${UPSTREAM/#\~/$HOME}"
PINNED_COMMIT="757f7692738069522195d2b486eec60a8b010c0c"
REPO_URL="https://github.com/conorarmstrong/noregrets.git"
PATCH="$BOT_ROOT/patches/serve-mode.patch"
LICENSE_SHA256="d14f8cfebaacaba7c93bd90c42b8a239f29e9f3562398bce5596a0eee01a2985"

if [[ ! -f "$PATCH" ]]; then
  echo "ERROR: missing $PATCH" >&2
  exit 1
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
git -C "$UPSTREAM" reset --hard --quiet "$PINNED_COMMIT"
git -C "$UPSTREAM" clean -fd --quiet -- src
ACTUAL_COMMIT="$(git -C "$UPSTREAM" rev-parse HEAD)"
if [[ "$ACTUAL_COMMIT" != "$PINNED_COMMIT" ]]; then
  echo "ERROR: expected pinned NoRegrets commit $PINNED_COMMIT, found $ACTUAL_COMMIT" >&2
  exit 1
fi
ACTUAL_LICENSE_SHA256="$(sha256sum "$UPSTREAM/LICENSE" | awk '{print $1}')"
if [[ "$ACTUAL_LICENSE_SHA256" != "$LICENSE_SHA256" ]]; then
  echo "ERROR: upstream LICENSE checksum mismatch: expected $LICENSE_SHA256, got $ACTUAL_LICENSE_SHA256" >&2
  exit 1
fi

git -C "$UPSTREAM" apply --whitespace=nowarn "$PATCH"
echo "NoRegrets upstream ready at $UPSTREAM ($ACTUAL_COMMIT, serve patch applied)"
