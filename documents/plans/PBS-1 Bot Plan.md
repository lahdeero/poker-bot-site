# PBS-1 Bot Plan

## Purpose and scope

Plan **PBS-1**, a new in-repo Texas Hold'em bot intended to be stronger than every
bot currently in the project. This document is research and planning only: it does
not implement PBS-1, change Protocol v1, change `poker-core` or `matcher`, or add
code. The bot name was set by the user as **PBS-1**.

The plan covers:

1. A strengths/weaknesses audit of the six current bots, using their code/docs,
   the POK-51 tournament, and the stored POK-51 hand actions.
2. A review of the academic poker-AI literature and the concrete lessons for PBS-1.
3. The proposed PBS-1 architecture, training/data workflow, and evaluation gates.
4. Risks, constraints, and an ordered implementation roadmap for later tasks.

### Definition of "better than every existing bot"

PBS-1 is successful when all of the following hold:

- In repeated long-run head-to-head matches it has positive expected chip result
  and a higher game win rate than every current bot (Calling Station, Aggressive 70,
  G5, Poker Sharingan, CFR NLHE 6max, NoRegrets), for both heads-up and 6-max, with
  balanced seats and held-out seeds.
- It wins repeated POK-51-style Swiss tournaments (multiple seed sets), not just a
  single 20-hand-capped run. Because 20-hand HU games are high variance, the final
  evidence must include longer matches and confidence intervals.
- It is not merely a counter-strategy to one weak opponent: it remains robust to
  off-menu bet sizing, short stacks, 2-6 players, and stronger opponents (for example
  G5 and Sharingan with online search enabled).
- It satisfies Protocol v1, legal-action, privacy, startup, latency, and memory
  constraints, and its improvement over the current field is supported by both
  results and approximate exploitability/best-response checks.

## Current bot audit

### Evidence used

- `bots/*/README.md`, `UPSTREAM.md`, and `VERIFICATION.md` for each bot.
- `documents/plans/Aggressive 70 VPIP Bot Plan.md` and
  `documents/plans/External Poker Bots Integration Plan.md`.
- `tournaments/POK-51/REPORT.md`, `standings.csv`, `games.csv`, `results.json`, and
  the `poker.sqlite` hand event logs for tournament game IDs.

### POK-51 results (70 rounds, 210 HU games, 20-hand cap, 50/100, 10,000 chips)

| Rank | Bot | W-L-D | Points | Win % | Net chips | Avg final stack |
| ---: | --- | --- | ---: | ---: | ---: | ---: |
| 1 | Aggressive 70 | 54-16-0 | 54 | 77.1% | +217,601 | 13,109 |
| 2 | G5 | 45-25-0 | 45 | 64.3% | +5,367 | 10,077 |
| 3 | Poker Sharingan | 38-31-1 | 38.5 | 55.0% | +24,671 | 10,352 |
| 4 | NoRegrets | 36-32-2 | 37 | 52.9% | -35,194 | 9,497 |
| 5 | Calling Station | 30-37-3 | 31.5 | 45.0% | -172,195 | 7,540 |
| 6 | CFR NLHE 6max | 3-65-2 | 4 | 5.7% | -40,250 | 9,425 |

Observed action-profile metrics from the same POK-51 stored hands (2-player only;
approximate parsing of preflop/postflop action logs):

| Bot | Hands | VPIP | PFR | Postflop bets/raises | Postflop calls | Postflop folds | WTSD | W$SD |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Calling Station | 1,329 | 62.4% | 0.0% | 0 | 551 | 0 | 77.6% | 52.3% |
| Aggressive 70 | 1,199 | 69.8% | 60.0% | 477 | 37 | 115 | 34.9% | 52.4% |
| G5 | 1,233 | 63.8% | 50.6% | 557 | 22 | 31 | 25.4% | 53.0% |
| Poker Sharingan | 1,374 | 12.2% | 11.7% | 153 | 32 | 20 | 16.4% | 56.4% |
| CFR NLHE 6max | 1,400 | 0.0% | 0.0% | 0 | 0 | 0 (1,610 checks, 861 folds) | 28.7% | 57.7% |
| NoRegrets | 1,335 | 54.2% | 5.3% | 0 | 288 | 0 | 60.1% | 49.4% |

Interpretation caveat: the tournament is heads-up with a 20-hand cap at 10,000
chips, while several bots are optimized for 6-max, different stack depths, or
different bet menus. These numbers diagnose behavior; they are not a complete
measure of each bot's general strength.

### Bot-by-bot findings

#### Calling Station (in-repo, Rust)

- **What it is:** minimal Protocol v1 example that checks when possible and calls
  otherwise; never folds or raises.
