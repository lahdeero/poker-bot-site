# NoRegrets Adapter Plan (POK-35)

## Objective

Integrate `conorarmstrong/noregrets` (MIT Rust, Pluribus-style 2-6 player
No-Limit Hold'em) as an in-house Protocol v1 bot under `bots/noregrets/`.
Upstream source remains outside the repository at pinned commit
`757f7692738069522195d2b486eec60a8b010c0c`; a small reviewed patch adds a
`pluribus serve` subcommand that speaks Protocol v1 JSON Lines on
stdin/stdout. A local blueprint is trained and kept as a gitignored artifact
outside version control.

## Implementation

- **Upstream patch** (`bots/noregrets/patches/serve-mode.patch`): adds
  `src/serve.rs` and a `Serve` CLI arm. Strictly validates Protocol v1
  envelopes, decimal strings, cards, public `hand` context, and
  `legal_actions`; reconstructs `Hand`/`Table`/`RangeTracker`/`SearchSession`
  from the public history (dealt-in players densified, only own hole cards
  read, opponent `hole_cards` never read), validates reconstruction against
  the observation, drives `Policy::blueprint_dist`/`search_dist`, and maps
  the chosen action to one legal Protocol decision (clamping raises or
  falling back deterministically to check/call/fold).
- **Serve defaults:** blueprint-only (`--no-search` equivalent) through
  `run.sh` for fast deterministic matches; `NOREGRETS_SERVE_SEARCH=1` enables
  bounded online resolving (`--search-ms`, `--safe-resolve`,
  `--adaptive-search`, `--qre-lambda`, optional value net). Selection is
  deterministic argmax unless `--sample` is enabled.
- **Artifacts/training:** `scripts/train-blueprint.sh` builds the bucket
  table (when absent) and trains a local 6-max 50/100 10,000-chip blueprint
  with default 200M iterations (`NOREGRETS_TRAIN_ITERS`, `--train-seed 0`,
  `pluribus` menu, 12 buckets); on the 15 GiB verification host a 30M
  blueprint (2.1 GB, 55.6M strategies) was trained because 200M exceeds its
  memory budget, while the script default remains 200M for larger hosts. Assets live at
  `~/poker-external/noregrets-assets` by default, outside git, with SHA-256
  verification and sidecar metadata.
- **Preset:** 6-max, small blind 50, big blind 100, 10,000 chips, no
  rake/ante. 2-6 dealt-in players are supported; zero-stack players remain in
  public context but are excluded from upstream's dense seat map. Other
  legal blinds/stacks are replayed faithfully; off-menu wagers map to the
  nearest abstract action for range tracking and are solved at the real size
  when search is enabled.
- **Process/privacy:** one process per BFF seat survives all hands; stdout
  is protocol-only; diagnostics/debug metadata go to stderr; malformed input
  fails nonzero with no invented response; debug logs omit cards/secrets; no
  network access.

## Verification

- Conformance tests cover preflop/flop/turn/river, all action kinds, raise
  bounds, all-in/short-stack, off-menu bets, heads-up/multiway/6-max,
  ignored `previous_hands`, privacy with populated opponent hole cards,
  malformed lines, lifecycle (EOF/exit codes), and deterministic output.
- `scripts/smoke-bff.sh` runs a 6-seat Admin BFF match through
  `ADMIN_BOT_REGISTRY`; `scripts/evaluate.sh` runs `evaluate_bots` for
  legal-action rate, latency, VPIP/PFR, and EV with sample size.
- Record measured startup, memory, latency, blueprint size/checksum, and
  evaluation results in `bots/noregrets/VERIFICATION.md`; commit with `(AI)`.
