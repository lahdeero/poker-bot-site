# POK-51 — 70-Round Swiss Heads-Up Bot Tournament

Status: **Complete** — 70/70 rounds, 210/210 games. Elapsed: 1h 22m.

## Format

- **Participants:** 6 bots (one seat per distinct bot implementation): Calling Station, Aggressive 70, G5, Poker Sharingan, CFR NLHE 6max, NoRegrets.
- **Format:** Swiss, heads-up, 70 rounds; every bot plays one game per round, 3 games per round, 210 games total.
- **Game settings:** 20-hand cap per game (or earlier elimination), 50/100 blinds, 10,000 starting chips (100 BB), no ante/rake.
- **Pairing:** Current standings order (points, Buchholz, wins) with exhaustive perfect-matching search that strongly avoids recent rematches and prefers close scores. Seat 0/1 assignments are balanced.
- **Scoring:** 1 point per game win, 0.5 per drawn game, 0 per loss. A game winner is the chip leader after 20 hands or the last player with chips.
- **Seeds:** Deterministic per game (`2026122700000` + round/board offset).

## Standings

| Rank | Bot | Played | Won | Lost | Drawn | Points | Win % | Buchholz | Net chips | Avg final stack | Hands |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | Aggressive 70 | 70 | 54 | 16 | 0 | 54 | 77.1% | 2539.0 | +217601 | 13109 | 1199 |
| 2 | G5 | 70 | 45 | 25 | 0 | 45 | 64.3% | 2620.0 | +5367 | 10077 | 1233 |
| 3 | Poker Sharingan | 70 | 38 | 31 | 1 | 38.5 | 55.0% | 2399.0 | +24671 | 10352 | 1374 |
| 4 | NoRegrets | 70 | 36 | 32 | 2 | 37 | 52.9% | 2172.5 | -35194 | 9497 | 1335 |
| 5 | Calling Station | 70 | 30 | 37 | 3 | 31.5 | 45.0% | 2324.0 | -172195 | 7540 | 1329 |
| 6 | CFR NLHE 6max | 70 | 3 | 65 | 2 | 4 | 5.7% | 2645.5 | -40250 | 9425 | 1400 |

## Head-to-head

| Bot | Calling Station | Aggressive 70 | G5 | Poker Sharingan | CFR NLHE 6max | NoRegrets |
| --- | --- | --- | --- | --- | --- | --- |
| Calling Station | — | 2-17 | 0-7 | 3-7 | 18-1-1 | 7-5-2 |
| Aggressive 70 | 17-2 | — | 15-5 | 13-4 | 4-0 | 5-5 |
| G5 | 7-0 | 5-15 | — | 13-4 | 9-0 | 11-6 |
| Poker Sharingan | 7-3 | 4-13 | 4-13 | — | 16-0-1 | 7-2 |
| CFR NLHE 6max | 1-18-1 | 0-4 | 0-9 | 0-16-1 | — | 2-18 |
| NoRegrets | 5-7-2 | 5-5 | 6-11 | 2-7 | 18-2 | — |

_Head-to-head cells are wins-losses-draws from the row bot perspective._

## Round-by-round results