- **Strengths:** very simple, fast, 100% deterministic, useful protocol baseline;
  cannot be bluffed and accidentally reaches many showdowns (WTSD 77.6%).
- **Weaknesses:** no aggression, no folding, no hand reading; loses to value bets
  and thin value; net -172,195 chips in POK-51. It is the floor of the field, not
  an aspiration.
- **Relevant lesson:** any serious PBS-1 policy must clearly beat this profile with
  disciplined value extraction, not by copying its passivity.

#### Aggressive 70 (in-repo, Rust heuristic)

- **What it is:** hand-crafted position-aware loose-aggressive policy using
  `poker-core` evaluation, heuristic hand tiers, fixed position entry curves, and
  pot-relative postflop rules.
- **Strengths:** empirically the POK-51 winner (77.1%, +217,601 chips); it pressures
  passive opponents, opens/raises a very wide range (VPIP 69.8%, PFR 60.0%), and
  takes value with strong hands. Also works across 6-max/9-max sizes and stack
  depths without external assets.
- **Weaknesses:** not solver/CFR-derived; deterministic threshold strategy with no
  range construction, no search, no cross-hand opponent model, and no mixed strategy.
  It over-folds to postflop aggression (folds 115 of 152 postflop bets faced, 75.7%)
  and commits heavily preflop. Its POK-51 edge is partly field exploitation and
  partly the tournament's 20-hand format; long-run 6-max strength is unproven.
- **Relevant lesson:** aggression and position awareness win against this field,
  but pure deterministic heuristics have a low ceiling and are exploitable by a
  stronger opponent that adapts.

#### G5 (external MIT adapter, C# + C++ native)

- **What it is:** 2018 ACPC six-player NLHE winner; Bayesian online opponent
  modeling plus expectiminimax search over modeled ranges, with bundled prior stats.
- **Strengths:** strongest traditional opponent-modeling/search bot in the field;
  second in POK-51 (64.3%, +5,367 chips), high hand win rate, 6-max 200BB preset,
  handles bounded `previous_hands` (up to 10) for cross-hand updates, 100% legal.
- **Weaknesses:** heavy startup/CPU (~1.8 s startup, ~584 MiB RSS, 40-522 ms warm
  decisions in recorded 6-max evaluations); hardcoded 2:1 blinds and 32-bit chip
  amounts; 6-max/200BB oriented, HU out of distribution; only 10 previous hands and
  cross-hand context is off unless `ADMIN_BOT_PREVIOUS_HANDS` is enabled; search is
  deterministic with sampling disabled; it models opponents but does not solve a
  full blueprint in the modern deep-search sense, and loses 5-15 to Aggressive 70 in
  POK-51. Its 25.4% WTSD and 31 postflop folds show a fold-heavy pressure response.
- **Relevant lesson:** opponent modeling adds real value, but fixed priors/limited
  history and preset assumptions leave exploitable gaps. PBS-1 should keep opponent
  modeling but combine it with a stronger blueprint and search, and must support
  off-preset stacks and HU/6-max cleanly.

#### Poker Sharingan (external Apache-2.0 bridge, Rust + local HTTP server)

- **What it is:** Pluribus-style Rust MCCFR blueprint for 2-6 players with optional
  turn/river real-time search; light `B-local-2e10` blueprint (~28.3 GB) used in this
  repo.
- **Strengths:** modern blueprint approach; third in POK-51 (55.0%, +24,671 chips)
  despite being tuned for 6-max; very fast warm blueprint answers (p50 ~2 ms);
  explicit legal-action validation; optional search support.
- **Weaknesses:** light `local` menu and blueprint-only default; 28.3 GB mmap causes
  disk/page-cache latency spikes (p95 up to ~1.2-1.8 s) on this 15 GiB host; upstream
  documents confirmed profitable attacks on the published checkpoints (+2,307 mbb/game
  vs SHARINGAN-1 without search; chip-rounding attack even larger with search off);
  no cross-hand opponent model (`previous_hands` ignored); HU is explicitly out of
  distribution for its 6-max blueprints. In POK-51 it folded preflop 60.9% of hands
  (VPIP 12.2%, PFR 11.7%) and reached only 16.4% of showdowns — overly tight in the
  HU/6-max-mismatch setting. Search is off by default.
- **Relevant lesson:** a blueprint plus search is the right family, but the current
  instance is a constrained research baseline, not an unbeatable bot. PBS-1 should
  use a right-sized abstraction, search on the local decision budget, and opponent
  adaptation that Sharingan lacks.

#### CFR NLHE 6max (external research adapter, Python + native)

- **What it is:** pretrained tabular CFR average policies for HU20/HU100 (and
  three-player when larger assets are provided) over a fixed `min-pot-conditional-jam`
  menu; no real-time search.
