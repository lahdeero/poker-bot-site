# Admin BFF

Local real-time WebSocket boundary for Poker Matcher. It binds to `127.0.0.1:8080` by default and stores games in `poker.sqlite`.

## Run

Configure the server-side bot registry as JSON. Each registry ID maps to an executable and argument vector; clients can choose IDs but cannot submit commands or paths.

```sh
export ADMIN_DB="$PWD/poker.sqlite"
export ADMIN_BOT_REGISTRY='[{"id":"calling-station-a","name":"Calling Station A","player_id":101,"program":"../target/release/calling-station","args":[]},{"id":"calling-station-b","name":"Calling Station B","player_id":102,"program":"../target/release/calling-station","args":[]},{"id":"aggressive-70-a","name":"Aggressive 70 A","player_id":201,"program":"../target/release/aggressive-70","args":[]},{"id":"aggressive-70-b","name":"Aggressive 70 B","player_id":202,"program":"../target/release/aggressive-70","args":[]}]'
cargo run
```

At least two registered bots with distinct `player_id` values are required to create a game. Registering two seats per executable lets the Admin UI show each bot type as one selectable group; the example above exposes both in-repo bots. `ADMIN_BIND` can override the address; keep it on localhost unless an authentication and deployment boundary is added.

Optional bot runtime settings are parsed/validated at startup (invalid or out-of-range values fail the BFF before matches start):

| Variable | Default | Range | Meaning |
| --- | --- | --- | --- |
| `ADMIN_BOT_STARTUP_TIMEOUT_MS` | `15000` | `1..=3600000` | Milliseconds allowed for process launch/warm-up through the first decision response. |
| `ADMIN_BOT_DECISION_TIMEOUT_MS` | `10000` | `1..=3600000` | Milliseconds allowed for each subsequent decision response. |
| `ADMIN_BOT_PREVIOUS_HANDS` | `0` | `0..=10` | Include the last N completed public hand summaries as `previous_hands`; `0` omits the field entirely. |

On a deadline or startup failure the BFF terminates the bot process and fails the game with a sanitized error; responses are capped at 64 KiB. Bot stderr is drained with bounded reads, control characters are stripped, lines are truncated to 512 bytes, and at most 8 KiB is logged to the BFF server stderr prefixed by bot ID (never stdout or public events/DTOs).

## WebSocket protocol

Connect to `ws://127.0.0.1:8080/ws`. Every client message has `protocol_version: 1`, a `request_id`, a `type`, and an optional `payload`.

```json
{"protocol_version":1,"request_id":"r1","type":"games.list","payload":{"limit":50,"offset":0}}
{"protocol_version":1,"request_id":"r2","type":"bots.list"}
{"protocol_version":1,"request_id":"r3","type":"games.create","payload":{"bot_ids":["calling-station-a","calling-station-b"],"hands":20,"initial_stack":"500","small_blind":"1","big_blind":"2"}}
{"protocol_version":1,"request_id":"r4","type":"games.subscribe","payload":{"game_id":"42"}}
```

Commands are `games.list`, `matches.list`, `matches.get`, `games.get`, `bots.list`, `games.create`, `matches.create`, `games.subscribe`, and `games.unsubscribe`. Lists are capped at 100. `games.list` accepts `status`, `limit`, and numeric `offset`. `matches.list` accepts the same filtering and pagination, and returns each match with its child games grouped in `games`. `matches.get` accepts `match_id` and returns that match with its child games. Each game row in a match includes a `winners` array with `player_id` and `name` for the highest final stack in a completed or stopped game; queued, running, and failed games return an empty array, and tied chip leaders are all listed in `winners`. `games.get` accepts `game_id` and `hand_limit`.

`matches.create` accepts the same game settings as `games.create`, plus `games` (1–100). It
creates one row in `matches`, reserves the requested game rows with that `match_id`, and returns
`match_id` and `game_ids`. A supplied seed is incremented for each game. `games.create` remains
available for a single game and attaches it to its own match record. On startup, the BFF attaches
any older ungrouped games to single-game match records so matches keep distinct IDs.

The server sends correlated `response` or `error` envelopes. Subscribers receive `game.updated` messages with a sanitized public state after each bot decision, `hand.completed` after settlement, and lifecycle changes. Disconnecting does not stop a game. IDs and chip quantities are decimal strings in DTOs. `bots.list` includes an opaque `bot_type` key so clients can group registry entries that use the same executable and arguments; it does not expose executable settings. Public data omits hole cards, executable settings, and legacy Rust debug columns.

Bot executables must implement Protocol v1 JSON Lines as described in `../documents/plans/Bot Standard Structure Plan.md`. The BFF keeps one process alive per player for a game, applies every response through Matcher/poker-core, and stops the process when the game ends.

Every `decision_request` includes the additive Protocol v1 `hand` object (hand number/ID, button, blinds, starting stacks, ordered public actions with street-total contributions, including blinds). When `ADMIN_BOT_PREVIOUS_HANDS` is greater than zero it also includes `previous_hands`, the last N completed public hand summaries in chronological order (hand metadata, final board, ordered actions, awards, final stacks), capped at 10. Neither field contains hole cards, private showdown ranks, or engine handles; only the acting player's own `observation.players[].hole_cards` is present. Existing bots safely ignore the optional fields. Exact shapes are in `../documents/protocol/protocol-v1.schema.json` with fixtures in `../documents/protocol/fixtures/context-cases.json`.

## Current limits

- The service has no authentication and is intended for local use only.
- Legacy games created before structured hand summaries were added remain listable, but their old debug-only hand rows are omitted from public hand reads.
- Bot subprocess I/O is synchronous inside a game worker thread; deadlines bound waiting per decision, but other players' decisions in the same game are sequential.
- Progress is emitted at each bot decision and after each completed hand. Games are not resumable after a server crash.
