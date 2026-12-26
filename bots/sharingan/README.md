# Poker Sharingan bridge (light `B-local-2e10` blueprint)

Thin Protocol v1 process bridge around the Apache-2.0
[`markokraemer/poker-sharingan`](https://github.com/markokraemer/poker-sharingan)
`sharingan-serve` local HTTP inference API. The upstream server runs as a separate
loopback process and exposes stateless `POST /v1/act`; the bridge maps one Protocol
v1 JSON Lines `decision_request` into a full public-hand `/v1/act` request and maps
the returned action back into our legal action semantics.

Upstream commit, license/NOTICE, model artifact sizes, and checksums are recorded in
[`UPSTREAM.md`](UPSTREAM.md). Upstream source, weights, and the bucket tables live
outside the repository (default `~/poker-external/...`) and are not committed.

## Status in one screen

- **Protocol:** Protocol v1 JSON Lines (`decision_request` -> `decision`). Requires
  the POK-31 `hand` public context (button, blinds, starting stacks, full ordered
  public actions). `previous_hands` is accepted/ignored: the blueprint is stateless
  per hand and has no cross-hand opponent model.
- **Recommended preset:** 6-max, small blind `50`, big blind `100`, 10,000 chips
  (100 BB), no ante/rake. 2-6 dealt-in players are supported by upstream (3-5 are
  embedded in the 6-max tree; heads-up is natively handled but out of distribution).
  Other legal blinds/stacks are forwarded, but upstream scales to 100 BB and caps
  single-hand commitment at 150 BB (`--max-stack-bb`).
- **Model:** light blueprint `B-local-2e10` (`local` action menu), about 28.3 GB
  reassembled plus 264 MB `buckets-200`. Only this checkpoint is fetched; the
  larger SHARINGAN-1/2 and A/C checkpoints are not downloaded.
- **Mode:** blueprint-only (`--no-search`) by default in `run-server.sh`, ~1 ms
  warm answers. `SHARINGAN_SERVER_SEARCH=1` enables upstream's bounded turn/river
  search (5 s budget, 16 threads, 2 concurrent searches, 2 s queue by default).
- **Determinism:** the bridge requests the upstream deterministic most-likely action
  (`sample: false`) by default, matching the deterministic behaviour of the other
  in-repo adapters. Set `SHARINGAN_BRIDGE_SAMPLE=1` for upstream's mixed-strategy
  sampling, optionally with `SHARINGAN_BRIDGE_SEED`.
- **State:** bridge is stateless per request and per BFF seat process; one shared
  loopback `sharingan-serve` can serve every seat in a match.
- **Safety:** only own hole cards are read; opponent `hole_cards` are never read,
  validated, or retained; `legal_actions` is authoritative; stdout is protocol-only;
  malformed input or server failure exits nonzero with a sanitized stderr
  diagnostic and no invented response. Tokens live in the environment, never args
  or logs.
- **Measured on this 16-core / 15 GiB host (blueprint-only):** server health ready
  in ~0.33 s (`load_ms` ~309 ms); first decision ~6-15 ms; warm p50 ~2 ms,
  p95 ~0.4-1.2 s from disk-backed page cache; server RSS ~0.76 GiB current /
  ~1.06 GiB peak after 1,676 decisions, with ~24.8 GB read from disk for the
  28.3 GB memory-mapped blueprint. 100% legal-action conformance in all runs.

## Architecture

```text
Admin BFF / Matcher  --Protocol v1 JSON Lines-->  sharingan-bridge (one per seat)
                                                    --HTTP POST /v1/act-->  sharingan-serve (shared, 127.0.0.1)
```

- `sharingan-bridge` (Rust, `bots/sharingan/bridge/`, no extra runtime dependencies)
  reads Protocol v1 requests on stdin, validates public context, maps seats/cards/
  actions, calls `SHARINGAN_API_URL`, and writes exactly one Protocol v1 response.
- `sharingan-serve` (pinned upstream Rust binary) loads the memory-mapped PLCP1
  blueprint and `buckets-200`, validates/replays each stateless request, and returns
  a legal action. The upstream server already falls back to the blueprint on search
  timeout/error; the bridge trusts only the returned action shape and re-checks it
  against our authoritative `legal_actions`.
- The bridge rejects non-loopback API URLs (`127.0.0.1`, `localhost`, `::1` only),
  so it cannot contact live poker rooms or remote services.

## Requirements

- Rust/Cargo (built and verified with 1.101.0) and `git`/`curl` for the one-time
  pinned source and asset fetch. Network is needed only for that fetch; matches use
  loopback HTTP only.
- Disk for the light blueprint (~28.3 GB blueprint + 264 MB buckets; download parts
  temporarily need another ~28.3 GB). RAM: works with 15 GiB and disk-backed paging,
  32 GiB+ makes lookups mostly page-cache resident.
- Node.js 22+ only for the optional Admin BFF WebSocket smoke script.

## Build, fetch, test, and run

Run from the repository root:

```sh
# 1. Pin upstream source and download/verify/reassemble the B-local-2e10 assets.
#    Default locations: ~/poker-external/poker-sharingan and
#    ~/poker-external/sharingan-assets. Override with SHARINGAN_UPSTREAM_DIR /
#    SHARINGAN_ASSETS_DIR if desired.
bots/sharingan/scripts/fetch-upstream.sh

# 2. Build sharingan-serve (release, panic=unwind) and the bridge into bots/sharingan/dist/.
bots/sharingan/scripts/build.sh

# 3. Mock-server tests + real sharingan-serve conformance tests (needs weights).
bots/sharingan/scripts/test.sh
# Mock tests only (no weights required):
bots/sharingan/scripts/test.sh --mock
```

`fetch-upstream.sh --source-only` fetches only the pinned upstream checkout;
`fetch-weights.sh` verifies existing files/partial downloads and only downloads the
`B-local-2e10` parts + `buckets-200.tar`, verifies part and full-file SHA-256
digests, reassembles the blueprint, extracts the bucket tables, and removes the
parts. `build.sh` copies binaries and upstream `LICENSE`, `NOTICE`, and
`MODEL_CARD.md` into `dist/` (all gitignored).

Start the shared inference server on loopback with a bearer token in the
environment (recommended), or `SHARINGAN_ALLOW_NO_AUTH=1` for an isolated local
trial:

```sh
export SHARINGAN_API_TOKEN="$(openssl rand -hex 24)"   # never pass as an argument
SHARINGAN_PORT=8080 bots/sharingan/run-server.sh
```

`run-server.sh` defaults to `127.0.0.1:${SHARINGAN_PORT:-8080}`, blueprint-only
(`--no-search`), `--sizing local`, and the fast light assets. It exports the token
to the server as `SHARINGAN_API_KEYS` in the child environment (not argv/logs).

Run the bridge directly (stdin/stdout are Protocol v1 JSON Lines):

```sh
export SHARINGAN_API_URL=http://127.0.0.1:8080
export SHARINGAN_API_TOKEN=...          # same token as the server
bots/sharingan/run.sh
```

Register it with Admin BFF (6-max preset; one Sharingan seat and five
calling-station seats). Start the BFF with the server URL/token in its environment
so spawned bridge processes inherit them:

```sh
export SHARINGAN_API_URL=http://127.0.0.1:8080
export SHARINGAN_API_TOKEN=...
export ADMIN_BOT_REGISTRY='[
  {"id":"sharingan-a","name":"Sharingan A","player_id":301,"program":"/abs/path/poker-bot-site/bots/sharingan/run.sh","args":[]},
  {"id":"calling-station-a","name":"Calling Station A","player_id":101,"program":"/abs/path/poker-bot-site/target/debug/calling-station","args":[]},
  {"id":"calling-station-b","name":"Calling Station B","player_id":102,"program":"/abs/path/poker-bot-site/target/debug/calling-station","args":[]}
]'
```

Create games with `initial_stack: "10000"`, `small_blind: "50"`,
`big_blind: "100"` and at most 6 seats. `bots/sharingan/scripts/smoke-bff.sh` starts
a fresh loopback server with a per-run token and runs a 6-seat smoke match through
a temporary Admin BFF + SQLite database (`SMOKE_HANDS=10` controls the number of
hands).

## Configuration and runtime assumptions

| Variable | Default | Meaning |
| --- | --- | --- |
| `SHARINGAN_API_URL` | `http://127.0.0.1:8080` | Loopback base URL of `sharingan-serve` (`http://` only; `127.0.0.1`, `localhost`, or `::1`). |
| `SHARINGAN_API_TOKEN` | unset | Bearer token sent to `/v1/act`; must match the server's `adapter=...` key. Unset is only for a `--no-auth` loopback server. |
| `SHARINGAN_BRIDGE_TIMEOUT_MS` | `9000` | Bridge connect/read/write timeout per HTTP request (1..3,600,000). Keep below the BFF decision deadline. |
| `SHARINGAN_BRIDGE_SAMPLE` | `false` | `true` uses upstream mixed-strategy sampling; `false` requests the deterministic most-likely action. |
| `SHARINGAN_BRIDGE_SEED` | unset | Optional unsigned request seed forwarded in `options.seed`. |
| `SHARINGAN_ADAPTER_DEBUG` | unset | `1`/`true` logs sanitized per-decision metadata/timing to stderr (never hole cards, tokens, or stdout). |
| `SHARINGAN_ASSETS_DIR` | `~/poker-external/sharingan-assets` | Where fetch/verify scripts store `weights/B-local-2e10.plcp` and `buckets-200/`. |
| `SHARINGAN_UPSTREAM_DIR` | `~/poker-external/poker-sharingan` | Pinned upstream checkout used for source build. |
| `SHARINGAN_BLUEPRINT` | `$SHARINGAN_ASSETS_DIR/weights/B-local-2e10.plcp` | Override blueprint path for `run-server.sh`/`test.sh`. |
| `SHARINGAN_BUCKETS` | `$SHARINGAN_ASSETS_DIR/buckets-200` | Override bucket-table directory. |
| `SHARINGAN_SIZING` | `local` | Upstream action menu; must match the blueprint (`local` for B-local). |
| `SHARINGAN_PORT` / `SHARINGAN_BIND` | `8080` / `127.0.0.1:$SHARINGAN_PORT` | Server loopback bind. |
| `SHARINGAN_SERVER_SEARCH` | `0` | `1` omits `--no-search`; upstream turn/river search defaults apply (bounded by `SHARINGAN_BUDGET_MS`, `SHARINGAN_SEARCH_THREADS`, etc.). |
| `SHARINGAN_ALLOW_NO_AUTH` | `0` | `1` permits `--no-auth` when `SHARINGAN_API_TOKEN` is unset (isolated loopback only). |
| `SHARINGAN_MAX_STACK_BB` etc. | upstream defaults | Passed through via upstream environment variables/flags (`--max-stack-bb 150`, `--budget-ms 5000`, `--search-threads 16`, `--search-concurrency 2`, `--queue-ms 2000`). |

Fixed bridge choices:

- `sample` defaults to `false` for reproducible evaluations and matches the
  deterministic behaviour of the in-repo bots; upstream's default is `true`.
- `include_probs` is `false` because Protocol v1 only accepts an action; the
  upstream response still includes `source`, `fallback_reason`, and `legal` for
  debugging/validation but they are not logged unless `SHARINGAN_ADAPTER_DEBUG=1`.
- The bridge ignores `previous_hands` (Sharingan is a blueprint/solver, not an
  opponent-modeling bot) and has no persistent per-hand state.

## Protocol behavior and mapping

`bots/sharingan/bridge/src/lib.rs` validates the Protocol v1 envelope, decimal-string
IDs/amounts (no floats), card codes, street/board length consistency, unique
players/seats/cards, own hole cards, paired raise bounds, and consistency between
`hand.starting_stacks` and `observation.players`. Legacy requests without `hand`
fail explicitly (the adapter requires POK-31 context).

- **Seats:** only dealt-in players (`starting_stacks.stack > 0`) are sent to
  Sharingan. They are sorted by Protocol `seat` and densified to `0..n-1` because
  upstream accepts seats `0..=9`; button, hero, and history players are mapped
  through the same table. The response action does not need a seat mapping.
- **Cards:** our `As`/`Td` codes are already Sharingan's 2-char format; only the
  acting player's own `hole_cards` are read from `observation.players`. Opponent
  `hole_cards` are deliberately never read, validated, or retained even if present.
- **Stacks/blinds/board:** `starting_stacks` are chips before blinds; full current
  board is forwarded; `hand_id`, small/big blinds, button seat, and hero seat are
  forwarded.
- **History:** `post_small_blind` -> `post_sb`, `post_big_blind` -> `post_bb`,
  `fold` -> `fold`, `check` -> `check`, `call` -> `call`, `bet` -> `bet`,
  `raise_to` -> `raise`, `all_in` -> `all_in`; street labels are included and
  totals are street "to" amounts (`to` omitted for fold/check, included for calls,
  bets, raises, all-ins and posts). Off-menu and short-stack histories are passed
  through for upstream replay/translation; Sharingan validates every history action
  and rejects inconsistent ones.
- **Response mapping:** `fold` -> `fold`; `check` -> `check` (or legal `call`
  fallback if needed); `call` -> `call` (including short all-in calls);
  `raise` -> `bet` when the current street bet is zero, otherwise `raise_to`, with
  the `to` target clamped to `[min_raise_to, max_raise_to]`; a target at or above
  `max_raise_to` becomes `all_in`. If upstream asks for an action unavailable in
  `legal_actions`, the bridge falls back deterministically to legal
  check -> call -> fold, logs under `SHARINGAN_ADAPTER_DEBUG`, or fails explicitly
  if no legal action exists. Every emitted action is checked against our
  authoritative `legal_actions` semantics.
- **Errors:** transport/HTTP-4xx/5xx/malformed JSON from the server, malformed
  Protocol input, or illegal server response exits nonzero with a stderr
  diagnostic and no stdout response line. There is no silent invention of an action.

## Privacy and process lifecycle

- Only own hole cards and public state/history are used. Tests assert opponent
  `hole_cards` (valid or malformed) never appear in the outbound request, stdout,
  or debug stderr, and tokens never appear in logs.
- `sharingan-serve` binds to `127.0.0.1` by default; bridge URL parsing rejects
  non-loopback hosts. No poker-room or remote network access exists in the bridge.
- One bridge process lives for one BFF seat/game; it survives all hands until
  stdin EOF (exit `0`) or a BFF deadline/cleanup kill. Missing/invalid configuration
  exits `2`; malformed requests or server failures exit `1`. The shared server
  process is started/stopped by the operator (or smoke script) and can serve multiple
  seats/matches.
- `scripts/smoke-bff.sh` starts the server with a fresh random bearer token in the
  environment, runs the BFF match, and reaps both processes with temporary DB/log
  cleanup on exit.

## Tests

`bots/sharingan/scripts/test.sh` builds the binaries and runs:

- **Bridge unit tests:** URL/loopback validation, every response shape
  (fold/check/call/bet/raise_to/all-in), raise-bound clamping, fallback order, and
  content-length/chunked HTTP decoding.
- **Mock-server conformance and subprocess tests**
  (`bots/sharingan/bridge/tests/conformance.rs` +
  `fixtures/sharingan-conformance.json`): 20 valid cases covering
  preflop/flop/turn/river, blinds/posts, fold/check/call/bet/raise_to/all_in
  histories, short stacks/all-in, off-menu bets, heads-up, 3-way, 4-way, 6-way,
  ignored `previous_hands`, and populated opponent `hole_cards`; checks outbound
  mapping, bearer auth, one matching response per request, clean stdout, and
  privacy/no-token logging. 19 malformed lines cover bad JSON/envelope/context,
  missing/duplicate cards, board/street mismatch, actor mismatch, bad bounds, and
  non-decimal/non-integer fields; each exits nonzero without contacting the server.
  Additional tests cover HTTP 422, unreachable server, read timeout, and sanitized
  failures.
- **Real-server conformance:** starts the built `sharingan-serve` with the pinned
  `B-local-2e10` blueprint (loopback + bearer token, blueprint-only) and sends all
  20 valid fixtures through the built bridge, checking exactly one legal Protocol
  response per request with matching `request_id` and empty stderr.

Verified runs on this host:

```text
$ bots/sharingan/scripts/test.sh
PASS bridge unit tests (4/4)
PASS mock/subprocess conformance tests (6/6)
PASS real sharingan-serve conformance (1/1, 20 fixtures, ~2.5 s)
```

## Evaluation results

Tool: `matcher/examples/evaluate_bots.rs` via `bots/sharingan/scripts/evaluate.sh`
(6-max, 50/100, 10,000 chips, seed 42, `--hands 100 --game-hands 100`, no rake,
blueprint-only `sharingan-serve`, bridge default `sample: false`). All decisions
were accepted by Matcher (`100%` legal-action rate). Because `sample: false` is
deterministic, two identical vs-calling-station runs produced identical VPIP/PFR/EV
and decision counts; latency varies with disk page cache.

| Opponent(s) | Hero decisions | Legal rate | First response | Warm latency mean / p50 / p95 / max | VPIP / PFR | EV (bb/hand ± 95% CI) | Sample |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 5x calling-station | 298 | 100% (298/298) | ~10.8-11.3 ms | 80.8-132.2 / 2.1-2.5 / 686-1233 / 1534-1747 ms | 15.0% / 12.0% | +2.180 ±8.076 | 100 hero-dealt hands (3 games) |
| 5x aggressive-70 | 160 | 100% (160/160) | ~6.0 ms | 78.7 / 2.1 / 409 / 1238 ms | 29.0% / 21.0% (3-bet 5/57, 8.8%) | -0.605 ±1.159 | 100 hero-dealt hands (1 game) |

The huge confidence interval vs calling stations comes from multiway all-in
variance: the `B-local` blueprint sometimes chooses extreme all-in translations
after off-menu/limped histories, and calling stations call them. For example, in
the 10-hand BFF smoke match the bot opened/committed all-in with `2d9s` after five
limpers (upstream reported 43% blueprint mass on the all-in raise with check at 0%),
was called by calling stations, and busted. This is upstream model behaviour
(known-exploitable research baseline), not a bridge mapping error; the bridge
preserves upstream's legal choice.

Admin BFF smoke match (`SMOKE_HANDS=10 bots/sharingan/scripts/smoke-bff.sh`, one
Sharingan seat + five calling-station seats, shared loopback server with bearer
token):

```text
game status: completed completed_hands: 10 requested_hands: 10 failure: null stop_reason: requested_hands_complete
participants: Sharingan A(seat 0, final 0); Calling Station 1(seat 1, final 59500); Calling Station 2(seat 2, final 0); Calling Station 3(seat 3, final 0); Calling Station 4(seat 4, final 0); Calling Station 5(seat 5, final 500)
hands recorded: 10
```

### Resource and disk measurements (this 16-core / 15 GiB host)

- **Startup/load:** `sharingan-serve` health ready ~328 ms after launch;
  upstream `load_ms` ~309 ms (blueprint mmapped, buckets loaded).
- **Model/disk:** `B-local-2e10.plcp` = 28,295,060,078 bytes (2,375,883,342
  infosets, `local` menu); extracted `buckets-200/` = 264 MB; `sharingan-serve`
  binary ~28 MB; bridge ~0.8 MB. Parts are removed after checksum-verified
  reassembly.
- **Memory/disk I/O:** after 1,676 requests, server `VmRSS` ~761 MiB, `VmHWM`
  ~1.06 GiB, `VmSize` ~28.9 GiB (mmap), swap 0; `/proc/<pid>/io` showed ~24.8 GB
  read over the session as the 28.3 GB mmap paged from disk. RSS alone is small;
  latency spikes when a lookup hits a cold page (p95 ~0.4-1.2 s vs p50 ~2 ms).
- **Server stats:** 1,676 requests, 0 fallbacks, 0 searches (blueprint-only),
  `panic_strategy: unwind`; warm single-request round-trips through the bridge were
  ~0.3-0.4 ms steady-state, ~10-15 ms first process/decision.

Recommended BFF limits for blueprint-only on this host: defaults
`ADMIN_BOT_STARTUP_TIMEOUT_MS=15000` and `ADMIN_BOT_DECISION_TIMEOUT_MS=10000` are
comfortable (smoke uses 30 s startup for safety); a 1.2-1.8 s page-fault outlier
fits. Run one shared server per host, keep it loopback-bound, and expect CPU
contention only if search is enabled (`SHARINGAN_SERVER_SEARCH=1`); if enabling
search, bound `SHARINGAN_BUDGET_MS` / `SHARINGAN_SEARCH_CONCURRENCY` /
`SHARINGAN_SEARCH_THREADS` and raise BFF decision deadlines above the server queue
plus budget.

## Known limits and failure modes

- **Hardware-dependent:** the 28.3 GB blueprint does not fit in 15 GiB RAM; lookups
  page from disk and latency is unpredictable (observed p95 up to ~1.2-1.8 s,
  read I/O ~24.8 GB over 1,676 decisions). A host with 32 GiB+ RAM makes it mostly
  page-cache resident. SHARINGAN-1/2 (125-170 GB) are not supported by the fetch
  script and are impractical here.
- **Known exploitable research baseline:** upstream's model card documents
  profitable attacks (including +2,307 ±75 mbb/game vs C@2e10 and +14,283 ±910 for
  an API chip-rounding attack with search off; search-augmented exploitability
  untested). `B-local-2e10` is the light `local`-menu blueprint; treat it as a
  research baseline, not a default recommendation.
- **Off-menu/limped pots:** `B-local` handles off-menu bets/histories via upstream
  action translation; observed extreme all-in choices vs limping calling stations
  (see evaluation section). Evaluate before promoting; do not change our rules to
  accommodate it.
- **Preset/format limits:** trained for 6-max 100 BB; 2-6 dealt players supported
  (3-5 embedded in 6-max tree; heads-up out of distribution and may fall back to
  check/call). No antes/straddles (Protocol v1 has none). Non-100-BB stacks are
  scaled by upstream; `--max-stack-bb 150` caps single-hand commitment and can
  rewrite raises. Very large chip amounts above signed 64-bit fail validation.
- **History consistency:** Sharingan rejects inconsistent/out-of-turn histories
  with HTTP 422; the bridge surfaces that as a nonzero failure (it does not invent
  an action). Legacy requests without `hand`/POK-31 context fail explicitly.
- **Process lifecycle:** BFF kills the bridge on deadline/game end; server process
  should run under operator supervision (no daemonization/systemd unit is provided).
  If the server is down or slow, the bridge fails nonzero after
  `SHARINGAN_BRIDGE_TIMEOUT_MS` and the BFF marks the game failed with a sanitized
  message. No token is ever written to args/logs; keep `SHARINGAN_API_TOKEN` only in
  the environment.

## Attribution

Poker Sharingan is Copyright 2026 Marko Kraemer and licensed under Apache-2.0,
including the published `B-local-2e10` weights; see [`UPSTREAM.md`](UPSTREAM.md)
and upstream `LICENSE` / `NOTICE` (copied to `dist/SHARINGAN-LICENSE.txt` and
`dist/SHARINGAN-NOTICE.txt`). The bridge under `bots/sharingan/bridge/` is project
MIT-licensed code and does not modify upstream sources.
