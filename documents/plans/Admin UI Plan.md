# React Admin UI Plan

## Purpose

Build a small React admin interface for running and reviewing local poker bot games. The landing page lists persisted matches, and opening a match lists its games. Selecting a game opens its hand history. An operator can start a match by choosing registered bots and setting the match parameters.

This document is a plan only. It does not add a frontend, API, or matcher behavior.

## Current project baseline

- `poker-core` owns deterministic Hold'em rules and settlement.
- `matcher` coordinates multi-hand games and currently persists players, games, participants, hands, results, and event summaries in SQLite.
- `admin-bff/` now provides a local Axum WebSocket service at `ws://127.0.0.1:8080/ws`. It implements list/detail reads, bot listing, asynchronous game creation, and game subscriptions.
- The BFF uses the shared SQLite database and exposes structured public DTOs. IDs and chip quantities are decimal strings, and public history omits hole cards, executable settings, and legacy debug columns.
- The BFF supports list/detail snapshots and pushes `games.changed`, `game.updated`, and `hand.completed` events. Lists are capped at 100 and use numeric offset pagination.
- No `admin-ui/` frontend package exists yet.
- Bot executables live under `bots/`; `bots/calling-station` is the current minimal JSON Lines bot. Runtime agent objects are supplied to Matcher and are not persisted.
- There is no existing frontend package or root Cargo workspace.
- `matcher-implementation.zip` contains a snapshot of Matcher source. The checked-out `matcher/` crate is the source of truth for this plan.

## Goals

1. Use React for a browser-based admin UI.
2. Show a browsable, paginated or otherwise bounded list of games, including status and useful summary fields.
3. Open a game to inspect its participants, final/current stacks when available, and ordered hands.
4. Open an individual hand to inspect its board, button, outcome, and recorded action/event summary, while never exposing private hole cards from general history.
5. Start a game by selecting available bots and providing the number of hands, starting stack, blinds, and seed behavior.
6. Clearly show running, completed, stopped, and failed states, plus actionable start/run errors.
7. Keep poker rules and bot execution in Matcher/poker-core; React is a client of the BFF WebSocket boundary and does not implement poker logic.

## Out of scope for the first UI

- Playing a hand interactively as a human.
- Editing bot source, credentials, or executable launch commands in the browser.
- Authentication/authorization beyond the local deployment's existing access boundary; deployment security must be decided before exposing the service beyond localhost.
- Match controls beyond starting games. The BFF currently has no stop-game command.
- Replay with private cards, strategy analytics, tournaments, or real-money features.

## Proposed user flows

### Games front page

- Load a recent-first list of matches from `matches.list`, showing each match once without child games.
- Show every player in each match row, ranked by games won with the match winner at the top, and zero-win players still listed.
- Clicking a match opens `/matches/:matchId`, which loads `matches.get` and lists the games belonging to that match.
- On the match detail view, show a results overview that lists every player in the match with their game wins (zero included, winners ranked first) and labels how many games are decided.
- Each game row on the match detail view shows the game's winner name when the game is completed or stopped, with a pending or no-winner label otherwise.
- Count and paginate matches rather than individual child games.
- Show game ID, status, created/finished time, completed/requested hands, and available stop/failure summary. The list DTO does not include participant count; load it from game detail when needed or omit it from the list row.
- Support status filtering and a clear empty state.
- Provide a prominent **New game** action.
- Apply pushed updates while connected and refresh the list on `games.changed`; use a modest periodic refresh as recovery for dropped broadcast events. Stop periodic refresh when the page is hidden.

### Game detail and hand history

- Clicking a game on a match detail page opens `/games/:gameId`.
- Show game configuration, lifecycle status, participants, seats, and starting/final stacks or chip deltas where known.
- List hands in hand-number order with board, button, status, and compact outcome.
- Clicking a hand opens `/games/:gameId/hands/:handNumber` or an equivalent detail panel. Show the public board and persisted event/action summary in sequence.
- If a game has no completed hands, show an explicit in-progress, stopped, or failed state rather than an empty unexplained table.
- General live UI/API reads must not return hole cards. Completed-hand review in the local hand viewer may show revealed hole cards persisted at settlement (POK-43); in-progress hands, bot observations, and summaries remain hole-card-free.

