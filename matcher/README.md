# matcher

`matcher` runs a requested number of Hold’em hands with runtime supplied agents. It uses the
`poker-core` crate for game state, legal actions, privacy-scoped observations, and settlement. A single
seeded deterministic stream shuffles one fresh deck per hand. The first core hand's button follows
`poker-core`'s documented seat behavior and the same `Game` instance rotates it on later hands.

The public library entry point is `play_game(GameConfig, Vec<GamePlayer>, &dyn MatchRepository)`.
Agents receive their own `PublicView` and the current `LegalActions`; they never receive the
authoritative `Game` or another player's hole cards. An agent error or rejected action stops the
match with hand/player context. If fewer than two stacks remain positive, the match stops early.

`SqliteRepository::open` initializes schema migrations and stores registrations, game
participants, settled hands, event summaries, and final stacks. Agents and credentials remain
runtime-only. The seed is stored in the game row for deterministic replay. Legacy event/result
debug summaries remain for diagnostics. Settled hands also store a versioned public JSON summary
for Admin BFF reads, with board/action/award information and no hole cards.

Run the example from this directory with `cargo run --example play_game`. The example uses an
in-memory database; replace it with `SqliteRepository::open("matches.sqlite")` for local storage.
