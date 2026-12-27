# External Texas Hold'em Poker Bots Research and Integration Plan

## Purpose and scope

Research which existing, externally authored Texas Hold'em poker bots could be added to this project, and define an integration plan. This document is research and planning only: no code, protocol, runtime, or UI changes are included.

The target is a real coded bot that we can obtain from GitHub or another public source and run locally against the project's existing match runner. "Bot" here means a Hold'em player implementation, not a solver GUI, a screen-reading assistant for online poker rooms, or a commercial remote service.

Out of scope for now: online/real-money poker automation, screen or client scrapers, commercial bot services, and changing the project's rules or protocol without an explicit plan update. External bots must be evaluated locally only; several upstream projects explicitly say not to use them against live poker services.

## Current project constraints

The integration target is the existing stack:

- `poker-core` owns Hold'em rules, legal actions, chips, and settlement.
- `matcher` orchestrates seeded multi-hand games and persistence.
- `admin-bff` launches one registered bot subprocess per player per game and speaks Protocol v1 JSON Lines.
- `bots/calling-station` and `bots/aggressive-70` are the current in-repo baseline bots.
- `admin-bff` registers bots through `ADMIN_BOT_REGISTRY` (`id`, `name`, `player_id`, `program`, `args`) and keeps each process alive for a game.

The current Protocol v1 `decision_request` from `admin-bff/src/main.rs` includes:

- envelope: `protocol_version`, `type`, `request_id`, `game_id`, `hand_id`, `player_id`;
- `observation`: `street`, `board`, `pot`, `actor`, `players[]` (ID, seat, stack, street/total contributions, folded, all-in, own hole cards only), `legal_actions` (`to_call`, fold/check/call flags, min/max raise-to);
- optional additive public context implemented in POK-31: `hand` (`hand_number`, `hand_id`, `button_player_id`, `small_blind`, `big_blind`, `starting_stacks`, ordered `actions` with street/player/action kind/resulting street `total`, including blind posts) and, when `ADMIN_BOT_PREVIOUS_HANDS` enables it, bounded `previous_hands` public summaries (max 10, chronological). Existing bots ignore these fields safely. Exact schema/fixtures: `documents/protocol/protocol-v1.schema.json`, `documents/protocol/fixtures/context-cases.json`.

Remaining operational gaps for strong external bots:

1. **Cross-hand context is opt-in and bounded.** `previous_hands` is omitted by default and capped at the last 10 completed hands; opponent-modeling bots must be evaluated with it enabled and within that bound.
2. **Adapters/bridges exist for G5, Sharingan, and CFR-NLHE-6max; NoRegrets still needs one.** Remaining external candidates need their own Protocol v1 adapters (Phase 2).
3. **Search-heavy bots need resource guidance.** The BFF now has configurable startup/decision deadlines (defaults `ADMIN_BOT_STARTUP_TIMEOUT_MS=15000`, `ADMIN_BOT_DECISION_TIMEOUT_MS=10000`) and sanitized bounded stderr diagnostics, but concurrency/memory limits remain operator setup responsibilities.
4. **Table preset compatibility.** External bots are trained for specific table sizes/stacks/blinds; use documented presets and benchmark off-menu sizes.

The existing `legal_actions` already match good external conventions in one useful way: our `bet`/`raise_to` total is the resulting street contribution ("to"), not the extra amount ("by"). Adapters still need to check each bot's amount semantics carefully.

## Screening criteria

A candidate was assessed on:

- Is it a real **standard 52-card No-Limit Texas Hold'em** bot (not short-deck, Leduc, limit-only, or a browser demo with trivial embedded AI)?
- Is the source and any required trained assets publicly accessible, with a usable license for local integration?
- Can it be run offline as a subprocess or behind a local inference boundary without violating the project's information boundary (own hole cards plus public state only)?
- Does it support a table size and stack depth compatible with our runner?
- How much adapter work is required (Protocol v1 bridge, history/context extension, state/action mapping, native build)?
- What are the runtime costs (disk, RAM, CPU, per-decision latency) and maintenance risks?
- Is it a genuine player bot rather than a training framework, solver library, game engine, or online-play assistant?

## Ranked candidate assessment

### Tier 1 — recommended first strong bots

#### 1. G5 (`Nemandza82/g5-poker-bot`)

- **What it is:** A real No-Limit Hold'em bot that won the 2018 Annual Computer Poker Competition six-player NLHE category and placed second in the 2017 heads-up NLHE category. It uses Bayesian online opponent modeling plus tree search / expectiminimax over a modeled opponent range.
- **License:** MIT (copyright 2021 Nemandza82).
- **Current upstream state:** HEAD `cc51e81` (2026-12-11, "Move to .NET 10 (LTS) and Ubuntu 24.04"); 72 xUnit tests. Projects are `G5.Logic` (managed game state/strategy), `DecisionMaking` (C++ shared library), `G5.Acpc`, `G5.Chipzen`, `G5Gym`, `G5.PlayVsBots`, and `G5.Tests`.
- **Language/stack:** C++11 native decision library (`src/DecisionMaking`, built with `make` to `libdec_making.so`, linked against TBB) plus C# / .NET. `G5.Logic` targets `netstandard2.0`; `G5.Chipzen` and tests target `net10.0`; Chipzen publishes self-contained. Build needs `build-essential`, `libtbb-dev`, and .NET 10 SDK; `scripts/test.sh [unit|native|all]` runs unit/native tests. The Dockerfile copies `libdec_making.so` as `DecisionMaking.dll` plus `libtbb.so.12`.
- **Assets included:** No separate training download is needed. `redist/` is ~184 MB: `PreFlopEquities.txt` (25 MB), `full_stats_list_6max.bin` (49 MB), `full_stats_list_6max_2m.bin` (81 MB), `full_stats_list_hu.bin` (9.6 MB), and `PreFlopCharts/` (20 MB).
- **Runtime file loading:** `DecisionMakingContext` passes the assembly folder to native `CreateGameContext`, which loads `PreFlopEquities.txt` from that folder; preflop charts default to `<assembly>/PreFlopCharts/200bb`. `OpponentModeling` takes a stats filename and loads it via `PlayerStats.loadStatsList` relative to the process working directory. The Docker image uses `WORKDIR /bot` with the data files beside the executable, so an external launcher must `cd` into a directory containing the stats file (or pass an absolute path for stats) and keep native files/charts beside the assembly.
- **Table/stakes assumptions:** The ACPC adapter (`AcpcGame.cs`) hardcodes 6-max, big blind `100`, starting stack `200 * BB` (20,000 chips; 50/100 blinds in ACPC convention), and 1000 recent hands for `OpponentModeling`. `AcpcGame` chooses `full_stats_list_6max.bin` or `full_stats_list_hu.bin`; `G5.Chipzen` hardcodes heads-up (`TableType.HeadsUp`, HU stats, no preflop charts, no rake) and reads stacks/big blind from the match messages. `BotGameState` assigns positions for 2–6 players and accepts arbitrary stack sizes/blinds, but `TableType` only has `HeadsUp` and `SixMax`; 3–5 seats and non-ACPC stack depths are untested upstream. Use 6-max 50/100 with 20,000 chips (200 BB) or heads-up 50/100 with 20,000 chips for initial presets unless explicitly benchmarked otherwise.
- **Native interface:** `BotGameState` exposes `startNewHand`, `dealHoleCards`, `playerActs(ActionType, byAmount)`, `goToNextStreet(cards)`, `finishHand(winnings)`, and `calculateHeroAction()` (returns action type, incremental `byAmount`, EV estimates, and timing/message). `ModelingEstimator` uses `OpponentModeling` priors and calls the native `DecisionMakingDll.Holdem_EstimateEV(...)`; after each completed hand the host must call `OpponentModeling.addHand(hand)` (as `AcpcGame`, `ChipzenGame`, and `G5Gym` do) to update the opponent model. `ChipzenGame.OnTurnResult` is a working blueprint for translating a "to"-total wire protocol into G5's incremental `byAmount` calls: it tracks per-seat street contributions, converts `raise`/`call`/`all_in`, calls `playerActs`, and in `OnTurnRequest` clamps `calculateHeroAction().byAmount` to the legal min/max and maps to fold/check/call/raise/all-in.
- **Integration approach:** Add a thin adapter process that reads Protocol v1 JSON Lines and drives `G5.Logic` / `DecisionMaking`, modeled on `ChipzenGame` and `AcpcGame`. Reuse G5's native decision library and bundled data. Replay the full current-hand public history into `BotGameState` (button, blinds, starting stacks, board, every action, hand results), map our cards/stacks/actions, and enforce our `legal_actions` bounds. Keep one `BotGameState` and `OpponentModeling` per BFF player process; after each completed hand call `addHand`.
- **Why it is a top candidate:** It is a proven 6-player NLHE bot, MIT-licensed, Linux-buildable, actively updated (Dec 2026), and ships usable prior/model data without a 100 GB download. That combination is rare.
- **Prerequisites/risks:** Needs a Protocol v1 context adapter (the protocol extension now supplies hand metadata, ordered public actions, and opt-in bounded previous-hand summaries; enable `ADMIN_BOT_PREVIOUS_HANDS` for `addHand`-style cross-hand updates). Needs a new adapter (the repo ships ACPC and Chipzen clients, not our JSON Lines protocol). C#/.NET + native build adds toolchain weight; on this host .NET 10 runtime is present but the SDK is absent, so building needs an SDK install. CPU-bound search latency is unmeasured here; G5 records `timeSpentSeconds` per decision, and the BFF deadlines now need per-bot tuning (`ADMIN_BOT_STARTUP_TIMEOUT_MS` / `ADMIN_BOT_DECISION_TIMEOUT_MS`). Cross-hand opponent modeling should be measured with/without completed-hand context.
- **Effort:** Medium-to-high adapter work; high payoff.

