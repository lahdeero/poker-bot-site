# matcher

`matcher` runs a requested number of Hold’em hands with runtime supplied agents. It uses the
`poker-core` crate for game state, legal actions, privacy-scoped observations, and settlement. A single
seeded deterministic stream shuffles one fresh deck per hand. The first core hand's button follows
`poker-core`'s documented seat behavior and the same `Game` instance rotates it on later hands.

The public library entry point is `play_game(GameConfig, Vec<GamePlayer>, &dyn MatchRepository)`.
Agents receive their own `PublicView`, the current `LegalActions`, and additive public context:
`hand` (`HandContext`: number/ID, button, blinds, starting stacks, ordered public actions including
blinds with resulting street totals) plus `previous_hands` (bounded to the last
`MAX_PREVIOUS_HANDS = 10` completed public summaries with boards, actions, awards, and final stacks).
Agents never receive the authoritative `Game`, opponent hole cards, private showdown ranks, or engine
handles. `hand_context_json`, `previous_hand_json`, and `public_action_json` serialize the public
context using decimal strings. An agent error or rejected action stops the match with hand/player
context. If fewer than two stacks remain positive, the match stops early.

`SqliteRepository::open` initializes schema migrations and stores registrations, game
participants, settled hands, event summaries, and final stacks. Every stored hand row has a
unique `uuid` (UUID v4) backed by an index; existing rows are backfilled during migration, and
the same `uuid` is included in the stored and live public hand JSON for Admin UI display. Agents
and credentials remain runtime-only. The seed is stored in the game row for deterministic
replay. Legacy event/result debug summaries remain for diagnostics. Settled hands also store a
versioned public JSON summary for Admin BFF reads, with board/action/award information and no
hole cards.

Run the example from this directory with `cargo run --example play_game`. The example uses an
in-memory database; replace it with `SqliteRepository::open("matches.sqlite")` for local storage.

## Bot batch evaluation

`cargo run --example evaluate_bots` runs seeded matches with real Protocol v1 bot
subprocesses and reports strategy metrics separately from chip outcomes. Build the
bots first, for example:

```sh
cargo build -p aggressive-70 -p calling-station
cargo run -p matcher --example evaluate_bots -- --hands 1500 --game-hands 10 --table-size 6
```

Use `--hero PATH` / `--villain PATH` to evaluate other Protocol v1 bot executables,
`--previous-hands N` (0-10, default 0) to include bounded completed-hand summaries,
and `--stack` / `--small-blind` / `--big-blind` for external presets (for example
`--table-size 6 --stack 20000 --small-blind 50 --big-blind 100 --previous-hands 10` for
G5). The report includes the hero bot's legal-action rate, first-response/warm
latency, VPIP/PFR/three-bet context, and chip EV with confidence intervals. The example
is development tooling only; `matcher`'s runtime library does not depend on
`aggressive-70`.

## Live play control hooks

`MatchRepository` provides default no-op hooks used by the Admin BFF Play-with-bots flow without changing bot-only games: `before_hand` can return `HandControl::Leave` at a between-hands boundary, and `on_hand_state` observes each decision point with the public hand context and game view. `PlayerAgent::take_leave_request` lets an agent request stopping after the current hand settles; when set (or when `before_hand` returns `Leave`), `play_game` records the completed hand and returns `StopReason::PlayerLeft`. SQLite persistence stores that stop reason with game status `stopped`, preserving completed hands for review.