### Start game

- Open a form from the front page.
- Load a selectable list of registered, launchable bots with stable IDs and display names. Implementation/version metadata is not currently returned by `bots.list`.
- Require at least two distinct bots. Show validation inline before submission.
- Collect requested hand count, starting stack, small blind, big blind, and a seed option. Prefer an automatically generated seed by default with an optional user-entered deterministic seed for reproducibility.
- Review the selected bots and settings before starting. On success, navigate to the new game detail page; on failure, retain the form and show a useful error.
- Do not allow arbitrary command strings to be entered as bot selections in this UI. Bot registration/launch configuration belongs to a separately controlled local setup path.

## Frontend structure

Add a dedicated frontend directory (suggested: `admin-ui/`) with its own `package.json`, lockfile, and build scripts. Keep the Rust crates independent; no root Cargo workspace is required.

Use React with TypeScript and a lightweight client-side router. Suggested routes:

```text
/matches                       match list / landing page
/matches/:matchId              match detail with its games
/games/new                     start-match form
/games/:gameId                game summary and hand list
/games/:gameId/hands/:number  hand detail
```

Organize the client around page components (`GameListPage`, `NewGamePage`, `GameDetailPage`, `HandDetailPage`), shared status/summary components, and a typed API client. Keep API data and loading/error/empty states explicit. Use ordinary semantic HTML controls, keyboard-accessible navigation, and responsive layouts. Avoid a heavy UI framework unless the existing project later establishes one.

## Existing BFF boundary

The BFF is implemented. The React client must use its WebSocket contract; do not add a parallel REST API for the initial UI. The browser must not connect directly to SQLite, execute bots, or contain database queries.

Connect to `/ws` and use version 1 command envelopes:

| Command | Payload / behavior |
| --- | --- |
| `games.list` | Optional `status`, bounded `limit`, numeric `offset`; returns recent-first summaries and `next_offset` |
| `matches.list` | Optional `status`, bounded `limit`, numeric `offset`; returns matches with their child games and `next_offset` |
| `matches.get` | `match_id`; returns that match record with its child games |
| `games.get` | `game_id` and optional bounded `hand_limit`; returns game, participants, up to the latest hands in chronological order, and `partial` |
| `bots.list` | Returns server-registered bot IDs, names, and player IDs |
| `games.create` | `bot_ids`, `hands`, `initial_stack`, `small_blind`, `big_blind`, and optional decimal-string `seed`; accepts promptly and returns queued game ID/status |
| `games.subscribe` | `game_id`; registers the connection and returns a current game snapshot |
| `games.unsubscribe` | `game_id`; stops pushed updates for that game |

Every client command has `protocol_version: 1`, `request_id`, `type`, and optional `payload`. Handle correlated `response` and `error` envelopes. Server pushes include `games.changed`, `game.updated`, and `hand.completed`; update the list after invalidation events and update an open game's detail from the snapshot/pushed data. Subscribe only after receiving the initial game snapshot to avoid missing progress. Use decimal-string IDs and chip values as strings in TypeScript; convert only for display-safe formatting, never through imprecise JavaScript number arithmetic.

The existing server already bounds list sizes, validates game settings and registered bot IDs, and returns stable error codes. Keep the UI aligned to the implemented envelope and command names rather than the earlier proposed `/api/v1/...` routes. The backend owns bot launch configuration through `ADMIN_BOT_REGISTRY`; the UI sends bot IDs only.

One browsing gap remains: `games.get` returns at most 100 hand summaries and has no offset/cursor parameter. The UI can browse all hands only for games with 100 or fewer hands. Before claiming complete history browsing for larger games, add bounded hand pagination to the BFF (for example `hand_offset` plus `next_hand_offset`, or a dedicated `hands.list` command) and cover it in the protocol. Until then, show a clear “showing latest 100 hands” message when the result reaches the limit.

Game creation is asynchronous: show the queued response immediately, navigate to the new game, then subscribe and render lifecycle/progress updates. Disconnecting from the socket does not stop the match. The current service binds to localhost by default and has no authentication; keep the deployment local until an explicit auth/deployment boundary is designed.