- **Strengths:** theoretically grounded average-strategy CFR; reproducible pinned
  assets; very fast per-decision lookup; useful research baseline and possible
  source of ideas for menu/abstraction.
- **Weaknesses:** empirical last place in POK-51 (5.7%). In POK-51 it never
  voluntarily entered a pot (0% VPIP/PFR; 861 folds and 1,610 checks) — consistent
  with the configured HU20 2,000-chip preset being far off the 10,000-chip event,
  plus its fixed menu/uniform fallback behavior. Preset strictness, off-menu
  translation, no search, no cross-hand opponent model, huge HU100 load time/RAM, and
  unresolved upstream `pokers` license further limit it.
- **Relevant lesson:** a trained blueprint must be evaluated and exposed at the
  actual stack/menu/player-count presets; tight preset calibration can make a
  principled strategy unusable. PBS-1 must remain legal and competent off-preset and
  should scale actions continuously (or have a dedicated off-preset fallback policy).

#### NoRegrets (external MIT Rust adapter, locally trained blueprint)

- **What it is:** Rust Pluribus-style 2-6 player MCCFR blueprint with EMD buckets,
  Bayesian range tracking, and optional online resolving; built locally from MIT
  source; this repo supplies a `serve` patch.
- **Strengths:** best long-term in-repo-friendly foundation: Rust-native, MIT code,
  2-6 players, no large external download required, rich upstream eval tooling,
  local training is practical on 16 cores (~30M iterations in this repo; upstream
  documents ~1 h at 200M on 16 cores). Fourth in POK-51 (52.9% game win rate) with
  zero postflop bets/raises and zero postflop folds across 1,335 hands in the stored
  tournament log — very passive in that HU run.
- **Weaknesses:** the 30M blueprint is too weak for top play; upstream itself reports
  a multiway LBR lower bound of +929 ±319 mbb/hand and poor Slumbot/Pluribus
  comparisons; coarse `pluribus` menu with 12 buckets; public repo is ~12 months
  behind and publishes no trained blueprints; search is off by default and recorded
  evaluation showed it can worsen results; ~19 s startup and ~5.8 GiB RSS for 30M;
  no cross-hand opponent model; its argmax blueprint was severely passive in POK-51.
- **Relevant lesson:** NoRegrets is the best Rust codebase to reuse or fork for the
  thinking engine, but it cannot be used out-of-the-box. PBS-1 needs better training,
  finer abstraction/menu coverage, active search, and an opponent-adaptation layer.

### Field-level gaps PBS-1 must fill

1. **No current bot combines all four strengths:** a strong blueprint, bounded
   real-time search, opponent adaptation, and robustness to off-menu/off-preset
   states. Every bot is missing at least one.
2. **Two exploitable profile extremes dominate the field:** Calling Station never
   folds/raises; NoRegrets is postflop check/call-only in POK-51; CFR is
   check/fold-only; Sharingan is very tight in HU. Aggressive 70 wins by attacking
   these leaks, not by balanced play.
3. **Pace of improvement:** deterministic thresholds and static blueprints leave
   clear counter-strategies. Mixed strategies and online search are needed to stay
   ahead as opponents improve.
4. **Context limits:** Protocol v1 gives full current-hand public history and up to
   10 previous hands only when enabled. PBS-1 should use all available public
   context and keep its own long-run opponent memory in-process, while respecting
   the protocol/privacy boundary.

## Academic research synthesis

### Key literature

