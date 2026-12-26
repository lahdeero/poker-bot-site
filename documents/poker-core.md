# Poker Core

`poker-core` is the deterministic Texas Hold'em rules engine. It owns cards, legal actions, betting state, hand evaluation, and settlement. It does not own randomness, storage, transport, or UI.

Run its unit suite with `cargo test -p poker-core`; play the sample hand with `cargo run -p poker-core --example play_hand`.
