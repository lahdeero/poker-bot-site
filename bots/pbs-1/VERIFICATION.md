# PBS-1 Verification

Measured on this local host (16 cores / 15 GiB, release builds, `previous_hands`
enabled = 10, 20-hand cap per game, 50/100 blinds, 10,000 chips unless noted).
Sample sizes below are modest; these are implementation smoke/regression
measurements, not the final long-run confidence-interval/lbr acceptance suite
from `documents/plans/PBS-1 Bot Plan.md`.

## Automated tests and protocol checks

```sh
cargo test -p pbs-1
```

Result: 24 tests pass (13 unit + 6 protocol-conformance/lifecycle + 5 strategy/blueprint
scenarios):

- All seven `documents/protocol/fixtures/context-cases.json` cases return legal
  responses with matching envelopes, including legacy requests and ten previous
  hands.
- Opponent `hole_cards` with malformed sentinel values are ignored and do not
  change decisions.
- Malformed requests exit non-zero with no stdout; empty stdin exits `0`.
- Fast evaluator ordering matches `poker-core` on 250 randomized seven-card
  deals.
- Scenarios cover mixed preflop opening/folding, light-3bet defense widening,
  short-stack call legality, flop trash fold, and river air bluff-raise gating.

Every evaluated PBS-1 response below was accepted by Matcher (100% legal-action
rate). Observed release latency in the harness runs was typically p50 ~2.8-4.2
ms, p95 ~5-10 ms, max ~16 ms; first response under 1 ms (plus tiny process
startup).

## Match evaluations

Run from the repository root:

```sh
cargo run --release -p matcher --example evaluate_bots -- \
  --hands <N> --game-hands 20 --table-size <2|6> --stack 10000 \
  --small-blind 50 --big-blind 100 --seed <seed> --hero-seat 1 \
  --previous-hands 10 --hero target/release/pbs-1 --villain <villain>
```

| Matchup | Hands/games | Seed | PBS-1 EV/hand | Win rate / notes |
| --- | ---: | ---: | ---: | --- |
| vs Calling Station (HU) | 200 / 17 | 42 | +554.40 chips (+5.54 bb/hand, 95% CI ±2.35) | 59.6% showdown wins, legal 100% |
| vs Aggressive 70 (HU) | 500 / 28 | 100 | +27.97 chips (+0.28 bb/hand, ±1.23) | positive point estimate |
| vs Aggressive 70 (HU) | 500 / 27 | 300 | -10.95 chips (-0.11 bb/hand, ±0.93) | combined 1000 hands ~+0.09 bb/hand |
| vs G5 (HU) | 300 / 17 | 700 | -7.86 chips (-0.08 bb/hand, ±1.92) | competitive; high variance |
| vs G5 (HU) | 300 / 17 | 900 | -41.63 chips (-0.42 bb/hand, ±1.91) | combined 600 hands ~-0.25 bb/hand |
| vs NoRegrets (HU) | 100 / 6 | 1100 | +293.63 chips (+2.94 bb/hand, ±2.82) | measured during implementation; legal 100% |
| vs 5× Calling Station (6-max) | 300 | 42 | +1690.50 chips (+16.91 bb/hand, ±9.96) | legal 100% |
| vs 5× Aggressive 70 (6-max) | 200 / 10 | 42 | +129.26 chips (+1.29 bb/hand, ±1.99) | legal 100% |

Latest HU rows above use the default 0.15 blueprint-prior weight. The prior
build/measurement variations were within the wide sample confidence intervals;
the long-run evaluation in the plan's acceptance gates remains necessary.

An earlier 100-hand HU run against CFR NLHE 6max with seed 500 measured
+0.655 bb/hand and 100% legal actions during implementation; rerunning the CFR
adapter was skipped after it became slow to load its large local assets.

## CFR+ blueprint reproduction

The embedded preflop blueprint artifact is reproducible with the in-repo
external-sampling MCCFR/CFR+ trainer (no external assets):

```sh
cargo run --release -p pbs-1 --example train_preflop_blueprint -- \
  --iterations 2000000 --equity-samples 80 --seed 12345 \
  --output bots/pbs-1/assets/preflop_blueprint.json
```

The trainer uses the fast strategy evaluator to build the 169-class preflop
equity matrix and solves the heads-up preflop betting tree over fold/call/raise
actions, writing average mixed strategies for seven infosets (SB open, BB vs
limp, SB limp-vs-raise, BB vs raise, SB vs 3-bet, BB vs 4-bet, and BB vs limp
3-bet). The bot parses the embedded artifact at startup and delegates the
configured fraction of HU preflop decisions (`PBS1_BLUEPRINT_WEIGHT`, default
0.15) to the blueprint prior; the remaining decisions use the chart/read layer.
The artifact is 72 KB and requires no mmap/RAM-heavy load.

Note: a long Aggressive-70 evaluation (2,000-hand run, seed base 100) hit an
existing Aggressive-70 short-stack issue where it emitted a bet below the big
blind after its stack fell to 96 chips (seed 129 hand 19), causing Matcher to
raise `Core { hand: 19, player: Some(PlayerId(102)), source: IllegalAction }`.
PBS-1 does not modify existing bots; the benchmark runs above stop before that
state. No PBS-1 illegal action was observed.

## Remaining validation work

- Longer multi-seed HU/6-max runs with duplicate-deal confidence intervals.
- Search-enabled G5/Sharingan comparisons and additional external/scripted
  counter-strategy tests.
- Local best-response/approximate exploitability checks and an offline
  CFR+/DCCFR blueprint-training comparison, as described in the plan.
