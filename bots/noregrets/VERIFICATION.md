# NoRegrets adapter verification record

Host: 16-core x86_64 Linux, 15 GiB RAM (23 GiB swap), ~1.3 TB free disk.
Toolchain: Rust/Cargo 1.101.0, Python 3 for tests, Node.js v24.21.0 (built-in
`WebSocket`) for the BFF smoke script.

Pinned upstream: `conorarmstrong/noregrets` commit
`757f7692738069522195d2b486eec60a8b010c0c` (MIT), plus
`bots/noregrets/patches/serve-mode.patch` adding Protocol v1 `serve` mode.
Trained local artifact (30M preset, outside git):
`~/poker-external/noregrets-assets/blueprint_30m.bin` (2,192,022,890 B,
SHA-256 `dfb42fd9f3d2a43fa162d68addcf40eddb6c3c5ef98e342550a4a550b27be411`).

## Commands and results

1. `bots/noregrets/scripts/fetch-upstream.sh`
   - Checked out pinned commit, verified `LICENSE` SHA-256, applied the
     serve-mode patch cleanly.
2. `NOREGRETS_TRAIN_ITERS=30000000 bots/noregrets/scripts/train-blueprint.sh`
   - Built `buckets.bin` (15,246,842 canonical pairs, 152,469,431 B, SHA-256
     `7f856f5408de46e026b3ce2db5038764cebcbeec97843d96257402ce86222a36`,
     189 s on 16 cores) and trained 30M iterations (6-max, 50/100 blinds,
     10,000 chips, 12 buckets, `pluribus` menu, seed 0, bucket table preload):
     175.8 s (170,658 iters/s), 67,565,645 infosets, 55,566,137 exported
     strategies, saved 2,192,022,890 B. 30M was chosen on this 15 GiB host:
     training peaked near ~12 GiB RSS and ~19 GiB swap during blueprint
     materialization; the script default remains 200M for larger hosts.
3. `bots/noregrets/scripts/build.sh`
   - Built the patched upstream release binary (`dist/pluribus`, ~5.1 MB) and
     copied `NOREGRETS-LICENSE.txt`; upstream `cargo build --release --locked`.
   - Baseline upstream release test suite at the pinned commit ran 136 tests:
     135 passed; `cfr::tests::multiway_focus_keeps_the_fixed_point` failed once
     under concurrent build/load and passed in isolation (pre-existing
     stochastic test behavior, unrelated to the patch).
4. `bots/noregrets/scripts/test.sh`
   - Build passed; unittest suite: **9/9 tests OK in 42.262 s** using the
     trained 30M blueprint. Covers 23 valid Protocol fixtures
     (preflop/flop/turn/river, fold/check/call/bet/raise_to/all_in,
     heads-up/3-way/4-way/6-max, short-stack all-in/call history, off-menu
     bets, zero-stack seat + populated `previous_hands`, ignored opponent
     sentinel hole cards), determinism, blank/EOF lifecycle, privacy/debug log
     sanitization, malformed-input nonzero exit with empty stdout (33 lines),
     missing-blueprint failure, multi-hand process persistence, and search mode
     (`--search-ms 50`) on flop/turn/river. Test helpers use a generated tiny
     valid blueprint for malformed/parser/privacy process cases and the trained
     30M blueprint for conformance/search cases; `NOREGRETS_TEST_SKIP_SEARCH=1`
     is available to skip search.
5. `SMOKE_HANDS=10 bots/noregrets/scripts/smoke-bff.sh`
   - Admin BFF smoke match through `ADMIN_BOT_REGISTRY` (6 seats: NoRegrets A
     seat 0 + five calling-station seats, 10,000 chips, 50/100 blinds, seed 42):
     `game status: completed completed_hands: 10 requested_hands: 10 failure:
     null stop_reason: requested_hands_complete`, `hands recorded: 10`.
     Participants: NoRegrets A final 0; Calling Station 1 final 59400; Calling
     Station 2 final 600; Calling Stations 3-5 final 0. NoRegrets busted early
     against calling stations (research-grade multiway behavior; no bridge or
     protocol error; all responses legal).
