# Poker Sharingan upstream attribution and pinned artifacts

This bridge targets [`markokraemer/poker-sharingan`](https://github.com/markokraemer/poker-sharingan),
licensed under the Apache License 2.0 (copyright 2026 Marko Kraemer). The upstream
source is checked out and built in a local gitignored directory
(default `~/poker-external/poker-sharingan`); it is not committed to this repository.
The Apache-2.0 license text and third-party NOTICE are copied into the built
`dist/` directory (`SHARINGAN-LICENSE.txt`, `SHARINGAN-NOTICE.txt`).

## Pinned revision

- Repository: `https://github.com/markokraemer/poker-sharingan.git`
- Commit: `6a11d9b4e44e4819ed5eacb53552118ed1374f1b` (2026-11-07, `6a11d9b`)
- Crate: `sharingan-1/serve` (`sharingan-serve`)
- Upstream license: Apache-2.0; see upstream `LICENSE` and `NOTICE`
- Bridge code under `bots/sharingan/bridge/` is project MIT-licensed code and
  does not modify upstream sources.

## Downloaded model assets

Only the light `B-local-2e10` blueprint is downloaded and used by this integration.
`SHARINGAN-1` / `SHARINGAN-2` and the larger `A-paper` / `C-medium` checkpoints are
not fetched. Assets live outside the repository (default
`~/poker-external/sharingan-assets`), are gitignored if placed locally, and are
reassembled and SHA-256-verified by `scripts/fetch-weights.sh`.

Source repository: `https://huggingface.co/markokraemer/sharingan-1` (Apache-2.0).

| File | Size | SHA-256 |
| --- | --- | --- |
| `B-local-2e10.plcp` (reassembled) | 28.3 GB | `cac8885131607607292f82794d870df4cb008a64a36863e0c2f105881151a264` |
| `B-local-2e10.plcp.part-00` | 26,843,545,600 B | `abf7c46f7076ff3ac44fc98564e1a38928932cae1c3b7a0842169a26152763f2` |
| `B-local-2e10.plcp.part-01` | 1,451,514,478 B | `1f6f79cb4e3f787c6966cd8f0d749e3060fa9448f82b7d2bff581c975b9198e4` |
| `buckets-200.tar` | 276,817,920 B | `72c46597e63c6a245037d65989e72e8d03e76078aa758f149a9b2c61694227bc` |

The blueprint must be loaded with `--sizing local` (menu mismatch gives garbage),
with the extracted `buckets-200` card-abstraction tables. The blueprint file is
memory-mapped by `sharingan-serve`; on this 15 GiB host it lives in disk-backed
page cache and is not loaded into the heap.

Model card identity: blueprint B at 2e10 iterations, `local` action menu, 6-max
100 bb, lossless preflop, 200 postflop buckets. The model card documents known
profitable deviations and is a research baseline, not a default strong bot; see
the upstream `MODEL_CARD.md` copied to `dist/SHARINGAN-MODEL_CARD.md`.

## Upstream license and NOTICE

Apache License 2.0, Copyright 2026 Marko Kraemer. The full Apache-2.0 text is
redistributed with the built server as `dist/SHARINGAN-LICENSE.txt` (copied from
the pinned upstream checkout). Third-party notice text follows and is copied to
`dist/SHARINGAN-NOTICE.txt`:

```text
SHARINGAN
Copyright 2026 Marko Kraemer
Licensed under the Apache License, Version 2.0.

This product includes or derives from the following third-party work:

* engine/iso is a Rust port of the hand-isomorphism indexer by Kevin Waugh
  (https://github.com/kdub0/hand-isomorphism, `hand_index.c`; K. Waugh, "A Fast and
  Optimal Hand Isomorphism Algorithm", 2013), distributed under this notice:

    Copyright (c) 2013 Kevin Waugh (waugh@cs.cmu.edu).
    All rights reserved.

    Redistribution and use in source and binary forms are permitted
    provided that the above copyright notice and this paragraph are
    duplicated in all such forms and that any documentation,
    advertising materials, and other materials related to such
    distribution and use acknowledge that the software was developed
    by the <organization>.  The name of the
    <organization> may not be used to endorse or promote products derived
    from this software without specific prior written permission.
    THIS SOFTWARE IS PROVIDED ``AS IS'' AND WITHOUT ANY EXPRESS OR
    IMPLIED WARRANTIES, INCLUDING, WITHOUT LIMITATION, THE IMPLIED
    WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE.

  The hand-isomorphism indexer was developed by Kevin Waugh.

External tools that are used as opponents or data but are NOT redistributed here:
* RLCard (https://github.com/datamllab/rlcard, MIT): arena/adapters/rlcard_*.py are our own
  bridge/training scripts that import it at runtime.
* PokerBench (HF `RZ412/PokerBench`, Apache-2.0 per its dataset card): download it separately.
* SvanBot (https://github.com/SvanLabs/SvanBot, Apache-2.0): arena/adapters/svan/extbridge.rs is our own
  glue code that links against SvanBot's crates at build time; SvanBot's source is not included.
* Open Poker (openpoker.ai) and Slumbot (slumbot.com): public services used through their APIs.

The Pluribus paper and supplement (Brown & Sandholm, Science 2019) are copyrighted by
their publisher and are not included.
```

## Upstream usage limits

Upstream is released for local research and experimentation and explicitly warns
against using bots to cheat on real-money poker services. This adapter only talks
to a loopback `sharingan-serve` process during local matches and never contacts a
poker room or other remote service.
