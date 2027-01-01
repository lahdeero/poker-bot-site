# aggressive-70

An independent loose-aggressive Protocol v1 poker bot. Its product target is a
loose-aggressive strategy profile that voluntarily enters roughly 70% of dealt
hands over a large sample, three-bets premium starting hands for value, applies
pressure with strong made hands, and raises very strong hands. The target is a
strategy profile, not a guarantee of positive expected value against every
field.

The bot follows [Bot Development Guide](../../documents/bots.md) and Protocol v1
from [`documents/protocol/protocol-v1.schema.json`](../../documents/protocol/protocol-v1.schema.json).
It does not modify `calling-station`, the wire contract, `poker-core`, or the
`matcher` runtime/orchestration behavior.

## Protocol behavior

- Reads one UTF-8 JSON Lines `decision_request` per turn from stdin.
- Validates `protocol_version: 1`, `type: "decision_request"`, the acting
  player's own cards, board length, and `legal_actions` shape.
- Writes exactly one `decision` response line with the same `request_id` and
  flushes stdout. Diagnostics go only to stderr.
- Reads only the acting player's own `hole_cards`; opponent `hole_cards` fields
  are ignored even if present. No hidden state, files, or other players' data
  are accessed.
- Treats `legal_actions` as authoritative. `bet` and `raise_to` totals are the
  resulting street contribution, clamped to `min_raise_to..=max_raise_to`.
  When raising is unavailable or a requested shape is impossible, it selects a
  legal fallback or fails clearly instead of inventing an action.
- Invalid requests/messages exit non-zero with a diagnostic on stderr and no
  fallback response.

The bot keeps only one piece of private in-process memory: position metadata
inferred from public preflop blind postings for the current hand. Every
decision uses the fresh observation. A process is expected to stay alive across
hands, as Matcher/BFF recommends.

## Strategy summary

### Position inference

Protocol v1 observations do not contain a literal button field. On the bot's
first preflop decision of a hand, the layout is derived from public blind
postings:

- The small blind is the dealt seat with the smallest positive street
  contribution.
- The big blind is the next dealt seat clockwise; its posted amount is used as
  the big-blind unit for sizing and raise detection.
- The button is the previous dealt seat before the small blind, or the small
  blind itself heads-up.

The same logic produces position labels and roles (`Early`, `Middle`, `Late`,
`SmallBlind`, `BigBlind`) for table sizes 2–9. If the process first sees a hand
postflop (not the normal lifecycle), a bounded neutral `UNKNOWN`/middle
fallback is used. Equal small/big blind amounts make blind identification
ambiguous; this is documented as a protocol-information limitation rather than
worked around by protocol changes.

### Preflop

- Starting hands are scored with a small reviewable heuristic based on pair
  rank, high-card strength, suitedness, connectivity, and broadway status. The
  heuristic is not solver-derived.
- Scores are mapped to percentiles over all 1,326 two-card combinations so
  position entry targets translate directly into a cutoff. Worst offsuit
  holdings are at the bottom of the ordering and are excluded earliest.
- Nominal entry targets widen from early to late position and normally target
  about 70% overall at a 6-max table. Early position still excludes the worst
  offsuit holdings. The default 6-max target curve is approximately
  UTG 50%, next 62%, CO 74%, BTN 86%, SB 90%, with BB entering mainly through
  value isolation/defense rather than checking its option. Targets scale with
  `target_vpip`; 3–5 handed and 7–9 handed tables use their own interpolation.
- First in: open-raise hands within the position entry target, expanding from
  early to late position. Marginal suited hands, connected hands, broadways,
  and selected offsuit hands enter progressively later.
- Versus limpers: isolate the stronger portion of the position range with a
  raise (about 3bb plus one bb per limper) and over-limp a bounded set of
  speculative hands. Offsuit weak holdings are not automatically limped behind
  the entire loose range. Once first in, the position target is raised rather
  than limped.
- Versus an open raise: only the configured premium tier value three-bets.
  Default tier is `JJ+` and `AK` (suited or offsuit). No bluff three-bet tier
  exists. Optional configuration can add `TT` and/or `AQ` for tuning.
- Facing a raise without a premium hand: call only within a position-based
  threshold tightened out of position, against larger prices, at shallow
  effective stacks, and for dominated weak offsuit holdings; otherwise fold.
  These hands are not called merely to chase the VPIP metric.
