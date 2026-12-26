# Rust Poker Game Logic Plan

## Goal and scope

Build an independent Rust crate for a complete, deterministic Texas Hold’em hand and table flow. The crate owns poker rules and state transitions only. It has no network, persistence, UI, or backend responsibilities. A future backend can call it and serialize its public views; a future frontend can render those views. Omaha and other variants are future work, so design seams for them without implementing their rules now.

## Core design decisions

- Use integer chip units (`u64` or a checked newtype), never floating point. Validate arithmetic and reject impossible stakes/configurations.
- Represent a hand as explicit phases and accept commands only through a transition function. Invalid actions return typed errors and leave state unchanged.
- Keep the engine deterministic. Inject a deck/shuffle source at hand start (or provide the shuffled deck); keep random number generation and seed policy outside rule evaluation. Tests should supply fixed decks.
- Separate private authoritative state from player-specific/public views. A caller must not accidentally expose opponents' hole cards.
- Model betting and settlement as pure, independently testable logic where practical.
- Prefer stable IDs (`PlayerId`, `HandId`) to vector indexes in public state. Maintain seat order explicitly.
- Put Hold’em-specific behavior behind a `PokerVariant`/rules boundary (hole-card count, board runout, hand-selection rule, betting structure). Implement only `TexasHoldem` now. Avoid making every core type generic unless it materially simplifies this boundary.

## Suggested crate layout

```text
poker_game/
  Cargo.toml
  src/
    lib.rs             # stable public API and exports
    cards.rs           # Suit, Rank, Card, Deck validation
    chips.rs           # Chips newtype and checked operations
    player.rs          # PlayerId, player/table seat data
    config.rs          # table and Hold'em rules validation
    evaluator.rs       # five-card rank and best-five-of-seven
    betting.rs         # legal actions, contribution accounting, side pots
    state.rs           # authoritative table/hand state and snapshots
    engine.rs          # commands and atomic state transitions
    events.rs          # domain events emitted by transitions
    error.rs           # typed errors
  tests/
    evaluator_cases.rs
    betting_rules.rs
    hand_flows.rs
```

Keep dependencies small. Use standard Rust types first; add serialization only if a later integration requirement needs it. Do not couple the crate to a web framework or database.

## Domain model

### Cards and evaluation

- `Card { rank: Rank, suit: Suit }`; ranks have a single well-defined ordering with Ace high for ordinary comparisons.
- Validate that a deck or supplied card set contains no duplicates.
- `HandRank` is an ordered value: category plus the exact category-specific tiebreak vector. Categories, weakest to strongest: high card, pair, two pair, three of a kind, straight, flush, full house, four of a kind, straight flush.
- Encode the wheel (`A-2-3-4-5`) as a five-high straight. Do not treat suits as a tiebreaker.
- `evaluate_five([Card; 5]) -> HandRank` is the small, clear reference implementation.
- `best_holdem_hand(hole: [Card; 2], board: &[Card]) -> Result<BestHand, EvalError>` evaluates all 5-card subsets of the 5–7 available cards (21 subsets at seven cards). Return the rank and chosen cards for explanation/testing. Before showdown, require a complete legal board; optionally support five-card evaluation as a lower-level function.
- Hold’em uses the best five from any combination of hole cards and board cards. Keep this policy in the variant boundary so Omaha can later require exactly two hole cards without changing evaluator primitives.

### Table and hand state

Suggested high-level states:

```rust
enum TableState {
    WaitingToStart { table: Table },
    HandInProgress { hand: HandState },
    HandComplete { result: HandResult, table: Table },
}
```

Within a hand, represent streets explicitly (`Preflop`, `Flop`, `Turn`, `River`, `Showdown`, `Complete`) and retain the hand's authoritative facts: dealer/button seat, small and big blind seats/amounts, ordered seats, hole cards (private), board, current street, current actor, current bet to call, last full raise size, per-player street and total contributions, folded/all-in/active status, and pending actors or equivalent derived betting-round completion data.

Do not keep multiple mutable facts that can disagree. In particular, derive `to_call` from the maximum live street contribution and derive eligible actors from player status and round obligations when feasible. If a cached `current_player` or `to_call` is kept for clarity/performance, update it only inside the transition function and assert its invariants in tests.

### Commands and outcomes

