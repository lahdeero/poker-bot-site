#!/usr/bin/env bash
# Fetch, pin, and prepare the CFR-NLHE-6max upstream checkout and Python 3.11 venv.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
UPSTREAM="${CFR_UPSTREAM_DIR:-$HOME/poker-external/CFR-NLHE-6max}"
UPSTREAM="${UPSTREAM/#\~/$HOME}"
PINNED_COMMIT="c813564eb62a5c945b0de8a2e3f17444fedb857d"
REPO_URL="https://github.com/dberweger2017/CFR-NLHE-6max.git"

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
ACTUAL="$(git -C "$UPSTREAM" rev-parse HEAD)"
if [[ "$ACTUAL" != "$PINNED_COMMIT" ]]; then
  echo "ERROR: expected pinned CFR-NLHE-6max commit $PINNED_COMMIT, found $ACTUAL" >&2
  exit 1
fi
for required in LICENSE.txt requirements-play.txt src/play_api/native_decisions.py native/hu20-trainer/Cargo.toml docs/releases/v0.4.0/LICENSE_AUDIT.md; do
  if [[ ! -e "$UPSTREAM/$required" ]]; then
    echo "ERROR: pinned upstream is missing $required" >&2
    exit 1
  fi
done

PYTHON="${CFR_PYTHON:-}"
if [[ -z "$PYTHON" ]]; then
  if [[ -x "$UPSTREAM/.venv/bin/python" ]]; then
    PYTHON="$UPSTREAM/.venv/bin/python"
  elif command -v uv >/dev/null 2>&1; then
    uv python install 3.11 >/dev/null
    PYTHON="$(uv python find 3.11)"
    "$PYTHON" -m venv "$UPSTREAM/.venv"
    PYTHON="$UPSTREAM/.venv/bin/python"
  else
    echo "ERROR: Python 3.11 is required; install uv or pass CFR_PYTHON." >&2
    exit 1
  fi
fi
"$PYTHON" -c 'import sys; assert sys.version_info[:2] == (3, 11), sys.version' || {
  echo "ERROR: CFR-NLHE-6max requires Python 3.11." >&2
  exit 1
}
if ! "$PYTHON" -c 'import numpy, pokers' >/dev/null 2>&1; then
  "$PYTHON" -m pip install --quiet --upgrade pip
  "$PYTHON" -m pip install --quiet -r "$UPSTREAM/requirements-play.txt"
fi
"$PYTHON" -c 'import numpy, pokers; print("Python", __import__("sys").version.split()[0], "and pinned pokers ready")'
echo "CFR-NLHE-6max upstream ready at $UPSTREAM ($ACTUAL)"
