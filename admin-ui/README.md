# Poker for bots UI

Local React client for the Admin BFF WebSocket service.

## Run locally

1. Start the BFF from `admin-bff/` as documented in its README. Configure `ADMIN_BOT_REGISTRY` there to enable match creation. The root `./scripts/dev.sh` command builds and registers the in-repo bots (`calling-station`, `aggressive-70`, `pbs-1`) and any optional external bots whose local artifacts are present.
2. From this directory, install dependencies and start Vite:

   ```sh
   npm install
   npm run dev
   ```

The UI connects to `ws://<current-hostname>:8080/ws`. When Vite is opened on a different host or port, set `VITE_ADMIN_WS` to the BFF WebSocket URL before starting the dev server, for example `VITE_ADMIN_WS=ws://127.0.0.1:8080/ws npm run dev`.

## Routes

- `/matches`: the match archive; each row includes every player and links to match/game detail and another dedicated `/games/new` match setup.
- `/bots`: the bot directory; header **Bots** opens player-style cards with each registered bot's avatar and brief description, and clicking a card opens a modal profile with full description, games played, wins, and links to the five most recent matches.
- `/games/new`: bot-only match setup.
- `/tournaments`: heads-up Swiss tournament setup and recent tournament archive; `/tournaments/:tournamentId` shows live standings and round-by-round pairings.
- `/play`: Play-with-bots setup, with the fixed human hero seat and one to five registered bot opponents.
- `/play/:gameId`: live play table for the local human seat.
- `/games/:gameId`: completed-hand viewer/replay.
- Legacy `/games` links redirect to `/matches`.

## Bots directory

The top bar shows **Matches**, **Bots**, and **Tournaments** next to **Play** and **+ New match**. `/bots` calls `bots.list` and renders every registered bot as a player-style card using the shared deterministic `BotAvatar` and its trimmed `description` (with fallback copy when absent). Clicking a card opens an accessible modal profile that calls `bots.get` for `bot_id`, shows the full description, games played, and wins, and lists up to five recent matches linking to `/matches/:matchId`. The modal closes on the close button, Escape, or backdrop click and exposes loading, error/retry, and no-recent-matches states.

## Tournaments

The **Tournaments** link in the top bar opens `/tournaments`. The setup page loads registered bots through `bots.list` and preselects every registered bot seat by default; the shared `BotPicker` lets the user remove or re-add seats. **Tournament type** defaults to **Swiss** (the only supported type), **Number of rounds** defaults to 3 with a 1–100 range, and the format is heads-up only. The preview shows players, games per round, 20 hands per game, 100 BB starting stacks, and 0.5 BB / 1 BB blinds. Submitting calls `tournaments.create` and navigates to `/tournaments/:tournamentId`.

The tournament detail page calls `tournaments.get`, refreshes on `tournaments.changed`/`games.changed` and while the event is queued or running, and shows status, round/game progress, standings (points, Buchholz, net chips in big blinds), and round-by-round heads-up pairings with byes, results, and links to each game's hand viewer. The tournaments page also lists recent tournaments from `tournaments.list` as an archive.

## Play with bots

The **Play** link in the top bar and the **Play with bots** link on the Matches page open `/play`. The setup screen groups registered `bots.list` entries by `bot_type` using the shared `BotPicker`, shows **You** as seat 01, requires 1–5 bot opponents (2–6 players), and defaults to a 100 BB starting stack with blinds at 0.5 BB / 1 BB. Play sessions have no max-hands setting and continue until the user leaves or fewer than two players have chips. Submitting calls `play.create`; the response token is stored in `sessionStorage` under `poker-play-token:<game_id>` and the browser navigates to `/play/:gameId`.

