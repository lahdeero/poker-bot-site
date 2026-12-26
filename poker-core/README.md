# poker-core

An independent Rust library for deterministic Texas Hold'em rules. It owns cards, hand ranking, table state, betting transitions, and settlement. Randomness, persistence, transport, and UI stay with the caller.

## Use

```rust
use poker_core::{Action, Chips, Game, HoldemRules, Player, PlayerId};

let mut game = Game::new(HoldemRules {
    small_blind: Chips(1),
    big_blind: Chips(2),
})?;
game.add_player(Player { id: PlayerId(1), seat: 1, stack: Chips(500) })?;
game.add_player(Player { id: PlayerId(2), seat: 2, stack: Chips(500) })?;
// Supply a caller-shuffled 52-card deck to start_hand.
// Query current_actor / legal_actions_for_current_player, then apply_action.
# Ok::<(), poker_core::GameError>(())
```

`Game::public_view(None)` hides every hole card. Pass `Some(player_id)` to include only that player's cards. `hole_cards_for` is an authoritative server-side accessor and should not be exposed directly to clients.

The engine uses integer chip units and treats `Bet` / `RaiseTo` amounts as total street contribution. A short all-in raise does not reopen raising for a player who already acted. Heads-up, the button posts the small blind and acts first preflop; postflop action starts left of the button. Odd chips go clockwise beginning left of the button.

From the project root, enter `poker-core/` and run the deterministic unit and flow suite with `cargo test`. To play through a sample check-through hand and print its result, run `cargo run --example play_hand`.
