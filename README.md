# Poker Bot Site

A local Texas Hold'em bot match runner with an administration interface.

See [`GLOSSARY.md`](GLOSSARY.md) for project terminology.

## Packages

- [`poker-core`](poker-core/README.md): deterministic Hold'em rules and hand evaluation.
- [`matcher`](matcher/README.md): seeded multi-hand matches and SQLite persistence.
- [`calling-station`](bots/calling-station/README.md): example check-or-call bot using JSON Lines.
- [`aggressive-70`](bots/aggressive-70/README.md): loose-aggressive Protocol v1 bot targeting roughly 70% VPIP.
- [`pbs-1`](bots/pbs-1/README.md): new PBS-1 Protocol v1 bot with a mixed preflop blueprint, bounded postflop EV/search, Bayesian range tracking, and bounded cross-hand opponent adaptation.
- [`g5`](bots/g5/README.md): external G5 6-max NLHE bot adapter (Protocol v1; requires .NET 10 SDK and pinned upstream fetch/build).
- [`sharingan`](bots/sharingan/README.md): external Poker Sharingan bridge to a loopback `sharingan-serve` (Protocol v1; light `B-local-2e10` blueprint, requires pinned fetch + ~28.3 GB local assets).
- [`cfr-nlhe-6max`](bots/cfr-nlhe-6max/README.md): external CFR-NLHE-6max Protocol v1 adapter (Python 3.11 + upstream `pokers`/`nplayer_serve`; pinned HU20/HU100 models, local evaluation only — unresolved `pokers` license).
- [`noregrets`](bots/noregrets/README.md): Rust-native NoRegrets Protocol v1 adapter (pinned MIT source + serve-mode patch; locally trained 30M blueprint kept outside git; 2-6 players, 6-max 50/100 10,000-chip preset).
- [`admin-bff`](admin-bff/README.md): local WebSocket service for games and bot processes.
- [`admin-ui`](admin-ui/README.md): React admin UI for the BFF.

## Rust workspace

All Rust packages share the root workspace and `Cargo.lock`:

```sh
cargo test -p poker-core
cargo run -p matcher --example play_game
cargo build -p calling-station --release
cargo build -p aggressive-70 --release
cargo build -p pbs-1 --release
cargo test -p aggressive-70
cargo test -p pbs-1
cargo run -p admin-bff

# Optional external G5 adapter (see bots/g5/README.md):
bots/g5/scripts/build.sh
bots/g5/scripts/test.sh

# Optional external Poker Sharingan bridge (see bots/sharingan/README.md):
bots/sharingan/scripts/fetch-upstream.sh
bots/sharingan/scripts/build.sh
bots/sharingan/scripts/test.sh

# Optional external CFR-NLHE-6max adapter (see bots/cfr-nlhe-6max/README.md):
bots/cfr-nlhe-6max/scripts/fetch-upstream.sh
bots/cfr-nlhe-6max/scripts/fetch-assets.sh
bots/cfr-nlhe-6max/scripts/build.sh
bots/cfr-nlhe-6max/scripts/test.sh

# Optional NoRegrets Rust adapter (see bots/noregrets/README.md):
bots/noregrets/scripts/fetch-upstream.sh
bots/noregrets/scripts/build.sh
NOREGRETS_TRAIN_ITERS=30000000 bots/noregrets/scripts/train-blueprint.sh
bots/noregrets/scripts/test.sh
```

The BFF needs its local bot registry configuration; see its README. Keep it bound to localhost.

## Start the full local app

Run one command from the repository root:

```sh
./scripts/dev.sh
```

The script builds the in-repo bot executables (`calling-station`, `aggressive-70`, and `pbs-1`), installs admin-ui dependencies when needed, then starts the Admin BFF and Vite dev server together. The baseline bots and PBS-1 are registered in the Admin UI as selectable seats. Open the Vite URL it prints (normally `http://127.0.0.1:5173`). Stop all services with Ctrl+C. See [`admin-ui/README.md`](admin-ui/README.md) for standalone UI commands and [`admin-bff/README.md`](admin-bff/README.md) for service configuration.

When their locally built binaries/assets are present, `scripts/dev.sh` also registers one seat each for the optional external bots documented below: G5 (`bots/g5`), Poker Sharingan (`bots/sharingan`), CFR-NLHE-6max (`bots/cfr-nlhe-6max`, HU20 by default), and NoRegrets (`bots/noregrets`). For Sharingan it starts a loopback `sharingan-serve` on `127.0.0.1:8090` (override with `SHARINGAN_DEV_PORT`; set `SHARINGAN_API_URL` to use an existing server), and it raises the default BFF bot startup/decision timeouts and `ADMIN_BOT_PREVIOUS_HANDS` for these bots. Set `ADMIN_BOT_REGISTRY` yourself to override the default registry; see each bot README for its recommended table preset.

To run the browser end-to-end test against the real stack:

```sh
cd admin-ui
npm install
npx playwright install chromium
npm run test:e2e
npm run test:unit
```

The browser test starts its own Admin BFF and Vite server on isolated ports with a temporary SQLite database; `npm run test:unit` runs the pure hand-timeline tests with Node's built-in runner. See [`documents/README.md`](documents/README.md) for the project architecture and documentation map, and [`admin-ui/README.md`](admin-ui/README.md) for detailed UI test coverage.

## Project documentation

Current project documentation lives in the [`documents/`](documents/) root, starting with [`documents/README.md`](documents/README.md). Files in [`documents/plans/`](documents/plans/) are initial work/design plans kept for history, not the current contract.