The live play page calls `play.subscribe`, renders the current snapshot with the shared `PokerTable` built through `src/play/liveFrame.ts`, and listens for targeted `play.updated` messages. The hero (**You**) is anchored in the bottom-middle seat, their own hole cards are face-up from `hero.hole_cards`, and opponents render face-down during active hands. On a hand result, opponent cards are revealed only for a showdown or all-in; fold wins keep them hidden. The table shows no street/current-hand summary or live action trail below it, and the centered legal controls sit directly under the table. Controls mirror `turn.legal_actions` through `src/play/playControls.ts` (`Fold`, `Check`, `Call <amount in BB>`, `Bet`/`Raise to` with the resulting street total entered and validated in big blinds and no separate All-in button), default postflop bets to half the pot clamped to the legal min/max, convert accepted big-blind totals to integer-chip `total` values in `play.act` with the current `request_id`, and disable while an action is in flight. Invalid/stale actions show the server error while keeping the pending turn recoverable.

After a hand settles, the result frame appears briefly and the table automatically requests `play.continue` to start the next hand while `pending_next_hand` is true; there is no `Next hand` button. The table view shows the current hand number, blinds, and opponents in its top-left corner, with **Live** and **History** tabs in the table view header: **History** replays completed hands in place with the shared `PokerTable` and `ReplayControls` (defaulting to the latest hand, loaded through `hands.get`, with `ArrowUp`/`ArrowDown` hand navigation), while the hidden Live panel stays subscribed and continues auto-advancing hands. The live table spans the full play stage width with no completed-hands side rail. The post-session game viewer remains available after leaving or ending the session and keeps the marked human (**You**) seat anchored in the bottom-middle position like the live table. `Leave table` calls `play.leave`, which folds a pending turn if needed and stops before the next hand with status `stopped`. Losing the WebSocket shows a reconnecting banner, disables controls without auto-folding, and `connection.reconnected` re-runs `play.subscribe` to restore the table and pending turn. If the token is missing from this browser, `/play/:gameId` shows an explicit missing-session state with links to `/play` and `/games/:gameId`.

Shared code used by both the viewer and Play flow lives in `src/poker/tableModel.ts`, `src/components/PokerTable.tsx`, `ChipStack.tsx`, `ActionTrail.tsx`, `HandSummaryRow.tsx`, `BotPicker.tsx`, and `src/hooks/useAdminSocket.ts`. Replay-only navigation stays in `src/viewer/ReplayControls.tsx`; play-specific state and controls stay under `src/play/`.

## Hand viewer

Opening a game (`/games/:gameId`) shows a table-centered replay viewer with a sticky right-side hand rail. When the snapshot includes a participant marked `is_human`, the viewer anchors that player (**You**) in the bottom-middle seat, matching Play-session table seating; bot-only games keep their existing seating. The viewer restores shareable `?hand=<n>&step=<n>` state, opens the first displayable hand at its preflop start frame, and loads hand summaries through bounded `hands.list` pages and per-hand `hands.get` detail reads. The selected hand's database-persisted UUID is shown in the viewer header (and exposed as `data-hand-uuid` on rail rows). Older links such as `/games/:gameId/hands/:handNumber` redirect to the canonical query route.

