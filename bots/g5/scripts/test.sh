#!/usr/bin/env bash
# Build and run the G5 adapter conformance tests.
#
#   scripts/test.sh          # build dist/ then run in-process and real-G5 subprocess tests
#   scripts/test.sh --unit   # run in-process tests only (no native/data required)
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
G5_ROOT="$(cd "$HERE/.." && pwd)"
MODE="${1:-all}"

if [[ -n "${DOTNET:-}" ]]; then
  DOTNET_BIN="$DOTNET"
elif [[ -x "$HOME/.dotnet/dotnet" ]]; then
  DOTNET_BIN="$HOME/.dotnet/dotnet"
elif command -v dotnet >/dev/null 2>&1; then
  DOTNET_BIN="$(command -v dotnet)"
else
  echo "ERROR: dotnet not found. Install .NET 10 SDK first." >&2
  exit 1
fi

if [[ "$MODE" == "--unit" ]]; then
  export G5_SKIP_SUBPROCESS_TESTS=1
  if [[ -n "${G5_UPSTREAM_DIR:-}" ]]; then
    UPSTREAM="${G5_UPSTREAM_DIR/#\~/$HOME}"
    G5_UPSTREAM_DIR="$UPSTREAM" "$HERE/fetch-upstream.sh"
  else
    UPSTREAM="$G5_ROOT/.upstream/g5-poker-bot"
    "$HERE/fetch-upstream.sh"
  fi
else
  "$HERE/build.sh"
  if [[ -n "${G5_UPSTREAM_DIR:-}" ]]; then
    UPSTREAM="${G5_UPSTREAM_DIR/#\~/$HOME}"
  else
    UPSTREAM="$G5_ROOT/.upstream/g5-poker-bot"
  fi
  export G5_ADAPTER_BIN="$G5_ROOT/dist/G5.ProtocolAdapter"
fi

DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1 "$DOTNET_BIN" run \
  --project "$G5_ROOT/tests/G5.ProtocolAdapter.Tests.csproj" \
  -c Release \
  -p:G5UpstreamDir="$UPSTREAM"
