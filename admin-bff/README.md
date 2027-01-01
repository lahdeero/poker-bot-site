# Admin BFF

Local real-time WebSocket boundary for Poker Matcher. It binds to `127.0.0.1:8080` by default and stores games in `poker.sqlite`.

## Run

Configure the server-side bot registry as JSON. Each registry ID maps to an executable and argument vector; clients can choose IDs but cannot submit commands or paths. Entries may include an optional `description` string for the Bots directory; omit it for a safe fallback.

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
{"protocol_version":1,"request_id":"r2b","type":"bots.get","payload":{"bot_id":"calling-station-a"}}
{"protocol_version":1,"request_id":"r3","type":"games.create","payload":{"bot_ids":["calling-station-a","calling-station-b"],"hands":20,"initial_stack":"500","small_blind":"1","big_blind":"2"}}
{"protocol_version":1,"request_id":"r4","type":"games.subscribe","payload":{"game_id":"42","include_hands":false}}
{"protocol_version":1,"request_id":"r5","type":"hands.list","payload":{"game_id":"42","limit":50,"before_hand_number":101}}
{"protocol_version":1,"request_id":"r6","type":"hands.get","payload":{"game_id":"42","hand_number":42}}
```

Commands are `games.list`, `matches.list`, `matches.get`, `games.get`, `hands.list`, `hands.get`, `bots.list`, `bots.get`, `games.create`, `matches.create`, `tournaments.list`, `tournaments.get`, `tournaments.create`, `games.subscribe`, `games.unsubscribe`, `play.create`, `play.subscribe`, `play.unsubscribe`, `play.act`, `play.continue`, and `play.leave`. Lists are capped at 100. `bots.list` returns `id`, `name`, `player_id`, opaque `bot_type`, and trimmed `description` for every registered bot. `bots.get` accepts `bot_id` and returns `{bot, stats, recent_matches}`: `stats.games` counts distinct games the bot's player participated in, `stats.wins` counts completed or stopped games where that player tied for highest final stack (matching `winners`), and `recent_matches` returns at most five newest matches containing the bot with their status, timestamps, and that bot's `games` and `wins`. Unknown bot IDs return `unknown_bot`; missing or empty `bot_id` returns `invalid_request`. `games.list` accepts `status`, `limit`, and numeric `offset`. `matches.list` accepts the same filtering and pagination, and returns each match with its child games grouped in `games`. `matches.get` accepts `match_id` and returns that match with its child games. Each match also includes a `players` array with every participant across its games (`player_id` and `name`, deduplicated and ordered by seat). Each game row in a match includes its `small_blind` and `big_blind` decimal strings plus a `winners` array with `player_id` and `name` for the highest final stack in a completed or stopped game; queued, running, and failed games return an empty array, and tied chip leaders are all listed in `winners`. `games.get` accepts `game_id`, `hand_limit`, and optional `include_hands` (default `true`); `games.subscribe` accepts `game_id` and optional `include_hands`. With `include_hands: false`, the snapshot omits the `hands` field while keeping game, participants, partial, failure, and match fields intact. Each participant includes an `is_human` boolean persisted from the player's kind; Play sessions mark their **You** seat as human so the completed-hand viewer can anchor it bottom-middle like the live table.

`uuid` is the unique database-backed hand identifier (UUID v4) and is also included in `games.get` hand snapshots and live `hand.completed` events. `hands.list` accepts `game_id`, optional `limit` (default 50, clamped 1–100), and an optional `before_hand_number` or `after_hand_number` cursor (not both). With no cursor it returns the latest page; `before_hand_number` pages toward older hands and `after_hand_number` pages forward toward newer hands. Summaries are returned in ascending `hand_number` order and include `hand_number`, `hand_id`, `uuid`, `button_player_id`, cumulative `board`, `awards`, decimal-string `pot`, and `final_stacks` (`{player_id, seat, stack}`). Responses include bounded `has_older` and `has_newer` flags computed with indexed lookups rather than unbounded counts. Rows without stored public hand JSON (legacy hands) are omitted consistently. `hands.get` accepts `game_id` and `hand_number` and returns `{hand}` with `hand_number`, `hand_id`, `uuid`, `button_player_id`, `small_blind`, `big_blind`, seat-ordered `starting_stacks` and `final_stacks` (`{player_id, seat, stack}`), cumulative `board`, ordered public `events`, `awards`, and revealed completed-hand `hole_cards` (`{player_id, cards}`). Private fields inside events are stripped; when a stored hand predates persisted `hole_cards`, the BFF recovers the revealed hole cards deterministically from the game seed, hand number, button, and starting stacks. `starting_stacks` is derived server-side from final stacks, event contributions, and award shares (including split pots) so older stored rows remain readable. Unknown games or missing/legacy hands return `not_found`; malformed IDs, cursors, limits, or missing required fields return `invalid_request`.

`matches.create` accepts the same game settings as `games.create`, plus `games` (1–100). It
creates one row in `matches`, reserves the requested game rows with that `match_id`, and returns
`match_id` and `game_ids`. A supplied seed is incremented for each game. `games.create` remains
available for a single game and attaches it to its own match record. On startup, the BFF attaches
any older ungrouped games to single-game match records so matches keep distinct IDs.

The server sends correlated `response` or `error` envelopes. Subscribers receive `game.updated` messages with a sanitized public state after each bot decision, `hand.completed` after settlement, and lifecycle changes. Disconnecting does not stop a game. IDs and chip quantities are decimal strings in DTOs. `bots.list` includes an opaque `bot_type` key so clients can group registry entries that use the same executable and arguments, plus optional description text; it does not expose executable settings. Live game state, bot observations, summaries, and decision contexts omit hole cards; completed-hand detail reads include revealed `hole_cards` for local review, and executable settings and legacy Rust debug columns stay omitted.

Bot executables must implement Protocol v1 JSON Lines as described in `../documents/bots.md` and `../documents/protocol/protocol-v1.schema.json`. The BFF keeps one process alive per player for a game, applies every response through Matcher/poker-core, and stops the process when the game ends.

Every `decision_request` includes the additive Protocol v1 `hand` object (hand number/ID, button, blinds, starting stacks, ordered public actions with street-total contributions, including blinds). When `ADMIN_BOT_PREVIOUS_HANDS` is greater than zero it also includes `previous_hands`, the last N completed public hand summaries in chronological order (hand metadata, final board, ordered actions, awards, final stacks), capped at 10. Neither field contains hole cards, private showdown ranks, or engine handles; only the acting player's own `observation.players[].hole_cards` is present. Existing bots safely ignore the optional fields. Exact shapes are in `../documents/protocol/protocol-v1.schema.json` with fixtures in `../documents/protocol/fixtures/context-cases.json`.

## Tournaments

The Admin UI **Tournaments** link opens `/tournaments`. `tournaments.create` accepts optional `bot_ids` (defaults to every registered bot when omitted or empty), optional `format` (or `type`, default `"swiss"`; only Swiss is accepted right now), optional `rounds` (1–100, default 3), and optional game settings `hands` (default 20), `initial_stack` (default `"200"`), `small_blind`/`big_blind` (defaults `"1"`/`"2"`), and `seed`. At least two unique registered bots are required; they play heads-up Swiss rounds with a bye when the field is odd. Each pairing creates a normal stored match/game with a deterministic seed from the tournament seed, round, and board, so every game remains readable through `games.get`, the hand viewer, and `matches.list`. The tournament worker waits for each round's games before pairing the next round and marks the tournament failed if a game fails. `tournaments.list` returns newest-first summaries with entrants, standings, and progress; `tournaments.get` accepts `tournament_id` and adds round-by-round pairings, results, and game IDs. Standings award 1 point per win or bye and 0.5 per draw, with Buchholz, wins, and net chips as tiebreaks. Mutations broadcast `tournaments.changed` alongside existing game events. Tournaments interrupted by a BFF restart are marked failed; completed games remain readable.

## Play with bots

`play.create` starts a single-game match where seat 0 is the local human (**You**) and 1–5 selected registered bots fill the remaining seats. It accepts `bot_ids` (unique, required, resolved from `ADMIN_BOT_REGISTRY`, 1–5 entries), `initial_stack` (default `"200"`), `small_blind`/`big_blind` (defaults `"1"`/`"2"`), and an optional decimal-string `seed`; Play sessions have no max-hands setting and continue until the user leaves or fewer than two players have chips (a legacy `hands` field is ignored). It returns `{accepted, game_id, match_id, play_id, player_id, token}`; the human player ID is allocated from the reserved 1,000,001+ range and never collides with registry or stored players, and its player row is stored with kind `human` so completed-hand snapshots keep the **You** seat identifiable after the session ends. The token is returned only in this response and is never included in snapshots, logs, or persisted hand data.

A Play session uses a BFF-side `HumanAgent` implementing Matcher's `PlayerAgent`. When it is the human's turn, `HumanAgent` publishes a full `PlayState` snapshot with `turn` (request ID plus decimal-string `legal_actions`), blocks until `play.act` delivers an action or `play.leave` cancels with a fold, and validates the submitted action shape/bounds before returning it to Matcher; poker-core remains authoritative. Matcher's new defaulted `MatchRepository::before_hand` hook blocks only Play games at the between-hands result until `play.continue` (the Admin UI requests it automatically after a brief result display) or `play.leave`, and Matcher's cooperative `PlayerAgent::take_leave_request` plus `StopReason::PlayerLeft` stop after the current hand settles. Play games are persisted as normal `games`/`hands` rows; Play sessions are open-ended and end only on leave or when fewer than two players have chips. Leaving stores game status `stopped` with `stop_reason` `player_left` (never `failed`) and completed hands stay readable. Existing bot-only games and Protocol v1 messages are unchanged.

- `play.subscribe` (`game_id`, `token`) validates the session capability, registers that WebSocket connection for targeted updates, and returns `{state}` with the current full snapshot so refresh/reconnect restores the table and pending turn.
- `play.unsubscribe` (`game_id`) removes that connection's registration without stopping the game.
- `play.act` (`game_id`, `token`, `request_id`, `action`) requires the matching pending turn, accepts `fold`, `check`, `call`, `all_in`, `bet`/`raise_to` with a decimal-string `total`, and rejects stale/duplicate requests with `stale_turn` or `no_pending_turn` and bad actions with `invalid_action` (the pending turn stays open and the current state is re-sent).
- `play.continue` (`game_id`, `token`) releases the between-hands gate (the Admin UI sends it automatically, with no manual `Next hand` button); `play.leave` (`game_id`, `token`) folds any pending human turn, stops before the next hand or at the boundary, and preserves completed hands.
- `play.updated` is sent only to sockets subscribed with that session token. It contains the full `PlayState` snapshot (`status`, hand/board/pot/blinds, seat stacks/contributions/folds/all-ins, button/actor, public actions, `hero.hole_cards`, optional `turn`, optional `result` with awards/winners/revealed cards, and `pending_next_hand`). Active snapshots never contain opponent hole cards. On result snapshots, opponent hole cards are included only when the hand reached showdown or an all-in; fold wins expose only the hero's cards. The global `events` broadcast continues to carry only public game events and never grants access to Play snapshots. The token is a localhost capability, not an account boundary.

## Current limits

- The service has no authentication and is intended for local use only.
- Legacy games created before structured hand summaries were added remain listable, but their old debug-only hand rows are omitted from public hand reads.
- Bot subprocess I/O is synchronous inside a game worker thread; deadlines bound waiting per decision, but other players' decisions in the same game are sequential.
- Progress is emitted at each bot decision and after each completed hand. Games are not resumable after a server crash; Play sessions likewise do not survive a BFF restart, though completed hands remain readable. Play sessions pause indefinitely at a pending human turn or between-hands boundary until the browser reconnects, continues, or leaves.
