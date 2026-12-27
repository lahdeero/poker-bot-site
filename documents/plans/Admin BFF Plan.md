# Admin BFF Plan

## Purpose

Provide a local administration boundary for browsing persisted poker games, creating games from server-registered bots, and watching game progress in real time. The BFF owns transport and DTOs; `matcher` owns game orchestration and persistence, and `poker-core` remains the only rules authority.

## Current baseline

- `poker-core` provides deterministic Hold'em rules and player-scoped views.
- `matcher` runs seeded multi-hand games, accepts runtime `PlayerAgent`s, and stores players, games, game participants, hands, outcomes, and event summaries in SQLite.
- `matcher::SqliteRepository` currently has write operations plus player registration/name lookup. Its database schema has no public read API.
- `bots/calling-station` implements the one-request-per-turn JSON Lines bot protocol. Matcher does not yet have a subprocess adapter.
- There is no root Cargo workspace or web service.
- The current implementation has a root Cargo workspace and WebSocket service; this historical baseline is superseded by the implementation phases below.
- The Admin UI plan's polling-only behavior is superseded by the requested real-time WebSocket interaction. The UI can use one WebSocket for list/detail requests, subscriptions, game creation, and pushed updates.

## First-version behavior

- Serve a same-origin WebSocket endpoint at `/ws` from a local Axum service.
- Accept versioned JSON commands to list games, read a game and its hands, list launchable bots, create a game, subscribe to game updates, and unsubscribe.
- Return versioned JSON responses with decimal strings for IDs and chip quantities. Bound list sizes and validate all game parameters and bot IDs on the server.
- Source bot registrations from server-owned startup configuration (`ADMIN_BOT_REGISTRY` JSON). Clients send registered bot IDs only; they never send executable paths or arguments.
- Accept game creation promptly, persist the game before execution, and run it in a background worker. Push list invalidations and game progress to subscribed clients as lifecycle and hand records change.
- Publish public game/hand DTOs only. Do not expose private in-progress hole cards, agent protocol payloads, executable configuration, or raw database debug text; completed-hand detail may expose revealed `hole_cards` for local hand review.
- Bind to localhost by default. Authentication and non-local deployment are out of scope until an explicit deployment boundary is defined.

## WebSocket v1 messages

Client commands use `{ "protocol_version": 1, "request_id": "...", "type": "...", "payload": {} }`.

Supported command types:

- `games.list`: optional status filter, bounded limit, and numeric offset.
- `matches.list`: optional status filter, bounded limit, and numeric offset; returns match rows with their child games grouped under each match.
- `matches.get`: match ID; returns the match record with its child games for the match detail view, plus a deduplicated `players` list of every participant across the match's games.
- Match game rows include `winners` with `player_id` and `name` for the highest final stack in completed or stopped games, so the UI can show per-game winners and count game wins per player.
- `games.get`: game ID and bounded hand limit.
- `bots.list`: server-registered launchable bots.
- `games.create`: bot IDs, requested hands, initial stack, blinds, and optional seed.
- `games.subscribe` / `games.unsubscribe`: subscribe to or stop receiving updates for one game.

Server messages include `response`, `error`, `games.changed`, `game.updated`, and `hand.completed`. Every response correlates by request ID. Errors have stable codes and optional field messages. A newly connected client may request a list snapshot before subscribing; subscription emits a game snapshot before later updates so progress is not lost between request and subscription.

## Data and execution boundaries

- Game statuses exposed to clients: `queued`, `running`, `completed`, `stopped`, and `failed`.
- Game list order is creation time descending with an ID tie-breaker; every query has a bounded maximum page size.
- Game and hand data use stable DTOs, not Rust `Debug` strings. Public hand history includes hand number, button, board when available, awards, and a sanitized ordered event/action summary.
- Existing Matcher schema currently stores result/event debug text and omits the board as a column. BFF reads must avoid making that debug format a permanent wire contract. Prefer adding structured serialization and read support in Matcher before returning detailed history.
- A background worker owns each started game. Start failures and agent failures result in a terminal failed status with a sanitized message. The service must not claim resumability after process restart without a durable agent/deck checkpoint.
- One process may run several games, but access to each SQLite connection must be serialized. WebSocket disconnects do not cancel games.
- Background game workers require `PlayerAgent` implementations to be `Send`. The poker rules crate is named `poker-core` so its dependency does not shadow Rust's standard `core` crate used by Tokio's main macro.

## Implementation phases

1. Implement versioned WebSocket command/event DTOs and the Axum local server.
2. Add bounded game, participant, and hand reads, returning structured public data from the shared SQLite store.
3. Add a server-side bot registry and process adapter for the existing JSON Lines protocol.
4. Add background game creation and status/progress fan-out to WebSocket subscribers.
5. Document configuration, local run instructions, protocol examples, and the localhost security boundary.

## Acceptance criteria

- A WebSocket client can list all persisted games and read game/hand details using bounded, stable DTOs.
- A client can create an asynchronous game by registered bot IDs and receive the new game ID/status promptly.
- Clients subscribed to a game receive lifecycle and progress updates without polling; disconnecting does not stop the game.
- Public history never includes private hole cards or raw Rust debug strings.
- Invalid requests receive correlated structured errors, and unknown bot IDs or invalid game settings cannot start a game.
- The service binds to localhost by default and has documented local configuration.
