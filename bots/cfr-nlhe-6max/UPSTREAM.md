# CFR-NLHE-6max upstream attribution and pinned artifacts

This adapter targets
[`dberweger2017/CFR-NLHE-6max`](https://github.com/dberweger2017/CFR-NLHE-6max)
(MIT repository code, copyright 2025 Davide Berweger Gaillard). The upstream
checkout, Python 3.11 venv, built native binary, release models, and K50 tables
live outside the repository (default `~/poker-external/...`), are downloaded or
built locally, and are not committed.

## License caveat (operator decision required before redistribution)

The pinned native Rust engine dependency `dberweger2017/pokers` at commit
`5db20e3d5d6862b32a7402035c1340b622d3b005` is a fork of
`Reinforcement-Poker/pokers`. Upstream CFRL-NLHE-6max documents in
`docs/releases/v0.4.0/LICENSE_AUDIT.md` that no upstream license grant was
verified: the fork author licenses fork changes under MIT, while the original
authors' terms remain unconfirmed. Repository code is MIT; the inherited
`pokers` engine has **license unverified / rights reserved by original authors**.

This integration is **local evaluation only**: it builds and runs the pinned
`pokers` engine and release models outside the repository, does not redistribute
engine binaries/model artifacts, and records this caveat for a later explicit
operator decision before any redistribution. The upstream release notes also
warn against using bots to cheat on real-money poker services; this adapter
never contacts a poker room or remote service.

## Pinned revision and build

- Repository: `https://github.com/dberweger2017/CFR-NLHE-6max.git`
- Commit: `c813564eb62a5c945b0de8a2e3f17444fedb857d` (2026-12-14, `c813564e`)
- Python: 3.11 (`requirements-play.txt`: `numpy==1.26.4`, `pokers @ git+https://github.com/dberweger2017/pokers.git@5db20e3d5d6862b32a7402035c1340b622d3b005`)
- Native service build:
  `cargo build --release --locked --manifest-path native/hu20-trainer/Cargo.toml --example nplayer_serve`
- Locally built `nplayer_serve` SHA-256 at verification time:
  `553b74a74f1544101422612f22e262585b98f4378de0d16afd2ee3bf709975d57`
  (build output is not committed)
- Upstream license file: `LICENSE.txt` (MIT for repository code). Full text is
  copied below.

## Downloaded model assets

Assets are verified by `scripts/fetch-assets.sh` and by upstream's standalone
bundle verifier / loaders. Only the v0.4.2 HU20 and v0.5.3 HU100 assets are
fetched by default. HU200 v0.5.5 and 3-player v0.6.0/v0.6.1 are not downloaded
on this 15 GiB host (resource requirements in README).

### HU20 v0.4.2 (default preset)

- Release source commit: `a53f167fa736a481339034d1a7235202d599418c`
- Tag: `v0.4.2`
- Model: `O10B-HU20-opponent-sampled-average-seed-2026100601.jsonl.gz`
- Size/SHA-256: `249,237,403 B` / `15736cc61a72baa1e6722b1566897917ffb6fdf8bea8874a82b5485fe95d4bae`
- Checkpoint SHA-256: `54553c008231126c94ec455e89dcbcdb162aa46736c1a40161cf0d63d666ab49`
- Configuration: HU20, two players, 50/100 blinds, 2,000-chip stacks reset each
  hand, no ante/rake, `min-pot-conditional-jam-v1` fixed menu, seed 2026100601,
  iteration 19,538,759, 10B-node budget.
- URLs:
  `https://github.com/dberweger2017/CFR-NLHE-6max/releases/download/v0.4.2/O10B-HU20-opponent-sampled-average-seed-2026100601.jsonl.gz`

### HU100 v0.5.3 (optional preset)

- Release tag/source commit: `v0.5.3` / `74f1be71c1b0f4851dac5e701862e22a1290da23`
- Whole model: `O5B-HU100-K50-menu-v2-frozen-average-seed-2026100601.jsonl.gz`
  (3,196,291,551 B; SHA-256 `c3a8edc4cc78098f07ac3e4ecbbb3dacae298a266b9fcd5fc788d0e2b6fcfc8e`)
  assembled from three ordered parts:
  - `.part-001`: 1,073,741,824 B / `3a0a95117efe3fafc1c99a93563683de57f976ec776ee0b755daf682af5a66c7`
  - `.part-002`: 1,073,741,824 B / `9ef0c480cc7ffea65a22c01d986b4ad6522060445d855a5e73734fcec3160592`
  - `.part-003`: 1,048,807,903 B / `f4171fa4309ada3df445cf0f70ff333296f4be4ff285eec88c1f51e49089f0d0e6`
- K50 postflop tables:
  - `flop-k50.bin`: 12,867,944 B / `084e243ded9fe93ad03cd59601f22f16c3210592f51e1e3646a60983b572c111`
  - `turn-k50.bin`: 139,600,524 B / `c0bc6a8aa0535553118109d18a32d3b4dc6880e937c263cdc87472b1ae9f168f`
  - `river-k50.bin`: 1,231,562,564 B / `70c1cb5ecf4cd292e4c89dc2200f7c8381100be3b0288ceeb0a12a3e83977629`
- Pinned bundle metadata/verifier: `release-manifest.json`
  (`86a6cd999db08b1af5ccf1551b12db4b4fb7e80f1ab23917c3b397c940b707db`),
  `SHA256SUMS` (`7600feb9be20b9f67ce5a72be619aeaf7d55ebab0b68f0553384cf341198df12`),
  `verify_hu100_bundle.py` (`e43e44e1a6fe1264ddfd74646eaf0ff4a31e94d318fe70ce62086dd4851717d7`),
  `INSTALL.md`, `MODEL_CARD.md`, `RELEASE_NOTES.md` (also pinned in the fetch
  script). Verified with
  `verify_hu100_bundle.py . --expect-source 74f1be71c1b0f4851dac5e701862e22a1290da23 --require-publication`.
- Configuration: HU100, two players, 50/100 blinds, 10,000-chip stacks reset
  each hand, K50 equity cards, frozen 5B-node opponent-sampled average, seed
  2026100601, translation adapter `hu100-public-menu-translation-equity-k50-menu-v2`
  (512 states/128 events).

### Native `nplayer-policy-v1` exports (not fetched here)

The upstream `nplayer_serve` service loads `nplayer-policy-v1` files (gzip JSON
or `NPLBIN01` binary), such as the v0.6.x 3-player releases. Their manifests and
verifiers are in the pinned checkout (`docs/releases/v0.6.0`, `v0.6.1`):
3-player 100 BB seeds are ~14.15 GB each plus 1.38 GB K50 tables, requiring
32 GB+ RAM and 35 GB free disk per seed. `CFR_MODEL=native` supports such a file
when supplied with an explicit path, SHA-256, and K50 table directory; no
native policy file is downloaded by default. Unit/lifecycle tests exercise the
native backend using a synthetic empty-row policy with the pinned K50 tables.

## Upstream repository license (MIT)

```text
Copyright 2025 Davide Berweger Gaillard

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the “Software”), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

The inherited `pokers` engine dependency remains **license unverified** as
described in the caveat above (`docs/releases/v0.4.0/LICENSE_AUDIT.md` in the
pinned checkout).