| Topic | Work | Main takeaway for PBS-1 |
| --- | --- | --- |
| CFR and HULHE solve | Bowling et al., *Heads-up Limit Hold'em Poker Is Solved*, Science 2015 | Counterfactual regret minimization on an abstraction is strong enough to solve HULHE; equilibrium-style strategy generation is the foundation, not hand rules. |
| MCCFR | Lanctot et al., *Monte Carlo Sampling for Regret Minimization in Extensive Games*, NeurIPS 2009 | Sampling-based CFR makes large Hold'em games tractable; blueprint training can use sampled regret minimization. |
| CFR+ | Tammelin, *Solving Large Imperfect Information Games Using CFR+*, arXiv:1407.5042 (2014) | Regret-matching+ accelerates convergence dramatically; practical default for large abstractions. |
| DeepStack | Moravčík et al., *DeepStack: Expert-Level AI in No-Limit Poker*, Science 2017 (arXiv:1701.01724) | Depth-limited search with learned value functions can play strong HUNL; decomposition + learned intuition is feasible without enumerating the full tree. |
| Libratus | Brown & Sandholm, *Superhuman AI for Heads-Up No-Limit Poker: Libratus Beats Top Professionals*, Science 2018 | Blueprint + nested safe subgame solving is superhuman; search quality and action abstraction matter. |
| Pluribus | Brown & Sandholm, *Superhuman AI for Multiplayer Poker*, Science 2019 | Multiplayer NLHE is tractable with self-play blueprint + search; multiway requires different handling than two-player zero-sum. |
| ReBeL | Brown et al., *Combining Deep RL and Search for Imperfect-Information Games*, NeurIPS 2020 (arXiv:2007.13544) | Value-based self-play + search converges to Nash in two-player zero-sum; reduces hand-crafted domain knowledge. |
| Student of Games | Schmid et al., *Student of Games*, Science Advances 2023 (arXiv:2112.03178) | Unified guided search, self-play learning, and game-theoretic reasoning beats the strongest open HUNL agent (Slumbot). |
| Depth-limited solving | Brown, Sandholm & Amos, arXiv:1805.08195 (2018) | A master-level HUNL bot defeated top agents on a 4-core CPU / 16 GB RAM setup using depth-limited search and value functions. This size of hardware is close to our host. |
| Value functions | Kovařík et al., arXiv:1906.06412 (2019) | Public information is sufficient context for depth-limited value functions; value networks generalize across subgames. |
| Safe search | Zhou et al., *DecisionHoldem*, arXiv:2201.11580 (2022) | Safe depth-limited subgame solving with diverse opponent ranges beat Slumbot/OpenStack by >700 mbb/h; open-source implementation exists. |
| Exploitability measurement | Lišý & Bowling, *Equilibrium Approximation Quality of Current No-Limit Poker Bots*, arXiv:1612.07547 (2016) | Existing abstract-game bots are often poor Nash approximations; local best response / exploitability bounds are essential evaluation tools, not optional. |
| Abstraction | Ganzfried & Sandholm, AAAI 2014; Johanson et al., AAMAS 2011 | Card/action abstraction choices dominate blueprint quality; potential-aware and EMD-based bucketing outperform naive abstractions; evaluate abstraction quality explicitly. |
| Regret algorithms | Farina, Kroer & Sandholm, arXiv:2007.14358 (2020) | Predictive/DCFR-style regret minimizers accelerate large-game solving; use modern solvers rather than vanilla CFR only. |
| Self-play RL | Heinrich & Silver, arXiv:1603.01121 (2016); Zha et al., arXiv:1910.04376 (2019) | NFSP and RLCard are useful for experimental neural agents/tooling, but do not ship ready strong NLHE bots; not the first lever for PBS-1. |
| Survey | Sonawane & Chheda, arXiv:2401.06168 (2024) | Contrasts GTO vs exploitative play, abstraction, bet sizing, and multiway limitations; supports a hybrid blueprint/search/exploitation design. |

### Lessons distilled

1. **Blueprint first.** Strong NLHE bots start from an equilibrium-approximation
   blueprint trained with CFR/MCCFR on a carefully chosen abstraction. Heuristic
   rules are useful for fast fallbacks and baselines, not the main brain.
2. **Search is the biggest strength multiplier.** Depth-limited real-time search
   with value functions (turn/river exact, flop depth-limited) turns a blueprint into
   a substantially stronger player and is practical on CPU with the right leaf
   values.
3. **Abstraction and action translation determine robustness.** A fixed narrow menu
   causes off-menu fallback disasters (as seen in POK-51). PBS-1 needs a wider
   training menu and principled action translation for arbitrary opponent sizes.
4. **Multiway is not HUNL.** Two-player zero-sum theory and exploitable checking do
   not directly transfer to 6-max; use Pluribus-style self-play and evaluate 6-max
   separately, while still using stronger two-player search where possible.
5. **Opponent modeling should be bounded.** G5 shows the value of Bayesian ranges
   and cross-hand stats, but public blueprints lack this. PBS-1 should track
   opponent ranges and tendencies and apply capped exploit deviations; it must not
   overfit to small samples or become trivially counter-exploitable.
6. **Measure exploitability and variance.** POK-51's 20-hand cap is noisy; LBR
   estimates, long-run duplicate seeds, balanced seats, and confidence intervals are
   required to claim "better than everyone."

## Proposed PBS-1 design

### Recommended approach

Build PBS-1 as a new Rust package under `bots/pbs-1/` speaking Protocol v1, with a
hybrid architecture:

**abstract CFR blueprint + bounded real-time search + Bayesian opponent model +
capped exploit adaptation + strict protocol/privacy layer.**

Recommended practical path:

- Use the MIT-licensed NoRegrets Rust solver/search code (already pinned and
  patched in this repo) as a **starting codebase or reference** for the CFR engine,
  range tracker, and search plumbing, but build PBS-1 as a distinct bot package with
  its own abstraction, training pipeline, opponent model, and policy. Do not edit
  existing bot packages or `poker-core`/`matcher`/Protocol v1 to accommodate PBS-1.
