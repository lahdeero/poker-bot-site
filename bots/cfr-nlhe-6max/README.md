# CFR-NLHE-6max adapter

Local evaluation-only Protocol v1 process adapter for
[`dberweger2017/CFR-NLHE-6max`](https://github.com/dberweger2017/CFR-NLHE-6max),
a research No-Limit Hold'em CFR project with published tabular average policies.
The adapter reads Protocol v1 JSON Lines on stdin and writes exactly one legal
decision JSON line per request on stdout.

Upstream provenance, pinned commits, asset checksums, and the unresolved
`pokers` engine license caveat are recorded in [`UPSTREAM.md`](UPSTREAM.md).
Upstream source, Python 3.11 environment, model weights, and K50 tables live
outside the repository (default `~/poker-external/...`) and are never committed.

## Status

- **Protocol:** Protocol v1 `decision_request` -> `decision`. Requires the POK-31
  public `hand` context (button, blinds, starting stacks, ordered public actions).
  `previous_hands` is accepted/ignored: the released policies are per-hand
  blueprint averages with no cross-hand opponent model.
- **Pinned presets tested on this host:**
  - `hu20`: HU20 v0.4.2, two players, 50/100 blinds, 2,000-chip initial
    stacks. Model file 249,237,403 B, SHA-256 `15736cc6…95d4bae`.
  - `hu100`: HU100 v0.5.3, two players, 50/100 blinds, 10,000-chip initial
    stacks. Three-part 3,196,291,551 B model, SHA-256 `c3a8edc4…b6fcfc8e`, plus
    K50 flop/turn/river tables. The official release loader verifies the bundle
    and enables its pinned translation (512 states/128 events).
- **Backends:** the public HU20/HU100 releases are Python stored-CFR average
  files (`holdem-*-stored-cfr-average-*`), not native `nplayer-policy-v1`
  exports, so `hu20`/`hu100` run upstream's `AveragePolicy` in the adapter
  process. `CFR_MODEL=native` wraps the pinned native `nplayer_serve` JSON Lines
  service for native `nplayer-policy-v1` exports (the format used by v0.6.x
  3-player releases); no native policy asset is shipped here.
- **Not downloaded/verified here:** HU200 v0.5.5 (borderline on a 15–16 GiB host:
  ~6.28 GB model + 1.38 GB tables, 16 GB machine, ~25 GB disk and a first-start
  cache build) and 3-player v0.6.0/v0.6.1 (~14.15 GB per seed, 32 GB+ RAM, 35 GB
  disk per seed). They need explicitly pinned assets and a larger machine.
- **Auto preset selection:** `CFR_MODEL=auto` (default) reads the first request:
  exact 2,000-chip heads-up 50/100 hands select `hu20`; exact 10,000-chip
  heads-up 50/100 hands select `hu100`; any other game uses the heuristic
  fallback directly without loading a mismatched model. Explicit `hu20` or
  `hu100` still works, and a preset mismatch now falls back to the heuristic
  instead of silently check/folding.
- **Menu/fallback:** released policies use the fixed
  `min-pot-conditional-jam-v1` menu (fold/check, call, minimum raise, pot raise,
  conditional all-in within 2× pot when offered). Off-menu opponent wagers are
  replayed faithfully. Where the released policy has no trained key, returns a
  uniform (missing/zero-mass) distribution, or the hand is off-preset, the
  adapter uses a deterministic heuristic fallback (`adapter/cfr_adapter/fallback.py`)
  based on rough hand strength and pot odds rather than check/fold or the first
  menu entry (`fold`).
- **Preset limits:** the published stores are calibrated only for equal starting
  stacks at the preset depth (`reset_each_hand`, 50/100 blinds). After chips
  move across hands in a multi-hand game, `hu20`/`hu100` log a fallback reason
  and use the heuristic for those decisions. Native `nplayer-policy-v1`
  policies have the same fixed-stack limitation and also use the heuristic on
  preset mismatches or uniform/missing-key responses.
- **Model cache:** the adapter uses upstream's verified compact average cache
  (`CFR_POLICY_CACHE`, default `~/.cache/cfr-nlhe-6max`) so parsed policy arrays
  are mapped on later process starts instead of re-reading millions of gzipped
  rows. First load still verifies and writes the cache.

## Install, build, and test

Requires `git`, `curl`, a Rust toolchain, and Python 3.11 (the fetch script uses
`uv` to install Python 3.11 and create the upstream venv if needed). The host
already has Python 3.11 via `uv`; no system Python 3.11 is needed at runtime.

```sh
# 1. Pin upstream and prepare the Python 3.11 venv + pokers wheel.
bots/cfr-nlhe-6max/scripts/fetch-upstream.sh

# 2. Download and SHA-256 verify HU20 v0.4.2 and HU100 v0.5.3 assets.
bash bots/cfr-nlhe-6max/scripts/fetch-assets.sh

# 3. Build native nplayer_serve and check adapter imports.
bots/cfr-nlhe-6max/scripts/build.sh

# 4. Conformance, privacy, lifecycle, and real HU20 adapter tests.
bots/cfr-nlhe-6max/scripts/test.sh

# Optional heavy HU100 bundle test (first start verifies/loads 97.3M rows):
CFR_TEST_HU100=1 bots/cfr-nlhe-6max/scripts/test.sh
```

`fetch-assets.sh --hu20-only` fetches only the 249 MB HU20 model. `test.sh`
runs unit fixtures plus real HU20 and native-service tests when assets/binary
are present; the HU100 test is opt-in via `CFR_TEST_HU100=1` because loading the
97.3M-row model takes minutes on this host.

## Run

Run the adapter directly (stdin/stdout are Protocol v1 JSON Lines; stdout is
protocol-only, diagnostics go to stderr):

```sh
CFR_MODEL=hu20 bots/cfr-nlhe-6max/run.sh
```

Register it with Admin BFF (HU20 heads-up preset: one CFR seat and one
calling-station seat, 2,000 chips, 50/100 blinds):

```sh
export ADMIN_BOT_REGISTRY='[
  {"id":"cfr-a","name":"CFR NLHE 6max A","player_id":301,"program":"/abs/path/poker-bot-site/bots/cfr-nlhe-6max/run.sh","args":[]},
  {"id":"cs-1","name":"Calling Station 1","player_id":101,"program":"/abs/path/poker-bot-site/target/debug/calling-station","args":[]}
]'
ADMIN_BOT_STARTUP_TIMEOUT_MS=180000 ADMIN_BOT_DECISION_TIMEOUT_MS=30000 \
CFR_MODEL=hu20 ADMIN_BIND=127.0.0.1:8080 ADMIN_DB=/tmp/cfr.sqlite \
  target/debug/admin-bff
```

Create a match with `bot_ids: ["cfr-a", "cs-1"]`, `initial_stack: "2000"`,
`small_blind: "50"`, `big_blind: "100"`, and `hands: 5` (or more). With
`CFR_MODEL=auto` (default) a 10,000-chip match selects HU100 automatically. The
first uncached HU100 load verifies/reads the 3.2 GB model (~760 s), so raise
`ADMIN_BOT_STARTUP_TIMEOUT_MS` accordingly (e.g. 1,800,000 ms); later starts use
the compact cache. BFF keeps stacks across hands; the models are trained at the
preset equal stacks and use the heuristic fallback after chips move.

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `CFR_MODEL` | `auto` | `auto`, `hu20`, `hu100`, or `native` (native `nplayer-policy-v1` export). `auto` matches exact 2,000/10,000-chip heads-up 50/100 presets and otherwise uses the heuristic fallback. |
| `CFR_UPSTREAM_DIR` | `~/poker-external/CFR-NLHE-6max` | Pinned checkout and its `.venv`. |
| `CFR_ASSETS_DIR` | `~/poker-external/cfr-nlhe-6max-assets` | Downloaded release assets. |
| `CFR_HU20_MODEL` | `$CFR_ASSETS_DIR/hu20-v0.4.2/O10B-…jsonl.gz` | HU20 pinned model override path. |
| `CFR_HU100_BUNDLE` | `$CFR_ASSETS_DIR/hu100-v0.5.3` | HU100 v0.5.3 verified bundle directory. |
| `CFR_PYTHON` | `$CFR_UPSTREAM_DIR/.venv/bin/python` | Python 3.11 interpreter. |
| `CFR_POLICY_CACHE` | `~/.cache/cfr-nlhe-6max` | Verified compact policy cache directory; set `off`/`none`/`0` to disable. |
| `CFR_ADAPTER_DEBUG` | unset | `1`/`true` writes sanitized per-decision metadata/timing to stderr (never cards or stdout). A per-process JSON summary is always written to stderr at exit. |
| `CFR_SEED` | `0` | Unsigned seed passed to policy requests and deterministic fallback/tie-break selection. |
| `CFR_NATIVE_POLICY` | `model` | Alias for the native policy (`CFR_MODEL=native`). |
| `CFR_NATIVE_MODEL` | none | Path to a native `nplayer-policy-v1` policy file. |
| `CFR_NATIVE_MODEL_SHA256` | none | Required 64-char lowercase SHA-256 pin for the native policy. |
| `CFR_NATIVE_CARD_BUCKETS` | none | Directory containing pinned `flop/turn/river-k50.bin`. |
| `CFR_NATIVE_BIN` | `$CFR_UPSTREAM_DIR/native/hu20-trainer/target/release/examples/nplayer_serve` | Native decision service binary. |
| `CFR_NATIVE_STARTUP_TIMEOUT_MS` | `1200000` | Native service startup/load timeout (1..86,400,000). |
| `CFR_NATIVE_REQUEST_TIMEOUT_MS` | `9000` | Native decision timeout; timeouts kill the child and fail sanitized. |

## Protocol behavior and mapping

`bots/cfr-nlhe-6max/adapter/cfr_adapter/protocol.py` strictly validates the
Protocol v1 envelope, decimal-string IDs/amounts (no float conversion), card
codes, street/board length consistency, unique players/seats/cards, own hole
cards, chip conservation between `starting_stacks` and observation players,
`legal_actions` consistency, and blind posts. Legacy requests without `hand`
fail explicitly.

- **Seats:** players are ordered by Protocol `seat` and densified to upstream
  indices `0..n-1`; `button_player_id` and every action `player_id` map through
  the same table. The adapter requires the acting player to be the requesting
  player.
- **Cards:** only the acting player's own `observation.players[].hole_cards` are
  read and validated. Opponent `hole_cards` are never read, validated, or
  retained, even when present with invalid types. Hero cards and the public
  board are placed into the upstream deck positions; unseen deck positions are
  filled with unused cards in ascending order. Upstream engines and spilling
  code never receive opponent cards.
- **History:** `post_small_blind` / `post_big_blind` are validated against the
  blinds and starting stacks and skipped (upstream posts them itself). `fold`,
  `check`, `call` (including short all-in calls), `bet`, `raise_to`, and `all_in`
  (street-total semantics) are replayed through upstream's hand engine. Any
  out-of-turn, wrong-street, wrong-total, or illegal history fails explicitly.
  Before every decision the Python engine parity is checked against the
  observation (street, board, pot, stacks, street/total contributions, folded,
  all-in, and legal-action bounds).
- **Menu/action mapping:** the policy's selected upstream action is mapped to
  Protocol semantics:
  - `fold` -> `fold`, `check` -> `check`, `call` -> `call` (including all-in calls);
  - a raise target is clamped to `[min_raise_to, max_raise_to]`;
  - targets at or above `max_raise_to` become `all_in`;
  - otherwise the kind is `bet` when no prior street contribution exists, else
    `raise_to`, with `total` as the resulting street contribution decimal string;
  - every response is re-checked against our authoritative `legal_actions`; an
    impossible/inconsistent action fails instead of emitting an illegal one.
- **Native backend:** sends the same hand record and expectation to
  `nplayer_serve` (`op: decide`, `agent: policy:NAME`, `expect` legal/players),
  selects the argmax of the returned legal menu probabilities, and maps the
  result through the same authoritative action mapper. Invalid engine/parity
  errors fail nonzero; preset mismatches, missing keys, and uniform responses
  use the heuristic fallback and log the reason.
- **Heuristic fallback:** used for off-preset stacks/players/blinds, missing
  policy keys, and uniform (zero-mass) distributions. It estimates preflop hand
  strength and postflop made-hand/draw strength from public state plus own hole
  cards, then chooses fold/check/call/raise using pot odds and deterministic
  seeded thresholds. Every fallback action is still re-checked against the
  authoritative `legal_actions`.
- **Determinism and telemetry:** trained decisions use deterministic argmax over
  the policy's legal menu probabilities; equal maxima are broken with a
  deterministic request-derived seed. Missing-key/uniform distributions never
  deterministically select the first menu entry. The adapter emits a compact
  stderr summary at exit with request/trained/fallback counts, fallback reasons,
  action frequencies, hands, VPIP hands, and PFR hands, plus a warning when all
  decisions used fallback.

## Privacy, process lifecycle, and resource limits

- Only own hole cards and public state/history are processed. Debug logs contain
  request IDs, hand IDs, street, action kind/total, timings, backend, and policy
  metadata only; they never contain card codes, hole cards, opponent cards, or
  secrets. Stdout is protocol JSON only.
- Malformed protocol input or unsupported presets write a sanitized stderr
  diagnostic and exit nonzero without a response. Empty stdin EOF exits `0`.
  `SIGTERM`/`SIGINT` close the native child.
- The native service is started once, kept long-lived across requests, and
  killed cleanly on EOF/errors. Startup/request timeouts terminate the child and
  return a sanitized failure; child stderr is never echoed into adapter output.
- No network services are used; everything runs locally in loopback/local files.
  No live poker-room contact exists.

Measured on this 16-core / 15 GiB host:

- **HU20 v0.4.2:** cold startup/model load ~52–53 s; with the compact cache
  the full adapter test suite loads and runs in a few seconds. Cache size on
  this host is ~400 MB. VmHWM 760,260 KiB (~743 MiB); warm decisions p50 ~0.4 ms,
  p95 ~0.7 ms; 249 MB model download.
- **HU100 v0.5.3:** 4.6 GB downloads + 3.0 GB assembled model; verification and
  load ~760 s (~12.7 min); VmHWM 5,718,092 KiB (~5.45 GiB); warm lookup ~0.7 ms.
- **Native `nplayer_serve`:** built from pinned source; startup verifies each
  policy/model hash and loads K50 tables. Native 3-player v0.6.x assets require
  a 32 GB+ / 35 GB-disk host and are intentionally not fetched here. Public
  HU20/HU100/HU200 releases are Python stored-average files, not native
  `nplayer-policy-v1` exports; the native backend supports native exports when
  provided with pinned path/hash/buckets.

## Verification commands and recorded results

```sh
# Conformance + privacy + lifecycle + real HU20 tests
bots/cfr-nlhe-6max/scripts/test.sh

# Admin BFF smoke match: one HU20 seat vs calling-station, 5 hands, 2000/50/100
SMOKE_HANDS=5 bots/cfr-nlhe-6max/scripts/smoke-bff.sh

# Admin BFF evaluation vs aggressive-70 (off-menu sizing), 20 hands
EVAL_HANDS=20 bots/cfr-nlhe-6max/scripts/evaluate.sh

# Direct reset-stack benchmark over 200 hands vs off-menu pressure
CFR_MODEL=hu20 bots/cfr-nlhe-6max/scripts/benchmark.sh \
  --hands 200 --seed 42 --opponent offmenu-pressure
```

Recorded results from this task's verification are in
[`VERIFICATION.md`](VERIFICATION.md).
