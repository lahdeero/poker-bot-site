# Poker Core

`poker-core` is the deterministic Texas Hold'em rules engine. It owns cards, legal actions, betting state, hand evaluation, and settlement. It does not own randomness, storage, transport, bot processes, or UI.

See [`../poker-core/README.md`](../poker-core/README.md) for usage examples. This document maps the crate structure and invariants.

## Module layout

The crate lives under [`../poker-core/src/`](../poker-core/src/):

- `cards.rs` - suits, ranks, card codes, and duplicate validation.
- `chips.rs` - integer chip units with checked arithmetic.
- `config.rs` - table rules such as blinds (`HoldemRules`).
- `player.rs` - player, hand, and seat identifiers plus `Player`.
- `evaluator.rs` - five-card ranking, best Hold'em hand selection, and the Hold'em variant boundary (`Category`, `HandRank`, `BestHand`, `TexasHoldem`).
- `betting.rs` - actions (`Action`), legal action summaries (`LegalActions`), current bet, and raise bounds.
- `events.rs` - domain events emitted by transitions (`Event`), including resulting street totals on `ActionTaken`.
- `state.rs` - authoritative `Game`, `HandState`, `PublicView`, `PlayerView`, `Street`, `HandResult`, and `PotAward`.
- `engine.rs` - hand start, atomic actions, street progression, runouts, and settlement.
- `error.rs` - `GameError` and `EvalError`.
- `lib.rs` - public API re-exports.

## Rules and invariants

- Chip units are integer `Chips`; all public views and wire amounts convert to decimal strings outside the engine.
- `Bet` and `RaiseTo` amounts are the player's total contribution on the current street, not incremental additions.
- `Game::public_view(None)` hides all hole cards; `public_view(Some(player_id))` includes only that player's cards. `hole_cards_for` is an authoritative server-side accessor and must not be exposed directly to clients.
- Heads-up: button posts the small blind and acts first preflop; postflop action starts left of the button. Multiway action follows standard left-of-button order.
- A short all-in raise does not reopen raising for a player who already acted.
- Side pots layer contributions by level; folded contributors stay in the pot; odd chips go clockwise beginning left of the button; tied winners split pots and awards.
- Invalid actions are rejected atomically with no state mutation. Zero-stack players are not dealt or asked to act. Players can be changed only between hands.

## Tests

```sh
cargo test -p poker-core
cargo run -p poker-core --example play_hand
```

Integration suites under `poker-core/tests/`:

- `evaluator_cases.rs` - hand categories, tiebreakers, suit irrelevance, and best-five selection.
- `betting_rules.rs` - setup validation, legal actions, raise reopening, short all-ins, side pots, ties, odd chips, and event street totals.
- `hand_flows.rs` - blind order, street progression, heads-up/multiway flows, privacy, deterministic replay, and player changes between hands.