#### 2. Poker Sharingan (`markokraemer/poker-sharingan`)

- **What it is:** An open-source Rust reproduction of the Pluribus method for 2–6 player No-Limit Hold'em: MCCFR blueprint plus optional turn/river real-time search. The repo also includes evaluation tooling, a Python/TypeScript SDK, and an arena.
- **License:** Apache-2.0, including the published model weights on Hugging Face (with NOTICE covering third-party hand-isomorphism code).
- **Current upstream state:** HEAD `6a11d9b` (2026-11-07). Rust workspace edition 2021; `sharingan-serve` is crate `sharingan-1/serve`; other crates include engine, abstraction, blueprint, search, `pluribus` (train/eval CLI), bench/exploit/arena, and SDKs.
- **Pretrained assets:** Model card lists several checkpoints, all requiring the ~264 MB `buckets-200.tar` (200 postflop buckets, unpacked to ~264 MB):
  - `SHARINGAN-2` (C@1.83e11): ~169.9 GB, final release, `medium` menu.
  - `SHARINGAN-1` (C@2e10): ~124.7 GB, earlier checkpoint, `medium` menu.
  - **`B-local-2e10` (`local` menu): ~28.3 GB — the "light option for normal machines".**
  - Also published for reference: `C-medium-4.77e10` (~141.7 GB) and `A-paper-2e10` (~186.9 GB).
  - Weights are split into 25 GB parts, reassembled and SHA256-verified; they are memory-mapped (disk required, RAM makes access faster, and the manifest requires matching `--sizing`).
- **Strength and known weaknesses:** The final C@1.83e11 beat C@2e10 by +5.09 ±1.16 mbb/game (3v3, 4M duplicate deals) and earlier C@4.77e10 by +2.0 ±1.0 mbb/game. However, both releases have **confirmed profitable attacks**: a frozen trained attacker wins +2,307 ±75 mbb/game vs SHARINGAN-1/C@2e10 and +2,466 ±75 vs SHARINGAN-2 without search; a separate API chip-rounding attack wins +14,283 ±910 mbb/game with search disabled. Search-augmented play was not tested for exploitability. It is a research baseline, not a superhuman/GTO bot.
- **Native interface:** `sharingan-serve` is a stateless local HTTP inference API (Rust, Axum):
  - `POST /v1/act` accepts `hand_id`, `small_blind`, `big_blind`, `button_seat`, `hero_seat`, own `hole_cards`, full `board`, all players' `stack_start` (before blinds) and `in_hand` flags, plus ordered public `history` entries `{seat, type, to}` (types `post_sb`, `post_bb`, `fold`, `check`, `call`, `bet`, `raise`, `all_in`; all amounts are street-total "to"). Optional `options`: `include_probs`, `time_budget_ms`, `seed`, `sample`, `search`.
  - Response gives the legal action, `source` (`blueprint`/`search`/`fallback`), probabilities, legal bounds, timing, and fallback notes. `/v1/info` reports model/search config and live counters; `/v1/health` is open; `/v1/act/batch` handles up to 64 decisions.
  - It is designed for 2–6 dealt players at 100 BB, no antes/straddles, with a `medium` menu (other menus: `tiny`, `local`, `pluribus`). Heads-up is explicitly out of distribution for the 6-max blueprints; the engine handles 2–6 by pushing 3–5 player games into the 6-max tree with phantom folders.
  - Search defaults to the turn/river only (`flop=0`), 5 s hard budget, 16 search threads, 2 concurrent searches, 2 s queue; on timeout/error it falls back to the blueprint. `--no-search` is blueprint-only (typically ~1 ms answers once loaded). `--max-stack-bb 150` caps a single hand's total commitment. Auth uses per-key Bearer tokens by default; `--no-auth` is only for isolated local servers and should bind loopback.
- **Integration approach:** Build `sharingan-serve` with Cargo, run it bound to `127.0.0.1` (e.g. `--blueprint ... --buckets ... --sizing medium --no-search --no-auth` or API-key auth), and add a small Protocol v1 bridge process that maps our observation plus public history into `/v1/act` and maps the response back (our `bet`/`raise_to`/`all_in` and `to` totals line up directly with its history/response convention). Start blueprint-only, then enable bounded search. Because the server is stateless it can be shared; the bridge can be stateless or per-seat. Protocol v1 needs the history/button/blinds/starting-stack extension before a faithful bridge is possible.
- **Why it is a top candidate:** It is the cleanest "real strong bot with a ready decision API", Apache-2.0, and has the lightest integration code path. `B-local-2e10` makes it testable on normal machines at 28.3 GB instead of 125–170 GB (accepting a smaller `local` menu and weaker/unverified strength).
- **Prerequisites/risks:** Even the light blueprint is 28+ GB of download/disk, and on a 15 GiB-RAM host most weight pages will come from disk; full SHARINGAN-1/2 (125–170 GB) are impractical there. Requires full action history/button/blinds/starting stacks in Protocol v1; no ante support and only 100 BB-native scaling; 6-max oriented; known exploitable weaknesses; search latency concurrency controls needed; verify checksums and keep weights gitignored outside the repo.
- **Effort:** Medium code effort plus large resource cost (28.3 GB light / 125–170 GB full); the API itself is easy to bridge.

#### 3. CFR-NLHE-6max (`dberweger2017/CFR-NLHE-6max`)