- Small blind completes a wide but bounded range versus limpers. Big blind
  checks its free option with weak hands (checks/blinds do not count as VPIP)
  and isolates strong hands. Blind posting is never treated as voluntary entry.

### Postflop

Each street is re-evaluated from the board, hole cards, pot, price, stack,
opponents, and position using `poker-core`'s five-card evaluator over all
five-card subsets (no rules are duplicated in the bot). The bot classifies:

- Made tiers: monster (trips/sets, straights, flushes, full houses, quads,
  straight flushes), strong (two pair), good (top pair, overpair), marginal
  (other pairs, ace/king high), weak (high card).
- Draws: flush draws, open-ended/strong straight draws, gutshots, combo draws.
  Draws are recomputed each street and disappear when the river arrives.
- Board texture: paired, two-suit/three-suit/four-suit, connected,
  straight-dense, wetness, and danger to one-pair hands.

Policy highlights:

- Monster and strong hands bet for value and raise when facing a bet; sizing
  rises with board wetness and very strong holdings.
- Good but vulnerable hands use small-to-medium value/protection bets; with
  multiple opponents on dry boards or dangerous turn/river textures they check
  more and call based on price, opponent count, position, and stack commitment.
- Marginal/weak hands check more often. Strong draws take restrained heads-up
  semi-bluffs in position or on wet/combo spots; multiway bluffs are avoided.
  River hands with no made value check rather than bluff unconditionally.
- Facing a bet, strong value and robust draws continue only when the pot price,
  board danger, and effective stack justify it. One-pair hands are not
  reflexively stacked off. Draw calls use street-dependent pot-odds limits;
  gutshots require a very cheap price. Good/marginal calls tighten when the
  board completes obvious draws.
- All bet/raise totals are pot-relative constants clamped to `legal_actions`
  bounds, including short-stack all-in totals represented as `raise_to`/`bet`
  with the maximum legal total.

### Sizing and configuration

Defaults live in `src/config.rs` (`PolicyConfig`, `PremiumTier`,
`SizingConfig`). They include the target VPIP, premium tier flags, isolation
and over-limp range fractions, blind-isolation fraction, open/iso/three-bet
sizes, and postflop value/protection/semi-bluff fractions.

Optional runtime overrides (invalid values fail at startup):

| Variable | Meaning | Default |
| --- | --- | --- |
| `AGGRESSIVE_70_TARGET_VPIP` | Nominal target VPIP fraction, `0.05..=0.95` | `0.70` |
| `AGGRESSIVE_70_PREMIUM_TT` | Add `TT` to premium three-bet tier | `false` |
| `AGGRESSIVE_70_PREMIUM_AQ` | Add `AQ` (suited/offsuit) to premium three-bet tier | `false` |

Blinds and stack are not configuration inputs: the bot derives the big-blind
unit from the public preflop posting pattern and reads stacks from each
observation.

## Build and launch

Build from the repository root using the shared workspace/lockfile:

```sh
cargo build --release -p aggressive-70
./target/release/aggressive-70
```

The executable runs directly as a Matcher/BFF subprocess (JSON Lines over
stdin/stdout). Example `ADMIN_BOT_REGISTRY` entries (use distinct `player_id`
values and add at least two bots total):

```json
[
  {"id":"aggressive-a","name":"Aggressive A","player_id":101,"program":"../target/release/aggressive-70","args":[]},
  {"id":"calling-a","name":"Calling A","player_id":102,"program":"../target/release/calling-station","args":[]}
]
```

The only library dependency of the bot executable is `poker-core` (for the
authoritative evaluator) and `serde_json`. The evaluation harness lives in
`matcher/examples/evaluate_bots.rs`; it is not a runtime dependency of the bot.

## Tests and deterministic fixtures

```sh
cargo test -p aggressive-70
```

- Unit tests cover hand scoring, premium tiers, position inference, postflop
  hand tiers/draws/texture, and all-in legality.
- `tests/fixtures/scenarios.json` contains 29 deterministic protocol scenarios
  (44 request/response steps) covering early/late position widening, unopened
  pots, limpers/over-limps, premium three-bet and flat spots, dominated folds,
  short stacks, multiway pots, dry/wet boards, flop/turn/river decisions,
  constrained legal actions, and privacy (extra opponent `hole_cards` ignored).