- If reusing NoRegrets code does not cleanly support the required upgrades, vendor
  only reviewed MIT components or implement the solver/search core in-repo under
  `bots/pbs-1/`. Keep upstream license/attribution and artifact provenance explicit.
- Do not make an ensemble/meta-bot the primary design. It would add latency and
  resource cost and is not an academically clean path; it may be considered only as
  a later comparison experiment.

### Architecture

```text
Protocol v1 decision_request
  -> strict validation / privacy check / public-state reconstruction
  -> belief state: public hand state + opponent ranges + cross-hand opponent profile
  -> strategy layer:
       preflop: solver-derived mixed blueprint charts
       postflop: blueprint + depth-limited real-time search (CFR+/safe resolving)
       exploit modifier: bounded, based on opponent profile and range beliefs
  -> action translation to legal_actions (off-menu sizes, all-in/short stack)
  -> mixed-strategy sampling (independent strategy RNG)
  -> Protocol v1 decision_response
```

### Components

1. **Protocol and state layer**
   - Strict Protocol v1 parsing/validation, own-cards-only privacy, decimal-string
     chip/ID handling, authoritative `legal_actions`, clean stdout/stderr lifecycle,
     exact one response per request.
   - Reconstruct exact public state from `observation` + `hand` and retain
     in-process history; use `previous_hands` when present but never require it.
     Handle legacy requests, malformed input, off-menu actions, side pots/all-ins,
     and 2-6 players.
   - Test parity between PBS-1's internal state and `poker-core`/Matcher observations
     on every decision.

2. **Abstraction and blueprint**
   - Train HU and 6-max blueprints separately if data shows material differences
     (HU and 6-max action geometry differ and current bots prove preset mismatch is
     costly).
   - Card abstraction: use potential-aware/EMD-style bucketing (or validated
     k-means as an initial step), with river closer to exact. Compare 12/24/48+
     buckets empirically on LBR and match results; NoRegrets' 12 buckets was too
     coarse.
   - Bet abstraction: include more than the minimal menu — preflop open sizes,
     3-bet/4-bet sizes, postflop 1/3, 1/2, 2/3, pot, and all-in — so the blueprint is
     not brittle to Aggressive 70/G5-like sizing. Add robust action translation for
     off-menu wagers; never fall back to check/fold by accident off-preset.
   - Use CFR+/DCFR-style regret minimizers; train with self-play MCCFR; save
     reproducible seeds/checkpoints/checksums outside git (artifacts remain local,
     documented in the bot README).
   - Keep a fallback preflop/postflop chart policy so PBS-1 is legal and competent
     even if model artifacts are missing during development; the final bot requires
     the checked artifact at runtime.

3. **Real-time search**
   - Turn and river: depth-limited subgame solving with sampled/exact card ranges,
     bounded by a per-decision budget and fallback to blueprint on timeout.
   - Flop: depth-limited search using learned value functions for leaf nodes
     (public-state value network) or a trained composite value estimator; evaluate
     benefit versus CPU/latency before enabling by default.
   - Use safe resolving/opponent-diverse ranges (DecisionHoldem/Libratus-style) to
     reduce exploitability; track timeout/fallback statistics.
   - Budget target on this 16-core/15 GiB host: p50 well under 250 ms, p95 under
     1-2 s, hard internal cap below the BFF 10 s deadline; keep worst-case memory well
     below the host limit (target < 4-8 GiB RSS) and avoid 28 GB mmap-style disk
     paging.

4. **Opponent model and exploit layer**
   - Bayesian range tracker for current hand, updated from public actions; widen
     beliefs for off-menu bets and unusual lines; no hidden information.
   - Cross-hand profile using `previous_hands` plus in-process memory across the
     whole match: VPIP/PFR/3-bet/fold-to-bet/fold-to-cbet/aggression/showdown
     tendencies, with decay and sample-size shrinkage. Note that Protocol v1/BFF
     currently supplies at most 10 previous hands and only when
     `ADMIN_BOT_PREVIOUS_HANDS=10`; the plan should request that setting for
     evaluation and default dev config. A future protocol extension for more
     context would need a separate approved plan.
   - Archetype/exploitation layer: identify broad opponent types (calling
     station, loose-aggressive, tight-passive, balanced/solver) from observed
     public behavior and apply bounded deviations (thin value vs callers, more
     bluff/value pressure vs over-folders, reduced bluffing vs stations, etc.).
     Cap deviation strength to avoid catastrophically overfitting or being exploited
     by a counter-strategy.
   - Do not hard-code behavior by bot name in the strategy; profiles should be
     learned from public actions. A togglable "field exploit" parameter is useful
     for ablation experiments.

