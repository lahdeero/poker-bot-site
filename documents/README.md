# Project documentation

This directory is the current source of truth for how the Poker Bot Site is structured and how its parts behave. Files in the `documents/` root describe the implemented system. Files in [`plans/`](plans/) are initial work and design documents written before or during implementation; treat them as historical context, not current documentation.

## Documentation map

- [`admin-bff.md`](admin-bff.md) - WebSocket service, protocol, bot processes, Play sessions, tournaments, and SQLite access.
- [`admin-ui.md`](admin-ui.md) - React routes, pages, shared components, live socket client, and UI conventions.
- [`matcher.md`](matcher.md) - multi-hand orchestration, public context, SQLite schema, examples, and tests.
- [`poker-core.md`](poker-core.md) - deterministic Hold'em rules engine, module layout, and invariants.
- [`bots.md`](bots.md) - bot development contract, privacy rules, repository inventory, and compatibility expectations.
- [`calling-station.md`](calling-station.md) - minimal reference bot.
- [`protocol/`](protocol/) - machine-readable Protocol v1 schema and conformance fixtures (`protocol-v1.schema.json`, `fixtures/context-cases.json`).

Project-wide context:

- [`../README.md`](../README.md) - quick start, package list, and common commands.
- [`../GLOSSARY.md`](../GLOSSARY.md) - shared terminology and UI/backend naming conventions.
- Package READMEs (`../poker-core/README.md`, `../matcher/README.md`, `../admin-bff/README.md`, `../admin-ui/README.md`, and per-bot READMEs) hold package-specific run and build details.

## Architecture at a glance

```text
admin-ui (React, Vite)
  | WebSocket protocol v1 (requests, responses, events)
  v
admin-bff (Rust, Axum WebSocket on 127.0.0.1:8080)
  |-- process adapter (JSON Lines over stdin/stdout) --> registered bot executables
  |-- Play sessions (HumanAgent seat, token-scoped play.updated channel)
  |-- Tournament runner (Swiss pairings, creates matches/games)
  v
matcher (Rust crate)
  |--> poker-core (rules, legal actions, evaluation, settlement)
  v
SQLite database (default poker.sqlite): matches, games, players, hands, tournaments
```

- `poker-core` owns Hold'em rules, card evaluation, betting legality, chip arithmetic, and settlement.
- `matcher` runs seeded multi-hand games through `PlayerAgent`s, builds bounded public hand context, and persists rows in SQLite.
- `admin-bff` is the local transport and DTO boundary. It serves the WebSocket API, launches registered bot processes, exposes completed-hand data with private fields stripped, and adds Play-with-bots and tournament orchestration.
- `admin-ui` presents matches, bots, hand replay, Play tables, and tournaments; it never computes authoritative poker rules.
- Bots under `bots/` are standalone Protocol v1 executables. The BFF registry controls which executables can be launched.

## Repository map

```text
.
|-- AGENTS.md                 Agent working rules and documentation policy
|-- README.md                 Project overview and common commands
|-- GLOSSARY.md               Shared terminology
|-- Cargo.toml / Cargo.lock   Rust workspace and shared dependency lockfile
|-- poker-core/               Rules engine crate (src/, tests/, examples/)
|-- matcher/                  Orchestration and persistence crate (src/lib.rs, tests/, examples/)
|-- admin-bff/                WebSocket service (src/main.rs, README.md)
|-- admin-ui/                 React app (src/, tests/, e2e/, README.md)
|-- bots/
|   |-- calling-station/      Minimal Rust Protocol v1 bot
|   |-- aggressive-70/        Rust loose-aggressive bot
|   |-- pbs-1/                Rust blueprint/search/adaptive bot
|   |-- g5/                   External C#/.NET adapter + bootstrap scripts
|   |-- sharingan/            External HTTP bridge + Rust bridge crate
|   |-- cfr-nlhe-6max/        External Python adapter + scripts
|   `-- noregrets/            External Rust upstream patch + scripts
|-- documents/                Current documentation (this directory) + protocol/
|   `-- plans/                Initial work/design plans (historical)
|-- scripts/dev.sh            Builds in-repo bots and starts BFF + Vite UI
`-- tournaments/              Archived tournament run reports/CSV artifacts
```

Generated/local paths such as `target/`, `admin-ui/node_modules/`, `admin-ui/dist/`, `poker.sqlite`, `playwright-report/`, and `test-results/` are not source.

## Main data model

SQLite schema is created by `matcher` migrations; the BFF adds tournament tables in the same database.

- `matches` - user-facing match grouping (`status`, `requested_games`, timestamps).
- `games` - individual multi-hand game (`status`, `requested_hands`, `completed_hands`, blinds, `initial_stack`, `seed`, `stop_reason`, `failure_message`, `match_id`).
- `players` - stable player identities (`id`, `name`, `kind`; `agent` or `human`).
- `game_players` - seat membership, starting/final stacks, chip deltas.
- `hands` - one row per completed hand with `uuid` and versioned public JSON summary (`public_json`); legacy debug columns stay private and are never exposed by the BFF.
- `tournaments`, `tournament_entrants`, `tournament_pairings` - Swiss tournament setup, entrants, pairings, and links to generated games.

A Play session is stored as a normal single-game match (`human` player kind marks the **You** seat) with open-ended requested hands and ends with status `stopped` and stop reason `player_left` on leave. See [`../GLOSSARY.md`](../GLOSSARY.md) for match/game wording.

## Where changes belong

| Change area | Primary locations |
| --- | --- |
| Poker rules, legality, evaluation, settlement | `poker-core/src`, `poker-core/tests` |
| Seeded orchestration, bot agent contract, persistence | `matcher/src`, `matcher/tests` |
| Protocol v1 wire shape and fixtures | `documents/protocol/`, `matcher/src/lib.rs`, tests in `matcher/tests` and bot packages |
| BFF commands, events, registry, bot process I/O | `admin-bff/src/main.rs` |
| Play sessions, human seat, snapshots | `admin-bff/src/main.rs`, `admin-ui/src/play`, `admin-ui/src/api.ts` |
| Tournaments API and worker | `admin-bff/src/main.rs`, `admin-ui/src/tournaments` |
| UI routes, viewer, tables, controls | `admin-ui/src` |
| Bot strategy/protocol implementation | `bots/<bot>/` |

## Common commands

```sh
# Rust checks
cargo test -p poker-core
cargo test -p matcher
cargo test -p admin-bff
cargo test -p aggressive-70
cargo test -p pbs-1

# Run the full local app (builds in-repo bots, starts BFF + Vite)
./scripts/dev.sh

# UI checks
cd admin-ui
npm run test:unit
npm run test:e2e
npm run build
```

## Documentation policy

- Update the relevant file in the `documents/` root (and package README when run commands change) whenever behavior, routes, protocol shape, schema, or repository structure changes.
- Save new plans in `documents/plans/` before implementation that needs a plan. Plans are initial work documents only; once work lands, record the current truth in the root documents listed above.
- Do not rely on a plan as the current contract. Prefer the root documentation and `documents/protocol/` artifacts, and update them rather than only editing an old plan.
- Commit completed documentation/code changes before marking a task done, staging only the files changed for that task and using the `(AI)` commit suffix required by [`../AGENTS.md`](../AGENTS.md).