## Data and state requirements

- Render the service's `queued`, `running`, `completed`, `stopped`, and `failed` states. The current BFF normally transitions queued → running → completed/failed; keep stopped available for the public contract and future stop support.
- Game detail returns an explicit `partial` flag for queued/running games, participant stack snapshots when available, and up to `hand_limit` recent public hands in chronological order. Legacy debug-only hand rows may be omitted.
- Use offset pagination for the games list. `games.get` bounds `hand_limit` to at most 100 but has no hand offset; a first UI pass must disclose that it shows only the latest 100 hands when applicable. Full unbounded game history requires a BFF pagination follow-up.
- Public hand results include the structured public summary and sanitized event/action data without hole cards. Do not add a client-side debug/history mode.
- Bot choices resolve to server-side registrations. The current `bots.list` response contains ID, name, and player ID.
- Seed can be entered as a decimal string or omitted for server generation; game detail currently includes the stored seed.
- Surface failure copy safely. The BFF intentionally provides sanitized execution failure text while detailed diagnostics remain in server logs.

## Implementation phases

1. **Scaffold React.** Add `admin-ui/` with TypeScript, a lightweight router, a typed WebSocket client, shared layout, and explicit loading/error/empty states.
2. **Build game browsing.** Implement recent-first list, status filtering, offset pagination, game detail, participant summary, hand history, and public hand rendering from `games.get` snapshots. Clearly label the latest-100 limit for longer games.
3. **Add real-time updates.** On game detail, request `games.get`, then `games.subscribe`; apply `game.updated` and `hand.completed` pushes, refresh on `games.changed`, and unsubscribe/close cleanly on navigation. Reconnect with a fresh snapshot and subscription after socket loss.
4. **Build game creation.** Load `bots.list`, validate at least two unique selections, collect hands/stack/blinds/optional seed, send `games.create`, and navigate to the queued game. Keep form values when a correlated error arrives.
5. **Integrate and document.** Add local frontend development/build commands and configure either same-origin static serving or a development proxy to `/ws`. Keep the production service local-only unless authentication is added.
6. **Extend BFF history pagination if needed.** Add a bounded hand offset/cursor to `games.get` or a `hands.list` command so the UI can browse every hand in games longer than 100 hands.
7. **Record other backend follow-ups separately.** The current BFF has no stop-game command, has no per-decision bot deadline, and cannot resume games after a crash. These do not block the first browsing/start UI; expose status accurately and do not imply stop, timeout, or resume controls exist.

## Verification plan for implementation

- Exercise protocol envelopes and correlated errors for each UI command against the running BFF.
- Exercise the list with empty, filtered, and multi-page results; exercise game detail with queued/running/completed/failed status, legacy games with omitted hand rows, and games at/over the 100-hand summary limit.
- Verify the UI displays hand boards/actions in the order supplied and never renders hidden-card data.
- Verify pushed `games.changed`, `game.updated`, and `hand.completed` events update list/detail views and that reconnect restores current state.
- Exercise bot selection and game creation, including invalid settings and unknown/duplicate bots.
- Build the React app and check keyboard navigation and narrow-screen layout.

## Acceptance criteria

- The React landing page lists persisted games and clearly displays each game's state and progress.
- Selecting a game shows its participants and browsable ordered hand history; selecting a hand shows public hand details.
- The user can start a game by selecting at least two registered bots and setting valid match parameters.
- The UI uses the implemented versioned WebSocket contract, while Matcher/poker-core remain responsible for bot execution, game progression, legality, and settlement.
- Running and failed games have clear status/error feedback, and no UI/API history response exposes private hole cards.
- The frontend and BFF have documented local run/build instructions.

## Open decisions for implementation

- Should the first version add player/bot search beyond the BFF's existing status filter and offset pagination?
- Should the games list refresh on `games.changed` alone, or also refresh periodically as a recovery path for dropped broadcast events?
- What registered bots should be enabled in the local `ADMIN_BOT_REGISTRY` for the intended deployment?