Expose an API along these lines:

```rust
fn apply_action(state: &mut TableState, actor: PlayerId, action: Action)
    -> Result<Vec<Event>, GameError>;

enum Action {
    Fold,
    Check,
    Call,
    Bet { total: Chips },
    RaiseTo { total: Chips },
    AllIn,
}
```

Prefer `RaiseTo`/`Bet` amounts as the player's resulting total street contribution, not an ambiguous incremental amount. The engine returns the normalized legal-action summary to clients (`to_call`, min raise-to, max raise-to, whether check/call/fold are available) so backend and UI do not reimplement rules. Actor identity must match the current actor. No action may mutate state on error.

Use a new-hand/setup command for joining/leaving and starting a hand. A player's stack is debited when they contribute chips; a contribution can never exceed their remaining stack. A player with zero stack is all-in and cannot take future actions. A short all-in that does not constitute a full raise does not reopen raising for players who already acted; explicitly implement and test the chosen no-limit reopening rule. Keep the betting structure configurable, but initially implement no-limit Hold’em only (unless existing product requirements specify another structure).

## State machine and flow

1. **Configure table**: validate unique IDs/seats, minimum player count, blind values, and stack/stake constraints. Adding/removing players is allowed only between hands; no in-hand seat mutation.
2. **Start hand**: require enough eligible players; select button and blinds by seat order, including heads-up blind rules; deal two private cards per player using injected deck order; post blinds as forced contributions, capped by stack; establish preflop actor.
3. **Betting action**: check legality against state and actor; apply fold/check/call/bet/raise/all-in; update stack, contributions, pot, statuses, and obligations atomically; emit events; advance actor to the next eligible seat.
4. **End betting round**: a round is complete when every non-folded, non-all-in player has matched the current street bet and had the required opportunity to act (including the preflop big blind option). If only one non-folded player remains, award the pot without revealing cards. Otherwise advance street and deal 3/1/1 community cards, resetting street contributions and round obligations.
5. **Runout**: if no further betting is possible because all remaining players are all-in, deal the remaining board cards automatically and go to showdown; do not ask ineligible players to act.
6. **Showdown/settlement**: form side pots from contribution levels; exclude folded players from winning while retaining their contributions; evaluate eligible hands per pot; split ties in integer chip units and award odd chips by a documented deterministic rule (clockwise from the first seat left of the button is a reasonable default). Produce a `HandResult` with winners, hand ranks, and each pot award. Check conservation: total chips before hand equals stacks after settlement (assuming no rake).
7. **Complete**: clear hand-private/transient data only through explicit lifecycle policy; keep a result/audit event history as configured by the caller; allow the next hand only from a completed/waiting state.

## Betting and pot rules to pin down

- Blinds count toward a player's street and total contributions. A blind poster can be short/all-in.
- `Check` is legal only when `to_call == 0`; `Call` is not a raise and pays `min(to_call, stack)`; if short, it becomes all-in.
- A bet is legal only when no bet is outstanding. A raise must exceed the current bet and meet the minimum full raise, except a stack-limited all-in may be short. Track the last full raise to calculate the next minimum raise.
- A raise does not exceed the player's stack; expose the precise legal bounds. Do not allow raising when all opponents are already all-in/folded and no opponent can respond (a call can still be required when facing a bet).
- A betting round must not stall when the next seat is folded/all-in. If one player can act but owes nothing and all others are all-in, the round ends without requiring meaningless checks.
- Side pots are layered by distinct contribution levels. Each pot has amount and eligible non-folded players who contributed to that level; uncalled excess is returned to the contributor, not awarded as a side pot. A sole eligible player wins that layer without hand comparison.
- Settlement is idempotent or only reachable once through the state machine, so a repeated command cannot pay twice.

## Events and API boundary

Emit domain events such as `HandStarted`, `BlindPosted`, `CardsDealt` (private payload scoped by recipient/view, never a global public event containing all holes), `ActionTaken`, `StreetAdvanced`, `BoardDealt`, `PlayerFolded`, `PlayerAllIn`, `PotAwarded`, and `HandCompleted`. Events support backend persistence/replay and frontend updates, but the game-logic crate itself performs no I/O. Prefer transition results containing both the new state/snapshot and events, or mutate atomically and return events. Make serialization a boundary concern.

