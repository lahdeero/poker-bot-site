# Poker Matcher Plan

## Recommendation

Build a small Rust library/application crate named **`matcher`** (user-facing name: **Poker Matcher**). It runs multi-player games, each containing a requested number of hands, persists players/games/hands in SQLite, and delegates hand rules, betting legality, and settlement to the existing `poker-core` crate.

This is a plan only. No matcher implementation is included.

## Goals

1. Let a caller request a game with N players and N Texas Hold’em hands, using supplied player implementations (bots first, with room for other player types).
2. Start each player with a caller-selected chip stack and use blinds supplied as game rules.
3. Reuse `poker_core::Game` as the sole authority for hand state, legal actions, chips, and settlement.
4. Provide a small Rust API first, with a stable boundary that a CLI or HTTP backend can wrap later.
5. Make games reproducible when the caller provides a seed, and return useful per-hand results and game totals.
6. Make it possible to add bot implementations later without adding bot-specific logic to `poker-core`.

## Out of scope for the first version

- Implementing actual strategy bots.
- A public network service, web UI, or user accounts. The first version does persist local player, game, and hand records in SQLite.
- Tournament structures, multi-table play, rake, cash deposits, or real-money features.
- Changing poker rules or hand evaluation already provided by `poker-core`.
- Supporting Omaha or other variants before the Hold’em path is complete.

## Proposed boundary

Add a workspace/package named `matcher` that depends on the `poker-core` crate by local path. Keep match coordination independent of transport, and put persistence behind a repository interface implemented first with SQLite.

Conceptual API (names can be adjusted during implementation):

```rust
pub trait PlayerAgent {
    fn choose_action(&mut self, observation: &PlayerObservation) -> Result<Action, AgentError>;
}

pub struct GameConfig {
    pub hands: u32,
    pub initial_stack: Chips,
    pub rules: HoldemRules,
    pub seed: u64,
}

pub struct GamePlayer {
    pub id: PlayerId,
    pub name: String,
    pub agent: Box<dyn PlayerAgent>,
}

pub fn play_game(
    config: GameConfig,
    players: Vec<GamePlayer>, // at least two
    store: &dyn MatchRepository,
) -> Result<GameResult, MatchError>;
```

The observation should include the acting player's `PublicView` (created with that player's ID so only their own hole cards are visible), their `LegalActions`, and the player's identifier. Do not pass `Game::hole_cards_for` for opponents or expose the authoritative `Game` to an agent. The adapter maps a chosen action to `Game::apply_action`; the core remains responsible for accepting or rejecting it. Make errors explicit rather than silently substituting an action.

The initial synchronous trait is enough for in-process agents. Keep the observation/action types serializable at the boundary when the implementation reaches that point, so a later process or HTTP adapter can use the same contract. Do not make serialization or async execution a prerequisite for the first working version.

## Game behavior

- `players` is a variable-length collection with at least two unique player IDs and seats. `hands` is the requested number of hands in one game. Create one `poker_core::Game` with all players and call `start_hand` again after each settled hand; the core retains stacks and rotates the button. Initialize stacks once.
- Treat `initial_stack` as the starting stack for every participating player, in integer chip units. Chips are play-money units, not currency.
- Stop early if fewer than two players have chips, and record the reason plus the number of hands completed. Do not silently count unplayed hands as completed.
- Use one match-level seeded deck source. Shuffle a fresh complete 52-card deck for each hand. The deck provider stays outside `poker-core`, whose `start_hand` already accepts a caller-shuffled deck.
- Assign deterministic seats from the supplied player order and document the core's first-button behavior; rely on the same persistent core `Game` to rotate the button across hands. If callers later need custom first-button selection, add a small explicit core option.
- For each actor turn, build a player-specific observation, call that player's agent, then pass the returned action to `apply_action`. Record core events for replay/debugging if the result size is acceptable.
- On completion, read `last_result()` and snapshot final stacks. A hand that ends by folds may have no showdown ranks; report awards as authoritative.
- If an agent errors or returns an illegal action, terminate the match with a structured error containing hand number and player ID. Do not invent retries or a fallback policy in the first version.

## Persistence model

Use **SQLite** for the first implementation. It is a good fit for a local bot-match tool, needs no separate database server, and supports transactional hand recording. Keep SQL behind a `MatchRepository` interface so the coordinator and bot contract do not depend on SQLite details. Use schema migrations from the beginning.

Suggested relational tables:

- `players`: stable player ID, display name, player kind (`bot` initially, with room for human/scripted agents), implementation key/version where applicable, and created/updated timestamps. Do not store credentials or API keys in player rows.
- `games`: game ID, variant (`texas_holdem`), status (`queued`, `running`, `completed`, `stopped`, `failed`), requested and completed hand counts, blinds, per-player starting stack, seed, timestamps, and stop/failure summary. Treat the seed as internal while the game is running; include it in completed records only if deterministic replay is desired.
- `game_players`: join table linking players to games, with seat, starting stack, final stack, chip delta, and optional finish rank. This supports N players and preserves the per-game stack snapshot even when a player later joins another game.
- `hands`: game ID, sequential hand number, core hand ID, button player ID, status, board, start/end timestamps, and serialized authoritative `HandResult`/summary. Unique constraint on `(game_id, hand_number)`.
- `hand_actions` (recommended): ordered action/event records keyed by game and hand, with sequence number, player ID, action kind/amount, and core event type. Store only what is needed for review/replay; do not persist hidden hole cards in the general hand record.

Persist player/game creation and the participant rows in one transaction. For each hand, mark it started, then atomically write its final status, board, result, and action/event log after core settlement; update game completed-hand count and participant stacks in the same transaction. On process restart, mark or resume any game left `running` only when recovery is safe and the necessary in-memory agent/deck state can be restored; otherwise mark it interrupted with an explicit reason. Do not claim exactly-once hand execution without a durable checkpoint design. Add indexes for player lookup, games by status/created time, and hands by game/order.

The database stores player registrations and historical game participation. Runtime agent objects are supplied to the API and are not serialized into the database. Keep public result reads separate from any future privileged debug store.

## Result model

Return a `GameResult` containing:

- game configuration summary (hand count requested, player IDs, blinds, initial stack, seed);
- completed hand count and a completion/early-stop reason;
- final stack by player and chip delta from start;
- per-hand ID/number, button, events or compact event log, and `HandResult` awards/ranks when available;
- winner/tie summary derived from final stacks, clearly distinguished from per-hand pot winners.

Use checked integer arithmetic and propagate core errors. Ensure the sum of player stacks remains equal to the initial total across each fully settled hand.

## Implementation phases

1. **Confirm the core seam.** Use the shipped `poker-core` lifecycle: one core `Game` per Matcher game, repeated `start_hand` after settlement, and `players()` for stack snapshots. Verify behavior for N players and use `public_view(Some(player_id))` for private observations. Add core methods only if a concrete missing capability appears; do not duplicate rules in the matcher.
2. **Create `matcher` crate.** Add a local dependency on `poker-core`, define game configuration, player agent, observation, result, and typed error models. Validate at least two unique players, positive hand count/stack, and valid blinds.
3. **Add deterministic deck source.** Implement seeded shuffle in the runner with a documented, pinned RNG dependency or a simple well-tested deterministic algorithm. Seed each hand reproducibly and avoid changing the core's caller-supplied-deck contract.
4. **Implement game loop.** Create one table with N players, repeatedly start hands with fresh shuffled decks, advance the acting agent, and collect each `last_result()` before the next hand. Keep orchestration separate from agent policies.
5. **Add test agents and examples.** Use scripted/check-call agents in tests and an example. No production bot is required for this stage.
6. **Add SQLite repository and migrations.** Implement player registration/listing, game creation/status, participant snapshots, and hand/action persistence with transactions and indexes. Keep database failure behavior explicit and avoid leaking private cards.
7. **Document caller usage.** Show registration/loading of N players, construction of `GameConfig`, execution of N hands, and reading stored game/hand results. Explain seed reproducibility and error behavior.
8. **Only later: adapters.** Once the Rust API works, add a CLI for local experiments and/or an HTTP backend as a separate layer. Use a versioned request/response contract and process isolation if bots become untrusted external programs.

## Verification plan for implementation

- Unit-test configuration validation and deterministic deck generation (same seed yields same hand sequence; distinct seeds can vary).
- Test two and more scripted agents through one hand and multiple hands, blind/button rotation, folds, all-ins/runouts, ties, and early stack exhaustion.
- Assert every emitted action is legal and each hand conserves chips.
- Test that an agent receives its own hole cards but not its opponent's.
- Test that agent errors and invalid actions terminate with identifying structured context.
- Run the core crate's existing suite and the new match crate suite.

## Acceptance criteria

- A caller can request one Hold’em game with N players and N hands, selected blinds, starting chips, and a reproducible seed; the game completes the requested hands unless fewer than two players retain chips.
- Matcher uses `poker-core` for hand progression and settlement without duplicating poker rules.
- Stacks and button order behave consistently across hand boundaries; all completed hands conserve chips.
- SQLite stores player records, each game, participant stack snapshots, hands, outcomes, and any early-stop/error reason.
- A documented example compiles and demonstrates the API without requiring future bots or a service.

## Match grouping follow-up

The Admin BFF currently treats every `games.create` request as an independent game. Add a
`matches` parent table and nullable `games.match_id` foreign key so a UI request for multiple
games creates one match row and links the requested games to it. Keep schema initialization
simple for the current empty local database; no migration framework is needed for this follow-up.
Keep the existing single-game command available. Add a versioned `matches.create` BFF command
that accepts a game count, creates the parent plus its child games, and starts each game worker.
The UI should use that command and call the count “Number of games”; its submit action should
say “Start match with N games”.

