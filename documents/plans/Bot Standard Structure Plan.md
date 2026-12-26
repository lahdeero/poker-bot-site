# Standard Bot Structure and Matcher Protocol Plan

## Purpose

Define one contract that every poker bot can use to receive a private, legal, current game state from Matcher and return one decision. Bot strategy stays independent: a bot implements the decision interface, while Matcher owns the table, rules, turn order, chip accounting, and settlement.

This is a plan. The existing in-process Rust API remains supported while a process adapter is added.

## Current baseline

- `poker-core` is the authoritative Hold’em engine. It exposes `PublicView` and `LegalActions`; a view can be scoped to one player.
- `matcher` currently calls `PlayerAgent::choose_action(&PlayerObservation)` in-process. `PlayerObservation` contains the acting player ID, scoped view, and legal actions.
- The Rust types do not currently derive serialization. `matcher` has no process or network transport.
- Do not expose `Game`, raw authoritative state, or opponent hole cards to a bot.

## Recommended standard shape

Use a **one-request-per-turn JSON Lines subprocess protocol** as the first cross-language boundary:

1. Matcher launches a configured bot process for a match/player, with no shell interpolation.
2. On each turn Matcher writes one UTF-8 JSON object and newline to the bot's stdin.
3. The bot writes exactly one response JSON object and newline to stdout, then flushes.
4. Matcher validates the response envelope and action, then submits the action to `poker_core::Game::apply_action`.
5. Matcher sends a fresh full player-scoped observation on every turn. A bot process may keep private strategy memory across turns, but must not depend on omitted game facts.

This keeps transport outside `poker-core`, is easy to run locally, and leaves room for an HTTP adapter to implement the same request/response contract later. Keep stderr for diagnostics; stdout is protocol-only. Do not require a separate SDK for a bot to participate.

## Protocol v1

All messages carry `protocol_version: 1` and a `request_id`. IDs and chip quantities are decimal strings in the wire format to avoid precision loss in languages whose default number type cannot exactly represent all 64-bit integers. Enum values are stable lowercase strings. Unknown protocol versions or malformed messages fail explicitly.

Example request:

```json
{
  "protocol_version": 1,
  "type": "decision_request",
  "request_id": "game-42-hand-7-turn-4",
  "game_id": "42",
  "hand_id": "7",
  "player_id": "202",
  "hand": {
    "hand_number": "7",
    "hand_id": "7",
    "button_player_id": "101",
    "small_blind": "1",
    "big_blind": "2",
    "starting_stacks": [
      { "player_id": "101", "seat": 1, "stack": "500" },
      { "player_id": "202", "seat": 2, "stack": "500" }
    ],
    "actions": [
      { "street": "preflop", "player_id": "101", "kind": "post_small_blind", "total": "1" },
      { "street": "preflop", "player_id": "202", "kind": "post_big_blind", "total": "2" },
      { "street": "preflop", "player_id": "101", "kind": "call", "total": "2" },
      { "street": "preflop", "player_id": "202", "kind": "check", "total": "2" },
      { "street": "flop", "player_id": "202", "kind": "bet", "total": "4" },
      { "street": "flop", "player_id": "101", "kind": "call", "total": "4" }
    ]
  },
  "observation": {
    "street": "turn",
    "board": ["2c", "7d", "Jh", "Td"],
    "pot": "12",
    "actor": "202",
    "players": [
      {
        "id": "101",
        "seat": 1,
        "stack": "494",
        "street_contribution": "0",
        "total_contribution": "6",
        "folded": false,
        "all_in": false,
        "hole_cards": null
      },
      {
        "id": "202",
        "seat": 2,
        "stack": "494",
        "street_contribution": "0",
        "total_contribution": "6",
        "folded": false,
        "all_in": false,
        "hole_cards": ["Ah", "Qc"]
      }
    ],
    "legal_actions": {
      "to_call": "0",
      "can_fold": true,
      "can_check": true,
      "can_call": false,
      "min_raise_to": "2",
      "max_raise_to": "494"
    }
  }
}
```

Example response:

```json
{
  "protocol_version": 1,
  "type": "decision",
  "request_id": "game-42-hand-7-turn-4",
  "action": { "kind": "raise_to", "total": "40" }
}
```

Action kinds are `fold`, `check`, `call`, `bet` with `total`, `raise_to` with `total`, and `all_in`. Bet/raise amounts mean the player's resulting contribution on the current street, matching `poker-core` semantics. `legal_actions` is authoritative guidance, but Matcher/poker-core remains the final validator.