5. **Randomization and safeguards**
   - Sample from mixed strategies with a strategy RNG independent of Matcher deck
     seeds; deterministic unit-test seeds and configurable evaluation seeds.
   - Deterministic legal fallback only for missing artifacts/malformed states; never
     silently invent an action.
   - Keep all strategy state inside the bot process; no filesystem/SQLite/Matcher
     inspection; logs go to stderr and contain no cards or secrets.

### What makes PBS-1 stronger than the current field

- Against **Calling Station**: value-bet thinner with strong hands and remove
  bluffs that never fold it; never rely on it folding.
- Against **Aggressive 70**: defend/call wider than heuristic baselines against its
  wide opening range, attack its 75.7% postflop fold-to-bet tendency with
  disciplined pressure, and use mixed strategies so its deterministic thresholds
  cannot exploit us.
- Against **G5**: contest with stronger search/blueprint play and exploit its
  preset/blind limitations; avoid relying on its 10-hand context and pressure its
  lower WTSD spots.
- Against **Sharingan**: widen aggressively against its 60.9% preflop fold rate in
  HU and its tight overall VPIP; force it into off-menu/off-preset spots; do not
  rely on its default blueprint-only mode staying off.
- Against **CFR NLHE 6max**: its preset fallback and passivity are exploitable; in
  general, avoid becoming a similarly brittle fixed-menu bot.
- Against **NoRegrets**: exploit extreme postflop passivity/missing folds and
  coarse-menu weaknesses; in general, avoid its blueprint-level passivity via search
  and diversified training.
- Against **unknown/stronger opponents**: rely on the blueprint + search core and
  bounded exploitation; measure with LBR and self-play, not only the six current
  bots.

## Evaluation and acceptance plan

### Harnesses and metrics

- Extend/reuse `matcher/examples/evaluate_bots.rs` and a repeatable Swiss/round-robin
  runner based on the POK-51 workflow.
- Report separately:
  - Outcomes: game win rate, chip EV/hand and bb/100 with 95% confidence intervals,
    net chips, average final stack, bust rate.
  - Behavior: VPIP, PFR, 3-bet/4-bet rates, aggression by street, c-bet/fold-to-bet,
    WTSD, W$SD, all-in rate, timeouts/fallbacks.
  - Resources: startup time, first decision, warm p50/p95/max latency, peak RSS,
    legal-action rate (must be 100%).
- Statistical design: balanced seats, at least multiple distinct seed sets, and
  enough games/hands that confidence intervals distinguish PBS-1 from the current
  best (not just 20-hand samples). Include duplicate/dealt-seed variance control
  where practical.
- Exploitability/robustness: compute local best response or approximate
  best-response for PBS-1's blueprint/abstract game where feasible; test against
  scripted counter-strategies (over-folder, calling station, maniac, off-menu sizing)
  and against G5/Sharingan with their stronger/search modes enabled.
- Presets: 50/100 blinds, 10,000 and 20,000 stacks, HU and 6-max, `previous_hands`
  0 and 10, 2-6 seats, off-menu bet sizes, short stacks/all-ins.

### Phase gates

1. **Gate 0 — Evaluation baseline:** reproducible baseline measurements for all six
   bots in both HU and 6-max, including longer matches and confidence intervals;
   baseline harness confirmed independently of POK-51's 20-hand cap.
2. **Gate 1 — PBS-1 protocol/state core:** 100% legal actions, privacy tests pass,
   clean lifecycle, handles all presets and malformed input; deterministic baseline
   policy can run in the BFF and tournament harness.
3. **Gate 2 — Blueprint bot:** trained HU + 6-max blueprint with wider menu and finer
   buckets beats the passive/stale baselines (at minimum clear positive EV vs
   Calling Station, CFR fallback, and 30M NoRegrets) and is not trivially exploitable
   by simple LBR/scripted counters.
4. **Gate 3 — Search bot:** bounded real-time search improves over the blueprint
   alone on held-out seeds and moves PBS-1 to statistically positive head-to-head
   vs G5, Sharingan, and Aggressive 70 in long-run matches.
5. **Gate 4 — Opponent adaptation:** bounded profile/exploit layer improves pool
   results without degrading robustness/LBR or self-play; PBS-1 is ranked first in
   repeated POK-51-style tournaments and beats every current bot over sufficient
   samples.
6. **Gate 5 — Final robustness:** latency/memory/startup within limits, docs and
   license/artifact provenance complete, full regression suite passes, and final
   benchmark report is reproducible on this host.

### Risks and mitigations

