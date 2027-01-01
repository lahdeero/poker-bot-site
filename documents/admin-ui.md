# Admin UI

`admin-ui` is the React + Vite client for the Admin BFF. It provides the match archive and match setup, bot directory, completed-hand replay viewer, live Play-with-bots table, and tournament setup/results. It does not add authentication or poker rules.

See [`../admin-ui/README.md`](../admin-ui/README.md) for local development, build, unit-test, and Playwright commands. This document summarizes routes, code layout, and display conventions.

## Routes

| Route | Page | Purpose |
| --- | --- | --- |
| `/`, `/matches` | Matches archive | List matches with every player ranked by games won; create matches; filter/paginate. |
| `/matches/:matchId` | Match detail | Results overview plus child games; links to match hands and game viewers. |
| `/matches/:matchId/hands` | Match hands | Combined hand browsing for a match. |
| `/games/new` | New match setup | Choose registered bots and settings; calls `matches.create`. |
| `/bots` | Bot directory | Cards for registered bots with modal profiles from `bots.get`. |
| `/tournaments` | Tournament setup/archive | Configure heads-up Swiss tournament and view recent tournaments. |
| `/tournaments/:tournamentId` | Tournament detail | Live standings and round-by-round pairings/results linked to games. |
| `/play` | Play setup | Pick 1-5 bot opponents against the fixed human **You** seat. |
| `/play/:gameId` | Live Play table | Token-scoped live table with automatic next-hand flow and History replay. |
| `/games/:gameId` | Hand viewer | Replay completed public hands for a game. |
| `/games/:gameId/hands/:handNumber` | Redirect | Legacy hand link redirecting to `?hand=&step=` query state. |
| `/games` | Redirect | Redirects to `/matches`. |

## Source layout

```text
admin-ui/src/
|-- main.tsx                    Router, Matches/Match/NewGame pages, app composition
|-- api.ts                      AdminSocket client, reconnect, request/response typing, DTO types
|-- hooks/useAdminSocket.ts     Shared socket hook and reconnect handling
|-- components/                 Layout/Shell, PokerTable, ChipStack, ActionTrail, HandSummaryRow,
|                               BotPicker, BotAvatar, PlayingCard
|-- bots/BotsPage.tsx           Bot directory cards and profile modal
|-- viewer/                     GameViewer, HandRail, MatchHands, ReplayControls
|-- play/                       PlaySetupPage, PlayPage, PlayControls, PlayHistory, liveFrame,
|                               playControls, session token storage
|-- tournaments/                TournamentsPage, TournamentPage
|-- poker/tableModel.ts         Shared table rendering model for viewer and Play
|-- hand/timeline.ts            BigInt hand frame/step/timeline derivation from events
|-- style.css                   UI styling
```

Pure tests live in `admin-ui/tests/` (`timeline.test.ts`, `play.test.ts`); Playwright specs live in `admin-ui/e2e/` with a mock backend for deterministic cases and a real-stack spec for tournaments. Build scripts live in `admin-ui/package.json`.

## WebSocket client and data flow

`AdminSocket` connects to `VITE_ADMIN_WS` or, by default, `ws://<current-hostname>:8080/ws`. It sends Protocol v1 requests with generated `request_id`s, resolves matching `response`/`error` envelopes, times out requests after 12 seconds, and automatically reconnects after loss. It emits local `connection.lost` and `connection.reconnected` events so pages can refresh or re-subscribe. Pages react to `games.changed`, `tournaments.changed`, `game.updated`, `hand.completed`, and `play.updated` events.

The UI talks only to the BFF. Bot launch settings, credentials, database paths, and private hand data never reach the browser. All poker amounts are stored as decimal strings/BigInt and converted for display.

## Main flows

### Matches and new match setup

The archive calls `matches.list` with status filters and 25-row pagination, refreshing on `games.changed` and periodically while visible. Each match row shows every player ranked by game wins (winner first); opening a match shows the same standings, overview metrics, and child games with winner names and status. `/games/new` calls `bots.list`, groups entries by `bot_type` through the shared `BotPicker`, requires at least two selected bots (1-100 games, 1-100000 hands per game, positive big-blind stack input, optional unsigned seed), and submits `matches.create` with blinds `1`/`2`. The UI label "Number of games" maps to `matches.create.games`.

### Hand viewer

`/games/:gameId` shows a table-centered replay with a sticky right-side hand rail:

