# Admin BFF

Local real-time WebSocket boundary for Poker Matcher. It binds to `127.0.0.1:8080` by default and stores games in `poker.sqlite`.

## Run

Configure the server-side bot registry as JSON. Each registry ID maps to an executable and argument vector; clients can choose IDs but cannot submit commands or paths.

```sh
export ADMIN_DB="$PWD/poker.sqlite"
export ADMIN_BOT_REGISTRY='[{"id":"calling-station-a","name":"Calling Station A","player_id":101,"program":"../target/release/calling-station","args":[]},{"id":"calling-station-b","name":"Calling Station B","player_id":102,"program":"../target/release/calling-station","args":[]}]'
cargo run
```

At least two registered bots with distinct `player_id` values are required to create a game. `ADMIN_BIND` can override the address; keep it on localhost unless an authentication and deployment boundary is added.

## WebSocket protocol

Connect to `ws://127.0.0.1:8080/ws`. Every client message has `protocol_version: 1`, a `request_id`, a `type`, and an optional `payload`.

```json
{"protocol_version":1,"request_id":"r1","type":"games.list","payload":{"limit":50,"offset":0}}
{"protocol_version":1,"request_id":"r2","type":"bots.list"}
{"protocol_version":1,"request_id":"r3","type":"games.create","payload":{"bot_ids":["calling-station-a","calling-station-b"],"hands":20,"initial_stack":"500","small_blind":"1","big_blind":"2"}}
{"protocol_version":1,"request_id":"r4","type":"games.subscribe","payload":{"game_id":"42"}}
```

Commands are `games.list`, `matches.list`, `games.get`, `bots.list`, `games.create`, `matches.create`, `games.subscribe`, and `games.unsubscribe`. Lists are capped at 100. `games.list` accepts `status`, `limit`, and numeric `offset`. `matches.list` accepts the same filtering and pagination, and returns each match with its child games grouped in `games` (legacy ungrouped games appear as single-game entries). `games.get` accepts `game_id` and `hand_limit`.

`matches.create` accepts the same game settings as `games.create`, plus `games` (1–100). It
creates one row in `matches`, reserves the requested game rows with that `match_id`, and returns
`match_id` and `game_ids`. A supplied seed is incremented for each game. `games.create` remains
available for callers that want one ungrouped game.

The server sends correlated `response` or `error` envelopes. Subscribers receive `game.updated` messages with a sanitized public state after each bot decision, `hand.completed` after settlement, and lifecycle changes. Disconnecting does not stop a game. IDs and chip quantities are decimal strings in DTOs. `bots.list` includes an opaque `bot_type` key so clients can group registry entries that use the same executable and arguments; it does not expose executable settings. Public data omits hole cards, executable settings, and legacy Rust debug columns.

Bot executables must implement Protocol v1 JSON Lines as described in `../documents/plans/Bot Standard Structure Plan.md`. The BFF keeps one process alive per player for a game, applies every response through Matcher/poker-core, and stops the process when the game ends.

## Current limits

- The service has no authentication and is intended for local use only.
- Legacy games created before structured hand summaries were added remain listable, but their old debug-only hand rows are omitted from public hand reads.
- A bot decision can block its worker while waiting on the subprocess; the first version does not configure a per-decision deadline.
- Progress is emitted at each bot decision and after each completed hand. Games are not resumable after a server crash.
