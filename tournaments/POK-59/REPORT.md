# POK-59 — 10-Round Swiss Heads-Up Bot Tournament

Status: **Complete** — 10/10 rounds, 30/30 games, 10 byes. Elapsed: 9m 01s.

## Format

- **Participants:** 7 bots (one seat per distinct bot implementation): Calling Station, Aggressive 70, G5, Poker Sharingan, CFR NLHE 6max, NoRegrets, PBS-1.
- **Format:** Swiss, heads-up, 10 rounds; every round has 3 games plus one bye (7 bots), 30 games total. Each bot plays at most one game per round.
- **Game settings:** 20-hand cap per game (or earlier elimination), 50/100 blinds, 10000 starting chips (100 BB), no ante/rake.
- **Pairing:** Current standings order (points, Buchholz, wins, net chips, name). Each round, the bye goes to the lowest-ranked bot with the fewest prior byes. The remaining six bots are paired by exhaustive perfect-matching search that minimizes prior rematches, then recent rematches, then points gap, max gap, standings-rank gap, and a deterministic tie-break. Seat 0/1 assignments are balanced by prior seat-0 counts.
- **Scoring:** 1 point per game win, 0.5 per drawn game, 0 per loss; a bye awards 1 point. A game winner is the chip leader after 20 hands or the last player with chips.
- **Seeds:** Deterministic per game (2026122710000 + (round - 1) * 10 + (board - 1), plus 1000 per retry attempt).

## Standings

| Rank | Bot | Played | Won | Lost | Drawn | Byes | Points | Game win % | Buchholz | Net chips | Avg final stack | Hands |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | Aggressive 70 | 9 | 7 | 2 | 0 | 1 | 8 | 77.8% | 48 | 16477 | 11831 | 172 |
| 2 | Poker Sharingan | 9 | 6 | 3 | 0 | 1 | 7 | 66.7% | 48 | 10495 | 11166 | 180 |
| 3 | G5 | 8 | 5 | 3 | 0 | 2 | 7 | 62.5% | 42 | -326 | 9959 | 141 |
| 4 | PBS-1 | 9 | 5 | 4 | 0 | 1 | 6 | 55.6% | 55 | -13653 | 8483 | 172 |
| 5 | NoRegrets | 9 | 5 | 4 | 0 | 1 | 6 | 55.6% | 52 | 11763 | 11307 | 161 |
| 6 | Calling Station | 8 | 2 | 6 | 0 | 2 | 4 | 25.0% | 50 | -17706 | 7787 | 160 |
| 7 | CFR NLHE 6max | 8 | 0 | 8 | 0 | 2 | 2 | 0.0% | 52 | -7050 | 9119 | 160 |

_Points include 1 point per bye; Game win % counts only played games (win = 1, draw = 0.5). Buchholz is the sum of final points of played opponents (byes contribute no opponent). Net chips and average final stack are across played games only._

## Head-to-head

| Bot | Calling Station | Aggressive 70 | G5 | Poker Sharingan | CFR NLHE 6max | NoRegrets | PBS-1 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Calling Station | — | 0-2 | 0-1 | 0-1 | 1-0 | 1-1 | 0-1 |
| Aggressive 70 | 2-0 | — | 1-0 | 0-1 | 1-0 | 1-1 | 2-0 |
| G5 | 1-0 | 0-1 | — | 1-1 | 2-0 | 0-1 | 1-0 |
| Poker Sharingan | 1-0 | 1-0 | 1-1 | — | 2-0 | 1-0 | 0-2 |
| CFR NLHE 6max | 0-1 | 0-1 | 0-2 | 0-2 | — | 0-1 | 0-1 |
| NoRegrets | 1-1 | 1-1 | 1-0 | 0-1 | 1-0 | — | 1-1 |
| PBS-1 | 1-0 | 0-2 | 0-1 | 2-0 | 1-0 | 1-1 | — |

_Head-to-head cells are wins-losses-draws from the row bot perspective; only played games are counted._

## Byes

| Round | Bot | Points |
| ---: | --- | ---: |
| 1 | Poker Sharingan | 1 |
| 2 | PBS-1 | 1 |
| 3 | CFR NLHE 6max | 1 |
| 4 | Calling Station | 1 |
| 5 | G5 | 1 |
| 6 | NoRegrets | 1 |
| 7 | Aggressive 70 | 1 |
| 8 | CFR NLHE 6max | 1 |
| 9 | Calling Station | 1 |
| 10 | G5 | 1 |

