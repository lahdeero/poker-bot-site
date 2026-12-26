# G5 upstream attribution and pinned artifacts

This adapter wraps [`Nemandza82/g5-poker-bot`](https://github.com/Nemandza82/g5-poker-bot),
licensed under the MIT License (copyright 2021 Nemandza82). Upstream source and data
are fetched into a gitignored local directory (default `bots/g5/.upstream/g5-poker-bot`)
and are not committed to this repository. The adapter links against the unmodified
upstream `G5.Logic` project and native `src/DecisionMaking` library; adapter code lives
under `bots/g5/adapter/`.

## Pinned revision

- Repository: `https://github.com/Nemandza82/g5-poker-bot.git`
- Commit: `cc51e81ceaf3e61887e84cabdc94f9be9b5792d8` ("Move to .NET 10 (LTS) and Ubuntu 24.04")
- Upstream license: MIT (copied below; also copied into the built `dist/` package)

## Checksums for redistributed data used at runtime

`bots/g5/scripts/fetch-upstream.sh` checks these SHA-256 digests after checkout.

| File | SHA-256 |
| --- | --- |
| `redist/PreFlopEquities.txt` | `f82fe2fa4d352c6188711dd139e1adda10acb1794d16ee94c180a8b860d63584` |
| `redist/full_stats_list_6max.bin` | `10f9d1fd2af5a9e500f6846db44437406db42687b4ba1a0936243155e2bdeec5` |
| `redist/full_stats_list_6max_2m.bin` | `0874c4916c16b0df5a911f925f6225eaa0708e22d0bc21abb65891281e9fbf15` |
| `redist/full_stats_list_hu.bin` | `32ab9c9f22fe2cade99a616d1387e9d174d3eb72ec061bd376ccfce212b8cad6` |

`full_stats_list_6max_2m.bin` and `redist/PreFlopCharts/` are fetched with the pinned
checkout but not copied into the adapter runtime directory: the adapter uses
`full_stats_list_6max.bin` / `full_stats_list_hu.bin`, `PreFlopEquities.txt`, the native
`DecisionMaking.dll` (`libdec_making.so`, renamed as upstream does), and disables
preflop chart loading (`loadPreFlopCharts: false`, matching the upstream decision path
where charts are currently disconnected).

## Upstream license

```
MIT License

Copyright (c) 2021 Nemandza82

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