- `ArrowLeft` / `ArrowRight` (or the Previous/Next step buttons) move through public action and board frames; `Shift+ArrowLeft` / `Shift+ArrowRight` and the street controls jump between street boundaries.
- `ArrowUp` / `ArrowDown` select the previous/next hand in the right rail (clicking a row works too); `Home`/`End` work when the rail is focused. Arrow keys are ignored inside editable controls and with `Ctrl`/`Alt`/`Meta`.
- Playing cards use a 4-color deck: black spades, red hearts, blue diamonds, and green clubs, with suit-colored faces in the table, hand rail, and action trail.
- Board, pot, stacks, bets, folded/all-in markers, awards, and winners are derived from hand events using `BigInt` chip arithmetic in `src/hand/timeline.ts`. Completed hand details include revealed hole cards for every seat, shown face-up throughout replay, including older hands recovered from their stored seed. All displayed poker amounts — seat stacks, pot, staged street bets, awards, action-trail totals, hand-rail pots, blind levels, participant stack/delta readouts, and Play controls/result text — use big-blind units (for example `5 BB`, `0.5 BB`) while internal arithmetic stays in `BigInt` chips; street bets appear as chip stacks in front of each player with their big-blind amount, and when the next street is dealt those pending stacks combine into the pot. Hole cards and the seat box render in front of staged bet and award stacks so cards are never hidden behind chips. Redundant board-frame text such as "Turn dealt", preflop blind narration such as "Preflop start · Aggressive 70 A small blind 0.5 BB · G5 A big blind 1 BB", and sentence-style action narration such as "Aggressive 70 A raises to 3 BB" are omitted because the board and seat chip stacks show the street, blinds, and action; action-trail items use compact labels such as "Raise" and "Call". The community board row and callout slot reserve fixed layout space so the board and pot do not shift as actions change, and the top and bottom seats sit farther from the center so staged bet and award stacks have room clear of the board and hole cards while staying close to their seat boxes. Each seat reserves the full first row for the player identity, then shows larger face-up hole cards on the left with the stack amount and status markers (blinds, acting, folded, all-in, winner) beside them in a separate right-hand column at the same height. The dealer button sits on the table at the center-facing edge of the seat box (above bottom seats, below top seats), offset clear of hole cards and chip stacks. On the result frame, winning seats show a gold chip stack with their awarded amount instead of a center pot-award info box. The hand rail defaults to sorting by pot size (largest first) and can be switched to hand number. Each match page has a View hands button that opens `/matches/:matchId/hands`, where hands from every game in the match are aggregated, sorted by pot size by default, load older hands on demand, and link back to the game viewer at that hand.
- Live `hand.completed` events append completed hands without moving the current hand/step; reconnect refreshes the shell and loaded hand pages. Running, completed, stopped, failed, legacy, empty, and error states have explicit copy and retry actions where applicable.
- Every bot/player gets a deterministic local default avatar from `src/components/BotAvatar.tsx`. The same identity is reused in match setup, matches list rows, match results, game winners, participants, table seats, the hand rail, action/award rows, and historical fallback players. Every matches list row lists all players in that match, including players with zero game wins, ranked by games won with the match winner first; the match results overview shows the same standings on the match detail view.

## Unit tests

The pure timeline builder and navigation helpers are tested with Node's built-in test runner and TypeScript type stripping (Node 22.6+):

```sh
npm run test:unit
```

## End-to-end tests

Playwright drives the real stack (Vite UI, Admin BFF, calling-station and aggressive-70 bot executables, and an isolated SQLite database). From this directory, install dependencies and Chromium once, then run:

```sh
npm install
npx playwright install chromium
npm run test:e2e
```

The command builds the Rust binaries, starts both servers on dedicated ports (`18080` and `15173`), uses `.test-tmp/e2e.sqlite`, and stops the servers when finished. Browser coverage includes real-stack Tournaments navigation and heads-up Swiss tournament setup/completion/standings/byes plus Bots directory cards and modal profiles, hand selection/navigation and avatars, keyboard and street controls, revealed hole cards at seats, staged chip stacks combining into the pot, big-blind display of pot/bets/awards/blinds/rail pots and big-blind Play action inputs, removal of redundant "dealt" and action-narration labels, stable board/pot layout across action steps, mocked sessions over 100 hands, live `hand.completed` updates, legacy/failed/retry states, historical fallback avatars, and Play-with-bots setup, bottom-middle hero placement, hero-card privacy, live action controls, automatic next-hand flow, open-ended leave, missing-token state, graceful leave, and reconnect/resubscribe restoration. Failures leave a report in `playwright-report/` and artifacts in `test-results/`.

## Build

```sh
npm run build
npm run preview
```

The static build expects an Admin BFF at the same host on port 8080 unless `VITE_ADMIN_WS` is set at build time. Keep the BFF bound to localhost; this UI does not add authentication.