Provide read-only snapshots and `legal_actions_for_current_player`. Public snapshots must omit hidden cards; a player-scoped view may include only that player's hole cards. Keep the authoritative state private or clearly marked as server-only.

## Test plan (required before implementation is considered done)

### Evaluator unit tests

Cover every hand category, all relevant tiebreak vectors (including kicker ordering), ace-low and ace-high straights, straight flushes, flush ties, full-house ordering, two-pair ordering, duplicate-card rejection, and suit irrelevance in ties. Add table-driven comparisons and regression cases for known tricky combinations. For seven cards, cover best hand using both, one, or zero hole cards and multiple competing five-card subsets.

### Betting and pot tests

Test legal action summaries and rejection paths for wrong actor, check facing a bet, call with short stack, minimum raise, full raise and re-raise, short all-in raise, reopening behavior, over-bet, invalid amounts, and blind edge cases. Test side-pot layering with 2+ contribution levels, folded contributors, tied winners, a player eligible only for a main pot, uncalled excess return, odd-chip distribution, and chip conservation.

### End-to-end hand flow tests

Use deterministic decks and command sequences. Cover a hand won by folds; check-through to showdown; preflop call/raise and big blind option; flop/turn/river progression; all-in and automatic runout; multiple all-ins and side pots; tied showdown; heads-up button/blind order; short blind; invalid action leaves state unchanged; and starting/finishing consecutive hands. Assert actor, street, stacks, contributions, board, terminal state, and awards after each important transition.

Use property-based tests (optional but strongly recommended) for invariants across generated legal action sequences: no negative/overflowed stacks, total chips conserved at settlement, no duplicate cards, at most one current actor, and terminal states reject actions. Keep seeded examples when reporting failures so regressions are reproducible.

## Implementation sequence

1. Define and document exact Hold’em rules and invariants, especially raise reopening, heads-up blinds, odd chips, and short all-ins.
2. Implement cards, chips, errors, and a straightforward five-card evaluator; establish evaluator tests first.
3. Implement seven-card best-hand selection and comparison tests.
4. Implement contribution ledger, legal action calculation, side-pot construction, and isolated betting tests.
5. Define authoritative state, snapshots, events, and command API; implement table setup and hand start.
6. Implement betting-round transitions and street dealing with fixed deck injection; add flow tests as each transition lands.
7. Implement fold wins, all-in runout, showdown, settlement, and chip-conservation tests.
8. Add property tests, API documentation, and examples; only then integrate the independent crate with backend/frontend packages.

## Acceptance criteria

- A caller can create a table, add players between hands, start a Hold’em hand, query the acting player and legal actions, submit actions, and obtain an unambiguous terminal result.
- Invalid commands return typed errors and do not partially change state.
- Correctly handles folds, checks, calls, bets, raises, all-ins, street advancement, showdown, side pots, ties, and odd chips.
- Evaluator output correctly ranks all five-card categories and best Hold’em hands; tests include regression coverage and edge cases listed above.
- Public/player-scoped views protect hole-card privacy.
- The crate has no backend/frontend/network dependency and can be consumed as a library.
- Tests demonstrate the core rules and flow, including chip conservation and deterministic replay with a supplied deck.

## Copyable implementation prompt

> Implement an independent Rust library crate for Texas Hold’em poker game logic based on this plan. Keep the crate transport, persistence, and UI agnostic so future backend and frontend packages can depend on it. Use explicit typed state and a single atomic command/transition API; invalid actions must not mutate state. Use integer chip units, stable player IDs, deterministic injected deck order, clear public versus private snapshots, and typed errors. Implement card types, a correct five-card hand evaluator and best-five-of-seven Hold’em evaluator, table/hand lifecycle, turn tracking, legal action calculation, blinds, betting rounds, all-in behavior, side-pot construction, showdown, tie and odd-chip settlement. Add focused evaluator, betting, pot, and end-to-end flow tests from the plan, with deterministic fixtures and chip-conservation assertions. Keep Texas Hold’em rules behind a small variant/rules boundary so Omaha can be added later without implementing Omaha now. Document any rule assumptions, especially no-limit raise reopening after short all-ins, heads-up blind order, and odd-chip order. Do not add a backend, frontend, networking, or database integration in this task.

