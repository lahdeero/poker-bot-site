# Admin BFF

`admin-bff` is the local WebSocket service for Poker Matcher. It exposes match/game/hand reads, launches server-registered bot executables, streams public game progress, runs Play-with-bots sessions with a human seat, and runs heads-up Swiss tournaments. It stores data in SQLite (`poker.sqlite` by default) through `matcher` plus tournament tables of its own.

See [`../admin-bff/README.md`](../admin-bff/README.md) for run commands and additional examples. This document summarizes the architecture and current contract.

## Source layout

The service is a single Rust binary in [`../admin-bff/src/main.rs`](../admin-bff/src/main.rs), organized by concern:

- Startup/configuration: `main`, `AppState`, `BotSpec`, `BotRuntimeConfig`, environment parsing and validation.
- WebSocket handling: `ws_handler`, `handle_socket`, request/response envelopes, subscription routing, and broadcast events.
- Bot process adapter: `ProcessAgent`, bounded stdout/stderr readers, `decision_request_json`, `parse_decision_response`, startup/decision deadlines.
- Play-with-bots: `PlaySession`, `PlayShared`, `HumanAgent`, snapshot builders, `play_*` command handlers.
- Match/game/hand queries and sanitization: `list_games`, `get_game`, `list_matches`, `get_match`, `list_hands`, `get_hand`, `list_bots`, `get_bot`, and helpers that strip private fields and derive public stacks.
- Game/match creation: `create_game`, `create_match`, `reserve_game`, and `BroadcastRepository` (a `MatchRepository` implementation that broadcasts progress and bridges Play hooks).
- Tournaments: tournament schema/migrations, `create_tournament`, `list_tournaments`, `get_tournament`, Swiss pairing/standings helpers, `run_tournament*` worker, and `tournaments.changed` broadcasts.
- Unit tests under `mod tests` cover winners/participants, bot directory stats, process limits, hand reads/sanitization, Play flow, and tournament pairing/standings.

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `ADMIN_DB` | `poker.sqlite` | SQLite database path. Matcher migrations run on startup; BFF tournament tables are ensured in the same DB. |
| `ADMIN_BIND` | `127.0.0.1:8080` | Listen address. Keep it on localhost unless an authentication boundary is added. |
| `ADMIN_BOT_REGISTRY` | `[]` | JSON array of registered bot entries (`id`, `name`, `player_id`, `program`, optional `args`, optional `description`). Clients select IDs only; they cannot submit executables or paths. |
| `ADMIN_BOT_STARTUP_TIMEOUT_MS` | `15000` | Milliseconds allowed for process launch/warm-up through the first decision (`1..=3600000`). |
| `ADMIN_BOT_DECISION_TIMEOUT_MS` | `10000` | Milliseconds allowed for each subsequent decision (`1..=3600000`). |
| `ADMIN_BOT_PREVIOUS_HANDS` | `0` | Include the last N completed public hand summaries in `decision_request` (`0..=10`; `0` omits the field). |

At least two registered bots with distinct `player_id` values are required for bot-only games and tournaments. `scripts/dev.sh` builds in-repo bots and sets a broader default registry, raising startup/decision timeouts and `ADMIN_BOT_PREVIOUS_HANDS=10` for the local dev stack.

## WebSocket protocol

Connect to `ws://<ADMIN_BIND>/ws` (default `ws://127.0.0.1:8080/ws`). Every client message is a JSON object with `protocol_version: 1`, a `request_id`, a `type`, and an optional `payload`.

Server replies are one of:

- `{"protocol_version":1,"type":"response","request_id":"...","body":{...}}`
- `{"protocol_version":1,"type":"error","request_id":"...","error":{"code":"...","message":"..."}}`

Common error codes include `invalid_request`, `invalid_json`, `unsupported_version`, `unknown_command`, `unknown_bot`, `not_found`, `stale_turn`, `no_pending_turn`, and `invalid_action`. IDs and chip amounts are unsigned decimal strings. Lists are capped at 100 rows.

