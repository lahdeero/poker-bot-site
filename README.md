# Poker Bot Site

A local Texas Hold'em bot match runner with an administration interface.

## Packages

- [`poker-core`](poker-core/README.md): deterministic Hold'em rules and hand evaluation.
- [`matcher`](matcher/README.md): seeded multi-hand matches and SQLite persistence.
- [`calling-station`](bots/calling-station/README.md): example check-or-call bot using JSON Lines.
- [`admin-bff`](admin-bff/README.md): local WebSocket service for games and bot processes.
- [`admin-ui`](admin-ui/README.md): React admin UI for the BFF.

## Rust workspace

All Rust packages share the root workspace and `Cargo.lock`:

```sh
cargo test -p poker-core
cargo run -p matcher --example play_game
cargo build -p calling-station --release
cargo run -p admin-bff
```

The BFF needs its local bot registry configuration; see its README. Keep it bound to localhost.

## Start the full local app

Run one command from the repository root:

```sh
./scripts/dev.sh
```

The script builds the example bot, installs admin-ui dependencies when needed, then starts the Admin BFF and Vite dev server together. Open the Vite URL it prints (normally `http://127.0.0.1:5173`). Stop both services with Ctrl+C. See [`admin-ui/README.md`](admin-ui/README.md) for standalone UI commands and [`admin-bff/README.md`](admin-bff/README.md) for service configuration.

## Project notes

Plans and design notes live in [`documents/plans/`](documents/plans/).