- **What it is:** A CFR-based No-Limit Hold'em bot project with published pretrained models and a local play/benchmarking stack. Despite the repository name, published playable models are currently for **2 players (20/100/200 BB)** and **3 players (100/200 BB)**; 4–6 player support is described as experimental. The models are average tabular CFR strategies over a fixed bet menu; there is no search/continuation solver in the released models.
- **License:** Repository code is MIT. One important caveat documented by the repo: the pinned upstream `pokers` native engine (`requirements-play.txt` pins `dberweger2017/pokers` commit `5db20e3d...`, a fork of `Reinforcement-Poker/pokers`) has **no verified upstream license grant**; the author licenses their fork changes under MIT, while original authors' terms are unresolved (`docs/releases/v0.4.0/LICENSE_AUDIT.md`). This needs a licensing decision before redistribution/integration. Playable releases contain inference artifacts but no engine binary.
- **Current upstream state:** HEAD `c813564` (2026-12-14); Python 3.11 + Rust toolchain for the pinned native engine. Play stack is `requirements-play.txt`; web/table servers live in `src/play_api/` and require building `cargo build --release --locked --manifest-path native/hu20-trainer/Cargo.toml --example nplayer_serve`.
- **Assets/metadata by release:**
  - **HU20 default (v0.4.2):** three pinned files are required for model selection: v0.4.2 default export 249,237,403 B (`O10B...jsonl.gz`), v0.4.1 142,677,367 B, v0.4.0 40,144,034 B; ~3 GiB peak RSS (measured 2.77 GiB).
  - **HU100 (v0.5.3):** ~3.20 GB average model, K50 tables, ~2 GB memory, ~8 GB disk; first start verifies ~97M entries (~10 min on an M1 Pro).
  - **HU200 (v0.5.5):** blended 6,282,968,150 B model + ~1.38 GB K50 tables, 16 GB machine, ~25 GB disk (includes 9.33 GB binary cache), ~12.75 GB measured peak family RSS over its research pipeline; first start ~20 min, later starts ~81 s.
  - **3-player 100 BB (v0.6.0) and 200 BB (v0.6.1):** ~14.15/14.3 GB model download per seed + 1.38 GB K50 tables; reconstruction needs another ~14 GB (v0.6.1 has three separately qualified seeds, no default selection); allow 32 GB+ RAM and 35 GB free disk per seed.
  - **All presets:** blinds 50/100, no ante/rake, stacks reset each hand, button rotates. 2p supports 20/100/200 BB (20/100/200 * BB; 100BB = 10,000 chips); 3p supports 100/200 BB. Model seats use the fixed menu `min-pot-conditional-jam-v1` (fold/check, call, min raise, pot raise, conditional all-in within 2x pot); lazy lookup with zero-mass/missing keys falling back to uniform over the legal menu. Free sizing exists experimentally but any off-menu wager leaves the trained policy and falls into uniform fallback.
- **Strength evidence:** HU200 v0.5.5 lost to Slumbot by ~19.67 BB/100 over 30,000 fresh hands (95% interval −38.57 to −0.76), including weak flop-fold and big-blind panels — a solid research baseline, not a superhuman bot. Three-player releases pass internal scripted comparisons across seeds; human strength and external strong-bot comparisons are not established.
- **Native interface:** Python play server/table server with a native decision service. `src/play_api/native_decisions.py` launches one long-lived `nplayer_serve` process and exchanges JSON Lines (`nplayer-decision-service-v1`): `{"op":"decide","hand":..., "seat":..., "agent":"menu", "seed":..., "expect":...}` and `{"op":"settle"}`, with policies pinned by path+SHA256 and card buckets (`--card-buckets`). The local web UI and `table_server` are wrappers over this; for automation, a Protocol v1 adapter should target the native service (or reuse `NativeDecisions` in a Python shim) rather than driving browser sessions.
- **Integration approach:** Bridge Protocol v1 to the native decision service or a small Python adapter around `NativeDecisions`, mapping our cards/stacks/board/history/button into their hand-record schema and mapping returned actions (their menu `call`/`raise` uses street totals matching our `to` convention; uniform fallback must be handled explicitly). Requires full history, starting stacks, button, and exact 2- or 3-player/stack presets. A direct adapter is preferable to driving its browser session API.
- **Why it is useful:** It provides ready, checksummed pretrained models for heads-up (20/100/200 BB) and 3-handed (100/200 BB) NLHE with detailed model cards and reproducible verification. It is the best fit if the project specifically wants 2–3 player research-grade bots with modest resources (HU20/HU100).
- **Prerequisites/risks:** License review for `pokers`; Python 3.11 + pinned native build; resource use (HU20/100 practical on a 16 GiB host; HU200 borderline; 3-player needs 32 GiB+); only 2–3 player published models; fixed menu and uniform off-menu fallback; our protocol history gap; no search.
- **Effort:** Medium-to-high adapter work plus license review.

#### 4. NoRegrets (`conorarmstrong/noregrets`)