- `tests/scenarios.rs` runs the actual binary across the fixture sequence,
  checks exactly one valid response per request with matching `request_id` and
  legal action bounds, checks malformed input fails loudly, verifies hand
  changes reset position memory, checks opponent cards do not affect decisions,
  and tests `TT`/`AQ` premium configuration.

## Evaluation batch

Build the bot and baseline, then run the Matcher example harness:

```sh
cargo build -p aggressive-70 -p calling-station
cargo run -p matcher --example evaluate_bots -- \
  --hands 1500 --game-hands 10 --table-size 6 --stack 500 --seed 42 \
  --hero target/debug/aggressive-70 --villain target/debug/calling-station
```

The harness launches real Protocol v1 subprocesses, uses seeded Matcher games
through `SqliteRepository::in_memory()`, and restarts short games
(`--game-hands`, default 10) so stack depletion does not skew the position
sample. It reports strategy metrics (VPIP/PFR/three-bet opportunities and
counts, showdown rate, per-position breakdown, binomial 95% bands) separately
from poker outcomes (chip EV/hand with 95% confidence interval, standard
deviation, net chips, aggregate sample size). `--trace` prints per-hand active
seats/deltas for debugging.

### Recorded baseline run (default configuration)

6-max, 1500 hero-dealt hands, 181 short games, stack 500, blinds 1/2, seed 42,
opponent `calling-station`:

| Metric | Value |
| --- | --- |
| Observed VPIP | **69.5% ± 2.3** (95% CI 67.2–71.8) |
| PFR | 61.5% |
| Three-bet opportunities | 0/0 (calling-station never raises; premium tier covered by fixtures/unit tests) |
| Showdown rate / win | 74.1% / 29.1% |
| Chip EV/hand | +79.77 chips ± 21.43 (SD 423.38), n=1500 |
| Per-position VPIP | UTG 49.8% (n=225), next 54.9% (n=237), CO 68.6% (n=271), BTN 83.1% (n=313), SB 87.4% (n=143), BB 70.8% (n=236) |

9-max exploratory run (900 hero-dealt hands, seed 7, same settings/opponents):
observed VPIP **67.1% ± 3.1** (95% CI 64.0–70.2), PFR 57.6%, chip EV +103.85
± 43.29 chips/hand. Early-position frequencies were tighter, consistent with
position-aware widening.

Caveats: the only checked-in baseline is `calling-station`, which never raises
or folds, so three-bet frequency cannot be observed in this batch and the EV
figures reflect only that baseline. The positive chip EV in this sample is not
evidence that the profile is strong against other fields, and VPIP is a
behavioral metric, not a quality metric. The 70% target is unusually loose in
standard games.

## Tuning record

Tuning was driven by seeded batches against `calling-station` and deterministic
fixtures; the checked-in default is a stable baseline:

1. Initial preflop prototype used isolation fraction 0.68 with narrow
   over-limp filters (gap<=1 middle, gap<=2 late) and applied the dominated
   offsuit filter to small-blind completions. Batch evaluation showed observed
   VPIP ~68% under a 30-hand game batch but under-entered middle/late seats.
2. Removed the dominated-offsuit filter from small-blind completion (kept it
   only for calls facing raises, per plan) and set big-blind isolation to the
   explicit `bb_isolate_fraction` knob (0.60). This lifted blind/broadway entry
   without adding weak offsuit calls versus raises.
3. Raised isolation fraction from 0.68 to 0.73 and expanded selected
   over-limps (middle gap<=2, late gap<=3). Observed 6-max VPIP moved toward
   69–70% while keeping early-position quality and selected late speculation.
4. Final baseline: isolation fraction 0.79, middle over-limps include gap<=2,
   K9o+/A9o-style selected offsuit hands, and A5o+; late over-limps include
   gap<=4, broadways, and aces. Short-game batch evaluation
   (`--game-hands 10`) gave 69.5% ± 2.3 VPIP at 6-max (1500 hands) and
   67.1% ± 3.1 at 9-max (900 hands). No changes were made to the matcher runtime,
   `poker-core`, Protocol v1, or `calling-station` (only the separate
   `matcher/examples/evaluate_bots.rs` evaluation example was added).
