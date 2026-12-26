# G5 6-max NLHE bot adapter

Thin Protocol v1 process adapter around the MIT-licensed
[`Nemandza82/g5-poker-bot`](https://github.com/Nemandza82/g5-poker-bot) decision
library. G5 is the 2018 ACPC six-player No-Limit Hold'em winner and uses Bayesian
online opponent modeling plus expectiminimax search over modeled ranges. The adapter
reuses upstream `G5.Logic` and the native `DecisionMaking` library unchanged; all
protocol, state-sync, card/action mapping, privacy, and validation logic lives under
`bots/g5/adapter/`.

Upstream provenance, pinned commit `cc51e81ceaf3e61887e84cabdc94f9be9b5792d8`, data
checksums, and the MIT license text are recorded in [`UPSTREAM.md`](UPSTREAM.md).
Upstream source and data are fetched into a gitignored directory and are not committed.

## Status in one screen

- **Protocol:** Protocol v1 JSON Lines (`decision_request` -> `decision`). Requires the
  POK-31 public `hand` context (button, blinds, starting stacks, full ordered public
  actions); tolerates missing or empty `previous_hands` and uses bounded completed-hand
  summaries for cross-hand opponent modeling.
- **Recommended preset:** 6-max, big blind `100`, small blind `50`, 20,000 chips
  (200 BB), no rake. `ADMIN_BOT_PREVIOUS_HANDS=10` is recommended for cross-hand
  modeling. Heads-up 50/100, 20,000 chips is also supported (uses the bundled HU stats
  and `TableType.HeadsUp`).
- **State:** one persistent `BotGameState`, `OpponentModeling`,
  `DecisionMakingContext`, and `ModelingEstimator` per adapter process, matching one
  BFF game seat process.
- **Safety:** `legal_actions` is authoritative; only own hole cards are parsed;
  opponent `hole_cards` are ignored even if present; stdout is protocol-only; malformed
  or unsupported input exits nonzero with a stderr diagnostic and no fallback response.
- **Measured (6-max preset):** startup/first decision about 1.8 s wall (~7-14 CPU-s,
  peak RSS ~584 MiB); warm 6-max decisions in 100-hand evaluations had p50
  40-149 ms and p95 305-522 ms; 100% legal-action conformance in all runs.

## Requirements

- .NET 10 SDK (built and verified with SDK `10.0.405`; host also has .NET 10 runtime).
  On a host with only the runtime, install a user-local SDK, for example:

  ```sh
  curl -sSL https://dot.net/v1/dotnet-install.sh -o /tmp/dotnet-install.sh
  bash /tmp/dotnet-install.sh --channel 10.0 --install-dir "$HOME/.dotnet" --no-path
  ```

  `bots/g5/scripts/build.sh` prefers `$HOME/.dotnet/dotnet` when it exists.
- `build-essential` (`g++`, `make`) and `libtbb-dev` / `libtbb.so.12`.
- `git`, `curl`/network only for the one-time upstream fetch (no network access at
  match time; the adapter never contacts poker rooms or any remote service).
- Optional for the BFF smoke script: Node.js 22+ (uses the built-in `WebSocket`).

## Build, test, and run

```sh
# From the repository root:
bots/g5/scripts/fetch-upstream.sh   # clones/verifies commit cc51e81 + data SHA-256s
bots/g5/scripts/build.sh            # native lib + self-contained adapter -> bots/g5/dist/
bots/g5/scripts/test.sh             # builds dist and runs all conformance tests
bots/g5/scripts/test.sh --unit      # in-process tests only (no native/data needed)
```

`build.sh` produces `bots/g5/dist/` (~162 MB including data: self-contained
`G5.ProtocolAdapter`, `DecisionMaking.dll` = upstream `libdec_making.so`,
`PreFlopEquities.txt`, `full_stats_list_6max.bin`, `full_stats_list_hu.bin`, license).
`dist/` and `.upstream/` are gitignored. To reuse an existing checkout instead of
cloning under `.upstream/`:

```sh
G5_UPSTREAM_DIR="$HOME/poker-external/g5-poker-bot" bots/g5/scripts/build.sh
```

Run the adapter directly (stdin/stdout are Protocol v1 JSON Lines):

```sh
bots/g5/run.sh
# or:
bots/g5/dist/G5.ProtocolAdapter
```

Register it with Admin BFF (6-max preset; one G5 seat and five calling-station seats):

```sh
export ADMIN_BOT_PREVIOUS_HANDS=10
export ADMIN_BOT_REGISTRY='[
  {"id":"g5-a","name":"G5 A","player_id":301,"program":"/abs/path/poker-bot-site/bots/g5/run.sh","args":[]},
  {"id":"calling-station-a","name":"Calling Station A","player_id":101,"program":"/abs/path/poker-bot-site/target/debug/calling-station","args":[]},
  {"id":"calling-station-b","name":"Calling Station B","player_id":102,"program":"/abs/path/poker-bot-site/target/debug/calling-station","args":[]}
]'
```

Create games with `initial_stack: "20000"`, `small_blind: "50"`, `big_blind: "100"`
and at most 6 seats (2 seats use the heads-up path). `bots/g5/scripts/smoke-bff.sh`
runs this exact 6-seat smoke match through a temporary Admin BFF + SQLite database;
`SMOKE_HANDS=10` controls the number of hands.

## Configuration and runtime assumptions

| Variable | Default | Meaning |
| --- | --- | --- |
| `G5_DATA_DIR` | directory containing `G5.ProtocolAdapter` | Directory searched for `full_stats_list_6max.bin` and `full_stats_list_hu.bin`. `PreFlopEquities.txt` and `DecisionMaking.dll` must also sit beside the assembly because upstream loads them from the assembly folder. |
| `G5_STATS_6MAX` | `$G5_DATA_DIR/full_stats_list_6max.bin` | Override 6-max prior-stats path. |
| `G5_STATS_HU` | `$G5_DATA_DIR/full_stats_list_hu.bin` | Override heads-up prior-stats path. |
| `G5_RECENT_HANDS` | `1000` | `OpponentModeling.Options.recentHandsCount` (matches upstream `AcpcGame`; valid `1..100000`). |
| `G5_ADAPTER_DEBUG` | unset | `1`/`true` writes sanitized per-decision metadata/timing to stderr (never hole cards, never stdout). |

Fixed adapter choices (documented because they differ from some upstream hosts):

- `PokerClient.G5` is used consistently for `Hand.Client`, `OpponentModeling.addHand`,
  and `ModelingEstimator` so cross-hand updates attach to the adapter's own players
  without colliding with bundled username priors.
- Rake is disabled (`rakeEnabled: false`), matching the local runner's rake-free games.
- Preflop charts are not loaded (`loadPreFlopCharts: false`). Upstream's
  `calculateHeroAction` has the chart branch disconnected (`pfcActionDistribution =
  null`), so this only saves startup time/memory; `PreFlopCharts/` is not copied.
- `randomlySampleActions` is `false`, so decisions are deterministic for a given
  observation/history (upstream's optional EV mixing is off).
- Upstream `Console.WriteLine` output is redirected to `TextWriter.Null`; only the
  adapter writes JSON responses on the original stdout stream.

## Protocol behavior and mapping

`bots/g5/adapter/Protocol.cs` strictly validates the Protocol v1 envelope and POK-31
`hand` context: decimal-string IDs/amounts (no floats), card codes, street/board length
consistency, unique seats/players/cards, own `hole_cards`, and paired raise bounds. All
chip amounts must fit upstream's signed 32-bit `int` representation; larger values fail
explicitly. Opponent `hole_cards` are deliberately never read, validated, or retained.

State sync (`G5Session.cs`):

- On a new hand the adapter sets each G5 player's stack to `starting_stacks`, sets the
  button from `button_player_id`, calls `startNewHand` (seating out zero-stack players),
  `dealHoleCards` with own cards only, then replays the public action history:
  - `post_small_blind` / `post_big_blind` are validated against G5's internally posted
    blinds and skipped;
  - `call`/`check`/`fold` map to G5 incremental actions; all-in calls and short stacks
    are handled by G5's own `playerActs` logic;
  - `bet`/`raise_to` totals are converted to incremental `byAmount = total -
    current_street_contribution`; `all_in` uses the remaining stack;
  - street changes call `goToNextStreet` with the board chunk from the observation and
    clear tracked street contributions; G5's `flopShown` hook runs as upstream.
- On later requests in the same hand only appended actions are replayed; history
  rollback/tampering, roster/metadata changes, and any mismatch between replayed G5
  state and the observation (street, board, pot, stacks, contributions, folded/all-in
  flags, actor) fail explicitly.
- Completed hands in `previous_hands` are converted from public summaries into G5
  `Hand` objects (starting/final stacks, board, ordered actions with `"to"` totals
  converted to increments, all-in/check/call/fold/bet/raise inference from public data,
  balance changes from final stacks; no hole cards) and passed once to
  `OpponentModeling.addHand`. Duplicate summaries are ignored. When the previous current
  hand appears in `previous_hands`, its remaining public actions are caught up and
  `finishHand` is driven with payouts derived from final stacks/contributions as a
  lifecycle/sanity check.
- Legacy requests without `hand` are rejected explicitly (this adapter requires the
  POK-31 context extension); absent or empty `previous_hands` is accepted.

Decision mapping (`ActionMapper.cs`):

- Uses upstream `calculateHeroAction()`; G5's `byAmount` is an increment, so a raise
  target is `hero_street_contribution + byAmount`.
- `currentBet` is the maximum street contribution in the observation: target with
  `currentBet == 0` emits `bet`; otherwise `raise_to`.
- Target is clamped to `[min_raise_to, max_raise_to]`; target at or above
  `max_raise_to` becomes `all_in` (matching the upstream Chipzen reference mapping).
- If raising is unavailable when G5 asks to raise, the adapter takes a legal fallback
  (`call`, then `check`, then `fold`) and logs the fallback under
  `G5_ADAPTER_DEBUG`; if no legal fallback exists it fails explicitly. Fold/check/call
  shapes are also checked against `legal_actions` flags.
- `all_in` is emitted when G5's shove/call-all-in rule fires and the hero has chips.
- Every response is re-checked by the test suite against `legal_actions`; malformed
  input or any unrecoverable state mismatch writes only stderr and exits nonzero (no
  invented response).

## Privacy and process lifecycle

- Only the acting player's own `observation.players[].hole_cards` are read. Opponent
  `hole_cards` are ignored even if present with arbitrary content; tests cover valid and
  malformed opponent values and assert no card codes appear in debug logs.
- No files, databases, processes, or network services are accessed beyond the pinned
  local G5 data/native files. No live poker-room access exists in the adapter.
- Protocol stdin EOF exits `0`; malformed input/state desync exits `1`; missing/invalid
  startup files or configuration exits `2` or nonzero before any response. The BFF
  reaps the process on game end or deadline.
- Startup validation rejects missing `DecisionMaking.dll`/`PreFlopEquities.txt`; the
  chosen stats file is validated before loading. Stats/model loading and native
  `DecisionMakingContext` creation run in parallel on the first request.

## Tests

`bots/g5/scripts/test.sh` builds `dist/` and runs a dependency-free C# test runner
(`bots/g5/tests/`, no NuGet packages) covering:

- **Action mapper:** all six response shapes (`fold`, `check`, `call`, `bet`,
  `raise_to`, `all_in`), clamping to min/max bounds, max/all-in threshold, off-menu
  bets/raises, raise-unavailable fallbacks, invalid inputs.
- **Protocol conformance fixtures** (`bots/g5/tests/fixtures/g5-conformance.json`):
  23 valid cases across preflop/flop/turn/river, every legal action shape, short stacks
  and all-in calls/shoves, raise-bound clamping, off-menu bet replay, 3/4/6-way tables,
  `previous_hands` absent/empty/10 entries, plus 16 malformed raw requests.
- **Privacy:** opponent `hole_cards` present as valid cards or an invalid type are
  ignored; debug logs contain no own/opponent card codes.
- **Cross-hand state:** 10 previous-hand summaries mapped/deduped into G5 `Hand`s;
  two-hand sequence exercises `finishHand`, `addHand`, per-hand stack/button reset, and
  duplicate-summary suppression; rollback of applied history fails.
- **Real G5 subprocess:** Protocol v1 requests over stdin/stdout against the built
  adapter with real native library and bundled data: valid POK-31/context fixture
  requests, selected adapter fixtures (including 6-max and short-stack), a two-hand
  previous-hands sequence, clean stdout/stderr, matching `request_id`, one legal
  response per request, and every malformed request exiting nonzero with stderr only.

Verified runs:

```text
$ bots/g5/scripts/test.sh
PASS action mapper shapes and bounds
PASS in-process conformance fixtures, privacy, previous hands, sequences
PASS real G5 subprocess protocol conformance
3/3 test groups passed

# upstream G5 checks (pinned checkout):
$ "$HOME/.dotnet/dotnet" test src/G5.Tests/G5.Tests.csproj --filter "Category!=Native"
Passed! - Failed: 0, Passed: 86, Skipped: 0, Total: 86
$ "$HOME/.dotnet/dotnet" test src/G5.Tests/G5.Tests.csproj --filter "Category=Native"
Total tests: 3, Passed: 3

# Admin BFF smoke match through ADMIN_BOT_REGISTRY (6 seats, previous hands enabled):
$ SMOKE_HANDS=10 bots/g5/scripts/smoke-bff.sh
game status: completed completed_hands: 10 requested_hands: 10 failure: null stop_reason: requested_hands_complete
participants: G5 A(seat 0, final 19500); Calling Station 1(seat 1, final 21300); Calling Station 2(seat 2, final 20000); Calling Station 3(seat 3, final 19000); Calling Station 4(seat 4, final 20200); Calling Station 5(seat 5, final 20000)
hands recorded: 10
```

## Evaluation results

Tool: `matcher/examples/evaluate_bots.rs` (extended for this task to emit
`previous_hands` with `--previous-hands N`, numeric `game_id` conformance, and hero-bot
decision latency/legal-action metrics). All runs used the 6-max preset
(`--table-size 6 --stack 20000 --small-blind 50 --big-blind 100 --hero-seat 1 --seed 42
--hands 100 --game-hands 100 --hero bots/g5/run.sh`), no rake, one seeded 100-hand game
per run. All G5 decisions were legal (`100.0%` validated by Matcher).

| Opponent(s) | `previous_hands` | Hero decisions | Legal rate | First response | Warm latency mean / p50 / p95 / max | VPIP / PFR | EV (bb/hand ± 95% CI) | Sample |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 5x calling-station | 10 | 307 | 100% (307/307) | 1740 ms (startup) | 93.4 / 46.4 / 311.3 / 429.4 ms | 57.0% / 20.0% | +1.175 ±1.509 | 100 hands |
| 5x calling-station | 0 (off) | 247 | 100% (247/247) | 1788 ms (startup) | 100.3 / 39.6 / 305.2 / 411.4 ms | 36.0% / 9.0% | +0.735 ±1.244 | 100 hands |
| 5x aggressive-70 | 10 | 189 | 100% (189/189) | 1629 ms (startup) | 134.4 / 114.8 / 391.2 / 921.3 ms | 55.0% / 25.0% (3-bet 14/71) | +1.732 ±3.720 | 100 hands |

Cross-hand opponent modeling (`previous_hands=10` vs omitting it) changed G5's VPIP/PFR
and outcomes noticeably against calling-station on the same seed; enable
`ADMIN_BOT_PREVIOUS_HANDS=10` for evaluations and normal play. "Other baselines" in the
sense of external/toolkit bots were not added in this task; the two in-repo bots
`calling-station` and `aggressive-70` cover passive and loose-aggressive/off-menu
sizing opponents at the required preset. Latencies include the G5 calculation plus
adapter replay/validation over the JSON-lines pipe; the first response per game
includes process startup and stats/native loading.

### Single-request resource measurement (6-max stats, Linux x86_64, 16 logical CPUs)

- Startup + first decision: ~1.7-2.0 s wall, ~7-14 CPU-seconds (parallel stats/base-model
  and native context loading), peak RSS ~584 MiB, ~162 MB on disk in `dist/`.
- Additional warm identical 6-max preflop decisions in the same process averaged ~166 ms
  wall in a repeated-request measurement; 100-hand evaluation p95 was ~305-522 ms.
- Six-max `newHand` model estimation runs once per hand; decisions use TBB/native search
  for smaller fields (especially heads-up postflop) and can be slower than the 6-max
  multiway numbers above.

Recommended BFF limits on the current 15 GiB host: defaults
`ADMIN_BOT_STARTUP_TIMEOUT_MS=15000` and `ADMIN_BOT_DECISION_TIMEOUT_MS=10000` are
comfortable for the 6-max preset; allow one G5 process per seat and expect ~0.6 GiB RSS
and CPU contention when several G5 seats run concurrently. If a match times out, the
BFF kills the process with a sanitized failure; there is no in-adapter timeout knob.

## Known limits and failure modes

- **Table type/stakes:** upstream `TableType` has only `HeadsUp` and `SixMax`; the
  adapter uses `HeadsUp` for 2 players and `SixMax` for 3-6 players (3-5 seats are
  supported by `BotGameState` but untested upstream). 6-max priors are used for 3-6
  players. Default preset is 6-max 50/100 with 20,000 chips; other stack depths work
  through `BotGameState` but are untested upstream.
- **Blinds:** G5's `BotGameState.startNewHand` hardcodes small blind = big blind / 2.
  The adapter rejects any hand where `big_blind != 2 * small_blind` rather than silently
  misposting blinds. Antes are not supported by Protocol v1/G5.
- **History dependency:** legacy requests without `hand` fail explicitly. Without
  `previous_hands` (the BFF default is `0`), cross-hand opponent-model updates are not
  possible; the bot still plays using priors and current-hand range updates. Bounded
  context is capped at 10 hands by the protocol/BFF.
- **Amounts:** G5 uses signed 32-bit chip integers; amounts above `2_147_483_647` fail
  explicitly.
- **Mapping quirks:** G5 models a postflop raise facing a bet, but an unopened or
  option spot (zero to call) is a bet internally; the adapter accepts that and maps
  protocol `raise_to`/`bet` by current bet. When G5's raise target is at/above the
  authoritative `max_raise_to`, the response is `all_in` (Chipzen convention).
- **Performance:** startup is CPU-heavy (parallel TBB/Task loading), and heads-up
  turn/river searches can take longer than multiway 6-max decisions; keep the default
  deadline or benchmark if running multiple G5 seats or heads-up deep-stack games.
- **No rake/preflop charts/randomization:** see fixed choices above; these match the
  local rake-free runner and upstream's active decision path.

## Attribution

G5 is Copyright (c) 2021 Nemandza82 and licensed under the MIT License; full license and
checksums are in [`UPSTREAM.md`](UPSTREAM.md). The adapter is MIT-licensed project code
under this repository and does not modify upstream sources.