| Risk | Mitigation |
| --- | --- |
| Blueprint/search quality insufficient to beat G5/Sharingan/Aggressive 70 | Start with strong CFR+/MCCFR training, wider menu, better buckets; use depth-limited search and value nets; gate each phase on head-to-head data. |
| Training/CPU/RAM cost on 15 GiB host | Keep compact abstract blueprint, use incremental/parallel training, quantize/mmap only moderate artifacts, bound search budget; avoid full 28 GB external blueprints. |
| Overfitting to the six known bots / POK-51 format | Learn behavior online rather than hard-coding names; evaluate held-out seeds, longer matches, mixed 6-max tables, and self-play/LBR; use capped exploitation. |
| Off-menu/preset failures (CFR/POK-51 failure mode) | Train on a wider menu; continuously scale stack/blind/player-count inputs; test off-preset and short-stack cases; principled action translation plus safe fallback. |
| Search timeout/instability | Hard time budgets, anytime blueprint fallback, per-decision timeout telemetry, concurrency limits, BFF deadline margin. |
| Protocol/context limits (`previous_hands` max 10) | Track in-process history; request BFF previous-hands=10 for evaluation; propose no protocol change without a separate approved plan. |
| Licensing/provenance | Keep MIT/Apache/upstream notices; no unresolved CFR `pokers` components; trained artifacts outside git with checksums and reproduction scripts. |
| Variance in short matches | Long-run evaluation and confidence intervals; do not declare victory from a single Swiss run. |

## Implementation roadmap (for follow-up tasks, not this task)

1. **Task A — Benchmark harness and baseline:** add/run long-run HU and 6-max
   evaluation, metrics extraction from SQLite, LBR/scripted-counter checks; record
   baseline reports.
2. **Task B — PBS-1 protocol/state skeleton:** new `bots/pbs-1/` Rust package with
   strict Protocol v1 adapter, public-state reconstruction, conformance/privacy
   tests, configurable runtime limits, and deterministic fallback policy.
3. **Task C — Abstraction and offline training:** define card/bet menus, train HU and
   6-max blueprints with CFR+/MCCFR, save reproducible artifacts, evaluate blueprint
   vs current field and LBR.
4. **Task D — Real-time search:** bounded turn/river and flop depth-limited search
   with value functions/safe resolving; tune latency/memory; verify improvement over
   blueprint.
5. **Task E — Opponent model and exploitation:** Bayesian ranges, cross-hand
   profiles, archetype adjustments with caps; ablations with/without adaptation.
6. **Task F — Integration, robustness, and final validation:** BFF registration and
   presets, docs/README, license/artifact checks, full regression, final long-run
   tournament and exploitability report.

No implementation work begins until these findings and this plan are reviewed and
approved.

## Sources

- Project docs: `bots/*/README.md`, `bots/*/UPSTREAM.md`, `bots/*/VERIFICATION.md`,
  `documents/plans/Aggressive 70 VPIP Bot Plan.md`,
  `documents/plans/External Poker Bots Integration Plan.md`,
  `tournaments/POK-51/REPORT.md`, `tournaments/POK-51/standings.csv`,
  `tournaments/POK-51/results.json`, `poker.sqlite`.
- Bowling, Burch, Johanson, Tammelin (2015), *Heads-Up Limit Hold'em Poker Is
  Solved*, Science 347(6218):145-149, doi:10.1126/science.1259433.
- Lanctot, Waugh, Zinkevich, Bowling (2009), *Monte Carlo Sampling for Regret
  Minimization in Extensive Games*, NeurIPS 2009.
- Tammelin (2014), *Solving Large Imperfect Information Games Using CFR+*,
  arXiv:1407.5042.
- Moravčík et al. (2017), *DeepStack: Expert-Level Artificial Intelligence in
  No-Limit Poker*, Science 356(6337):508-513, arXiv:1701.01724.
- Brown & Sandholm (2018), *Superhuman AI for Heads-Up No-Limit Poker: Libratus
  Beats Top Professionals*, Science 359(6374):418-424, doi:10.1126/science.aao1733.
- Brown & Sandholm (2019), *Superhuman AI for Multiplayer Poker*, Science
  365(6456):885-890, doi:10.1126/science.aay2400.
- Brown, Bakhtin, Lerer, Gong (2020), *Combining Deep Reinforcement Learning and
  Search for Imperfect-Information Games*, NeurIPS 2020, arXiv:2007.13544.
- Schmid et al. (2023), *Student of Games: A Unified Learning Algorithm for Both
  Perfect and Imperfect Information Games*, Science Advances 9:eadg3256,
  arXiv:2112.03178.
- Brown, Sandholm, Amos (2018), *Depth-Limited Solving for Imperfect-Information
  Games*, NeurIPS 2018, arXiv:1805.08195.
