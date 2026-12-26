#!/usr/bin/env bash
# Build the G5 native decision library and the Protocol v1 adapter into bots/g5/dist/.
#
# Prerequisites: .NET 10 SDK (10.0.x), g++/make (build-essential), libtbb-dev/libtbb12.
# The pinned upstream checkout is fetched with scripts/fetch-upstream.sh unless
# G5_UPSTREAM_DIR points at an existing checkout.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
G5_ROOT="$(cd "$HERE/.." && pwd)"

if [[ -n "${G5_UPSTREAM_DIR:-}" ]]; then
  UPSTREAM="${G5_UPSTREAM_DIR/#\~/$HOME}"
  if [[ ! -d "$UPSTREAM/.git" ]]; then
    echo "ERROR: G5_UPSTREAM_DIR=$UPSTREAM is not a git checkout" >&2
    exit 1
  fi
  G5_UPSTREAM_DIR="$UPSTREAM" "$HERE/fetch-upstream.sh"
else
  "$HERE/fetch-upstream.sh"
  UPSTREAM="$G5_ROOT/.upstream/g5-poker-bot"
fi

if [[ -n "${DOTNET:-}" ]]; then
  DOTNET_BIN="$DOTNET"
elif [[ -x "$HOME/.dotnet/dotnet" ]]; then
  DOTNET_BIN="$HOME/.dotnet/dotnet"
elif command -v dotnet >/dev/null 2>&1; then
  DOTNET_BIN="$(command -v dotnet)"
else
  echo "ERROR: dotnet not found. Install .NET 10 SDK (for example: https://dot.net/v1/dotnet-install.sh --channel 10.0)." >&2
  exit 1
fi
if ! "$DOTNET_BIN" --list-sdks 2>/dev/null | grep -qE '^10\.'; then
  echo "ERROR: a .NET 10 SDK is required (found: $("$DOTNET_BIN" --list-sdks 2>/dev/null | tr '\n' ';'))" >&2
  exit 1
fi

for tool in make g++; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "ERROR: $tool not found (install build-essential and libtbb-dev)." >&2
    exit 1
  fi
done

echo "==> Building G5 native decision library"
make -C "$UPSTREAM/src/DecisionMaking" -j"$(nproc)"

echo "==> Publishing G5 Protocol v1 adapter (self-contained linux-x64)"
DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1 "$DOTNET_BIN" publish \
  "$G5_ROOT/adapter/G5.ProtocolAdapter.csproj" \
  -c Release \
  -r linux-x64 \
  --self-contained true \
  -p:G5UpstreamDir="$UPSTREAM" \
  -o "$G5_ROOT/dist"

cp "$UPSTREAM/src/DecisionMaking/libdec_making.so" "$G5_ROOT/dist/DecisionMaking.dll"
cp "$UPSTREAM/redist/PreFlopEquities.txt" "$G5_ROOT/dist/PreFlopEquities.txt"
cp "$UPSTREAM/redist/full_stats_list_6max.bin" "$G5_ROOT/dist/full_stats_list_6max.bin"
cp "$UPSTREAM/redist/full_stats_list_hu.bin" "$G5_ROOT/dist/full_stats_list_hu.bin"
cp "$UPSTREAM/LICENSE" "$G5_ROOT/dist/G5-LICENSE.txt"

echo "==> Built $G5_ROOT/dist/G5.ProtocolAdapter"
du -sh "$G5_ROOT/dist"