- **What it is:** A Rust implementation of a Pluribus-style 2–6 player No-Limit Hold'em AI: Linear MCCFR blueprint, EMD k-means card abstraction, Bayes range tracking, and time-budgeted online subgame resolving (turn/river exact CFR+, flop depth-limited/search, optional value net). The repo also contains a substantial measurement stack: `train`, `bucket-table`, `play`, `eval`, `br` (exact turn/river best response), `lbr` (local best response), `ablate-safety`, `gen-turn-data`, `train-value-net`, `distill`, `crossplay`, `slumbot`, `clone`, `inspect`, `benchmark`.
- **Current upstream state:** HEAD `757f769` (2026-09-08); ~34,000 lines of Rust in `src/`, 136 unit/integration tests; dependencies are normal crates (`rand`, `rayon`, `dashmap`, `serde`, `bincode`, etc.), no external assets.
- **License:** MIT for the public code. The repo explicitly says the public repository is not the current version (roughly **12 months behind** a private repository), accepts no external pull requests, and never publishes trained blueprints or checkpoints; those are available only under a commercial license. We can train our own blueprint from source, but the code will age and any improvements stay private.
- **Assets/training cost:** No pretrained blueprint in the repo. Training is local: 200M iterations is documented as ~1 hour on 16 cores (a measured 79 minutes in `BASELINES.md`); the resulting 200M blueprint was 4,343,417,426 bytes (~4.3 GB). 30M-iteration blueprints are ~2.2 GB. Defaults: 6-max, 50/100 blinds, 10,000 chips (100 BB), 12 postflop buckets per street, `pluribus` coarse bet menu (also `wide`, `pluribus-fine-pre`); `--stack`, `--players`, `--menu`, `--buckets`, `--train-seed`, etc. are configurable. A precomputed `bucket-table` (15.2M flop/turn entries, ~152 MB) speeds training ~2.7x; optional value nets are tiny (~5–12 MB) but not shipped and must be trained from generated turn data.
- **Measured strength (upstream's own numbers):** On the standing 200M `blueprint_plu200.bin` (August 2026 roadmap), the 6-max heads-up-line BR lower bound is +116 mbb/hand pooled over 8 seeds (from +472 in July), but the multiway LBR bound is **+929 ±319 mbb/hand** — the bot plays trained but wrong three-way+ poker. Against the real Pluribus's 10,000 logged hands its top-1 action agreement is 66.8% (preflop 75.6%, flop 49.9%, turn 46.0%, river 44.3%). Heads-up 200 BB loses to Slumbot by −714.5 ±331.5 mbb/hand over 10k hands (search made it worse at −1771). There is no external 6-max benchmark; upstream candidly positions it as well behind Pluribus, with the roadmap targeting exploitative 6-max play rather than claiming GTO strength.
- **Native interface:** Rust binary only. `play` is an interactive terminal game (human seat 0) — not a machine protocol. In `play`, online resolving is on by default for postflop bots (`--no-search` disables it; `--search-ms` default 2000 ms; `--safe-resolve`, `--value-net FILE`, `--adaptive-search`, `--qre-lambda`, `--seed 42` are options). There is no JSON-lines serve mode or library crate boundary, but `slumbot.rs` (HTTP client with incremental parsing of Slumbot's `k/c/f/bNNN///` action strings), `table.rs` (`Table` concrete/abstract mapping), `bot.rs` (`Policy`, `RangeTracker`, `SearchSession`), and `main.rs` show how to drive decisions and maintain ranges. `SearchSession`/range state are per hand; the blueprint is static, so cross-hand state is not required for current play (the bot is not an opponent-modeling adaptive bot).
- **Integration approach:** Fork or wrap the MIT source to add a `serve` mode (or a small Rust Protocol v1 shim linking the modules) that reads our observations plus public history, drives `Policy::act_blueprint`/`act_with_search` against a `Table`, and emits one legal decision per request. Train a local blueprint once and store it (and any value net) as a gitignored local artifact outside version control. Needs the Protocol v1 history/context extension; with per-request history the shim can reconstruct `Table`/`RangeTracker` each hand (or persist a per-seat `Table`/tracker if the protocol includes completed hands).
- **Why it is useful:** It is Rust-native, MIT-licensed, supports 2–6 players, has no huge external download, has a rich reproducible evaluation/measurement stack, and can be trained locally. It is the best long-term option if we want an in-house-friendly Rust bot that we can study and improve rather than an external heavyweight service.
- **Prerequisites/risks:** Adapter/serving mode must be added (medium-high Rust work); blueprint training CPU/time (200M iterations ~1 h on 16 cores and ~4.3 GB artifact); no pretrained weights; current public release is 12 months behind private development; measured multiway play is weak and heads-up loses badly to Slumbot; coarse bet menu; our protocol history gap; upstream freshness/licensing split must be tracked carefully.
- **Effort:** Medium-to-high; good strategic fit with the Rust workspace.

### Tier 2 — useful second wave or narrower scope

#### 5. PyPokerEngine sample players (`ishikota/PyPokerEngine`)

- **Repository:** MIT-licensed Python No-Limit Hold'em engine (`setup.py` version 1.0.1; stdlib only; last commit `a52a048` on 2017-04-02). README documents Python 2.7/3.5; a local smoke run under Python 3.14 imported and played the sample players without modification.
- **Interface:** callbacks on `BasePokerPlayer`: `declare_action(valid_actions, hole_card, round_state)`, plus notification callbacks for game start, round start, street start, game update, and round result. `valid_actions` is always `[{fold, amount 0}, {call, amount <street target>}, {raise, amount {min, max}}]`; `raise` uses `min: -1, max: -1` when raising is impossible. Card strings are suit-first with uppercase rank (`SA`, `DK`); our codes are rank-first with lowercase suit (`As`, `Td`), so the shim must swap them.
- **Samples in `examples/players/`:**
  - `FishPlayer` — always takes `valid_actions[1]` (call; checks when the call amount is 0) and calls any bet/all-in. Pure calling station; closest external analogue to our `calling-station`.
  - `FoldMan` — always returns `('fold', 0)`, even when checking is free. Fold baseline.
  - `HonestPlayer` — Monte Carlo equity with `NB_SIMULATION = 1000` (estimates win rate over remaining board and random opponents' cards); calls if win rate ≥ `1 / nb_player`, otherwise folds. `nb_player` is set from `receive_game_start_message`, so the shim must call that callback once per match (or set the attribute). Never raises; ignores pot odds, bet size, and position. Upstream docs note it loses to `FishPlayer`.
  - `RandomPlayer` — chooses fold/call/raise from configured ratios (default `1/3` each), then picks a uniform raise amount from `[min, max]` inclusive. Quirk: `__choice_action` compares `r <= fold_ratio` then `r <= call_ratio`, so with equal defaults the call branch is unreachable — a 100,000-draw local check gave ~33% fold / 0% call / ~67% raise. It can also pick raise when `min == -1`; the engine then coerces the illegal action. Useful only as a chaotic smoke opponent.
  - `EmulatorPlayer` — real turn lookahead: simulates fold/call/min-raise/max-raise 1000 times each with `Emulator.run_until_round_finish`, filling opponents' cards randomly, and picks the action with the best average ending stack. Needs a full `round_state` (seats, side pots, `action_histories`) to restore the game; Protocol v1 now supplies the public action history needed by a shim. It also has `DEBUG_MODE = True` printing to stdout, which must be suppressed to keep protocol stdout clean.
  - `ConsolePlayer` — interactive `raw_input`/`print` demo using Python 2-era `raw_input`; not an automated bot and not suitable for the runner.
- **Why useful:** The four small samples need only current observation state (`valid_actions`, own hole cards, board, street) and no action history. They are tiny, MIT-licensed, and ideal for proving the out-of-repo connector and for adding weak style baselines (call, fold, equity-threshold, random). They are not competitive bots.
- **Local smoke results (outside repo, for sizing only):** at 100-chip stacks and 5-chip small blind, 30-hand heads-up runs had `FishPlayer` bust each opponent (vs `FoldMan` and `RandomPlayer` near-instant; vs `HonestPlayer` ~3 s due to the 1000-simulation Monte Carlo). A 4-player 5-hand mixed table ran in ~1.1 s under Python 3.14.
- **Adapter/conformance caveats:**
  - PyPokerEngine call and raise amounts are **street-total targets ("to")**, matching our `bet`/`raise_to` totals, while our `legal_actions.to_call` is the incremental shortfall. Build `valid_actions` from our observation: call target = own `street_contribution + to_call`; raise `{min,max}` from `min_raise_to`/`max_raise_to` (or `-1` when absent). Map a returned call target back to `check` when it equals own street contribution, `call` when it equals the current bet, `all_in` when equal to stack + street contribution; map a returned raise target to `bet`/`raise_to`/`all_in` within our legal bounds.
  - `HonestPlayer` and `EmulatorPlayer` use Python's global `random` module; seed it in the shim for deterministic trials if desired (strategy randomness only; never touch Matcher deck seeds).
  - Sample classes live under `examples/` in the upstream repo, not in the installed package; the external trial launcher can add the pinned clone to `PYTHONPATH` or copy only the MIT-licensed sample file.
  - `valid_actions[2]` always exists; the shim must treat `min == -1` as raise-unavailable and never forward a raise when our `legal_actions` has no raise range.
  - The upstream engine supports up to 9 players and antes; our runner uses its own blinds/stack without antes. For these samples only `nb_player` and `valid_actions` matter, so they adapt to our presets without engine emulation.
- **Effort:** Small; ideal first out-of-repo connector proof and optional weak baselines, not a strong-bot candidate.

#### 6. RLCard (`datamllab/rlcard`)

- **What it is:** MIT-licensed Python card-game RL toolkit with a No-Limit Hold'em environment and agents (CFR, DQN, NFSP, DMC, random, etc.).
- **Status for NLHE:** The model zoo ships pretrained models for Leduc, Limit Hold'em, DouDizhu, etc., but **not** a pretrained NLHE agent. To use it we would need to train/export a No-Limit Hold'em agent and bridge its state/action abstraction to our protocol.
- **Use:** Reasonable for adding RL-trained experimental bots or training experiments later. Not a turnkey competitive bot.
- **Effort:** Medium; lower priority than the Tier 1 bots.

#### 7. rosbo/texas-holdem-poker-ai

- **What it is:** MIT-licensed Java Hold'em AI with hand-strength calculation, pre-flop rollouts, and opponent modeling (three AI phases), Maven/H2 simulator.
- **Status:** Real strategy code, but it is built around its own Java simulator/phase runners rather than a turn-by-turn bot API. Integration would mean adding a Java subprocess adapter or porting its decision layer; the project is dated and its strength is unverified.
- **Effort:** Medium; optional variety bot.

### Tier 3 — training/research toolkits, not turnkey bots

These are valuable if the project later wants to train or customize strong bots, but they are not directly runnable third-party bots today:

- **robopoker (`krukah/robopoker`, MIT, Rust):** Very complete Rust poker library/workspace (NLHE engine, abstraction, MCCFR, Deep CFR, search, AIVAT, PHH, benchmark `bout`, `portal`/`parlor` hosting). Most training/hosting paths require PostgreSQL, and no trained blueprint/weights are published as a ready bot. Good long-term Rust foundation, high setup effort.
- **Slumbot2019 (`ericgjackson/slumbot2019`, MIT, C++17):** CFR+/MCCFR solver and match-evaluation toolkit from the Slumbot author. No finished bot binary or pretrained strategy; would require training, abstraction, and an inference wrapper. Research use.
- **OpenSpiel (`google-deepmind/open_spiel`, Apache-2.0, C++/Python):** Extensive games/RL algorithms; `universal_poker` wraps the ACPC poker engine, but there is no ready strong NLHE bot/weights. Heavy build and research integration.
- **PokerRL (`EricSteinberger/PokerRL`, MIT, Python):** Multi-agent deep-RL framework (NFSP, Deep CFR, etc.); no published ready-to-play trained bot. Framework only.
- **neuron_poker (`dickreuter/neuron_poker`, MIT, Python):** RL environment/training project; not a ready bot.

### Excluded or deferred candidates

- **`fedden/poker_ai` (GPL-3.0, Python):** Not standard Texas Hold'em for our purpose — it currently only implements a 20-card short-deck game, and is GPL-3.0 copyleft. Excluded.
- **`whatsdis/pluribus`:** No license, single incomplete file with Python syntax errors/placeholder code, no trained assets. Excluded as non-functional.
- **`zanussbaum/pluribus` and `agnarbjoernstad/Pluribus`:** No license (first) / MIT (second), but Hold'em is not implemented (only Kuhn/Leduc experiments). Excluded.
- **`AI-Decision/DecisionHoldem`:** AGPL-3.0 and required blueprint/abstraction data is hosted on Baidu Netdisk; older C++ research code. Deferred due to license and asset-access friction.
- **DeepStack / Libratus / official Pluribus:** The original DeepStack HUNL repository is no longer available at its former GitHub path (`lifrord/DeepStack` and `lifrordi/DeepStack` return 404); only `lifrordi/DeepStack-Leduc` remains (951 stars, Leduc-only, no license, Lua). Official Pluribus code was never released; official Libratus code is not available. Use the maintained reimplementations above instead.
- **`masterai-top/TexasHoldem-Poker-AI-HeadsUp-Engine`, `deepseek7878/holdem-ai-source`:** Unclear provenance/NOASSERTION license or source-dump collections; not trusted for integration without independent audit.
- **Screen-reading / online-assist bots** such as `cornernote/autoit-poker_bot` (GPL-3.0 AutoIt), `dustij/texas-holdem-bot` (MIT Python screen reader), browser-extension-assisted bots, commercial services (PokerBotAI, PokerBot.com), and remote Slumbot play: Excluded. They target live poker clients/real-money rooms (against site terms and anti-RTA rules), cannot be integrated into a local simulation runner cleanly, and do not fit the project's information boundary.
- **`ivan-alles/poker-acpc`:** Fixed-limit Hold'em only, old Visual Studio/SVN port. Not applicable to No-Limit Hold'em.
- **`mixedsolver/poker-arena`:** Not a strong bot, but a useful reference: MIT Rust arena with a JSON-lines wire protocol and `examples/bot.py`; built-in bots are only caller/random. Useful as a protocol-design comparison, not a bot candidate.

## Comparison summary

| Candidate | License | Language | NLHE scope | Pretrained assets | Native interface | Protocol/history need | Effort | Recommendation |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| G5 | MIT | C++ / C# .NET | 6-max (ACPC winner), HU path | Included (~184 MB redist) | ACPC/Chipzen clients; native lib | Full history/button/blinds; completed-hand summaries | M–H | **First strong 6-max bot** |
| Poker Sharingan | Apache-2.0 | Rust (+ HTTP API) | 2–6 players (6-max trained) | 28.3 GB local (B) / 125–170 GB (C) + 264 MB buckets | Stateless HTTP `/v1/act` | Full history/button/blinds/stacks | S–M code, XL resources | **Best API; hardware-dependent; known exploitable** |
| CFR-NLHE-6max | MIT code; `pokers` unresolved | Python + native | 2–3 players published | HU20 ~0.43 GB set; HU100 3.2 GB; HU200 6.28 GB; 3p ~14 GB/seed | Local play/table server + `nplayer_serve` JSON lines | Full history/button/blinds/stacks | M–H | Best HU/3-max pretrained option (license caveat) |
| NoRegrets | MIT code; blueprints commercial | Rust | 2–6 players | None published; train locally (~4.3 GB, ~1 h/16 cores at 200M iters) | CLI, interactive play only | Add protocol mode + history | M–H | Best Rust-native long-term option (research-grade now) |
| PyPokerEngine samples | MIT | Python | 2–9 player engine; weak sample bots | N/A | `BasePokerPlayer` callback | Current state only | S | Easy smoke/baseline bots |
| RLCard | MIT | Python | NLHE env; no NLHE pretrained model | Train/export required | Python env/agent API | Translate state/history | M | Experimental RL variety |
| rosbo AI | MIT | Java | Yes (own simulator) | N/A | Java simulator classes | Add Java bridge | M | Optional variety |
| robopoker | MIT | Rust | 2–6+ library | none ready; PG required | library/CLI/HTTP server | Heavy integration | H | Later/research |
| Slumbot2019 | MIT | C++ | ACPC Hold'em solver | none ready | solver CLI | Training + wrapper | H | Later/research |
| OpenSpiel | Apache-2.0 | C++/Python | ACPC universal poker | none ready | framework/ACPC | Heavy integration | H | Later/research |

### Practical fit on the current development host (2026-12-26)

Observed: 16 logical CPUs, ~15 GiB RAM, ~1.3 TB free on `/home`, Linux x86_64; Rust/Cargo 1.101, g++ 16, and TBB libraries present; .NET 10 runtime present but no .NET SDK; Python 3.14 (no 3.11); no `hf` CLI. If this host will run the evaluations:

- **G5:** Resources fit comfortably (~184 MB data, .NET + TBB). Needs a .NET 10 SDK install and a .NET adapter; first choice for a 6-max strong bot once the protocol context extension lands.
- **Poker Sharingan:** `B-local-2e10` (28.3 GB) fits disk and the Rust toolchain is present, but 15 GiB RAM is below the mapped weight size, so expect disk-backed paging and unpredictable decision latency; `SHARINGAN-1/2` (125–170 GB) are impractical here. Only viable as a light-menu/blueprint-only trial after downloading `B-local`; not the default recommendation on this host.
- **CFR-NLHE-6max:** HU20/HU100 fit resources (~3 GiB / ~2 GB memory and 8 GB disk); HU200 is borderline on 15 GiB; 3-player (32 GiB+ RAM) does not fit. Needs Python 3.11 (absent) and a Rust build of `pokers`; license caveat remains. Best immediate heads-up option.
- **NoRegrets:** 16 CPUs matches the documented ~1 hour 200M-iteration blueprint training; the ~4.3 GB blueprint fits RAM/disk and Rust is present. Best fit for an in-house Rust bot and local training, but current strength is research-grade and a serve mode must be written.

## Integration architecture

### Adapter pattern

An external bot is always reached through an adapter that speaks Protocol v1 on stdin/stdout. During evaluation the adapter can live entirely outside the repository and be launched by absolute path through `ADMIN_BOT_REGISTRY`; only a bot that is kept long-term becomes a repository-owned package under `bots/<name>/`. The upstream bot stays as unmodified as possible:

- **Subprocess wrapper:** preferred for bots that already expose a CLI/library or can run as a local process (G5, NoRegrets, PyPokerEngine, rosbo).
- **Local HTTP/WebSocket bridge:** preferred for bots with a local inference server (Poker Sharingan; potentially CFR-NLHE-6max), with the server bound to localhost and the bridge process handling Protocol v1 translation.
- **No in-process coupling to Matcher/BFF internals.** Keep strategy and upstream code outside `poker-core` and `matcher`; transport stays in the adapter process.

The adapter must own:

- card code mapping (`As`, `Kd`, ...), seat IDs, and street names;
- decimal string/integer conversions without floating-point loss;
- action mapping between our `fold/check/call/bet/raise_to/all_in` semantics and the upstream bot's API, always respecting `legal_actions` as authoritative;
- deterministic legal fallback or explicit failure when an upstream bot cannot express an action; never silently emit an illegal action;
- history/context translation once Protocol v1 provides it;
- configuration (model/path/table preset) through environment/config, not embedded secrets or private cards;
- stderr-only diagnostics and clean process shutdown.

### Trying a bot without adding it to the repository

The existing `ADMIN_BOT_REGISTRY` is already the connector: the BFF launches any executable given as an absolute `program` path with `args`, using stdin/stdout Protocol v1. Nothing under `bots/` is required to run a trial. A trial deployment looks like:

- Keep external material in a local root outside the repository, e.g. `~/poker-external/<candidate>/`, containing a pinned clone/build, model/weight files, a `run.sh` launcher, and a short local README. Do not commit it; if a scratch location inside the workspace is ever used, add it to `.gitignore`.
- Write (or reuse) a thin Protocol v1 shim — the connector — that reads one JSON request per line, drives the upstream bot (library call, CLI, or localhost HTTP service), and emits one legal `decision` per request. The shim can be written in the upstream's language or Python/Rust and stays outside the repo for trials.
- Registry entries support only `id`, `name`, `player_id`, `program`, and `args`, and the BFF spawns `Command::new(program).args(args)` with no `env` or `cwd` fields. Make `program` an executable launcher script (e.g. `~/poker-external/g5-try/run.sh`) that exports the candidate's paths, thread limits, and local config, then `exec`s the shim. Because the BFF passes its own environment and working directory through, the launcher is the explicit config boundary.
- Start the BFF with a trial registry that combines in-repo baselines and the external trial bot, e.g.:

```sh
export ADMIN_BOT_REGISTRY='[
  {"id":"calling-station-a","name":"Calling Station A","player_id":101,"program":"'"$PWD"'/target/release/calling-station","args":[]},
  {"id":"g5-try","name":"G5 (trial)","player_id":201,"program":"'"$HOME"'/poker-external/g5-try/run.sh","args":[]}
]'
```

  Each trial bot still needs a unique `player_id`; `bot_type` groups registry entries by executable + args, so the trial has its own opaque type. Clients only see `id`, `name`, `player_id`, and `bot_type`; external paths are never sent to the UI.
- Pair the trial bot with `calling-station`/`aggressive-70` (or another trial) for smoke matches. For a sidecar bot such as Sharingan, either have the launcher start/verify the localhost server before `exec`ing the bridge or run the server separately; keep it bound to loopback.

Operational caveats for trials:

- **No code changes needed for state-only bots:** PyPokerEngine sample players can be tried with a small out-of-repo shim today, because the current observation already carries the board, stacks, own hole cards, and legal actions. This is the quickest way to prove the connector pattern end to end.
- **History-dependent bots can use Protocol context:** `hand` metadata/actions are included on every request, and `previous_hands` can be enabled with `ADMIN_BOT_PREVIOUS_HANDS` (0..=10, default 0). G5, Sharingan, CFR-NLHE-6max, and NoRegrets still need their own adapters to translate that context into their native state, but no further protocol change is required for current-hand history or bounded completed-hand updates. Enable previous hands when testing opponent-modeling bots and measure latency/size impact.
- **Per-decision deadlines are configurable:** the BFF defaults to `ADMIN_BOT_DECISION_TIMEOUT_MS=10000` for subsequent decisions, `ADMIN_BOT_STARTUP_TIMEOUT_MS=15000` for launch/warm-up through the first response, and a 64 KiB response cap. A timeout terminates the bot process and fails the match explicitly with a sanitized error; tune deadlines for search-heavy adapters and start with blueprint/no-search modes while measuring latency.
- **Diagnostics:** the BFF captures bounded stderr, strips control characters, and logs sanitized lines to the server log (never stdout or public DTOs). The launcher/shim must also keep stdout protocol-only and avoid logging private cards or secrets.
- **Failure behavior:** the BFF verifies the response envelope and passes every action through `poker-core`; an illegal action fails the game. The shim must honor `legal_actions` bounds and fail clearly rather than guessing.

Promotion path: if a trial bot is worth keeping, then (and only then) add a repository-owned wrapper under `bots/<name>/` (or a pinned build/fetch script), follow the acceptance checklist below, and record license/attribution. The trial launcher can then point to the in-repo package. Trials are cheap to discard because they never entered repository history.

### Protocol v1 public context extension (implemented in POK-31)

The backward-compatible **optional public context** is now part of Protocol v1 (allowed by the project compatibility rule: add fields only when old consumers can safely ignore them):

- `hand` is included on every BFF `decision_request`: `hand_number`, `hand_id`, `button_player_id`, `small_blind`, `big_blind`, `starting_stacks` (`[{player_id, seat, stack}]`), and an ordered `actions` list for the current hand. Each action is `{street, player_id, kind, total}` with street `preflop|flop|turn|river`, kind `post_small_blind|post_big_blind|fold|check|call|bet|raise_to|all_in`, and `total` as the resulting street contribution (including posted blinds and all public actions; no opponent hole cards or private engine state).
- `previous_hands` is an optional bounded array of completed public summaries (max 10, chronological oldest to newest) containing the same hand metadata, final `board`, ordered public `actions`, `awards` (`[{amount, winners}]`), and `final_stacks`. It is omitted by default and enabled only with `ADMIN_BOT_PREVIOUS_HANDS` (`0..=10`); unsolicited message events are not needed, so request/response bots remain unchanged.
- Exact schema and conformance fixtures live in `documents/protocol/protocol-v1.schema.json` and `documents/protocol/fixtures/context-cases.json`; Rust serialization lives in `matcher` (`PlayerObservation.hand`, `PlayerObservation.previous_hands`, `hand_context_json`, `previous_hand_json`) and `admin-bff` (`decision_request_json`).
- Privacy holds by construction: `hand`/`previous_hands` are derived from public events and contain no hole cards, showdown ranks, or engine handles; only the acting player's own `observation.players[].hole_cards` is populated. `calling-station` and `aggressive-70` continue to pass their tests unchanged and are covered by fixture compatibility tests.

This foundation remains a prerequisite for G5, Sharingan, dberweger, NoRegrets, and any other history-dependent bot; the next work is their adapters (Phases 1–2).

### Semantics, table presets, and betting menus

- **Table/stack presets:** Match each bot's supported format. G5's ACPC path expects 6-max, big blind 100, 200 BB stack (20,000 chips); Sharingan targets 6-max/100 BB with medium sizing; CFR-NLHE-6max has fixed HU20/HU100/HU200 and 3-player 100/200 BB models; NoRegrets defaults to 6-max, 50/100 blinds, 10,000 chips. Do not assume an external bot is calibrated for our UI's arbitrary stack/blind settings; document recommended presets and either restrict or warn in operator setup.
- **Bet-size abstraction:** Our engine allows arbitrary legal totals, but most strong external bots were trained on finite action menus. Off-menu opponent bets can cause abstraction mapping or uniform fallback (e.g. CFR-NLHE-6max free sizing; Sharingan does best-effort translation). Test this explicitly against `aggressive-70` (which uses pot-relative sizes) and document expected degradation; do not change `poker-core` rules to accommodate one bot.
- **Action mapping:** External APIs vary between "by" (incremental amount) and "to" (street total). Map through our authoritative `legal_actions` bounds (`to_call`, `min_raise_to`, `max_raise_to`) and short-stack/all-in edge cases. Test all legal action shapes.
- **Determinism:** Deck seeding remains Matcher's concern. External bots that sample actions should expose a seed/config if available; otherwise document nondeterminism and do not let bot RNG influence deck seeds.

### Assets, licensing, and repository hygiene

- Keep upstream code/weights separate from project source unless the license and size justify it. Prefer pinned fetch/build scripts or git submodules with exact commits/tags and checksums; keep large downloaded weights (especially Sharingan) gitignored.
- Record the upstream license and attribution in each adapter's README. G5 is MIT; Sharingan is Apache-2.0 with a NOTICE; NoRegrets is MIT for code but its trained blueprints are commercial-only (we train our own); CFR-NLHE-6max has an unresolved upstream `pokers` license and needs a decision before redistributing artifacts.
- Do not commit secrets, API keys, or private hole cards. Local inference servers must bind to localhost. Never paste tokens into command-line arguments, logs, or issue comments.

### Runtime and operations

- Add/confirm a configurable per-decision timeout and startup/warm-up budget in the BFF before adding slow solvers; record latency, memory, and failure messages in a sanitized form.
- Resource-heavy bots (Sharingan, CFR-NLHE-6max 3-player, G5 search) need operator guidance and concurrency limits (e.g. run one heavy bot per match or bound search threads/budget). Keep blueprint-only/fast modes as defaults where possible.
- Preserve process-per-player lifecycle so stateful bots such as G5 keep opponent-modeling state across hands. Adapters that proxy to a shared local server should be stateless per request or isolate state by seat/game.

## Phased implementation plan

Phases 1+ are proposed follow-up work once approved. Phase 0 protocol/runtime foundation items 1 and 3 are implemented (POK-31); item 2 is documented in `documents/bots.md` and this plan; item 4 remains a trial adapter exercise.

### Phase 0 — Protocol and adapter foundation

1. **Done (POK-31):** Added optional public context fields to Protocol v1 (`hand` metadata + ordered public `actions`, optional bounded previous-hand summaries) across `poker-core`/`matcher`, BFF serialization, protocol docs/schema, and conformance fixtures. Old bots remain compatible.
2. **Documented:** External-bot adapter contract and protocol context are in `documents/bots.md` and this plan (wrapper layout, config/env conventions, legal fallback, logging, licensing/assets).
3. **Done (POK-31):** Added configurable `ADMIN_BOT_DECISION_TIMEOUT_MS` / `ADMIN_BOT_STARTUP_TIMEOUT_MS`, startup failure handling, 64 KiB response cap, and sanitized bounded stderr diagnostics in the BFF.
4. Prove the connector pattern first with an out-of-repo trial adapter (PyPokerEngine `FishPlayer`/`HonestPlayer`) launched via a trial `ADMIN_BOT_REGISTRY`; promote it to a repository-owned wrapper under `bots/` only if it proves useful. This validates the adapter workflow with minimal resources and no repository churn.

### Phase 1 — Strong 6-max bots

1. **Done (POK-32) — G5 adapter:** implemented under `bots/g5/` with pinned upstream fetch/checksum verification (`cc51e81ceaf3e61887e84cabdc94f9be9b5792d8`, MIT), reproducible `build.sh` (native `libdec_making.so` + self-contained .NET 10 Protocol v1 adapter), `run.sh`, `smoke-bff.sh`, and dependency-free conformance tests (`scripts/test.sh`). The adapter requires POK-31 `hand` context, processes bounded `previous_hands` into `OpponentModeling.addHand`, maps `"to"` totals to G5 incremental actions and back within authoritative `legal_actions`, hides opponent hole cards/logs, and validates replayed state against observations. Default preset: 6-max, 50/100 blinds, 20,000 chips, rake off, preflop charts off; heads-up 2-seat path uses HU stats. Verified: 3/3 adapter test groups, upstream 86 unit + 3 native tests, 10-hand Admin BFF smoke match through `ADMIN_BOT_REGISTRY`, and 100-hand 6-max evaluations with `evaluate_bots` (100% legal actions; G5 vs calling-station with `previous_hands=10`: VPIP 57%/PFR 20%, +1.175±1.509 bb/hand; without previous hands: VPIP 36%/PFR 9%, +0.735±1.244; vs aggressive-70: VPIP 55%/PFR 25%, +1.732±3.720; startup ~1.6-1.8 s wall, ~584 MiB peak RSS, warm p50 40-149 ms/p95 305-522 ms). Details and limits in `bots/g5/README.md`.
2. **Done (POK-33) — Poker Sharingan bridge (light blueprint):** implemented under `bots/sharingan/` with pinned upstream fetch/checksum script (`6a11d9b4e44e4819ed5eacb53552118ed1374f1b`, Apache-2.0 with NOTICE), `B-local-2e10` download/reassembly/SHA-256 verification (28,295,060,078 bytes + 264 MB `buckets-200`; assets kept outside the repo), `build.sh` producing `sharingan-serve` (release `panic=unwind`) and the Rust Protocol v1 bridge, `run-server.sh`/`run.sh`, `test.sh`, `smoke-bff.sh`, and `evaluate.sh`. The bridge maps POK-31 `hand` context (densified seats, only own hole cards, all public history/action kinds and street "to" totals), uses authoritative `legal_actions` with clamping/legal fallback, defaults to deterministic `sample:false`, rejects malformed/legacy input nonzero, and only talks to loopback `sharingan-serve` with a bearer token in the environment. Verified: 4 unit + 6 mock/subprocess + real-server conformance (20 fixtures, 100% legal), 10-hand Admin BFF smoke match, and 100-hand 6-max evaluations (`evaluate_bots`, 50/100, 10,000 chips, seed 42): vs 5x calling-station 298 decisions/100% legal, VPIP 15%/PFR 12%, +2.180 ±8.076 bb/hand; vs 5x aggressive-70 160 decisions/100% legal, VPIP 29%/PFR 21%, -0.605 ±1.159 bb/hand. Blueprint-only startup ~0.33 s; warm p50 ~2 ms, p95 0.4-1.2 s with ~24.8 GB read from disk over 1,676 decisions and ~1.06 GiB peak RSS on the 15 GiB host. Documented known exploitable baseline and observed extreme all-in translations in limped/off-menu calling-station pots; bounded search not enabled by default (`SHARINGAN_SERVER_SEARCH=1` available). Details/limits in `bots/sharingan/README.md`.

### Phase 2 — Heads-up/3-max and Rust-native strong bots

1. **Done (POK-34) — CFR-NLHE-6max adapter (local evaluation only):** implemented under `bots/cfr-nlhe-6max/` with pinned upstream commit `c813564eb62a5c945b0de8a2e3f17444fedb857d`, Python 3.11 venv via `uv` and pinned `pokers`, reproducible `nplayer_serve` build, checksum-verified HU20 v0.4.2 (249 MB) and HU100 v0.5.3 (3.2 GB + K50 tables) assets kept outside the repo, and documented unresolved upstream `pokers` license (operator decision before redistribution). The Protocol v1 adapter strictly maps POK-31 `hand` context (seats/cards/history/board/streets, own hole cards only, authoritative `legal_actions` with clamping and all-in mapping) through upstream engines; public HU20/HU100 stored-average releases use upstream Python policies (native `nplayer_serve` rejects those formats), while a native backend wraps `nplayer_serve` for `nplayer-policy-v1` exports with timeouts/child cleanup/off-preset legal fallback. Verified: 12-test suite (fixtures across all streets/action shapes/all-in/short-stack/off-menu/multiway, malformed inputs, privacy, native lifecycle/timeouts) OK + opt-in HU100 process test OK (~12.2 min); 5-hand Admin BFF smoke match completed; 20-hand Admin BFF evaluation vs aggressive-70 100% legal, p50 0.28 ms/p95 0.65 ms, VPIP 15%/PFR 10%/-74 BB/100 (20 hands, with documented off-preset-stack fallback after chips move); direct reset-stack benchmark over 200 hands vs off-menu pressure: 100% legal, p50 0.39 ms/p95 0.70 ms, VPIP 68%/PFR 46.5%, +53.36 BB/100 (scripted sample; 94.7% trained), HU20 startup ~52 s/VmHWM ~743 MiB, HU100 startup ~13 min/VmHWM ~5.45 GiB. HU200 (~16 GB machine) and 3-player (32 GB+ RAM, 35 GB disk/seed) not fetched on this 15 GiB host. Details/limits in `bots/cfr-nlhe-6max/README.md`, `UPSTREAM.md`, and `VERIFICATION.md`.
2. **Done (POK-35) — NoRegrets adapter:** implemented under `bots/noregrets/` with pinned upstream commit `757f7692738069522195d2b486eec60a8b010c0c` (MIT) and a small reviewed `patches/serve-mode.patch` adding a `pluribus serve` Protocol v1 JSON-lines mode (strict validation, dense dealt-in seat map, public-history reconstruction into `Hand`/`Table`/`RangeTracker`/`SearchSession`, own-cards-only privacy, authoritative `legal_actions` clamping/fallback, deterministic argmax blueprint default with optional bounded search), plus `fetch-upstream.sh`/`build.sh`/`run.sh`/`test.sh`/`smoke-bff.sh`/`evaluate.sh` and a reproducible `train-blueprint.sh` storing local artifacts outside git. Verified on this 15 GiB host: bucket table + 30M-iteration blueprint (55.6M strategies, 2.1 GB, ~5.8 GiB peak serve RSS, ~19 s startup), 9/9 conformance/privacy/malformed/search tests OK, 10-hand Admin BFF smoke match completed, and 100-hand 6-max evaluations at 50/100/10,000 seed 42 with 100% legal actions (vs calling-station: 376 decisions, p50 2.03 ms/p95 15.80 ms, VPIP 48%/PFR 14%, +1.819±7.814 bb/hand; vs aggressive-70: 249 decisions, p50 0.84 ms/p95 15.76 ms, VPIP 40%/PFR 17%, -6.963±7.313 bb/hand). 200M training default documented for larger hosts; artifact gitignored. Details/limits in `bots/noregrets/README.md`, `UPSTREAM.md`, and `VERIFICATION.md`.

### Phase 3 — Variety, RL, and optional experiments

1. RLCard: train/export an NLHE agent only if we want an RL-style opponent; add a bridge and document abstract action limits.
2. rosbo Java bot adapter if a Java rule/simulation bot is desired; otherwise skip.
3. **Partially done (POK-32):** `matcher/examples/evaluate_bots.rs` now supports `--previous-hands 0..10`, generic `--hero`/`--villain`, and reports the hero bot's legal-action rate and first/warm latency alongside VPIP/PFR/EV and sample size; external baseline comparisons beyond the in-repo bots remain to be added.

### Phase 4 — Research/training toolkits (optional)

Only if long-term custom-bot training becomes a goal: evaluate robopoker (Rust + PostgreSQL) or Slumbot2019/OpenSpiel as training pipelines, with separate infrastructure and licensing review. Do not integrate as first-wave bots.

## Acceptance checklist for adding any external bot

- Upstream source/commit/release pinned; build/install reproducible from a clean checkout; checksums recorded for downloaded artifacts; license/notice present and compatible with our distribution rules.
- Adapter package documented with purpose, supported protocol version, upstream version, build/run commands, required environment/config, resource requirements, and recommended match preset (table size/blinds/stack).
- Protocol conformance fixtures cover preflop/flop/turn/river, every legal action kind, all-in/short-stack, raise bounds, off-menu bets, multiway tables, and malformed/invalid requests.
- Privacy verified: only own hole cards and public state/history are used; opponent `hole_cards` are ignored even if present; no hidden files/process/DB access; no private cards in logs.
- Exactly one legal response per request with matching `request_id`; stdout is protocol-only; diagnostics go to stderr; malformed input fails nonzero rather than inventing actions.
- Process lifecycle verified: startup/warm-up within budget, process survives across hands as expected, clean shutdown/reap, timeouts produce explicit sanitized failures.
- Browser/Admin BFF smoke match completes through the registered `ADMIN_BOT_REGISTRY` entry; evaluation batch records legal-action rate, latency, VPIP/PFR/EV and sample size; no network access to live poker rooms.
- Resource limits and failure modes documented; local inference servers bound to loopback with tokens kept out of args/logs/comments.

## Recommendation and decisions for the next step

Recommended default path if we want a strong 6-max bot without a 125+ GB download: **Phase 0 protocol/adapter foundation, then G5** (MIT, proven 6-max bot, bundled prior data, Linux build), with **PyPokerEngine sample bots** as the quick first adapter proof. On the current 15 GiB host, **CFR-NLHE-6max HU20/HU100** is the most practical pretrained option for heads-up (subject to the `pokers` license), **Poker Sharingan** is the cleanest API integration but should start with the 28.3 GB `B-local-2e10` light blueprint and is a known-exploitable research baseline, **CFR-NLHE-6max 3-player** needs a 32 GiB+ machine, and **NoRegrets** is the best Rust-native in-house/training path but needs a new serve mode and is research-grade in its public release. Before approving repository changes, state-only candidates can be trialled immediately through the out-of-repo connector and a trial `ADMIN_BOT_REGISTRY`; history-dependent candidates need the optional protocol context fields first.

Decisions still needed before coding starts:

1. Which table sizes and stack depths matter most for the site's matches (heads-up vs 3-max vs 6-max; 100 BB vs 200 BB)?
2. Is ~125–170 GB of external weights download/storage plus substantial RAM/CPU acceptable for the Sharingan option?
3. Is adding an optional public-history/hand-context block to Protocol v1 acceptable (required for all strong bots), and do we also want bounded previous-hand context for cross-hand opponent modeling?

## Sources

- Project protocol and bot guidance: `documents/bots.md`, `documents/plans/Bot Standard Structure Plan.md`, `admin-bff/README.md`, `admin-bff/src/main.rs`, `matcher/src/lib.rs`.
- G5: https://github.com/Nemandza82/g5-poker-bot (README, `src/G5.Acpc/`, `src/G5.Chipzen/`, `src/DecisionMaking/`, `redist/`, `Dockerfile`, `scripts/test.sh`).
- Poker Sharingan: https://github.com/markokraemer/poker-sharingan (README, `sharingan-1/serve/README.md`, `docs/TABLE_API.md`, `model-cards/README.md`); weights: https://huggingface.co/markokraemer/sharingan-1 and https://huggingface.co/markokraemer/sharingan-2.
- CFR-NLHE-6max: https://github.com/dberweger2017/CFR-NLHE-6max (readme, releases, `docs/play-web.md`, `docs/play-web-tables.md`).
- NoRegrets: https://github.com/conorarmstrong/noregrets (README, `src/bot.rs`, `src/main.rs`).
- PyPokerEngine: https://github.com/ishikota/PyPokerEngine (`examples/players/`).
- RLCard: https://github.com/datamllab/rlcard (README, `rlcard/agents/`, `rlcard/models/`).
- rosbo/texas-holdem-poker-ai: https://github.com/rosbo/texas-holdem-poker-ai.
- robopoker: https://github.com/krukah/robopoker.
- Slumbot2019: https://github.com/ericgjackson/slumbot2019.
- OpenSpiel: https://github.com/google-deepmind/open_spiel (`open_spiel/games/universal_poker/`).
- Excluded/reference repos checked: `fedden/poker_ai`, `whatsdis/pluribus`, `zanussbaum/pluribus`, `agnarbjoernstad/Pluribus`, `AI-Decision/DecisionHoldem`, `lifrordi/DeepStack-Leduc`, `mixedsolver/poker-arena`, `ivan-alles/poker-acpc`, `cornernote/autoit-poker_bot`, `dustij/texas-holdem-bot`, `masterai-top/TexasHoldem-Poker-AI-HeadsUp-Engine`, `deepseek7878/holdem-ai-source`.