6. `EVAL_HANDS=100 EVAL_GAME_HANDS=100 EVAL_SEED=42 bots/noregrets/scripts/evaluate.sh`
   - 100 hero-dealt hands over 3 games (6-max, 50/100, 10,000 chips, seed 42,
     blueprint-only deterministic argmax):
     - Hero decisions 376; **legal-action rate 100.0% (376/376)**.
     - First response mean 18,985 ms (max 19,020 ms; blueprint load); warm 373
       decisions mean 6.26 ms / p50 2.03 ms / p95 15.80 ms / max 17.16 ms.
     - VPIP 48.0% (±9.8), PFR 14.0%, EV +1.819 ±7.814 bb/hand
       (+181.90 ±781.43 chips/hand; n=100).
7. `EVAL_VILLAIN=$PWD/target/release/aggressive-70 EVAL_HANDS=100 EVAL_GAME_HANDS=100 EVAL_SEED=42 bots/noregrets/scripts/evaluate.sh`
   - 100 hero-dealt hands over 8 games (several stopped when fewer than two
     players had chips):
     - Hero decisions 249; **legal-action rate 100.0% (249/249)**.
     - First response mean 19,005 ms (max 19,227 ms); warm 241 decisions mean
       3.88 ms / p50 0.84 ms / p95 15.76 ms / max 17.02 ms.
     - VPIP 40.0% (±9.6), PFR 17.0%, 3-bet 13/76 (17.1%), EV -6.963 ±7.313
       bb/hand (-696.25 ±731.28 chips/hand; n=100).

## Resource measurements (30M blueprint, this host)

- Startup/load: first response ~19.0-19.2 s across processes; steady-state
  process `VmRSS` 4,879,372 KiB (~4.65 GiB), `VmHWM` 5,805,680 KiB (~5.54 GiB),
  `VmSize` 6,999,352 KiB, no swap used by the serve process itself.
- Warm decisions: repeated simple-state loop p50 0.032 ms / max 0.055 ms; across
  real evaluation hands p50 0.84-2.03 ms / p95 ~15.8 ms / max ~17.2 ms (first
  postflop bucket computations dominate tail latency).
- Model/disk: `blueprint_30m.bin` 2,192,022,890 B; `buckets.bin` 152,469,431 B;
  `dist/pluribus` ~5.1 MB. Trained artifacts remain outside the repository.
- Search mode: conformance test with `--search-ms 50` passed on flop/turn/river
  fixtures; search is off by default in `run.sh` and uses upstream online
  resolving/rayon workers when enabled. Recommended limits: keep blueprint-only
  for fast matches on 15 GiB hosts; if enabling search, bound
  `NOREGRETS_SEARCH_MS`/`RAYON_NUM_THREADS` and raise BFF decision deadlines.

## Known limits and failure modes

- 200M-iteration blueprint training (`scripts/train-blueprint.sh` default) needs
  more memory than this 15 GiB host comfortably provides; use a larger host or
  `NOREGRETS_TRAIN_ITERS=30000000` (verified artifact above).
- Upstream public model strength is research-grade: multiway LBR exploitability
  +929 ±319 mbb/hand at 200M, weak heads-up vs Slumbot, coarse `pluribus` menu;
  off-preset stacks can trigger menu-size mismatch fallback and extreme legal
  actions in limped/off-menu pots. Do not change shared rules to accommodate it.
- Blueprint load dominates startup (~19 s for 30M; more for 200M). BFF startup
  timeouts must be raised above the load time; decisions after load are fast.
- NoRegrets' engine treats fold-when-checking-is-free as a check; serve mode
  explicitly rejects such public history rather than replaying an inconsistent
  state. All matcher-produced histories and fixtures follow protocol semantics.
- Search mode is stochastic/time-budgeted; deterministic argmax blueprint output
  is reproducible per identical request (verified), while search timing/output
  can vary with hardware/load.
