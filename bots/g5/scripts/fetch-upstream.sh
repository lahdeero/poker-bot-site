#!/usr/bin/env bash
# Fetch and pin the G5 upstream checkout used by the adapter.
#
# Default checkout: bots/g5/.upstream/g5-poker-bot (gitignored).
# Override with G5_UPSTREAM_DIR=/path/to/g5-poker-bot to reuse an existing checkout.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
UPSTREAM="${G5_UPSTREAM_DIR:-$HERE/../.upstream/g5-poker-bot}"
UPSTREAM="${UPSTREAM/#\~/$HOME}"
PINNED_COMMIT="cc51e81ceaf3e61887e84cabdc94f9be9b5792d8"
REPO_URL="https://github.com/Nemandza82/g5-poker-bot.git"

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
  echo "ERROR: expected pinned G5 commit $PINNED_COMMIT, found $ACTUAL_COMMIT" >&2
  exit 1
fi

verify_sha256() {
  local expected="$1"
  local file="$2"
  local actual
  actual="$(sha256sum "$file" | awk '{print $1}')"
  if [[ "$actual" != "$expected" ]]; then
    echo "ERROR: checksum mismatch for $file" >&2
    echo "  expected $expected" >&2
    echo "  actual   $actual" >&2
    exit 1
  fi
}

verify_sha256 "f82fe2fa4d352c6188711dd139e1adda10acb1794d16ee94c180a8b860d63584" "$UPSTREAM/redist/PreFlopEquities.txt"
verify_sha256 "10f9d1fd2af5a9e500f6846db44437406db42687b4ba1a0936243155e2bdeec5" "$UPSTREAM/redist/full_stats_list_6max.bin"
verify_sha256 "0874c4916c16b0df5a911f925f6225eaa0708e22d0bc21abb65891281e9fbf15" "$UPSTREAM/redist/full_stats_list_6max_2m.bin"
verify_sha256 "32ab9c9f22fe2cade99a616d1387e9d174d3eb72ec061bd376ccfce212b8cad6" "$UPSTREAM/redist/full_stats_list_hu.bin"

echo "G5 upstream ready at $UPSTREAM ($ACTUAL_COMMIT)"
