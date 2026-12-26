# Aggressive 70% VPIP Bot Plan

## Purpose and scope

Plan a new independent bot under `bots/` with a loose-aggressive style. The explicit product target is to voluntarily enter roughly 70% of dealt hands over a sufficiently large sample, three-bet premium starting hands for value, put good made hands under pressure across streets, and raise very strong hands. The target is a strategy profile, not a guarantee of positive expected value against every field.

This plan is for a new bot package; keep `calling-station` as the minimal protocol example. Follow [Bot Development Guide](../bots.md) and Protocol v1 in [Bot Standard Structure and Matcher Protocol Plan](Bot%20Standard%20Structure%20Plan.md). Do not change the wire contract, core rules, or Matcher for strategy convenience.

## Research notes and design implications

- PokerStars Learn's starting-hand guide says early-position ranges should be tighter (its example is around 10%) and selection should widen through middle and late position. This conflicts with treating 70% as a conventional full-ring baseline. Keep early-position hand quality higher and meet the user’s loose target mainly through late-position opens, blind defense, and profitable calls/raises; measure actual VPIP rather than hard-coding every seat to 70%.
- PokerStars Learn describes three-bets as value/pot-building and isolation actions, and gives a typical overall three-bet frequency of 6–11% with position and opponent type affecting opportunities. The requested “premium only” policy should be an explicit value-heavy range; avoid making weak hands three-bet just to inflate aggression.
- Postflop continuation betting is not automatic: whether to bet depends on hand strength, board connection, and likely opponent holdings. Value bets should build the pot when worse hands can continue; strong but vulnerable hands may bet for protection. On later streets, sizing should reflect board texture and the opponent’s calling range.
- The 70% goal is unusually loose in many standard games. The bot must report it as an observed long-run metric and evaluate win rate/EV separately. VPIP is not a quality metric by itself.

Sources:

- [PokerStars Learn: Poker starting hands](https://www.pokerstars.com/poker/learn/lesson/poker-starting-hands/)
- [PokerStars Learn: Are you three-betting enough?](https://www.pokerstars.com/poker/learn/strategies/are-you-three-betting-enough-heres-how-to-find-out/)
- [PokerStars Learn: C-betting](https://www.pokerstars.com/poker/learn/lesson/6-max-cash-game-guide-c-betting/)
- [PokerStars Learn: Poker bet sizing strategy](https://www.pokerstars.com/poker/learn/lesson/bet-sizing/)
- [PokerStars Learn: Poker positions](https://www.pokerstars.com/poker/learn/news/poker-positions-seats-names-and-their-strategies/)

## Strategy specification

### Preflop

1. Classify table position from the acting player’s seat relative to the dealer/button and active seats. Keep the policy usable for different table sizes; derive relative position rather than assuming fixed seat numbers.
2. Use a documented starting-hand score/tiers based on pair rank, high-card strength, suitedness, and connectivity. Prefer a simple, reviewable heuristic initially; do not imply that it is solver-derived.
3. Open-raise first-in. Expand the open range from early to late position. To target 70% VPIP, add marginal suited hands, connected hands, broadways, and selected offsuit hands progressively from cutoff/button and small blind, while keeping the worst offsuit holdings out of early position.
4. Versus limpers, raise/isolate stronger hands and over-limp selected speculative hands when pot odds, position, and effective stacks support it. Avoid automatic limp-behind with the entire loose range.
5. Three-bet a value tier of premium hands (initial candidate: `JJ+`, `AK`; allow a configuration or later tuning for `TT`/`AQ` by position and opener range). Prefer value three-bets over flat calls when the premium tier faces an open. Do not add a bluff three-bet tier in the initial version.
6. Call raises with a wider but bounded set in position and/or at favorable price; tighten out of position, against larger sizing, and with shallow effective stacks. Fold dominated weak hands rather than calling solely to hit the VPIP target.
7. Treat blind VPIP carefully: a posted blind is not voluntary entry; distinguish forced contribution from voluntary call/raise in telemetry if the matcher data allows it.

### Postflop

1. Evaluate made-hand category, relative strength, board texture, draws, position, pot odds, effective stack, and number of opponents. Reuse an existing evaluator if a suitable public API exists; do not duplicate authoritative rules or card evaluation in Matcher.
2. With strong value hands, bet/raise for value on flop, turn, and river when worse hands can plausibly call. Raise very strong hands (sets/two pair+ on appropriate boards, strong straights/flushes, full houses/quads) when doing so earns value or protects against draws; do not raise blindly on every board.
3. With good but vulnerable hands, use small-to-medium value/protection bets, increasing size on draw-heavy boards when calls from worse hands or draws are available. With marginal showdown value, check more often and use pot odds to decide whether to call.
4. Continuation-bet selectively based on range/board fit and opponent count. Do not fire every street merely because the bot was the preflop raiser. Use a restrained bluff/semi-bluff policy initially: choose credible equity/blocker spots, and avoid multiway bluffs.
5. As the board changes, re-evaluate hand strength and draws each street. A hand that was good on the flop may become a check/call or fold on a turn/river that completes obvious draws or materially improves the opponent’s range.
6. Size bets and raises as legal `total` contributions within `legal_actions` bounds. Use pot-relative sizing tiers (small on dry boards, medium on ordinary value/protection spots, larger on wet boards or with very strong value), capped by stack and legal action bounds. Never invent an unavailable bet/raise.
7. When facing a raise, continue with strong value and robust draws; avoid reflexively stacking off one-pair hands. Fold when price, board, and likely range make continuing poor.

### Adaptation and bounded behavior

- Start with no opponent-specific exploit assumptions; use only the current observation plus optional private memory accumulated from prior public actions in this process.
- If opponent tendencies are tracked, use only public actions, decay small samples, and cap deviations so noisy reads do not dominate the baseline.
- Honor the acting player’s observation boundary: use own hole cards and public board/actions only; never infer or access hidden cards.
- Treat `legal_actions` as authoritative and always return one legal Protocol v1 action with the matching request ID.

## Implementation plan

1. Inspect the root workspace and relevant `poker-core` API/README before selecting dependencies or hand-strength inputs. Inspect Matcher observation fields to determine which public history and position information is actually available; do not request protocol expansion for convenience.
2. Create `bots/aggressive-70/` as a separate Rust package following root workspace conventions and the `calling-station` JSON Lines example. Document its policy, protocol version, build, and launch instructions.
3. Implement and unit-test pure policy helpers: position classification, preflop tiering, starting-hand score, postflop category/texture decisions, sizing clamped to legal bounds, and action selection for each legal-action shape.
4. Keep configuration conservative and explicit: target VPIP (default 70%), premium three-bet tier, and sizing/threshold parameters. If full configurability adds complexity, start with documented constants.
5. Add deterministic scenario fixtures spanning positions, unopened pots, limpers, opens, premium three-bet spots, multiway pots, all streets, wet/dry boards, short stacks, and constrained legal actions. Ensure only the acting player’s cards influence its decision.
6. Run tournament/match batches against `calling-station` and other available baselines. Record VPIP, PFR, three-bet rate, aggression by street, showdown rate, chip EV per hand, and sample size. Compare by position and report uncertainty; tune toward 70% VPIP without treating the target as evidence of winning play.
7. Review policy failures and adjust thresholds with reproducible fixtures. Keep a stable baseline configuration and record each tuning change.

## Acceptance criteria

- A separate bot package is planned and documented without changing `calling-station` or Protocol v1.
- The implementation can process repeated JSON Lines requests and emit exactly one valid response for each, using only the supplied acting-player observation.
- Preflop opens widen by position; three-bets are value-focused and limited to the configured premium tier.
- Postflop decisions distinguish value, protection, draws, marginal showdown hands, and weak hands; aggression is conditional rather than an unconditional bet-every-street rule.
- Bets and raises respect all legal bounds and use the protocol’s resulting street contribution semantics.
- Batch evaluation reports observed VPIP near the 70% target and separately reports poker outcomes, with sample size and per-position breakdown.
- No opponent private information is exposed, read, logged, or persisted.

## Open tuning decisions

These can be settled during implementation and do not block this plan:

- Whether the reference table is six-max, full-ring, or mixed; position-aware logic should support the matcher’s actual table sizes.
- Exact hand-score thresholds and whether `TT`/`AQ` belong in the premium three-bet tier at each position.
- Effective-stack bands and opening/three-bet sizing constants.
- How many hands are needed for evaluation and what baseline opponents are available.

## Implementation status (2026-12-26)

Implemented as a separate workspace package `bots/aggressive-70/` without changes to Protocol v1, `poker-core`, `matcher` runtime behavior, `calling-station`, or the BFF wire contract. A development-only evaluation example was added at `matcher/examples/evaluate_bots.rs` with a dev-dependency on `aggressive-70`.

- Bot library/binary: `bots/aggressive-70/src/` (`policy.rs`, `hand_score.rs`, `position.rs`, `postflop.rs`, `observation.rs`, `config.rs`, `main.rs`). The executable depends only on `poker-core` for hand evaluation and `serde_json` for the JSON Lines protocol.
- Position is inferred from public preflop blind postings because v1 observations have no button field. Position labels and entry curves support table sizes 2–9. Equal blind amounts are documented as an inference limitation; postflop-first fallback is neutral.
- Preflop uses a reviewable heuristic score mapped to 1,326-combination percentiles, position-widening entry curves calibrated for a 70% target, selected over-limping versus limpers, and a value-only premium three-bet tier defaulting to `JJ+`/`AK`. `TT` and `AQ` can be enabled via configuration. Dominated offsuit hands are not called versus raises merely for VPIP.
- Postflop re-evaluates made tiers, draws, board texture, price, position, opponents, and effective stack each street using `poker-core::evaluate_five` over five-card subsets. Value/protection betting, strong-hand raises, restrained heads-up semi-bluffs, draw pot-odds calls, check-heavy marginal spots, and one-pair fold/check rules are implemented. Sizing is pot-relative and clamped to `legal_actions`.
- Deterministic fixtures: `bots/aggressive-70/tests/fixtures/scenarios.json` (29 scenarios, 44 steps) plus `tests/scenarios.rs` run the real binary through repeated JSON Lines requests, malformed input, privacy, legal-bound, configuration, and position-memory tests. Unit tests cover scoring, tiers, layout inference, postflop classification, draws, and texture.
- Batch evaluation harness lives in `matcher/examples/evaluate_bots.rs` and launches real bot subprocesses. It reports VPIP, PFR, three-bet opportunities/counts, aggression/showdown context, per-position breakdown, sample size, and chip EV with confidence intervals separately.

Recorded results against the only checked-in baseline (`calling-station`):

- 6-max: 1,500 hero-dealt hands over 181 short seeded games, stack 500, blinds 1/2, seed 42. Observed VPIP **69.5% ± 2.3** (95% CI 67.2–71.8), PFR 61.5%, showdown rate 74.1%, chip EV +79.77 ± 21.43 chips/hand (SD 423.38). Per-position VPIP: UTG 49.8%, next 54.9%, CO 68.6%, BTN 83.1%, SB 87.4%, BB 70.8%.
- 9-max exploratory: 900 hero-dealt hands, seed 7. Observed VPIP **67.1% ± 3.1** (95% CI 64.0–70.2), PFR 57.6%, chip EV +103.85 ± 43.29 chips/hand. Early-position frequencies remained tighter than late.

Tuning settles the open decisions as follows: reference curves support 6-max and full-ring; default premium three-bet tier is `JJ+`/`AK` with config toggles for `TT`/`AQ`; sizing is pot/big-blind relative with documented constants; evaluation uses short seeded game batches so stack depletion does not skew position samples. Exact tuning changes and caveats are recorded in `bots/aggressive-70/README.md`.

Limitations and honest interpretation: `calling-station` never raises or folds, so three-bet frequency is covered by fixtures/unit tests rather than observed in the baseline batch. Positive EV in this specific sample is not evidence of general winning play, VPIP is not a quality metric, and a 70% VPIP target is unusually loose in standard games.
