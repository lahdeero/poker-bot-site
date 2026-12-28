# POK-62 — 10-Round Swiss Heads-Up Bot Tournament

Status: **Complete** — 10/10 rounds, 30/30 games, 10 byes. Elapsed: 5m 33s.

## Format

- **Participants:** 7 bots (one seat per distinct bot implementation): Calling Station, Aggressive 70, G5, Poker Sharingan, CFR NLHE 6max, NoRegrets, PBS-1.
- **Format:** Swiss, heads-up, 10 rounds; every round has 3 games plus one bye (7 bots), 30 games total. Each bot plays at most one game per round.
- **Game settings:** 20-hand cap per game (or earlier elimination), 50/100 blinds, 10000 starting chips (100 BB), no ante/rake.
- **Pairing:** Current standings order (points, Buchholz, wins, net chips, bot ID). Each round, the bye goes to the lowest-ranked bot with the fewest prior byes. The remaining six bots are paired by exhaustive perfect-matching search that minimizes prior rematches, then recent rematches (avoiding the most recent meetings first), then points gap, max gap, standings-rank gap, and a deterministic tie-break. Seat 0/1 assignments are balanced by prior seat-0 counts, breaking ties by bot ID.
- **Scoring:** 1 point per game win, 0.5 per drawn game, 0 per loss; a bye awards 1 point. A game winner is the chip leader after 20 hands or the last player with chips.
- **Seeds:** Deterministic per game (2026122810000 + (round - 1) * 10 + (board - 1), plus 1000 per retry attempt).
- **CFR model note:** CFR NLHE 6max uses the adapter default `CFR_MODEL=auto`, which selects the HU100 model for 10,000-chip 50/100 heads-up games and the heuristic fallback once stacks move off the preset depth.

## Standings

| Rank | Bot | Played | Won | Lost | Drawn | Byes | Points | Game win % | Buchholz | Net chips | Avg final stack | Hands |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | G5 | 9 | 8 | 1 | 0 | 1 | 9 | 88.9% | 45 | 28938 | 13215 | 126 |
| 2 | PBS-1 | 9 | 7 | 2 | 0 | 1 | 8 | 77.8% | 45 | 28846 | 13205 | 162 |
| 3 | Poker Sharingan | 9 | 4 | 5 | 0 | 1 | 5 | 44.4% | 57 | -1611 | 9821 | 180 |
| 4 | Aggressive 70 | 9 | 4 | 5 | 0 | 1 | 5 | 44.4% | 53 | 9833 | 11093 | 166 |
| 5 | NoRegrets | 8 | 3 | 5 | 0 | 2 | 5 | 37.5% | 45 | -6692 | 9164 | 160 |
| 6 | CFR NLHE 6max | 8 | 2 | 6 | 0 | 2 | 4 | 25.0% | 53 | -23570 | 7054 | 125 |
| 7 | Calling Station | 8 | 2 | 6 | 0 | 2 | 4 | 25.0% | 49 | -35744 | 5532 | 135 |

_Points include 1 point per bye; Game win % counts only played games (win = 1, draw = 0.5). Buchholz is the sum of final points of played opponents (byes contribute no opponent). Net chips and average final stack are across played games only._

## Head-to-head

| Bot | Calling Station | Aggressive 70 | G5 | Poker Sharingan | CFR NLHE 6max | NoRegrets | PBS-1 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Calling Station | — | 0-2 | 0-1 | 0-1 | 1-0 | 1-0 | 0-2 |
| Aggressive 70 | 2-0 | — | 1-1 | 1-0 | 0-1 | 0-2 | 0-1 |
| G5 | 1-0 | 1-1 | — | 2-0 | 2-0 | 1-0 | 1-0 |
| Poker Sharingan | 1-0 | 0-1 | 0-2 | — | 1-0 | 2-0 | 0-2 |
| CFR NLHE 6max | 0-1 | 1-0 | 0-2 | 0-1 | — | 1-0 | 0-2 |
| NoRegrets | 0-1 | 2-0 | 0-1 | 0-2 | 0-1 | — | 1-0 |
| PBS-1 | 2-0 | 1-0 | 0-1 | 2-0 | 2-0 | 0-1 | — |

_Head-to-head cells are wins-losses(-draws) from the row bot perspective; only played games are counted._

## Byes

| Round | Bot | Points |
| ---: | --- | ---: |
| 1 | Poker Sharingan | 1 |
| 2 | CFR NLHE 6max | 1 |
| 3 | Calling Station | 1 |
| 4 | Aggressive 70 | 1 |
| 5 | NoRegrets | 1 |
| 6 | PBS-1 | 1 |
| 7 | G5 | 1 |
| 8 | Calling Station | 1 |
| 9 | NoRegrets | 1 |
| 10 | CFR NLHE 6max | 1 |

