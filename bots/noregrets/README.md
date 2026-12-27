# NoRegrets Protocol v1 adapter (Rust, 2-6 players)

Native Protocol v1 process adapter for the MIT-licensed
[`conorarmstrong/noregrets`](https://github.com/conorarmstrong/noregrets)
Pluribus-style 2-6 player No-Limit Hold'em bot. Upstream is a Rust binary-only
project with no machine protocol; a small reviewed patch adds a `pluribus serve`
subcommand that reads Protocol v1 JSON Lines on stdin and writes exactly one
legal decision per request on stdout. The blueprint and bucket table are trained
locally, kept outside the repository, and gitignored.

Upstream commit pin, license text, patch provenance, artifact checksums, and
training parameters are recorded in [`UPSTREAM.md`](UPSTREAM.md); measured
commands/results are in [`VERIFICATION.md`](VERIFICATION.md).

## Status in one screen

- **Protocol:** Protocol v1 JSON Lines (`decision_request` -> `decision`).
  Requires the POK-31 public `hand` context (button, blinds, starting stacks,
  ordered public actions). `previous_hands` is accepted and ignored; the
  blueprint is stateless per hand (`SearchSession` persists only within the same
  hand ID for continual resolving).
- **Recommended preset:** 6-max, small blind `50`, big blind `100`, 10,000 chips
  (100 BB), no ante/rake. 2-6 dealt-in players are supported; zero-stack public
  seats are validated but excluded from upstream's dense seat map. Coarse
  `pluribus` bet menu with 12 postflop buckets. Other legal stacks/blinds replay
  faithfully, though off-preset stacks can hit menu-size mismatches and fall back
  to check/call for that lookup (upstream logs a one-time warning).
- **Blueprint artifact:** `~/poker-external/noregrets-assets/blueprint_30m.bin`
  on this 15 GiB host: 2,192,022,890 B, 55,566,137 strategies, SHA-256
  `dfb42fd9f3d2a43fa162d68addcf40eddb6c3c5ef98e342550a4a550b27be411`,
  trained with 30M iterations (6-max, 50/100, 10,000 chips, 12 buckets,
  `pluribus` menu, train seed 0). The training script defaults to 200M
  iterations (~4 GB) for hosts with enough memory; see `UPSTREAM.md` and
  `VERIFICATION.md` for the 15 GiB host memory note.
- **Mode:** `run.sh` defaults to blueprint-only (`--no-search`) and deterministic
  argmax for fast, reproducible matches. `NOREGRETS_SERVE_SEARCH=1` enables
  upstream bounded online resolving (`--search-ms`, default 2,000 ms, optional
  `--safe-resolve`, `--adaptive-search`, `--qre-lambda`, `--value-net`).
  `NOREGRETS_ADAPTER_SAMPLE=1` samples the mixed strategy instead of argmax.
- **State:** one process per BFF seat survives all hands. Blueprint is loaded
  once at startup (observed first response ~19 s and VmHWM ~5.8 GiB with the
  30M blueprint; warm decisions p50 ~0.8-2 ms, p95 ~15 ms).
- **Safety:** only own hole cards are read; opponent `hole_cards` are never
  read, validated, or retained (even malformed values); `legal_actions` is
  authoritative; stdout is protocol-only; malformed input or missing config fails
  nonzero with a sanitized stderr diagnostic and no invented response; debug logs
  never contain cards or secrets; no network access.

## Architecture

```text
Admin BFF / Matcher --Protocol v1 JSON Lines--> bots/noregrets/run.sh
                                                  exec dist/pluribus serve ...
```

`dist/pluribus` is built from the pinned upstream checkout with
[`patches/serve-mode.patch`](patches/serve-mode.patch), which adds
`src/serve.rs` and a `Serve` CLI arm. Serve mode validates the Protocol v1
envelope/fields, densifies dealt-in seats, places only the acting player's own
cards and the public board into a reconstructed `Hand`/`Table`, replays the
ordered public history through `Table::apply_concrete` while updating
`RangeTracker` (with belief widening), verifies the reconstructed state against
the observation (`street`, board, pot, stacks, contributions, folded/all-in,
legal bounds), then asks `Policy::blueprint_dist` or `Policy::search_dist` for a
distribution and maps the selected abstract action to a Protocol action.

## Requirements

- Rust/Cargo (built and verified with 1.101.0), `git`, and `curl`/network only
  for the one-time pinned upstream fetch.
- Disk for the local blueprint/table (~2.3 GB for the 30M preset; ~4.3 GB for
  the 200M script default). RAM for serving: ~5.8 GiB peak measured with the 30M
  blueprint; 200M loading needs more RAM and is not recommended on a 15 GiB host.
- Node.js 22+ only for the optional Admin BFF WebSocket smoke script.

## Build, fetch, train, test, and run

Run from the repository root:

```sh
# 1. Pin upstream source (default ~/poker-external/noregrets) and apply serve patch.
bots/noregrets/scripts/fetch-upstream.sh

# 2. Build the release binary into bots/noregrets/dist/.
bots/noregrets/scripts/build.sh

# 3. Train a local blueprint + bucket table outside version control.
#    Default 200M iterations; use 30M on a 15 GiB host:
NOREGRETS_TRAIN_ITERS=30000000 bots/noregrets/scripts/train-blueprint.sh

# 4. Conformance, privacy, lifecycle, and search-mode tests.
bots/noregrets/scripts/test.sh
```

`fetch-upstream.sh` checks out pinned commit
`757f7692738069522195d2b486eec60a8b010c0c`, verifies the upstream `LICENSE`
SHA-256, resets/cleans only the upstream checkout's `src/`, and applies
`patches/serve-mode.patch`. `build.sh` copies `pluribus` and
`NOREGRETS-LICENSE.txt` into the gitignored `dist/`. `train-blueprint.sh`
reuses existing bucket table/blueprint unless `--force` is passed and writes
`.sha256` and `.meta.txt` sidecars.

Run directly (stdin/stdout are Protocol v1 JSON Lines; diagnostics on stderr):

```sh
bots/noregrets/run.sh
# optional search mode with a 500 ms budget:
NOREGRETS_SERVE_SEARCH=1 NOREGRETS_SEARCH_MS=500 bots/noregrets/run.sh
```

Blueprint resolution order in `run.sh`: `NOREGRETS_BLUEPRINT`, then
`$NOREGRETS_ASSETS_DIR/blueprint_200m.bin`, then
`$NOREGRETS_ASSETS_DIR/blueprint_30m.bin`.

Register with Admin BFF (6-max preset; one NoRegrets seat and five
calling-station seats):

```sh
export ADMIN_BOT_REGISTRY='[
  {"id":"noregrets-a","name":"NoRegrets A","player_id":301,"program":"/abs/path/poker-bot-site/bots/noregrets/run.sh","args":[]},
  {"id":"calling-station-a","name":"Calling Station 1","player_id":101,"program":"/abs/path/poker-bot-site/target/debug/calling-station","args":[]},
  {"id":"calling-station-b","name":"Calling Station 2","player_id":102,"program":"/abs/path/poker-bot-site/target/debug/calling-station","args":[]}
]'
```

Create games with `initial_stack: "10000"`, `small_blind: "50"`,
`big_blind: "100"` and at most 6 seats. Because the blueprint loads at process
start, raise BFF startup timeouts (`ADMIN_BOT_STARTUP_TIMEOUT_MS`, e.g. 600000
on this host); `scripts/smoke-bff.sh` does this automatically. The 30M blueprint
answers warm decisions in milliseconds, so the default decision timeout is fine.

## Configuration and runtime assumptions

| Variable | Default | Meaning |
| --- | --- | --- |
| `NOREGRETS_BIN` | `bots/noregrets/dist/pluribus` | Built patched upstream binary launched by `run.sh`. |
| `NOREGRETS_ASSETS_DIR` | `~/poker-external/noregrets-assets` | Local bucket table/blueprint directory (outside git). |
| `NOREGRETS_BLUEPRINT` | first existing of `blueprint_200m.bin`, `blueprint_30m.bin` in assets dir | Trained blueprint path. |
| `NOREGRETS_UPSTREAM_DIR` | `~/poker-external/noregrets` | Pinned upstream checkout used by fetch/build scripts. |
| `NOREGRETS_TRAIN_ITERS` | `200000000` | Iterations for `train-blueprint.sh` (use `30000000` on 15 GiB hosts). |
| `NOREGRETS_PLAYERS` / `NOREGRETS_STACK` / `NOREGRETS_BUCKETS` / `NOREGRETS_MENU` / `NOREGRETS_TRAIN_SEED` | `6` / `10000` / `12` / `pluribus` / `0` | Blueprint training preset (blinds are upstream defaults 50/100). |
| `NOREGRETS_THREADS` | all cores | Optional `--threads` for bucket-table/train. |
| `NOREGRETS_SEED` | `42` | Base RNG seed passed to `serve`; per-decision seed is derived from hand/history metadata. |
| `NOREGRETS_SERVE_SEARCH` | `0` | `1` enables online subgame resolving (omits `--no-search`). |
| `NOREGRETS_SEARCH_MS` | `2000` | Search budget per searched postflop decision. |
| `NOREGRETS_SAFE_RESOLVE` / `NOREGRETS_ADAPTIVE_SEARCH` | `0` | `1` enables upstream gadget-safe resolves / adaptive search. |
| `NOREGRETS_QRE_LAMBDA` | unset | Optional upstream QRE exploitation lambda. |
| `NOREGRETS_VALUE_NET` | unset | Optional upstream ReBeL flop value net path. |
| `NOREGRETS_ADAPTER_SAMPLE` | `0` | `1` samples the mixed strategy instead of deterministic argmax. |
| `NOREGRETS_ADAPTER_DEBUG` | unset | `1` logs sanitized per-decision metadata/timing to stderr (never cards/tokens/stdout). |

Direct serve flags mirror `play`: `--blueprint`, `--no-search`, `--search-ms`,
`--safe-resolve`, `--adaptive-search`, `--qre-lambda`, `--value-net`,
`--sample`, `--seed`. Note `serve` itself defaults to search enabled (like
upstream `play`); `run.sh` passes `--no-search` unless `NOREGRETS_SERVE_SEARCH=1`.

## Protocol behavior and mapping

- **Context:** `hand` is required; legacy requests without it fail explicitly.
  `previous_hands` (and any other unknown additive fields) are ignored; the
  blueprint has no cross-hand opponent model.
- **Seats:** players with `starting_stacks.stack > 0` are sorted by Protocol
  `seat` and densified to `0..n-1` (2..6 required). Busted zero-stack seats must
  be folded/all-in with zero contributions and are kept out of upstream's dense
  table. Button and every history actor map through the same table.
- **Cards/history:** only the acting player's own hole cards and public board
  are parsed; unseen deck slots are filled deterministically from unused cards.
  Blind posts must match upstream blind order/amounts. Subsequent actions replay
  exactly: `fold`, `check`, `call` (including short all-in calls whose `total`
  is the actual stacked total), `bet`, `raise_to`, and `all_in` (raising or
  calling all-in) are validated against the reconstructed engine's street totals
  and raise bounds. Off-menu and short-stack wagers are mapped to the nearest
  abstract action for the shadow hand/range tracker; live search roots at the
  real table state so off-tree bets are solved at their real size.
- **Observation parity:** the reconstructed hand must match the request's
  street, board, pot, actor, every player's stack/contributions/folded/all-in,
  `to_call`, `can_check`, and `max_raise_to`; mismatches fail instead of guessing.
- **Decision mapping:** deterministic argmax (ties choose earliest menu action)
  unless `--sample`. `fold` -> `fold`; `CheckCall` -> `check` when legal else
  `call`; `AllIn` -> `all_in`; a `Bet` target is computed from the reconstructed
  hand, clamped to authoritative `[min_raise_to, max_raise_to]`, emitted as
  `all_in` at/above max, otherwise `bet` when the current bet is zero or
  `raise_to` with the street-total string. If upstream selects an action
  unavailable in `legal_actions` (e.g. off-preset menu/short-raise edge), the
  adapter falls back deterministically to legal check -> call -> fold and logs
  under `NOREGRETS_ADAPTER_DEBUG`, or fails if no legal action exists.
- **Errors:** malformed JSON/envelope/context/history/legal bounds, missing own
  cards, wrong actor, privacy-violating card duplicates, or inconsistent
  observation state exit nonzero with a sanitized stderr line and no response.
  Empty stdin exits `0`; blank lines are ignored.

## Privacy, process lifecycle, and resource limits

- Only own hole cards and public observation/history are used. Tests populate
  opponent `hole_cards` with invalid sentinel values and assert they never
  appear in output/debug logs and do not affect decisions.
- Stdout is protocol JSON only. Debug metadata (request/hand IDs, street, action
  kind/total, elapsed ms) goes to stderr only when enabled; no card codes,
  opponent cards, or secrets are logged.
- One process lives for one BFF seat/game and survives hands; EOF exits `0`.
  Missing binary/blueprint exits nonzero before reading stdin. No network
  connection or poker-room access exists.
- **Memory/startup:** the 30M blueprint loaded into ~4.88 GiB RSS (~5.81 GiB
  VmHWM) in ~19 s on this 16-core/15 GiB host; warm blueprint decisions were
  p50 0.03 ms on repeated simple states and p50 0.8-2 ms / p95 ~15 ms across
  100-hand evaluations (first postflop bucket computations dominate p95).
  Enabling search uses online rayon workers (all cores by default) and the
  `--search-ms` budget per decision; bound `RAYON_NUM_THREADS`/search budget and
  raise BFF decision deadlines accordingly, and expect higher CPU/memory.
- **Model limits:** public upstream release is research-grade and roughly a
  year behind a private commercial repo; it publishes no blueprints. Upstream's
  own measurements show a large multiway exploitability lower bound
  (+929 ±319 mbb/hand at 200M) and weak heads-up play vs Slumbot; the coarse
  `pluribus` menu and off-preset/limped pots can produce extreme legal choices.
  Treat this bot as a research baseline, not a strong default; evaluate before
  promoting.
- **Training memory:** 30M iterations produced 67.5M infosets and peaked around
  ~12 GiB RSS (plus heavy swap during blueprint materialization) on this 15 GiB
  host. The 200M default needs substantially more RAM; train it on a larger
  host, or keep 30M. Blueprints/bucket tables are never committed.

## Evaluation summary (30M blueprint, this host)

`evaluate_bots` 6-max, 50/100 blinds, 10,000 chips, seed 42, 100 hero-dealt
hands, blueprint-only deterministic argmax:

| Opponent(s) | Hero decisions | Legal rate | First response | Warm latency mean / p50 / p95 / max | VPIP / PFR | EV (bb/hand ± 95% CI) |
| --- | --- | --- | --- | --- | --- | --- |
| 5x calling-station | 376 | 100% | ~18.99 s (blueprint load) | 6.26 / 2.03 / 15.80 / 17.16 ms | 48.0% / 14.0% | +1.819 ±7.814 |
| 5x aggressive-70 | 249 | 100% | ~19.01 s (blueprint load) | 3.88 / 0.84 / 15.76 / 17.02 ms | 40.0% / 17.0% (3-bet 17.1%) | -6.963 ±7.313 |

Small scripted-baseline samples with wide confidence intervals, not a strength
claim. The 10-hand BFF smoke match completed 10/10 hands; NoRegrets busted
early against five calling stations (`final 0`), consistent with the
research-grade multiway quality and off-preset behavior documented upstream.

## Attribution

NoRegrets is Copyright (c) 2026 Conor Armstrong and licensed under the MIT
License; the license text is copied into `dist/NOREGRETS-LICENSE.txt` and
[`UPSTREAM.md`](UPSTREAM.md). The fork patch under `bots/noregrets/patches/` is
project MIT-licensed code modifying upstream sources; upstream source and
trained artifacts stay outside version control.