The checked-in contract source is [`documents/protocol/protocol-v1.schema.json`](../protocol/protocol-v1.schema.json), with request fixtures in [`documents/protocol/fixtures/context-cases.json`](../protocol/fixtures/context-cases.json). Rust wire serialization in `matcher` and `admin-bff` follows that schema.

## Optional public context fields (additive in v1)

Protocol v1 adds optional, additive fields so history-dependent solver and opponent-modeling bots can reconstruct the current node and update after hands in which they did not act. Existing bots that ignore unknown fields remain compatible; `calling-station` and `aggressive-70` are covered by fixture tests. All IDs, hand numbers, blinds, chip amounts, stacks, and awards remain unsigned decimal strings. Streets and action kinds are stable lowercase enums.

### `hand`

`admin-bff` sends `hand` on every new `decision_request`; it is optional for bots/older senders, so consumers must tolerate its absence.

| Field | Type | Meaning |
| --- | --- | --- |
| `hand_number` | decimal string | Sequential hand number within the game, matching `HandSummary.number` / `HandId`. |
| `hand_id` | decimal string | `poker-core` hand ID. |
| `button_player_id` | decimal string | Button/acting-order anchor for the hand. |
| `small_blind` / `big_blind` | decimal string | Rules blinds for the game. |
| `starting_stacks` | array of `{player_id, seat, stack}` | Every seat's stack immediately before blinds/dealing for this hand, sorted by seat. `seat` is a JSON integer; `player_id` and `stack` are decimal strings. |
| `actions` | ordered array | All public actions of the current hand so far, in occurrence order, including both blind posts. |

Each `actions` entry is:

```json
{ "street": "flop", "player_id": "202", "kind": "bet", "total": "4" }
```

- `street` is one of `preflop`, `flop`, `turn`, `river`.
- `player_id` is a decimal string.
- `kind` is one of `post_small_blind`, `post_big_blind`, `fold`, `check`, `call`, `bet`, `raise_to`, `all_in`.
- `total` is the player's resulting contribution on that street as a decimal string. Street totals reset when the street advances. For example, a flop bet of 4 then a raise to 10 reports `total` `"4"` and `"10"`, not cumulative hand contribution. Blinds report their posted amount (a short all-in blind reports the actual amount posted).
- `all_in` is the public action kind when the player selected all-in. A short-stack `call` that happens to commit the player's last chips remains kind `call` with its resulting `total`; the accompanying `observation.players[].all_in`/`stack` reflect the resulting state.
- `actions` never includes hole cards, private showdown ranks, engine handles, or non-public state.

`previous_hands` is an optional, bounded array of completed-hand public summaries on a `decision_request`. It is **omitted by default** and included only when the operator opts in with `ADMIN_BOT_PREVIOUS_HANDS` (for example `3`). Values are validated to `0..=10` (invalid or out-of-range configuration fails BFF startup); when enabled the BFF includes the last `N` completed hands in chronological order (oldest to newest), and includes an empty array when no hand has completed yet. Maximum bound is `MAX_PREVIOUS_HANDS = 10` in `matcher`. Each entry has the same metadata fields as `hand` plus:

```json
{
  "hand_number": "6",
  "hand_id": "6",
  "button_player_id": "202",
  "small_blind": "1",
  "big_blind": "2",
  "starting_stacks": [{ "player_id": "101", "seat": 1, "stack": "500" }],
  "board": ["2c", "7d", "Jh", "Td", "9s"],
  "actions": [{ "street": "preflop", "player_id": "101", "kind": "fold", "total": "0" }],
  "awards": [{ "amount": "4", "winners": ["202"] }],
  "final_stacks": [{ "player_id": "101", "seat": 1, "stack": "498" }]
}
```

- `board` is the final public board (0–5 cards), including public streets after a bot folded.
- `actions` is the same ordered public action shape as `hand.actions`.
- `awards` lists each pot/award amount and winning player IDs as decimal strings.
- `final_stacks` lists settled stacks per seat immediately after the hand.
- Summaries omit hole cards, private ranks, and authoritative engine state. Because they ride on the next decision request rather than unsolicited messages, simple request/response bots do not need a second message type.

`matcher::PlayerObservation` carries `hand`, `previous_hands` (bounded to 10 by `matcher`), the scoped `PublicView`, and `LegalActions`. `matcher` exposes JSON helpers (`hand_context_json`, `previous_hand_json`, `public_action_json`) and `admin-bff` serializes them in `ProcessAgent::choose_action`. `poker-core`'s `Event::ActionTaken` includes the resulting street `total` used to build this context; rules and action semantics are unchanged.

## Ownership and component layout

