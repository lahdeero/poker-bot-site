#!/usr/bin/env bash
# Download, verify, reassemble and extract the light B-local-2e10 Poker Sharingan blueprint.
#
# Assets are kept outside the repository (default ~/poker-external/sharingan-assets)
# and are never committed. Existing verified files are reused; partial downloads resume.
set -euo pipefail

ASSETS_DIR="${SHARINGAN_ASSETS_DIR:-$HOME/poker-external/sharingan-assets}"
ASSETS_DIR="${ASSETS_DIR/#\~/$HOME}"
WEIGHTS_DIR="$ASSETS_DIR/weights"
BLUEPRINT_NAME="B-local-2e10.plcp"
BLUEPRINT="$WEIGHTS_DIR/$BLUEPRINT_NAME"
BASE_URL="https://huggingface.co/markokraemer/sharingan-1/resolve/main"

PART_00_SHA="abf7c46f7076ff3ac44fc98564e1a38928932cae1c3b7a0842169a26152763f2"
PART_01_SHA="1f6f79cb4e3f787c6966cd8f0d749e3060fa9448f82b7d2bff581c975b9198e4"
BUCKETS_SHA="72c46597e63c6a245037d65989e72e8d03e76078aa758f149a9b2c61694227bc"
BLUEPRINT_SHA="cac8885131607607292f82794d870df4cb008a64a36863e0c2f105881151a264"

sha256_of() {
  sha256sum "$1" | awk '{print $1}'
}

verify_sha256() {
  local expected="$1"
  local file="$2"
  local actual
  actual="$(sha256_of "$file")"
  if [[ "$actual" != "$expected" ]]; then
    echo "ERROR: checksum mismatch for $file" >&2
    echo "  expected $expected" >&2
    echo "  actual   $actual" >&2
    return 1
  fi
}

download_verified() {
  local name="$1"
  local expected="$2"
  local destination="$WEIGHTS_DIR/$name"
  if [[ -f "$destination" ]] && verify_sha256 "$expected" "$destination" 2>/dev/null; then
    echo "verified existing $name"
    return 0
  fi
  if [[ -f "$destination" ]]; then
    echo "removing $destination with stale/incomplete checksum before download" >&2
    rm -f "$destination"
  fi
  echo "downloading $name ..."
  if ! curl -fsSL --retry 8 --retry-delay 3 -C - -o "$destination" "$BASE_URL/$name"; then
    echo "ERROR: download failed for $name" >&2
    return 1
  fi
  verify_sha256 "$expected" "$destination"
}

mkdir -p "$WEIGHTS_DIR"

if [[ ! -f "$WEIGHTS_DIR/buckets-200.tar" ]] || ! verify_sha256 "$BUCKETS_SHA" "$WEIGHTS_DIR/buckets-200.tar" 2>/dev/null; then
  download_verified "buckets-200.tar" "$BUCKETS_SHA"
fi
if [[ ! -f "$ASSETS_DIR/buckets-200/meta.txt" ]]; then
  echo "extracting buckets-200.tar ..."
  tar -xf "$WEIGHTS_DIR/buckets-200.tar" -C "$ASSETS_DIR"
fi
for bucket_file in flop.u16 turn.u16 river.u16 meta.txt; do
  if [[ ! -f "$ASSETS_DIR/buckets-200/$bucket_file" ]]; then
    echo "ERROR: missing extracted bucket table $ASSETS_DIR/buckets-200/$bucket_file" >&2
    exit 1
  fi
done

if [[ -f "$BLUEPRINT" ]] && verify_sha256 "$BLUEPRINT_SHA" "$BLUEPRINT" 2>/dev/null; then
  echo "verified existing $BLUEPRINT"
else
  if [[ -f "$BLUEPRINT" ]]; then
    echo "removing $BLUEPRINT with unexpected checksum" >&2
    rm -f "$BLUEPRINT"
  fi
  download_verified "B-local-2e10.plcp.part-00" "$PART_00_SHA"
  download_verified "B-local-2e10.plcp.part-01" "$PART_01_SHA"
  echo "reassembling $BLUEPRINT ..."
  cat \
    "$WEIGHTS_DIR/B-local-2e10.plcp.part-00" \
    "$WEIGHTS_DIR/B-local-2e10.plcp.part-01" \
    > "$BLUEPRINT.tmp"
  verify_sha256 "$BLUEPRINT_SHA" "$BLUEPRINT.tmp"
  mv "$BLUEPRINT.tmp" "$BLUEPRINT"
  rm -f "$WEIGHTS_DIR/B-local-2e10.plcp.part-00" "$WEIGHTS_DIR/B-local-2e10.plcp.part-01"
fi

cat > "$ASSETS_DIR/VERIFIED.txt" <<EOF
Upstream: https://github.com/markokraemer/poker-sharingan @ 6a11d9b4e44e4819ed5eacb53552118ed1374f1b
Model: markokraemer/sharingan-1 $BLUEPRINT_NAME (menu: local)
Blueprint SHA-256: $BLUEPRINT_SHA
buckets-200.tar SHA-256: $BUCKETS_SHA
Part 00 SHA-256: $PART_00_SHA
Part 01 SHA-256: $PART_01_SHA
License: Apache-2.0 (see upstream LICENSE and NOTICE)
EOF

echo "Poker Sharingan light assets ready at $ASSETS_DIR"
ls -lh "$BLUEPRINT" "$WEIGHTS_DIR/buckets-200.tar"