- Kovařík et al. (2019), *Value Functions for Depth-Limited Solving in Zero-Sum
  Imperfect-Information Games*, arXiv:1906.06412.
- Zhou et al. (2022), *DecisionHoldem: Safe Depth-Limited Solving With Diverse
  Opponents for Imperfect-Information Games*, arXiv:2201.11580.
- Lišý & Bowling (2016), *Equilibrium Approximation Quality of Current No-Limit
  Poker Bots*, arXiv:1612.07547.
- Ganzfried & Sandholm (2014), *Potential-Aware Imperfect-Recall Abstraction with
  Earth Mover's Distance in Imperfect-Information Games*, AAAI 2014.
- Johanson, Waugh, Bowling, Zinkevich (2011), *Evaluating State-Space Abstractions
  in Extensive-Form Games*, AAMAS 2011.
- Farina, Kroer, Sandholm (2020), *Faster Game Solving via Predictive Blackwell
  Approachability: Connecting Regret Matching and Mirror Descent*,
  arXiv:2007.14358.
- Heinrich & Silver (2016), *Deep Reinforcement Learning from Self-Play in
  Imperfect-Information Games*, arXiv:1603.01121.
- Zha et al. (2019), *RLCard: A Toolkit for Reinforcement Learning in Card Games*,
  arXiv:1910.04376.
- Sonawane & Chheda (2024), *A Survey on Game Theory Optimal Poker*,
  arXiv:2401.06168.

## Implementation status (POK-58)

PBS-1 is implemented as a new Rust package in `bots/pbs-1/` following this
plan's Protocol v1, privacy, and in-repo-only constraints. It does not modify
`poker-core`, `matcher`, Protocol v1, or existing bot packages.

Implemented components:

- **Protocol/state core (`protocol.rs`, `main.rs`, `card.rs`)**: strict
  Protocol v1 parser/validator with legacy and `hand`/`previous_hands` context,
  own-cards-only privacy boundary, bounded malformed-input failure, command
  `all_in`/`bet`/`raise_to` mapping, and fast strategy-internal evaluator
  parity-tested against `poker-core`.
- **Mixed preflop blueprint (`preflop.rs`, `ranges.rs`, `position.rs`,
  `blueprint.rs`)**: a reproducible in-repo CFR+ external-sampling MCCFR
  trainer (`examples/train_preflop_blueprint.rs`) solves a compact heads-up
  preflop tree over a 169-class hand abstraction and produces the embedded
  `assets/preflop_blueprint.json` artifact (seven mixed-strategy infosets,
  72 KB). The bot blends this bounded blueprint prior (`PBS1_BLUEPRINT_WEIGHT`,
  default 0.15) with 169 hand-class / 1,326-combo position, price, stack, and
  opponent-frequency adjusted mixed ranges for opening, isolation,
  3-bet/4-bet, blind defense, and light-3bet adaptation.
- **Bounded postflop search (`postflop.rs`, `equity.rs`, `hand_info.rs`)**:
  Monte Carlo equity against Bayesian preflop/postflop ranges plus a continuing
  range, bounded candidate action EV search with fold/call/raise-response
  resistance, risk premium on later-street calls, mixed near-optimal selection,
  and anytime fallback under `PBS1_SEARCH_MS`.
- **Opponent model and adaptation (`opponent.rs`)**: incremental per-hand
  public-action stats (VPIP, PFR, 3-bet, fold-to-bet, call/aggression, c-bet,
  WTSD, showdowns) with diff updates over `previous_hands`, shrunk tendency
  estimates, bounded `PBS1_EXPLOIT` scaling, and action-weighted Bayesian
  ranges. No bot names or hidden information are used.
- **Integration and docs**: workspace membership, `scripts/dev.sh` registration
  as PBS-1 A, root README updates, `bots/pbs-1/README.md`,
  `bots/pbs-1/VERIFICATION.md`, 24 unit/integration tests covering protocol
  fixtures, privacy, lifecycle, evaluator parity, and strategy scenarios.

Remaining differences from the research plan / follow-up work:

- The CFR+ preflop blueprint currently uses a compact heads-up preflop tree
  with a precomputed 169-class preflop equity matrix rather than a full
  postflop action/card abstraction, and its LBR/match-quality comparison and
  calibration remain follow-up work.
- The real-time search is bounded depth-limited Monte Carlo EV search with an
  opponent-response model rather than a full nested safe subgame solver or
  learned value network.
- Gate-level evaluation still needs long-run multi-seed HU/6-max runs,
  confidence intervals, LBR/best-response estimates, and external bot ablation
  (including G5 and Sharingan search-enabled modes) beyond the local smoke
  results recorded in `bots/pbs-1/VERIFICATION.md`.
