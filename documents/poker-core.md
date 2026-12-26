# Poker Core

`poker-core` is the deterministic Texas Hold'em rules engine. It owns cards, legal actions, betting state, hand evaluation, and settlement. It does not own randomness, storage, transport, or UI.

## Module layout

- `src/cards.rs` - suits, ranks, cards, and duplicate validation.
- `src/chips.rs` - integer chip units with checked arithmetic.
- `src/config.rs` - table rules such as blinds.
- `src/player.rs` - player, hand, and seat identifiers.
- `src/evaluator.rs` - five-card ranking, best Hold'em hand selection, and the variant boundary.
- `src/betting.rs` - actions, legal action summaries, and raise bounds.
- `src/events.rs` - domain events emitted by transitions, including resulting street totals on `ActionTaken`.
- `src/state.rs` - authoritative game state, hand state, and public/player views.
- `src/engine.rs` - hand start, atomic actions, street progression, runouts, and settlement.
- `src/lib.rs` - public API re-exports.

## Testing

Run the unit and integration suite with `cargo test -p poker-core`. The integration suites live in `tests/`:

- `tests/evaluator_cases.rs` - hand categories, tiebreakers, suit irrelevance, and best-five selection.
- `tests/betting_rules.rs` - legal actions, raise reopening, short all-ins, side pots, ties, and odd chips.
- `tests/hand_flows.rs` - blind order, street progression, heads-up and multiway flows, privacy, and deterministic replay.

Play the sample hand with `cargo run -p poker-core --example play_hand`.