- Loads bounded `hands.list` pages and per-hand `hands.get` detail; restores shareable `?hand=<n>&step=<n>` state and defaults to the first displayable hand at preflop start.
- Displays the selected hand's persisted UUID in the viewer header (and `data-hand-uuid` on rail rows).
- Steps through public action and board frames (`ArrowLeft`/`ArrowRight`, Previous/Next buttons), jumps street boundaries (`Shift+Arrow*` or controls), and selects hands (`ArrowUp`/`ArrowDown`, `Home`/`End`, or rail click).
- Replays seats, stacks, revealed hole cards, staged street bet chip stacks, board, pot, action context, and awards. Pending street bets remain in front of players and merge into the pot on the next street.
- Uses `BigInt` chip arithmetic in `hand/timeline.ts`; all displayed poker amounts use big-blind units (`5 BB`, `0.5 BB`). Cards use a 4-color deck (black spades, red hearts, blue diamonds, green clubs).
- Handles live `hand.completed` updates, reconnect refreshes, and explicit loading/empty/legacy/error states.
- When a participant has `is_human`, anchors that **You** seat bottom-middle like the live Play table; bot-only games keep their seating.

### Bot directory

`/bots` calls `bots.list` and renders player-style cards with the shared deterministic `BotAvatar` and trimmed description (fallback copy when absent). Clicking a card opens an accessible modal that calls `bots.get` for full description, games played, wins, and up to five recent match links, with loading/error/retry/no-recent states.

### Play with bots

`/play` uses `bots.list` grouped by `bot_type`, shows **You** as seat 01, requires 1-5 bot opponents (2-6 players), and defaults to a 100 BB stack with 0.5 BB / 1 BB blinds. `play.create` returns a per-session token stored in `sessionStorage` under `poker-play-token:<game_id>`.

`/play/:gameId` calls `play.subscribe`, renders full snapshots through `poker/tableModel.ts` + `components/PokerTable.tsx`, and listens for targeted `play.updated` messages:

- Hero (**You**) is anchored bottom-middle with face-up cards from `hero.hole_cards`; opponents are face-down during active hands. Result frames reveal opponent cards only after showdown/all-in; fold wins keep them hidden.
- Legal controls under the table mirror `turn.legal_actions` (`Fold`, `Check`, `Call`, `Bet`/`Raise to` with street total entered in big blinds; no separate All-in button). Postflop bets default to half pot clamped to legal min/max; accepted big-blind totals convert to integer-chip `total` in `play.act`. Controls disable while an action is in flight; invalid/stale actions show server errors while keeping the turn recoverable.
- After a hand settles the result frame appears briefly and the UI automatically sends `play.continue` when `pending_next_hand` is true; there is no manual Next hand button.
- Table header shows hand number, blinds, opponents, and **Live**/**History** tabs. History replays completed hands in place via `hands.get` with `ArrowUp`/`ArrowDown` navigation while Live continues underneath. There is no completed-hands side rail.
- `Leave table` calls `play.leave` and preserves completed hands. Losing the socket shows a reconnecting banner, disables controls without auto-folding, and re-subscribes on `connection.reconnected`. Missing tokens show an explicit missing-session state.

### Tournaments

`/tournaments` preselects all registered bots with `BotPicker`, offers Swiss type (only supported type) and 1-100 rounds (default 3), previews the 20-hand/100 BB setup, submits `tournaments.create`, and lists a recent archive. `/tournaments/:tournamentId` calls `tournaments.get`, refreshes on `tournaments.changed`/`games.changed` while active, and shows status, progress, standings (points, Buchholz, net chips in BB), and round pairings with byes, results, and links to each game's viewer.

## Shared presentation conventions

- Every bot/player uses a deterministic local default avatar from `components/BotAvatar.tsx` across setup, archive, results, participants, seats, rails, and awards, including historical fallback players.
- Shared table logic/components (`poker/tableModel.ts`, `PokerTable`, `ChipStack`, `ActionTrail`, `HandSummaryRow`, `BotPicker`, `useAdminSocket`) are reused by the viewer and Play flow.
- Completed-hand details include revealed hole cards for every seat for local review, including older hands recovered by the BFF; live Play snapshots never include in-progress opponent cards.
- Terminology follows [`../GLOSSARY.md`](../GLOSSARY.md): Match for the user-facing grouping, Game for an individual stored multi-hand session.

## Tests and build

```sh
cd admin-ui
npm run test:unit   # pure timeline/navigation helpers using Node test runner
npm run test:e2e    # Playwright against real Vite + BFF + bots with isolated SQLite
npm run build       # tsc --noEmit && vite build
npm run preview
```

The Playwright real stack starts its own BFF and Vite on dedicated ports (`18080`, `15173`) and uses `.test-tmp/e2e.sqlite`; mocked specs cover deterministic edge cases. Test coverage includes tournament navigation/setup/completion, bots directory, hand viewer controls/avatars/privacy/reveal/layout, Play setup/controls/auto-next/leave/reconnect, and legacy/error states.