### Commands

**Reads**

- `matches.list` / `matches.get` - newest-first match archive; a match groups child `games`, includes `requested_games`, status, timestamps, and a deduplicated `players` array. Each game row includes blinds and `winners` (highest final stacks for completed/stopped games; ties list every leader; undecided games return `[]`).
- `games.list` / `games.get` - single-game reads. `games.get` accepts `game_id`, optional `hand_limit`, and optional `include_hands` (default `true`); `include_hands: false` preserves game/participants/status/match fields but omits `hands`.
- `hands.list` - bounded summary pagination by `game_id`, optional `limit` (default 50, clamped 1-100), and optional `before_hand_number` or `after_hand_number` cursor. Returns summaries in ascending hand order with `hand_number`, `hand_id`, `uuid`, button, cumulative board, awards, pot, final stacks, and `has_older`/`has_newer`. Legacy rows without public hand JSON are omitted.
- `hands.get` - canonical completed-hand detail for `game_id` + `hand_number`: UUID, blinds, seat-ordered `starting_stacks` and `final_stacks`, board, sanitized public events, awards, and revealed completed-hand `hole_cards`. Private event fields are stripped; older rows without persisted cards recover them deterministically from the stored seed, hand number, button, and starting stacks; starting stacks are derived from final stacks/contributions when needed.
- `bots.list` / `bots.get` - registered bot listing (opaque `bot_type` groups entries sharing program+args, trimmed `description`) and per-bot profile with games played, wins (tied highest final stack in completed/stopped games), and up to five recent matches.

**Writes and subscriptions**

- `games.create` / `matches.create` - launch a single game or a grouped match (`games` 1-100, deterministic seed incremented per game). `games.create` attaches its game to a single-game match row.
- `games.subscribe` / `games.unsubscribe` - subscribe the connection to a game's progress events.
- `play.create`, `play.subscribe`, `play.unsubscribe`, `play.act`, `play.continue`, `play.leave` - Play-with-bots lifecycle; see below.
- `tournaments.create`, `tournaments.list`, `tournaments.get` - tournament lifecycle; see below.

### Events

- `games.changed` and `tournaments.changed` are broadcast to all connected clients.
- Subscribed game connections receive `game.updated` (sanitized public state after each bot decision), `hand.completed`, and lifecycle changes.
- Play subscriptions receive full snapshots only over `play.updated` for the matching token-scoped session.
- Disconnecting does not stop a running game. Private hole cards, credentials, executable settings, and legacy Rust debug columns never appear in public game/event snapshots.

## Bot process boundary

`ProcessAgent` keeps one subprocess per player for the duration of a game (`bots` executable plus configured args), with startup and per-decision deadlines. Responses are bounded to 64 KiB; malformed/illegal responses fail the game with a sanitized error. Stderr is drained with bounded reads, control characters stripped, lines truncated to 512 bytes, and at most 8 KiB logged to BFF stderr prefixed by bot ID (never stdout or public DTOs).

Each `decision_request` uses the acting player's scoped observation and additive Protocol v1 public context:

- `hand` - current hand number/ID, button, blinds, starting stacks, and ordered public actions with resulting street totals (including blinds).
- `previous_hands` - optional array of up to `ADMIN_BOT_PREVIOUS_HANDS` (max 10) completed public hand summaries in chronological order.

Neither field contains hole cards, private showdown ranks, or engine handles; only the acting player's own `observation.players[].hole_cards` is present. Exact shapes live in [`protocol/protocol-v1.schema.json`](protocol/protocol-v1.schema.json) with fixtures in [`protocol/fixtures/context-cases.json`](protocol/fixtures/context-cases.json). Bot behavior rules are in [`bots.md`](bots.md).

## Play with bots