Proposed Rust modules within `matcher` (or split into a small protocol crate if another consumer appears):

- `protocol`: versioned wire structs, JSON Schema, card/action encoding, validation.
- `observation`: conversion from core player-scoped state to wire state; enforce privacy by construction.
- `agent`: existing in-process trait and adapter interface.
- `process_agent`: subprocess lifecycle, stdin/stdout framing, timeout, output limits, and error mapping.
- `runner`: current match loop; asks the adapter for an action and applies it through core.
- `strategy`: belongs to each bot, not Matcher/poker-core. A bot exposes a small `decide(observation) -> action` function and any optional per-process private memory.

Keep the in-process `PlayerAgent` as one adapter. Add a `ProcessPlayerAgent` that implements the same internal adapter contract, so game-loop behavior does not fork by bot kind. Avoid making a bot depend on SQLite or Matcher internals.

## Error and lifecycle rules

- One response is allowed per request. Reject mismatched request IDs, unsupported versions, extra non-whitespace stdout messages, malformed JSON, unknown actions, and actions rejected by core.
- Enforce a configurable decision deadline and maximum message size. On timeout, early exit, invalid response, or illegal action, return a structured match error with game, hand, player, and request identifiers. The current BFF defaults are `ADMIN_BOT_DECISION_TIMEOUT_MS=10000` (subsequent decisions), `ADMIN_BOT_STARTUP_TIMEOUT_MS=15000` (process launch/warm-up through first response), and a 64 KiB response cap; invalid/out-of-range configuration fails at startup. Bot stderr is bounded and sanitized to the BFF server log, never stdout or public DTOs.
- First version: fail the match/hand with an explicit reason. Do not silently substitute check/fold or retry an action; an explicit fallback policy can be added later as match configuration.
- Terminate child processes on match completion or failure and reap them. Never put secrets in command-line arguments, observations, or persisted action logs.
- Persist protocol version, bot implementation key/version, and sanitized failure summary. Do not persist private hole cards in general hand/action history.
- Seeded decks make game states reproducible; bot determinism is separate. If repeatable decisions are required, add an explicit per-bot seed field in a later protocol version rather than deriving hidden randomness.

## Compatibility and versioning

- Protocol version is independent of the crate version.
- Version 1 is additive only when old consumers can safely ignore a new optional field. Changes to required meaning, field type, action semantics, or privacy behavior require a new protocol version.
- Matcher must advertise or configure supported protocol versions before a game starts. Unsupported bot versions fail before the first hand.
- Keep conformance fixtures with request/response pairs and schema checks so Rust, Python, or other bot SDKs can share the same contract.

## Delivery phases

1. **Freeze the v1 contract:** settle required observation fields, enum encodings, decimal-string numeric policy, and error codes; commit JSON Schema and protocol notes.
2. **Add Rust wire conversion:** serialize the existing player-scoped view and legal actions. Test that only the acting player's hole cards are present and that action totals round-trip.
3. **Add adapter abstraction:** route the existing in-process trait through the same internal decision interface without changing match rules.
4. **Implement subprocess adapter:** JSON Lines framing, timeout, size cap, stderr capture, cleanup, and typed failures.
5. **Add a minimal example bot:** deterministic check/call policy that consumes a request and emits one valid response; include a launch configuration example.
6. **Add conformance and failure tests:** valid actions for every action kind; wrong/missing request ID; bad JSON/version/action; timeout; process exit; oversized output; illegal action; privacy; multiple turns and multiple hands.
7. **Document authoring:** how to implement a bot, run it against Matcher, inspect diagnostics, and declare its implementation key/version.
8. **Consider remote transport later:** implement HTTP or another transport as an adapter over the same protocol only when deployment needs it; do not make transport part of core rules.

## Acceptance criteria

- Any bot language can implement v1 from the schema without depending on core or Matcher Rust types.
- Every decision receives enough current public state, the bot's own hole cards, and core-calculated legal action bounds to decide.
- An observation never includes opponent hole cards or authoritative engine handles.
- Matcher applies every returned action through core and rejects invalid output with identifying errors.
- Existing in-process bots continue working through the shared decision interface.
- Process lifecycle, timeout, malformed output, privacy, and deterministic fixture behavior are documented and covered before the adapter is considered production-ready.

## Open choices to confirm during implementation

These do not block this plan:
- Process command/configuration source (per player registration versus per match override).
- Whether the process persists for an entire match (recommended) or restarts per hand (not recommended because it discards strategy memory).
- Exact timeout and message-size defaults.
- Whether bot version metadata is supplied by the caller or reported by a startup handshake.