## Round-by-round results

| Round | Board | Game | Match | Result | Hands | Stop reason |
| ---: | ---: | --- | ---: | --- | ---: | --- |
| 1 | 1 | Aggressive 70 vs Calling Station | 285 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 1 | 2 | CFR NLHE 6max vs G5 | 286 | G5 beat CFR NLHE 6max | 1 | FewerThanTwoPlayersWithChips |
| 1 | 3 | NoRegrets vs PBS-1 | 287 | NoRegrets beat PBS-1 | 20 | RequestedHandsComplete |
| 2 | 1 | G5 vs Aggressive 70 | 288 | G5 beat Aggressive 70 | 20 | RequestedHandsComplete |
| 2 | 2 | Poker Sharingan vs NoRegrets | 289 | Poker Sharingan beat NoRegrets | 20 | RequestedHandsComplete |
| 2 | 3 | Calling Station vs PBS-1 | 290 | PBS-1 beat Calling Station | 6 | FewerThanTwoPlayersWithChips |
| 3 | 1 | G5 vs Poker Sharingan | 291 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 3 | 2 | Aggressive 70 vs NoRegrets | 292 | NoRegrets beat Aggressive 70 | 20 | RequestedHandsComplete |
| 3 | 3 | PBS-1 vs CFR NLHE 6max | 293 | PBS-1 beat CFR NLHE 6max | 16 | FewerThanTwoPlayersWithChips |
| 4 | 1 | NoRegrets vs G5 | 294 | G5 beat NoRegrets | 20 | RequestedHandsComplete |
| 4 | 2 | PBS-1 vs Poker Sharingan | 295 | PBS-1 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 4 | 3 | Calling Station vs CFR NLHE 6max | 296 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 5 | 1 | G5 vs PBS-1 | 297 | G5 beat PBS-1 | 20 | RequestedHandsComplete |
| 5 | 2 | Poker Sharingan vs Calling Station | 298 | Poker Sharingan beat Calling Station | 20 | RequestedHandsComplete |
| 5 | 3 | CFR NLHE 6max vs Aggressive 70 | 299 | CFR NLHE 6max beat Aggressive 70 | 20 | RequestedHandsComplete |
| 6 | 1 | Calling Station vs G5 | 300 | G5 beat Calling Station | 10 | FewerThanTwoPlayersWithChips |
| 6 | 2 | Aggressive 70 vs Poker Sharingan | 301 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 6 | 3 | CFR NLHE 6max vs NoRegrets | 302 | CFR NLHE 6max beat NoRegrets | 20 | RequestedHandsComplete |
| 7 | 1 | PBS-1 vs Aggressive 70 | 303 | PBS-1 beat Aggressive 70 | 20 | RequestedHandsComplete |
| 7 | 2 | NoRegrets vs Calling Station | 304 | Calling Station beat NoRegrets | 20 | RequestedHandsComplete |
| 7 | 3 | Poker Sharingan vs CFR NLHE 6max | 305 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 8 | 1 | Aggressive 70 vs G5 | 306 | Aggressive 70 beat G5 | 7 | FewerThanTwoPlayersWithChips |
| 8 | 2 | CFR NLHE 6max vs PBS-1 | 307 | PBS-1 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 8 | 3 | NoRegrets vs Poker Sharingan | 308 | Poker Sharingan beat NoRegrets | 20 | RequestedHandsComplete |
| 9 | 1 | G5 vs CFR NLHE 6max | 309 | G5 beat CFR NLHE 6max | 8 | FewerThanTwoPlayersWithChips |
| 9 | 2 | PBS-1 vs Poker Sharingan | 310 | PBS-1 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 9 | 3 | Calling Station vs Aggressive 70 | 311 | Aggressive 70 beat Calling Station | 19 | FewerThanTwoPlayersWithChips |
| 10 | 1 | Poker Sharingan vs G5 | 312 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 10 | 2 | Calling Station vs PBS-1 | 313 | PBS-1 beat Calling Station | 20 | RequestedHandsComplete |
| 10 | 3 | Aggressive 70 vs NoRegrets | 314 | NoRegrets beat Aggressive 70 | 20 | RequestedHandsComplete |

## Data files

- `games.csv` — every game with round, board, match/game ID, players, winner, hands, stacks, and chip deltas.
- `standings.csv` — final/current standings.
- `byes.csv` — bye assignments per round.
- `results.json` — full machine-readable tournament state including seeds, attempts, pairings, and byes.
- `runner.log` — timestamped execution log.