## Round-by-round results

| Round | Board | Game | Match | Result | Hands | Stop reason |
| ---: | ---: | --- | ---: | --- | ---: | --- |
| 1 | 1 | Aggressive 70 vs Calling Station | 227 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 1 | 2 | CFR NLHE 6max vs G5 | 228 | G5 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 1 | 3 | NoRegrets vs PBS-1 | 229 | NoRegrets beat PBS-1 | 20 | RequestedHandsComplete |
| 2 | 1 | Aggressive 70 vs NoRegrets | 230 | Aggressive 70 beat NoRegrets | 20 | RequestedHandsComplete |
| 2 | 2 | Calling Station vs CFR NLHE 6max | 231 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 2 | 3 | G5 vs Poker Sharingan | 232 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 3 | 1 | G5 vs Aggressive 70 | 233 | Aggressive 70 beat G5 | 20 | RequestedHandsComplete |
| 3 | 2 | Calling Station vs NoRegrets | 234 | NoRegrets beat Calling Station | 20 | RequestedHandsComplete |
| 3 | 3 | PBS-1 vs Poker Sharingan | 235 | PBS-1 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 4 | 1 | PBS-1 vs Aggressive 70 | 236 | Aggressive 70 beat PBS-1 | 20 | RequestedHandsComplete |
| 4 | 2 | Poker Sharingan vs CFR NLHE 6max | 237 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 4 | 3 | NoRegrets vs G5 | 238 | NoRegrets beat G5 | 1 | FewerThanTwoPlayersWithChips |
| 5 | 1 | Poker Sharingan vs Aggressive 70 | 239 | Poker Sharingan beat Aggressive 70 | 20 | RequestedHandsComplete |
| 5 | 2 | Calling Station vs PBS-1 | 240 | PBS-1 beat Calling Station | 20 | RequestedHandsComplete |
| 5 | 3 | CFR NLHE 6max vs NoRegrets | 241 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 6 | 1 | Aggressive 70 vs CFR NLHE 6max | 242 | Aggressive 70 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 6 | 2 | Poker Sharingan vs Calling Station | 243 | Poker Sharingan beat Calling Station | 20 | RequestedHandsComplete |
| 6 | 3 | G5 vs PBS-1 | 244 | G5 beat PBS-1 | 20 | RequestedHandsComplete |
| 7 | 1 | Calling Station vs G5 | 245 | G5 beat Calling Station | 20 | RequestedHandsComplete |
| 7 | 2 | CFR NLHE 6max vs PBS-1 | 246 | PBS-1 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 7 | 3 | NoRegrets vs Poker Sharingan | 247 | Poker Sharingan beat NoRegrets | 20 | RequestedHandsComplete |
| 8 | 1 | Aggressive 70 vs Calling Station | 248 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 8 | 2 | G5 vs Poker Sharingan | 249 | Poker Sharingan beat G5 | 20 | RequestedHandsComplete |
| 8 | 3 | PBS-1 vs NoRegrets | 250 | PBS-1 beat NoRegrets | 20 | RequestedHandsComplete |
| 9 | 1 | NoRegrets vs Aggressive 70 | 251 | NoRegrets beat Aggressive 70 | 20 | RequestedHandsComplete |
| 9 | 2 | CFR NLHE 6max vs G5 | 252 | G5 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 9 | 3 | PBS-1 vs Poker Sharingan | 253 | PBS-1 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 10 | 1 | Aggressive 70 vs PBS-1 | 254 | Aggressive 70 beat PBS-1 | 12 | FewerThanTwoPlayersWithChips |
| 10 | 2 | Calling Station vs NoRegrets | 255 | Calling Station beat NoRegrets | 20 | RequestedHandsComplete |
| 10 | 3 | Poker Sharingan vs CFR NLHE 6max | 256 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |

## Data files

- `games.csv` — every game with round, board, match/game ID, players, winner, hands, stacks, and chip deltas.
- `standings.csv` — final/current standings.
- `byes.csv` — bye assignments per round.
- `results.json` — full machine-readable tournament state including seeds, attempts, pairings, and byes.
- `runner.log` — timestamped execution log.
