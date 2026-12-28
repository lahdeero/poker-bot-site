# CFR-NLHE-6max adapter verification record

Host: 16-core x86_64 Linux, 15 GiB RAM (23 GiB swap), ~1.3 TB free disk.
Toolchain used: Python 3.11.18 installed via `uv`, Rust/Cargo 1.101.0, Node.js
with built-in `WebSocket`.

Pinned upstream: `dberweger2017/CFR-NLHE-6max` commit
`c813564eb62a5c945b0de8a2e3f17444fedb857d`; built `nplayer_serve` SHA-256
`553b74a74f1544101422612f22e262585b98f4378de0d16afd2ee3bf709975d57`.

## Commands and results

1. `bots/cfr-nlhe-6max/scripts/fetch-upstream.sh`
   - Checked out pinned commit, created Python 3.11 venv, installed
     `numpy==1.26.4` and pinned `pokers` wheel `0.2.0` from commit
     `5db20e3d5d6862b32a7402035c1340b622d3b005`.
2. `bash bots/cfr-nlhe-6max/scripts/fetch-assets.sh`
   - Verified all 13 pinned assets and upstream v0.5.3 bundle verifier
     (`--expect-source 74f1be71c1b0f4851dac5e701862e22a1290da23 --require-publication`):
     HU20 v0.4.2 model (249,237,403 B) and HU100 v0.5.3 three-part model
     (3,196,291,551 B) plus K50 tables and release metadata.
3. `bots/cfr-nlhe-6max/scripts/build.sh`
   - Built `nplayer_serve` release example from pinned source with
     `--locked`; adapter imports ready.
4. `bots/cfr-nlhe-6max/scripts/test.sh`
   - Build passed; `unittest` suite: **12 tests OK, 1 skipped** (opt-in HU100
     test). Covers protocol/engine fixtures (preflop/flop/turn/river, off-menu
     bets, short-stack/all-in, min==max raise, multiway rejection, privacy,
     malformed requests), real HU20 subprocess conformance/privacy/lifecycle,
     and native-service startup/request timeout/cleanup/fallback tests.
5. `cd bots/cfr-nlhe-6max/tests && CFR_TEST_HU100=1 ... -m unittest
   test_adapter.Hu100IntegrationTests -v` (opt-in HU100 adapter process test)
   - **OK in 733.6 s** (~12.2 min); loaded the verified v0.5.3 bundle through the
     adapter, returned legal responses for `hu100_preflop_open` and
     `hu100_flop_check_offmenu_bet`, stayed protocol-only on stdout, emitted no
     card codes in debug stderr, and exited 0 on stdin EOF.
6. `SMOKE_HANDS=5 bots/cfr-nlhe-6max/scripts/smoke-bff.sh` (Admin BFF smoke
   match through `ADMIN_BOT_REGISTRY`, HU20 preset 2000 chips / 50-100 blinds,
   CFR seat vs `calling-station`):
   - `game status: completed completed_hands: 5 requested_hands: 5 failure: null`
   - `hand_completed` 5/5; participants: CFR final 900 (delta -1100),
     Calling Station final 3100 (delta +1100).
7. `EVAL_HANDS=20 bots/cfr-nlhe-6max/scripts/evaluate.sh` (Admin BFF match vs
   `aggressive-70`, off-menu bet sizes, HU20 preset, seed 42):
   - 20/20 hands completed; 30 CFR decisions, 30 adapter-logged decisions,
     **legal_action_rate 1.0**.
   - Latency p50 0.28 ms, p95 0.654 ms, max 0.808 ms.
   - VPIP 15%, PFR 10%, EV -1,480 chips (-74 BB/100); sample size 20 hands.
   - Policy log: 9/30 trained (0.30 in-preset-stack), 21 decisions fell back
     with `model expects exact starting stacks` after chips moved across
     hands; this is the documented fixed-preset limitation, so the direct
     reset-stack benchmark below is the meaningful policy sample.
8. `CFR_MODEL=hu20 bots/cfr-nlhe-6max/scripts/benchmark.sh --hands 200
   --seed 42 --opponent offmenu-pressure`:
   - 200 hands, 547 decisions; startup 52.28 s; peak adapter RSS 760,260 KiB
     (~743 MiB VmHWM, measured on a 20-hand run).
   - **100% legal actions**; latency p50 0.392 ms, p95 0.698 ms, max 0.975 ms.
   - Action counts: check 170, raise_to 106, call 90, bet 87, fold 76, all_in 18.
   - 518/547 trained (94.7%); 29 off-menu/missing-key decisions used uniform
     retained-menu fallback; all stacks in preset (2000 each at each hand start).
   - VPIP 68.0%, PFR 46.5%, EV +10,672 chips (+53.36 BB/100) over 200 scripted
     hands (not a strength claim).
