#!/usr/bin/env bash
# Download and SHA-256 verify the pinned HU20 v0.4.2 and HU100 v0.5.3 release assets.
# Assets stay outside the repository (default ~/poker-external/cfr-nlhe-6max-assets).
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ASSETS_DIR="${CFR_ASSETS_DIR:-$HOME/poker-external/cfr-nlhe-6max-assets}"
ASSETS_DIR="${ASSETS_DIR/#\~/$HOME}"
MODE="${1:-all}"
if [[ "$MODE" != "all" && "$MODE" != "--hu20-only" && "$MODE" != "--hu100-only" ]]; then
  echo "usage: fetch-assets.sh [--hu20-only|--hu100-only]" >&2
  exit 2
fi

ensure_file() {
  local dir="$1" name="$2" size="$3" sha="$4" url="$5"
  local path="$dir/$name"
  if [[ -f "$path" && ! -L "$path" && "$(stat -c %s "$path")" == "$size" ]]; then
    if printf '%s  %s\n' "$sha" "$path" | sha256sum -c --status; then
      echo "OK   $name"
      return 0
    fi
  fi
  mkdir -p "$dir"
  rm -f "$path" "$path.part"
  echo "GET  $name ($size bytes)"
  curl -fSL --retry 3 --retry-delay 2 -o "$path.part" "$url"
  local actual_size
  actual_size="$(stat -c %s "$path.part")"
  if [[ "$actual_size" != "$size" ]]; then
    echo "ERROR: $name size $actual_size != $size" >&2
    rm -f "$path.part"
    exit 1
  fi
  if ! printf '%s  %s\n' "$sha" "$path.part" | sha256sum -c --status; then
    echo "ERROR: $name SHA-256 differs" >&2
    rm -f "$path.part"
    exit 1
  fi
  mv "$path.part" "$path"
  echo "OK   $name"
}

PYTHON="${CFR_PYTHON:-$HOME/poker-external/CFR-NLHE-6max/.venv/bin/python}"
if [[ ! -x "$PYTHON" ]]; then
  PYTHON="$(command -v python3)"
fi

if [[ "$MODE" != "--hu100-only" ]]; then
  HU20_DIR="$ASSETS_DIR/hu20-v0.4.2"
  HU20_BASE="https://github.com/dberweger2017/CFR-NLHE-6max/releases/download/v0.4.2"
  ensure_file "$HU20_DIR" \
    "O10B-HU20-opponent-sampled-average-seed-2026100601.jsonl.gz" \
    249237403 \
    "15736cc61a72baa1e6722b1566897917ffb6fdf8bea8874a82b5485fe95d4bae" \
    "$HU20_BASE/O10B-HU20-opponent-sampled-average-seed-2026100601.jsonl.gz"
fi

if [[ "$MODE" != "--hu20-only" ]]; then
  HU100_DIR="$ASSETS_DIR/hu100-v0.5.3"
  HU100_BASE="https://github.com/dberweger2017/CFR-NLHE-6max/releases/download/v0.5.3"
  ensure_file "$HU100_DIR" "flop-k50.bin" 12867944 \
    "084e243ded9fe93ad03cd59601f22f16c3210592f51e1e3646a60983b572c111" "$HU100_BASE/flop-k50.bin"
  ensure_file "$HU100_DIR" "INSTALL.md" 2570 \
    "697e5d77578a33eea8b32ecff33aedaaa29173ca694a7e347b0b7e7a5025b5b8" "$HU100_BASE/INSTALL.md"
  ensure_file "$HU100_DIR" "MODEL_CARD.md" 4420 \
    "a63ea023144a552aa1ba4ea439c2fd9d1beaea9d72e0952a022d4243079807f7" "$HU100_BASE/MODEL_CARD.md"
  ensure_file "$HU100_DIR" "O5B-HU100-K50-menu-v2-frozen-average-seed-2026100601.jsonl.gz.part-001" 1073741824 \
    "3a0a95117efe3fafc1c99a93563683de57f976ec776ee0b755daf682af5a66c7" \
    "$HU100_BASE/O5B-HU100-K50-menu-v2-frozen-average-seed-2026100601.jsonl.gz.part-001"
  ensure_file "$HU100_DIR" "O5B-HU100-K50-menu-v2-frozen-average-seed-2026100601.jsonl.gz.part-002" 1073741824 \
    "9ef0c480cc7ffea65a22c01d986b4ad6522060445d855a5e73734fcec3160592" \
    "$HU100_BASE/O5B-HU100-K50-menu-v2-frozen-average-seed-2026100601.jsonl.gz.part-002"
  ensure_file "$HU100_DIR" "O5B-HU100-K50-menu-v2-frozen-average-seed-2026100601.jsonl.gz.part-003" 1048807903 \
    "f4171fa4309ada3df445cf0f70ff333296f4be4ff285eec88c1f51e49089f0e6" \
    "$HU100_BASE/O5B-HU100-K50-menu-v2-frozen-average-seed-2026100601.jsonl.gz.part-003"
  ensure_file "$HU100_DIR" "release-manifest.json" 3676 \
    "86a6cd999db08b1af5ccf1551b12db4b4fb7e80f1ab23917c3b397c940b707db" "$HU100_BASE/release-manifest.json"
  ensure_file "$HU100_DIR" "RELEASE_NOTES.md" 2757 \
    "f4337ffa4daa3d7cf17142a89502a87cc3c3990710bae5df0a086d6615c30c33" "$HU100_BASE/RELEASE_NOTES.md"
  ensure_file "$HU100_DIR" "river-k50.bin" 1231562564 \
    "70c1cb5ecf4cd292e4c89dc2200f7c8381100be3b0288ceeb0a12a3e83977629" "$HU100_BASE/river-k50.bin"
  ensure_file "$HU100_DIR" "SHA256SUMS" 1066 \
    "7600feb9be20b9f67ce5a72be619aeaf7d55ebab0b68f0553384cf341198df12" "$HU100_BASE/SHA256SUMS"
  ensure_file "$HU100_DIR" "turn-k50.bin" 139600524 \
    "c0bc6a8aa0535553118109d18a32d3b4dc6880e937c263cdc87472b1ae9f168f" "$HU100_BASE/turn-k50.bin"
  ensure_file "$HU100_DIR" "verify_hu100_bundle.py" 19347 \
    "e43e44e1a6fe1264ddfd74646eaf0ff4a31e94d318fe70ce62086dd4851717d7" "$HU100_BASE/verify_hu100_bundle.py"
  "$PYTHON" "$HU100_DIR/verify_hu100_bundle.py" "$HU100_DIR" \
    --expect-source 74f1be71c1b0f4851dac5e701862e22a1290da23 --require-publication >/dev/null
  echo "OK   HU100 v0.5.3 bundle verified (source 74f1be71c1b0f4851dac5e701862e22a1290da23)"
fi