`play.create` starts a single-game match where seat 0 is the local human (**You**) and 1-5 registered bots fill other seats. It accepts `bot_ids` (1-5 unique registered IDs), optional `initial_stack` (default `"200"`), `small_blind`/`big_blind` (defaults `"1"`/`"2"`), and optional decimal-string `seed`. Sessions are open-ended (no max hands; legacy `hands` is ignored) and end when the user leaves or fewer than two players have chips. The response returns `game_id`, `match_id`, `play_id`, human `player_id`, and a one-time capability `token`. The human player ID is allocated from the 1,000,001+ range and stored with player kind `human` so completed-hand snapshots keep the **You** seat identifiable.

- `HumanAgent` implements Matcher's `PlayerAgent`. On the human's turn it publishes a full snapshot with `turn` (request ID + decimal-string legal actions), blocks until `play.act` or `play.leave`, and validates action shape/bounds; `poker-core` remains authoritative.
- Matcher's defaulted `before_hand` hook gates Play games between hands until `play.continue` (Admin UI sends it automatically after a brief result display) or `play.leave`. `StopReason::PlayerLeft` ends with game status `stopped` and `stop_reason: "player_left"`.
- `play.subscribe` (`game_id`, `token`) validates the session capability and registers targeted updates, returning the current snapshot for refresh/reconnect. `play.unsubscribe` removes registration without stopping the game.
- `play.act` accepts `fold`, `check`, `call`, `all_in`, `bet`/`raise_to` with decimal `total`; stale/duplicate requests return `stale_turn`/`no_pending_turn`, invalid actions return `invalid_action` and re-send current state.
- `play.continue` releases the between-hands gate; `play.leave` folds a pending turn, stops before the next hand or at a boundary, and preserves completed hands.
- `play.updated` contains the full `PlayState` snapshot (status, hand/board/pot/blinds, seats, actions, `hero.hole_cards`, optional turn/result/pending gate). Active snapshots expose only the hero's cards; result snapshots reveal opponent cards only after showdown or all-in; fold wins expose only hero cards. The global event channel never carries Play snapshots. The token is a localhost capability, not an account boundary.

Play games are persisted as normal games/matches/hands and remain readable through the archive and hand viewer after the session ends.

## Tournaments

`tournaments.create` accepts optional `bot_ids` (defaults to every registered bot), optional `format`/`type` (only `"swiss"` accepted), optional `rounds` (1-100, default 3), and optional game settings (`hands` default 20, `initial_stack` default `"200"`, blinds `"1"`/`"2"`, optional seed). At least two unique registered bots are required.

- The runner plays heads-up Swiss rounds with a bye for odd fields. Pairings avoid rematches where possible and create normal stored matches/games with deterministic seeds derived from tournament seed/round/board, so every game is readable via `games.get`, `hands`, and `matches.list`.
- Standings award 1 point per win or bye and 0.5 per draw, with Buchholz, wins, and net chips as tiebreaks. The worker waits for a round's games before pairing the next round and marks the tournament failed if a game fails.
- `tournaments.list` returns newest-first summaries with entrants, standings, and progress; `tournaments.get` adds round pairings/results/game IDs. Mutations broadcast `tournaments.changed`.
- BFF startup marks interrupted tournaments failed while preserving completed games. Tournament state lives in `tournaments`, `tournament_entrants`, and `tournament_pairings`.

## Current limits

- No authentication; intended for local use only.
- Bot subprocess I/O is synchronous inside a game worker thread; decisions in one game are sequential.
- Progress is emitted per decision and completed hand. Games, Play sessions, and tournaments are not resumable across a BFF crash, though completed hands/games remain readable and Play can pause/reconnect while the BFF is alive.
- Legacy games created before structured public hand summaries remain listable, but old debug-only hand rows are omitted from public hand reads.

## Tests

Run `cargo test -p admin-bff` from the repository root. The crate's unit tests cover match/game winner logic, player/participant deduplication, bot directory stats, decision context serialization and bounded history, bot startup/timeouts/stderr sanitization, hand pagination/detail/legacy recovery, Play validation/flow/privacy/leave, and tournament pairing/standings/validation.