9. `CFR_MODEL=hu20 bots/cfr-nlhe-6max/scripts/benchmark.sh --hands 200
   --seed 43 --opponent calling-station`:
   - 200 hands, 748 decisions; startup 52.31 s; **100% legal actions**;
     latency p50 0.418 ms, p95 0.707 ms, max 0.995 ms; 748/748 trained;
     action counts: check 342, bet 237, raise_to 92, call 30, all_in 30, fold 17.
   - VPIP 61.0%, PFR 46.0%, EV +25,650 chips (+128.25 BB/100), scripted
     baseline only.

## POK-51 follow-up improvements (2026-12-27)

Changes made in response to the tournament CFR 3-65-2 result:

- `CFR_MODEL` default is now `auto`: full 2,000-chip heads-up 50/100 hands select
  HU20, full 10,000-chip heads-up 50/100 hands select HU100, and unmatched games
  use the heuristic fallback without loading a mismatched model. Explicit
  `CFR_MODEL=hu20|hu100|native` remains supported and logs the resolved preset
  and model at startup.
- Off-preset stacks/players/blinds, missing policy keys, and uniform/zero-mass
  distributions now use the deterministic public-state heuristic fallback in
  `adapter/cfr_adapter/fallback.py` (rough hand strength + pot odds, checked
  against `legal_actions`) instead of check/fold or the first uniform menu
  entry. Stacks that move after hand 1 still hit the fixed-stack fallback by
  design, but now play a real strategy.
- Enabled upstream's verified compact average cache via `CFR_POLICY_CACHE`
  (default `~/.cache/cfr-nlhe-6max`). Measured HU20 cached load: **0.70 s**
  (cold load was ~52 s); cache size ~400 MB on this host. Cache loading still
  verifies model and cache hashes.
- The adapter now always emits an exit summary on stderr with request/trained/
  fallback counts, fallback reasons, action counts, hands, VPIP hands, PFR
  hands, and an `all decisions used fallback` warning.

Verification commands run:

```sh
bots/cfr-nlhe-6max/scripts/test.sh
```

- Build passed; `unittest` suite: **19 tests OK, 1 skipped** (opt-in heavy HU100
  test). New coverage: preset selection (`hu20`/`hu100`/unmatched), heuristic
  legality/determinism across all fixtures, uniform-distribution fallback,
  off-preset/multiway and stack-change fallback, auto-default unmatched game,
  cache directory configuration, and exit summary fields. Existing HU20
  subprocess conformance/privacy/lifecycle and native-service tests also pass,
  now exercising the heuristic on off-preset/missing-key requests.
- The opt-in HU100 integration test was not rerun in this follow-up (it requires
  loading the 3.2 GB model, ~12.7 min cold before cache build); its cached
  loader path mirrors the pinned v0.5.3 validation used by `load_policy`.

## Resource notes measured

- **HU20 v0.4.2:** startup/load ~52–53 s; VmHWM 760,260 KiB (~743 MiB);
  warm decisions <1 ms; 249 MB model download. Fits comfortably on this host.
- **HU100 v0.5.3:** 4.6 GB downloads + 3.0 GB assembled model; complete
  verification and Python load took ~760 s (~12.7 min); VmHWM 5,718,092 KiB
  (~5.45 GiB); warm decision lookup ~0.7 ms (release translation enabled).
  Startup timeouts should be raised (BFF `ADMIN_BOT_STARTUP_TIMEOUT_MS`) when
  using this preset.
- **Native `nplayer_serve`:** synthetic empty-row `nplayer-policy-v1` policy
  loads with pinned K50 tables; off-preset fixed-stack hand returns legal safe
  fallback; startup and request timeouts return sanitized errors and terminate
  the child. Public HU20/HU100 assets are Python stored-average files, not
  native `nplayer-policy-v1` exports, so the public presets use the adapter's
  in-process Python backend; the native backend is exercised by tests and is
  ready for a native v0.6.x policy (3-player assets need 32 GB+ RAM / 35 GB disk
  per seed and were not fetched here).
- **HU200 v0.5.5:** not downloaded/verified; needs a 16 GB machine, ~25 GB disk
  (`6.28 GB` model parts + `1.38 GB` tables + cache), borderline on this host.