| Round | Board | Game | Match | Result | Hands | Stop reason |
| ---: | ---: | --- | ---: | --- | ---: | --- |
| 1 | 1 | Aggressive 70 vs Calling Station | 16 | Aggressive 70 beat Calling Station | 16 | FewerThanTwoPlayersWithChips |
| 1 | 2 | CFR NLHE 6max vs G5 | 17 | G5 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 1 | 3 | NoRegrets vs Poker Sharingan | 18 | Poker Sharingan beat NoRegrets | 20 | RequestedHandsComplete |
| 2 | 1 | Aggressive 70 vs G5 | 19 | Aggressive 70 beat G5 | 20 | RequestedHandsComplete |
| 2 | 2 | Calling Station vs Poker Sharingan | 20 | Calling Station beat Poker Sharingan | 20 | RequestedHandsComplete |
| 2 | 3 | CFR NLHE 6max vs NoRegrets | 21 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 3 | 1 | Aggressive 70 vs NoRegrets | 22 | Aggressive 70 beat NoRegrets | 20 | RequestedHandsComplete |
| 3 | 2 | Calling Station vs G5 | 23 | G5 beat Calling Station | 20 | RequestedHandsComplete |
| 3 | 3 | CFR NLHE 6max vs Poker Sharingan | 24 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 4 | 1 | Aggressive 70 vs Poker Sharingan | 25 | Poker Sharingan beat Aggressive 70 | 20 | RequestedHandsComplete |
| 4 | 2 | G5 vs NoRegrets | 26 | G5 beat NoRegrets | 20 | RequestedHandsComplete |
| 4 | 3 | Calling Station vs CFR NLHE 6max | 27 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 5 | 1 | Aggressive 70 vs CFR NLHE 6max | 28 | Aggressive 70 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 5 | 2 | G5 vs Poker Sharingan | 29 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 5 | 3 | Calling Station vs NoRegrets | 30 | Calling Station beat NoRegrets | 20 | RequestedHandsComplete |
| 6 | 1 | Aggressive 70 vs Calling Station | 31 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 6 | 2 | CFR NLHE 6max vs G5 | 32 | G5 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 6 | 3 | NoRegrets vs Poker Sharingan | 33 | Poker Sharingan beat NoRegrets | 20 | RequestedHandsComplete |
| 7 | 1 | Aggressive 70 vs G5 | 34 | Aggressive 70 beat G5 | 1 | FewerThanTwoPlayersWithChips |
| 7 | 2 | Calling Station vs Poker Sharingan | 35 | Poker Sharingan beat Calling Station | 20 | RequestedHandsComplete |
| 7 | 3 | CFR NLHE 6max vs NoRegrets | 36 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 8 | 1 | Aggressive 70 vs NoRegrets | 37 | NoRegrets beat Aggressive 70 | 20 | RequestedHandsComplete |
| 8 | 2 | Calling Station vs G5 | 38 | G5 beat Calling Station | 20 | RequestedHandsComplete |
| 8 | 3 | CFR NLHE 6max vs Poker Sharingan | 39 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 9 | 1 | Aggressive 70 vs Poker Sharingan | 40 | Poker Sharingan beat Aggressive 70 | 20 | RequestedHandsComplete |
| 9 | 2 | G5 vs NoRegrets | 41 | NoRegrets beat G5 | 20 | RequestedHandsComplete |
| 9 | 3 | Calling Station vs CFR NLHE 6max | 42 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 10 | 1 | G5 vs Poker Sharingan | 43 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 10 | 2 | Aggressive 70 vs CFR NLHE 6max | 44 | Aggressive 70 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 10 | 3 | Calling Station vs NoRegrets | 45 | Calling Station beat NoRegrets | 20 | RequestedHandsComplete |
| 11 | 1 | Aggressive 70 vs G5 | 46 | Aggressive 70 beat G5 | 20 | RequestedHandsComplete |
| 11 | 2 | Calling Station vs Poker Sharingan | 47 | Poker Sharingan beat Calling Station | 20 | RequestedHandsComplete |
| 11 | 3 | CFR NLHE 6max vs NoRegrets | 48 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 12 | 1 | Aggressive 70 vs Calling Station | 49 | Aggressive 70 beat Calling Station | 4 | FewerThanTwoPlayersWithChips |
| 12 | 2 | NoRegrets vs Poker Sharingan | 50 | Poker Sharingan beat NoRegrets | 20 | RequestedHandsComplete |
| 12 | 3 | CFR NLHE 6max vs G5 | 51 | G5 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 13 | 1 | Aggressive 70 vs Poker Sharingan | 52 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 13 | 2 | G5 vs NoRegrets | 53 | G5 beat NoRegrets | 20 | RequestedHandsComplete |
| 13 | 3 | Calling Station vs CFR NLHE 6max | 54 | Draw | 20 | RequestedHandsComplete |
| 14 | 1 | Aggressive 70 vs NoRegrets | 55 | Aggressive 70 beat NoRegrets | 20 | RequestedHandsComplete |
| 14 | 2 | CFR NLHE 6max vs Poker Sharingan | 56 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 14 | 3 | Calling Station vs G5 | 57 | G5 beat Calling Station | 18 | FewerThanTwoPlayersWithChips |
| 15 | 1 | Aggressive 70 vs G5 | 58 | Aggressive 70 beat G5 | 15 | FewerThanTwoPlayersWithChips |
| 15 | 2 | Calling Station vs Poker Sharingan | 59 | Poker Sharingan beat Calling Station | 20 | RequestedHandsComplete |
| 15 | 3 | CFR NLHE 6max vs NoRegrets | 60 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 16 | 1 | Aggressive 70 vs CFR NLHE 6max | 61 | Aggressive 70 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 16 | 2 | G5 vs Poker Sharingan | 62 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 16 | 3 | Calling Station vs NoRegrets | 63 | NoRegrets beat Calling Station | 20 | RequestedHandsComplete |
| 17 | 1 | Aggressive 70 vs Poker Sharingan | 64 | Poker Sharingan beat Aggressive 70 | 20 | RequestedHandsComplete |
| 17 | 2 | G5 vs NoRegrets | 65 | G5 beat NoRegrets | 20 | RequestedHandsComplete |
| 17 | 3 | Calling Station vs CFR NLHE 6max | 66 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 18 | 1 | Aggressive 70 vs Calling Station | 67 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 18 | 2 | CFR NLHE 6max vs G5 | 68 | G5 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 18 | 3 | NoRegrets vs Poker Sharingan | 69 | NoRegrets beat Poker Sharingan | 20 | RequestedHandsComplete |
| 19 | 1 | Aggressive 70 vs G5 | 70 | G5 beat Aggressive 70 | 20 | RequestedHandsComplete |
| 19 | 2 | Calling Station vs Poker Sharingan | 71 | Calling Station beat Poker Sharingan | 20 | RequestedHandsComplete |
| 19 | 3 | CFR NLHE 6max vs NoRegrets | 72 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 20 | 1 | Aggressive 70 vs NoRegrets | 73 | NoRegrets beat Aggressive 70 | 20 | RequestedHandsComplete |
| 20 | 2 | G5 vs Poker Sharingan | 74 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 20 | 3 | Calling Station vs CFR NLHE 6max | 75 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 21 | 1 | G5 vs NoRegrets | 76 | G5 beat NoRegrets | 20 | RequestedHandsComplete |
| 21 | 2 | Aggressive 70 vs Calling Station | 77 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 21 | 3 | CFR NLHE 6max vs Poker Sharingan | 78 | Draw | 20 | RequestedHandsComplete |
| 22 | 1 | CFR NLHE 6max vs G5 | 79 | G5 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 22 | 2 | Aggressive 70 vs Poker Sharingan | 80 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 22 | 3 | Calling Station vs NoRegrets | 81 | Calling Station beat NoRegrets | 20 | RequestedHandsComplete |
| 23 | 1 | Aggressive 70 vs G5 | 82 | Aggressive 70 beat G5 | 7 | FewerThanTwoPlayersWithChips |
| 23 | 2 | Calling Station vs Poker Sharingan | 83 | Poker Sharingan beat Calling Station | 20 | RequestedHandsComplete |
| 23 | 3 | CFR NLHE 6max vs NoRegrets | 84 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 24 | 1 | Aggressive 70 vs NoRegrets | 85 | NoRegrets beat Aggressive 70 | 20 | RequestedHandsComplete |
| 24 | 2 | G5 vs Poker Sharingan | 86 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 24 | 3 | Calling Station vs CFR NLHE 6max | 87 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 25 | 1 | G5 vs NoRegrets | 88 | G5 beat NoRegrets | 20 | RequestedHandsComplete |
| 25 | 2 | Aggressive 70 vs Calling Station | 89 | Aggressive 70 beat Calling Station | 12 | FewerThanTwoPlayersWithChips |
| 25 | 3 | CFR NLHE 6max vs Poker Sharingan | 90 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 26 | 1 | Calling Station vs G5 | 91 | G5 beat Calling Station | 20 | RequestedHandsComplete |
| 26 | 2 | Aggressive 70 vs Poker Sharingan | 92 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 26 | 3 | CFR NLHE 6max vs NoRegrets | 93 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 27 | 1 | Aggressive 70 vs G5 | 94 | G5 beat Aggressive 70 | 8 | FewerThanTwoPlayersWithChips |
| 27 | 2 | NoRegrets vs Poker Sharingan | 95 | Poker Sharingan beat NoRegrets | 20 | RequestedHandsComplete |
| 27 | 3 | Calling Station vs CFR NLHE 6max | 96 | CFR NLHE 6max beat Calling Station | 20 | RequestedHandsComplete |
| 28 | 1 | G5 vs Poker Sharingan | 97 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 28 | 2 | Aggressive 70 vs CFR NLHE 6max | 98 | Aggressive 70 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 28 | 3 | Calling Station vs NoRegrets | 99 | Calling Station beat NoRegrets | 20 | RequestedHandsComplete |
| 29 | 1 | G5 vs NoRegrets | 100 | NoRegrets beat G5 | 20 | RequestedHandsComplete |
| 29 | 2 | Aggressive 70 vs Calling Station | 101 | Aggressive 70 beat Calling Station | 12 | FewerThanTwoPlayersWithChips |
| 29 | 3 | CFR NLHE 6max vs Poker Sharingan | 102 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 30 | 1 | Aggressive 70 vs G5 | 103 | Aggressive 70 beat G5 | 8 | FewerThanTwoPlayersWithChips |
| 30 | 2 | Calling Station vs Poker Sharingan | 104 | Calling Station beat Poker Sharingan | 20 | RequestedHandsComplete |
| 30 | 3 | CFR NLHE 6max vs NoRegrets | 105 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 31 | 1 | Aggressive 70 vs NoRegrets | 106 | NoRegrets beat Aggressive 70 | 4 | FewerThanTwoPlayersWithChips |
| 31 | 2 | G5 vs Poker Sharingan | 107 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 31 | 3 | Calling Station vs CFR NLHE 6max | 108 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 32 | 1 | CFR NLHE 6max vs G5 | 109 | G5 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 32 | 2 | Aggressive 70 vs Poker Sharingan | 110 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 32 | 3 | Calling Station vs NoRegrets | 111 | Calling Station beat NoRegrets | 20 | RequestedHandsComplete |
| 33 | 1 | G5 vs NoRegrets | 112 | NoRegrets beat G5 | 20 | RequestedHandsComplete |
| 33 | 2 | Aggressive 70 vs Calling Station | 113 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 33 | 3 | CFR NLHE 6max vs Poker Sharingan | 114 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 34 | 1 | Aggressive 70 vs G5 | 115 | Aggressive 70 beat G5 | 20 | RequestedHandsComplete |
| 34 | 2 | Calling Station vs Poker Sharingan | 116 | Poker Sharingan beat Calling Station | 20 | RequestedHandsComplete |
| 34 | 3 | CFR NLHE 6max vs NoRegrets | 117 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 35 | 1 | Aggressive 70 vs NoRegrets | 118 | Aggressive 70 beat NoRegrets | 5 | FewerThanTwoPlayersWithChips |
| 35 | 2 | G5 vs Poker Sharingan | 119 | Poker Sharingan beat G5 | 20 | RequestedHandsComplete |
| 35 | 3 | Calling Station vs CFR NLHE 6max | 120 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 36 | 1 | Aggressive 70 vs Poker Sharingan | 121 | Aggressive 70 beat Poker Sharingan | 10 | FewerThanTwoPlayersWithChips |
| 36 | 2 | CFR NLHE 6max vs G5 | 122 | G5 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 36 | 3 | Calling Station vs NoRegrets | 123 | NoRegrets beat Calling Station | 20 | RequestedHandsComplete |
| 37 | 1 | Aggressive 70 vs Calling Station | 124 | Aggressive 70 beat Calling Station | 9 | FewerThanTwoPlayersWithChips |
| 37 | 2 | G5 vs NoRegrets | 125 | G5 beat NoRegrets | 20 | RequestedHandsComplete |
| 37 | 3 | CFR NLHE 6max vs Poker Sharingan | 126 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 38 | 1 | Aggressive 70 vs G5 | 127 | G5 beat Aggressive 70 | 20 | RequestedHandsComplete |
| 38 | 2 | NoRegrets vs Poker Sharingan | 128 | Poker Sharingan beat NoRegrets | 20 | RequestedHandsComplete |
| 38 | 3 | Calling Station vs CFR NLHE 6max | 129 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 39 | 1 | Aggressive 70 vs Poker Sharingan | 130 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 39 | 2 | Calling Station vs G5 | 131 | G5 beat Calling Station | 10 | FewerThanTwoPlayersWithChips |
| 39 | 3 | CFR NLHE 6max vs NoRegrets | 132 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 40 | 1 | Aggressive 70 vs NoRegrets | 133 | Aggressive 70 beat NoRegrets | 20 | RequestedHandsComplete |
| 40 | 2 | CFR NLHE 6max vs G5 | 134 | G5 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 40 | 3 | Calling Station vs Poker Sharingan | 135 | Poker Sharingan beat Calling Station | 20 | RequestedHandsComplete |
| 41 | 1 | Aggressive 70 vs G5 | 136 | Aggressive 70 beat G5 | 9 | FewerThanTwoPlayersWithChips |
| 41 | 2 | NoRegrets vs Poker Sharingan | 137 | NoRegrets beat Poker Sharingan | 20 | RequestedHandsComplete |
| 41 | 3 | Calling Station vs CFR NLHE 6max | 138 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 42 | 1 | Aggressive 70 vs Calling Station | 139 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 42 | 2 | G5 vs NoRegrets | 140 | G5 beat NoRegrets | 20 | RequestedHandsComplete |
| 42 | 3 | CFR NLHE 6max vs Poker Sharingan | 141 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 43 | 1 | Aggressive 70 vs Poker Sharingan | 142 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 43 | 2 | Calling Station vs G5 | 143 | G5 beat Calling Station | 20 | RequestedHandsComplete |
| 43 | 3 | CFR NLHE 6max vs NoRegrets | 144 | CFR NLHE 6max beat NoRegrets | 20 | RequestedHandsComplete |
| 44 | 1 | Aggressive 70 vs G5 | 145 | Aggressive 70 beat G5 | 14 | FewerThanTwoPlayersWithChips |
| 44 | 2 | NoRegrets vs Poker Sharingan | 146 | Poker Sharingan beat NoRegrets | 20 | RequestedHandsComplete |
| 44 | 3 | Calling Station vs CFR NLHE 6max | 147 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 45 | 1 | Aggressive 70 vs NoRegrets | 148 | Aggressive 70 beat NoRegrets | 20 | RequestedHandsComplete |
| 45 | 2 | CFR NLHE 6max vs G5 | 149 | G5 beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 45 | 3 | Calling Station vs Poker Sharingan | 150 | Poker Sharingan beat Calling Station | 20 | RequestedHandsComplete |
| 46 | 1 | Aggressive 70 vs Calling Station | 151 | Calling Station beat Aggressive 70 | 20 | RequestedHandsComplete |
| 46 | 2 | G5 vs Poker Sharingan | 152 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 46 | 3 | CFR NLHE 6max vs NoRegrets | 153 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 47 | 1 | Aggressive 70 vs G5 | 154 | G5 beat Aggressive 70 | 20 | RequestedHandsComplete |
| 47 | 2 | NoRegrets vs Poker Sharingan | 155 | Poker Sharingan beat NoRegrets | 20 | RequestedHandsComplete |
| 47 | 3 | Calling Station vs CFR NLHE 6max | 156 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 48 | 1 | Aggressive 70 vs NoRegrets | 157 | NoRegrets beat Aggressive 70 | 20 | RequestedHandsComplete |
| 48 | 2 | Calling Station vs G5 | 158 | G5 beat Calling Station | 18 | FewerThanTwoPlayersWithChips |
| 48 | 3 | CFR NLHE 6max vs Poker Sharingan | 159 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 49 | 1 | Aggressive 70 vs Calling Station | 160 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 49 | 2 | G5 vs Poker Sharingan | 161 | Poker Sharingan beat G5 | 16 | FewerThanTwoPlayersWithChips |
| 49 | 3 | CFR NLHE 6max vs NoRegrets | 162 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 50 | 1 | Aggressive 70 vs Poker Sharingan | 163 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 50 | 2 | G5 vs NoRegrets | 164 | G5 beat NoRegrets | 20 | RequestedHandsComplete |
| 50 | 3 | Calling Station vs CFR NLHE 6max | 165 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 51 | 1 | Aggressive 70 vs G5 | 166 | Aggressive 70 beat G5 | 20 | RequestedHandsComplete |
| 51 | 2 | CFR NLHE 6max vs Poker Sharingan | 167 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 51 | 3 | Calling Station vs NoRegrets | 168 | Calling Station beat NoRegrets | 20 | RequestedHandsComplete |
| 52 | 1 | Aggressive 70 vs Calling Station | 169 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 52 | 2 | G5 vs Poker Sharingan | 170 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 52 | 3 | CFR NLHE 6max vs NoRegrets | 171 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 53 | 1 | Aggressive 70 vs Poker Sharingan | 172 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 53 | 2 | G5 vs NoRegrets | 173 | NoRegrets beat G5 | 5 | FewerThanTwoPlayersWithChips |
| 53 | 3 | Calling Station vs CFR NLHE 6max | 174 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 54 | 1 | Aggressive 70 vs G5 | 175 | Aggressive 70 beat G5 | 7 | FewerThanTwoPlayersWithChips |
| 54 | 2 | CFR NLHE 6max vs Poker Sharingan | 176 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 54 | 3 | Calling Station vs NoRegrets | 177 | Calling Station beat NoRegrets | 20 | RequestedHandsComplete |
| 55 | 1 | Aggressive 70 vs Calling Station | 178 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 55 | 2 | G5 vs Poker Sharingan | 179 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 55 | 3 | CFR NLHE 6max vs NoRegrets | 180 | CFR NLHE 6max beat NoRegrets | 20 | RequestedHandsComplete |
| 56 | 1 | Aggressive 70 vs Poker Sharingan | 181 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 56 | 2 | G5 vs NoRegrets | 182 | G5 beat NoRegrets | 20 | RequestedHandsComplete |
| 56 | 3 | Calling Station vs CFR NLHE 6max | 183 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 57 | 1 | Aggressive 70 vs G5 | 184 | Aggressive 70 beat G5 | 8 | FewerThanTwoPlayersWithChips |
| 57 | 2 | CFR NLHE 6max vs Poker Sharingan | 185 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 57 | 3 | Calling Station vs NoRegrets | 186 | Draw | 20 | RequestedHandsComplete |
| 58 | 1 | Aggressive 70 vs Calling Station | 187 | Calling Station beat Aggressive 70 | 20 | RequestedHandsComplete |
| 58 | 2 | G5 vs Poker Sharingan | 188 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 58 | 3 | CFR NLHE 6max vs NoRegrets | 189 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 59 | 1 | Aggressive 70 vs Poker Sharingan | 190 | Poker Sharingan beat Aggressive 70 | 20 | RequestedHandsComplete |
| 59 | 2 | G5 vs NoRegrets | 191 | G5 beat NoRegrets | 20 | RequestedHandsComplete |
| 59 | 3 | Calling Station vs CFR NLHE 6max | 192 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 60 | 1 | Aggressive 70 vs G5 | 193 | Aggressive 70 beat G5 | 20 | RequestedHandsComplete |
| 60 | 2 | CFR NLHE 6max vs Poker Sharingan | 194 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 60 | 3 | Calling Station vs NoRegrets | 195 | NoRegrets beat Calling Station | 20 | RequestedHandsComplete |
| 61 | 1 | Aggressive 70 vs Calling Station | 196 | Aggressive 70 beat Calling Station | 10 | FewerThanTwoPlayersWithChips |
| 61 | 2 | G5 vs Poker Sharingan | 197 | Poker Sharingan beat G5 | 20 | RequestedHandsComplete |
| 61 | 3 | CFR NLHE 6max vs NoRegrets | 198 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 62 | 1 | Aggressive 70 vs Poker Sharingan | 199 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 62 | 2 | G5 vs NoRegrets | 200 | NoRegrets beat G5 | 3 | FewerThanTwoPlayersWithChips |
| 62 | 3 | Calling Station vs CFR NLHE 6max | 201 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 63 | 1 | Aggressive 70 vs G5 | 202 | Aggressive 70 beat G5 | 20 | RequestedHandsComplete |
| 63 | 2 | CFR NLHE 6max vs Poker Sharingan | 203 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 63 | 3 | Calling Station vs NoRegrets | 204 | NoRegrets beat Calling Station | 20 | RequestedHandsComplete |
| 64 | 1 | Aggressive 70 vs Calling Station | 205 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 64 | 2 | G5 vs Poker Sharingan | 206 | Poker Sharingan beat G5 | 8 | FewerThanTwoPlayersWithChips |
| 64 | 3 | CFR NLHE 6max vs NoRegrets | 207 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 65 | 1 | Aggressive 70 vs Poker Sharingan | 208 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 65 | 2 | G5 vs NoRegrets | 209 | NoRegrets beat G5 | 20 | RequestedHandsComplete |
| 65 | 3 | Calling Station vs CFR NLHE 6max | 210 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 66 | 1 | Aggressive 70 vs G5 | 211 | G5 beat Aggressive 70 | 20 | RequestedHandsComplete |
| 66 | 2 | CFR NLHE 6max vs Poker Sharingan | 212 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 66 | 3 | Calling Station vs NoRegrets | 213 | NoRegrets beat Calling Station | 20 | RequestedHandsComplete |
| 67 | 1 | Aggressive 70 vs Calling Station | 214 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 67 | 2 | G5 vs Poker Sharingan | 215 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 67 | 3 | CFR NLHE 6max vs NoRegrets | 216 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 68 | 1 | Aggressive 70 vs Poker Sharingan | 217 | Aggressive 70 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 68 | 2 | G5 vs NoRegrets | 218 | G5 beat NoRegrets | 18 | FewerThanTwoPlayersWithChips |
| 68 | 3 | Calling Station vs CFR NLHE 6max | 219 | Calling Station beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 69 | 1 | Aggressive 70 vs G5 | 220 | Aggressive 70 beat G5 | 20 | RequestedHandsComplete |
| 69 | 2 | CFR NLHE 6max vs Poker Sharingan | 221 | Poker Sharingan beat CFR NLHE 6max | 20 | RequestedHandsComplete |
| 69 | 3 | Calling Station vs NoRegrets | 222 | Draw | 20 | RequestedHandsComplete |
| 70 | 1 | Aggressive 70 vs Calling Station | 223 | Aggressive 70 beat Calling Station | 20 | RequestedHandsComplete |
| 70 | 2 | G5 vs Poker Sharingan | 224 | G5 beat Poker Sharingan | 20 | RequestedHandsComplete |
| 70 | 3 | CFR NLHE 6max vs NoRegrets | 225 | NoRegrets beat CFR NLHE 6max | 20 | RequestedHandsComplete |

## Data files

- `games.csv` — every game with round, board, match/game ID, players, winner, hands, stacks.
- `standings.csv` — current standings.
- `results.json` — full machine-readable tournament state including seeds and attempt history.
- `runner.log` — timestamped execution log.

