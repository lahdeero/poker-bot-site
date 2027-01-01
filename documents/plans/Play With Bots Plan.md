# Play With Bots Plan

## Goal

Add a **Play** entry point next to **New match** that lets the local user take a human seat against selected registered bots. The flow includes an opponent-selection screen and a live table where the user sees only their own hole cards, chooses legal actions on their turn, sees hand results, and can leave the table. Organize the React code first so the live table and the completed-hand viewer share table rendering, cards, avatars, chips, action trail, and hand-picker code instead of duplicating them.

This document is a plan only. It does not implement the feature or change existing bot protocol behavior.

## Current baseline

- The Admin UI top bar (`admin-ui/src/components/Layout.tsx`) links to Matches and `+ New match`. `/games/new` (`admin-ui/src/main.tsx`, `NewGamePage`) groups `bots.list` entries by `bot_type`, lets the user add/remove registered bot seats, and starts bot-only games through `matches.create` or `games.create`.
- Every game worker in `admin-bff/src/main.rs` builds `matcher::GamePlayer` entries with `ProcessAgent` (subprocess bots). `matcher::play_game` calls each agent synchronously through `PlayerAgent::choose_action(&PlayerObservation)`, applies the returned `Action`, records each completed hand, then continues to the next hand without pausing.
- `PlayerObservation` already contains everything a human turn needs without exposing hidden state: `view` (`poker_core::public_view(Some(actor))`, which includes only that actor's hole cards), `legal_actions`, and public `hand` context (hand number, button, blinds, starting stacks, ordered actions).
- Live BFF updates are broadcast to every subscriber of a game (`game.updated` with public state after each decision, `hand.completed` after settlement). The broadcast channel cannot carry a player's private hole cards.
- The hand viewer is split into `admin-ui/src/hand/timeline.ts`, `admin-ui/src/viewer/GameViewer.tsx`, `PokerTable.tsx`, `ReplayControls.tsx`, `HandRail.tsx`, `MatchHands.tsx`, plus `components/BotAvatar.tsx` and `components/PlayingCard.tsx`.
- `PokerTable` currently depends on `HandTimeline` plus a replay `HandFrame`. `ReplayControls` owns both replay navigation and the action trail. `HandRail` and `MatchHands` duplicate hand-summary row markup. `NewGamePage`, `GameViewer`, `MatchHands`, and `MatchesPage` each construct their own `AdminSocket`.
- `matcher` has no cooperative stop or between-hands pause; a game runs until the requested hand count or until fewer than two players have chips.

## Scope

### In scope

- A **Play** button in the top bar next to **+ New match**, plus a matching call-to-action on the Matches page, opening `/play`.
- A **Play setup** screen where the user is the fixed hero seat and selects one or more registered bots as opponents, reusing the existing bot-group/seat stepper behavior.
- A **live play table** route `/play/:gameId` with:
  - public table state updated after every action and street change,
  - the hero's own hole cards face-up and opponents' hole cards hidden until the hand is settled,
  - turn prompt and legal-action controls (`Fold`, `Check`, `Call`, `Bet`/`Raise` with decimal-string amount, `All-in` where legal),
  - current-hand action trail,
  - hand result view and an explicit next-hand step,
  - leave/end-session action, error/retry states, and reconnect/resume of a pending turn.
- New BFF commands and targeted delivery for a human player, built on a `HumanAgent` that implements matcher's `PlayerAgent` and blocks on a pending human decision instead of a bot subprocess.
- Small matcher additions for a between-hands gate and graceful player-leave stop reason, with no behavior change for existing bot-only games.
- A shared React component/model refactor so the viewer and live play table render the same table primitives, and setup/selector components are shared with New match.
- Tests, README/docs, and glossary updates.

### Out of scope

- Changes to Protocol v1 bot messages or bot behavior. Bots keep receiving the existing `decision_request` shape and remain unaware that another seat is human.
- Authentication, accounts, remote multiplayer, multiple human seats, or a public deployment boundary. Play uses a localhost-only session token as a capability.
- Resuming a play session after the BFF process restarts. Like existing games, in-progress workers are not persisted; completed hands remain in SQLite and reviewable.
- Live replay controls for the in-progress hand (stepping backward while the hand is live) and mid-hand undo/edit. The existing game viewer remains the completed-hand replay surface.
- A full visual redesign of the Admin UI.

## Shared React architecture

Do this refactor first so the live play feature builds on shared pieces and viewer behavior is protected by existing tests.

### Shared table model

Move the table-facing types out of replay-only ownership:

- Create `admin-ui/src/poker/tableModel.ts` (or keep the file under `src/hand/` if preferred, but one import path for both surfaces) with:
  - `TablePlayer` (`playerId`, `seat`, `name`),
  - `TableFrame` containing the render state currently in `HandFrame`: street/frame kind, board, stacks by player, street contributions, pot, folded/all-in sets, blinds, actor, action result, awards/winners, result flag, description,
  - `TableModel` containing `players`, `buttonPlayerId`, `smallBlind`, `bigBlind`, `holeCards` keyed by player ID, and `frame`.
- `hand/timeline.ts` continues to build replay frames, but returns frames typed as `TableFrame` and exposes a small adapter from `(timeline, frame)` to `TableModel`.
- Add `admin-ui/src/play/liveFrame.ts` with a pure `buildLiveTableModel(playState, names)` that maps the BFF live snapshot to the same `TableModel`. Use `BigInt`/decimal-string parsing from `hand/timeline.ts`; never use `Number` for chips.
- Rename/generalize `PokerTable` props to accept `TableModel` instead of `HandTimeline` + `HandFrame`. It only reads the model and remains a pure presentation component.

### Shared components and hooks

- `components/PokerTable.tsx` (moved from `viewer/`): shared table stage used by both `GameViewer` and `PlayPage`. Keep `PlayingCard`, `BotAvatar`, seat markers, staged bet stacks, pot/board layout, awards, and reveal behavior. A `holeCards` entry absent for a seat renders face-down placeholders as it already does.
- `components/ChipStack.tsx`: extract the repeated chip-stack markup used for staged bets and awards.
- `components/ActionTrail.tsx`: extract the action-trail rendering and `trailTitle`/`trailDetail` helpers from `ReplayControls`. It accepts frames, active index, `onSelect?` (undefined for live read-only mode), names, and bots. `ReplayControls` keeps previous/next step and street navigation and composes `ActionTrail`.
- `components/StreetTabs.tsx` if street tab markup is shared; live play may only show a read-only current-street label unless it reuses tabs as view-only.
- `components/HandSummaryRow.tsx`: extract the hand-summary row (number, winners/avatars, board cards, pot) from `HandRail` and `MatchHands`; both use the shared component. The live play page can reuse it in a read-only completed-hands list.
- `components/BotPicker.tsx`: extract `botGroupName`, `BotGroupCard`, bot grouping, and the add/remove seat stepper from `NewGamePage`; use it in both `NewGamePage` and `PlaySetupPage`.
- `hooks/useAdminSocket.ts`: extract socket creation/cleanup and reconnect event handling currently duplicated across pages. Keep a single socket per page as today.
- Keep `viewer/GameViewer.tsx`, `viewer/HandRail.tsx`, `viewer/MatchHands.tsx`, and `viewer/ReplayControls.tsx` as viewer controllers. New `play/PlaySetupPage.tsx`, `play/PlayPage.tsx`, and `play/PlayControls.tsx` own play-specific state and controls.

### Refactor guardrails

- The first commit/phase must be behavior-preserving for existing viewer routes and New match. Existing unit and Playwright tests should pass before adding play routes.
- Do not move unrelated match pages out of `main.tsx` as part of this feature unless needed for imports; keep the refactor narrow to table/shared components and hooks.
- Preserve the existing CSS classes and `data-testid`/`data-*` hooks used by current e2e tests (`table-pot`, `seat-stack-*`, `hole-cards-*`, hand rows, etc.), or update tests intentionally in the same phase.

## UX design

### Entry points

- `Layout.Header` nav: add `Play` immediately before/next to `+ New match`, routing to `/play`. Use a visually distinct button style consistent with existing header/button classes and an accessible label.
- Matches page heading: add a secondary `Play with bots` link next to `Start a match` pointing to `/play`.
- Route table in `main.tsx`:
  - `/play` -> `PlaySetupPage`
  - `/play/:gameId` -> `PlayPage`

### Play setup (`/play`)

The screen is the opponent-selection step requested by the task.

- Heading: `Play with bots`, with copy such as "Take a seat against registered local bots."
- **Your seat**: a fixed hero card showing the shared human avatar/name (`You`) and seat position. The user always occupies one seat; bots fill the remaining seats.
- **Choose opponents**:
  - Load `bots.list` and group by `bot_type` exactly like New match.
  - Use the shared `BotPicker` group cards: avatar, group name, registered seat count, and `-` / count / `+` controls. Selecting a group adds an available registered seat; removing takes one back.
  - Require at least one opponent and cap the table at six players total (hero + up to five bots). If fewer than one registered bot exists, show the existing "No bots registered" empty state with guidance to configure `ADMIN_BOT_REGISTRY`.
  - Show selected seats as a summary (`You`, then each selected bot seat in seat order).
- **Session settings** (compact, sensible defaults):
  - Starting stack: 100 BB (200 chips at 1/2), editable using the same validation as New match.
  - Open-ended session: no max-hands setting; play continues until the user leaves or fewer than two players have chips.
  - Blinds: keep 1 / 2 fixed for this flow unless a compact control is added; reuse the same decimal/stack validation.
- Primary button: `Take a seat` (enabled with >= 1 opponent).
- Submitting calls `play.create` with selected bot IDs and settings, stores the returned session token in `sessionStorage` keyed by `game_id`, and navigates to `/play/:gameId`.
- If the token is missing on `/play/:gameId` (for example a shared link or cleared storage), show a clear "Play session not found in this browser" state with links to `/play` and the game's completed-hand viewer `/games/:gameId`.

### Live table (`/play/:gameId`)

- Header: `Play` breadcrumb/context, hand number, blinds, hero name vs opponents, connection status, and `Leave table`.
- Main stage: shared `PokerTable` driven by the live `TableModel`:
  - hero hole cards face-up (`playState.hero.hole_cards`),
  - opponent hole cards omitted by the server and rendered face-down,
  - stacks, street bets, pot, board, button/blind markers, folded/all-in/acting markers, and winner/award state all update from server pushes.
- Below the table:
  - Current-street label and shared read-only `ActionTrail` for the current hand, auto-scrolled to the latest action.
  - `PlayControls`:
    - While waiting for bots or between states: status copy such as `Waiting for Aggressive 70 A…`.
    - On the hero's turn: show the turn prompt and enable only legal controls from `turn.legal_actions`:
      - `Fold` when `can_fold`,
      - `Check` when `can_check`,
      - `Call <to_call>` when `can_call` (show amount in big-blind/chip units; wire `to_call` as decimal string),
      - `Bet` when the current street bet is zero and `min_raise_to`/`max_raise_to` are present; `Raise to` otherwise. The input is the player's **resulting street total** (matching poker-core and Protocol v1), prefilled to the minimum, bounded by min/max, parsed as a decimal string; offer quick controls for min, max, and all-in if useful.
      - Submit sends `{ kind, total? }` with `total` as a decimal string. `Check`/`Fold`/`Call`/`All-in` omit `total`.
    - Disable controls while an action request is in flight; show the server error if rejected and re-enable from the refreshed legal actions.
    - Never derive legality only in the browser; controls mirror `legal_actions`, and the server/matcher/poker-core remain authoritative.
- **Hand result and next hand**:
  - After the hand settles, show the shared result frame (awards/winners, board, revealed cards per the completion payload) and a `Next hand` button (plus `Leave table`). The table stays on the result until the next hand is requested.
  - The server pauses at the between-hands gate; `Next hand` sends `play.continue` and the next hand starts. If hero bust or fewer than two players have chips ends the session, show a session summary with links to view hands and matches instead of `Next hand`.
- **Completed hands**:
  - Show a compact `Hands played` list using the shared `HandSummaryRow`, updated from completed-hand snapshots/events. Selecting a hand opens the in-session History tab replay (see the follow-up below); the game viewer at `/games/:gameId` remains available after leaving or ending the session.
- **Leave table**:
  - Confirm or immediately call `play.leave`, then navigate to the game viewer or matches. Server behavior is defined below; completed hands stay reviewable.
- **Responsive/accessibility**:
  - Table scales/stack controls as in the viewer; action buttons are touch-sized; focus moves logically to controls on the hero's turn without stealing focus while typing an amount; live region announces turn/street/result changes; respect reduced motion.

## Live state and BFF protocol

Keep Protocol v1 messages (`protocol_version: 1`, `request_id`, `response`/`error` envelopes, decimal-string IDs/chips) and the localhost-only boundary. Reuse existing game rows/players/match storage so played games appear in the existing archive and completed hands use the existing persistence and viewer.

### `HumanAgent` and targeted play channel

- Add a BFF-side `PlaySession` registry in `AppState`, keyed by `game_id` (or opaque `play_id`), containing:
  - the capability token created for the session,
  - the human player ID/name/seat,
  - the latest `PlayState` snapshot,
  - an optional pending turn (`request_id`, legal actions, observation snapshot),
  - a channel to deliver the human action/leave/continue outcome to `HumanAgent`,
  - a set of subscriber senders (per WebSocket connection) for targeted pushes.
- Implement `HumanAgent` as `impl PlayerAgent`:
  - On `choose_action`, build a `PlayState` snapshot from `PlayerObservation` and store/emit the pending turn.
  - Block on the session channel for `Act(Action)`, `Leave`, or cancellation. Validate the submitted action shape against the observation's legal action bounds before returning it; matcher/poker-core still apply authoritative validation.
  - Do not write private observations to the global `events` broadcast channel.
- Update the WebSocket handler so a connection subscribed to a play session receives targeted `play.updated` snapshots through an `mpsc` sender, merged into its `tokio::select!` loop. The global `broadcast` channel continues for existing public `game.updated`/`hand.completed`/`games.changed` events and other clients; it must never carry in-progress hole cards. Only a socket that presented the matching play token for that game receives targeted play snapshots.
- On every human turn, after every bot decision (using the next observation or a repository/agent update hook), and at hand transitions, publish a fresh full snapshot. Full snapshots avoid incremental ordering bugs and make reconnect/resume simple.

### Play state DTO

Use one full snapshot type so the client can rebuild after reconnect and adapt to `TableModel` without special cases:

```json
{
  "game_id": "42",
  "match_id": "17",
  "status": "running",
  "human_player_id": "1000001",
  "hand_number": "3",
  "hand_id": "3",
  "button_player_id": "201",
  "small_blind": "1",
  "big_blind": "2",
  "street": "flop",
  "board": ["As", "7h", "2c"],
  "pot": "12",
  "players": [
    {
      "player_id": "1000001",
      "name": "You",
      "seat": 0,
      "stack": "188",
      "street_contribution": "0",
      "total_contribution": "12",
      "folded": false,
      "all_in": false,
      "is_human": true
    }
  ],
  "starting_stacks": [{ "player_id": "1000001", "seat": 0, "stack": "200" }],
  "actions": [{ "street": "preflop", "player_id": "201", "kind": "raise_to", "total": "6" }],
  "hero": { "player_id": "1000001", "hole_cards": ["Kh", "Qd"] },
  "turn": {
    "request_id": "play-42-hand-2-turn-5",
    "legal_actions": {
      "to_call": "4",
      "can_fold": true,
      "can_check": false,
      "can_call": true,
      "min_raise_to": "8",
      "max_raise_to": "188"
    }
  },
  "result": null,
  "pending_next_hand": false
}
```

- `turn` is non-null only while waiting for the human. `result` carries awards/winners and revealed completed-hand cards when a hand has settled; otherwise null.
- `hero.hole_cards` is the only hole-card data in an active-hand snapshot. Opponent hole cards are absent until the hand is settled. Completed-hand detail follows the existing completed-hand reveal rules for local review.
- Reuse existing `HandContext`/`Observation` serialization helpers and `card_code`, and keep public action kind/`total` semantics identical to `hand_context_json`.
- Include a `hand_result`/completed hand summary or reuse the completed hand detail shape for the result view; do not persist any new in-progress hand state.

### Commands

#### `play.create`

Payload:

```json
{
  "bot_ids": ["calling-station-a", "aggressive-70-a"],
  "initial_stack": "200",
  "small_blind": "1",
  "big_blind": "2",
  "seed": "123"
}
```

- `bot_ids` is required, unique, resolved from `ADMIN_BOT_REGISTRY`, with `1..=5` entries (2–6 players including hero). Reuse existing registry/game validation and extract shared helpers with `create_game`.
- Play sessions are open-ended: there is no max-hands setting. `hands` is ignored if a legacy client sends it, and the session continues until the user leaves or fewer than two players have chips. Stack/blinds use the same positive/BigInt/decimal-string checks; seed optional and auto-generated as today.
- Allocate a human player ID that does not collide with any registry bot or stored player (for example a reserved high range or the smallest unused positive ID), with name `You`. Reserve a single-game match/game row through the existing storage flow (`players`/`game_players`/`games`) so archive queries work unchanged.
- Start a game worker whose seat 0 is `HumanAgent` and remaining seats are `ProcessAgent`s from the selected registry entries. Assign seats deterministically (hero seat 0, bots in selected order; button rotation remains `poker-core`'s job).
- Response: `{ accepted: true, game_id, match_id, play_id, player_id: "1000001", token: "<opaque-high-entropy-token>" }`. Return the token only in this response.

#### `play.subscribe`

Payload `{ "game_id": "...", "token": "..." }`.

- Validate the game exists and the token matches the session token; otherwise structured `not_found`/`forbidden` errors.
- Register the connection for targeted `play.updated` pushes for that game and immediately return `{ "state": <PlayState> }` so refresh/reconnect restores the table and any pending turn.
- `play.unsubscribe` removes the connection from the play session without stopping the game.

#### `play.act`

Payload:

```json
{
  "game_id": "42",
  "token": "...",
  "request_id": "play-42-hand-2-turn-5",
  "action": { "kind": "raise_to", "total": "8" }
}
```

- Validate token, session, and that `request_id` matches the current pending human turn. Reject stale/duplicate requests with explicit `stale_turn` (or `no_pending_turn`) without corrupting the game.
- Parse `action` with the same semantics as `parse_decision_response` (shared helper): `fold`, `check`, `call`, `all_in`, `bet` with `total`, `raise_to` with `total`; `total` must be a decimal string and within legal bounds. Respond with a request-level `error` (`invalid_action`) on failure and re-send the current state; keep the pending turn open.
- On success, deliver the action to `HumanAgent` and return `{ accepted: true }`. The subsequent state update/action application is pushed as `play.updated`.

#### `play.continue`

Payload `{ "game_id": "...", "token": "..." }`.

- Release the between-hands gate to deal the next hand. Return `{ accepted: true }` or an error if not at a hand boundary/session is ended.

#### `play.leave`

Payload `{ "game_id": "...", "token": "..." }`.

- Mark the session leaving. If a human action is pending, resolve it as `Fold` so the current hand can finish; if waiting at a hand boundary, stop immediately. The game then stops before the next hand with a new `StopReason::PlayerLeft` (stored status `stopped`, completed hands preserved) and emits normal `game.updated`/`games.changed` events. Return `{ accepted: true }`.
- Browser navigation/unsubscribe alone does not mark leave; the session stays paused at the pending turn so a refresh can resume.

### Matcher additions

Keep existing bot-only behavior unchanged:

- Add a defaulted between-hands hook on `MatchRepository` (for example `fn before_hand(&self, game_id: i64, next_hand_number: u32) -> Result<HandControl, String> { Ok(HandControl::Continue) }`, with `Continue`/`Leave`). Call it before starting each hand after the first (or before every hand for simplicity). `SqliteRepository` and existing test repositories use the default no-op; `admin-bff`'s `BroadcastRepository` blocks on the `PlaySession` gate only for human games.
- Add a defaulted/cooperative leave signal for agents (for example a `PlayerAgent` method returning an optional stop request, or a small `AgentDecision` wrapper) so `HumanAgent` can request stopping after the current hand settles. When set, `play_game` records the completed hand, stops the loop, and returns `StopReason::PlayerLeft`; BFF persists the game as `stopped` without a failure message. Do not report leave as `failed`.
- Ensure an agent error or leave does not leave a partially applied hand unpersisted; finish the current hand normally after a pending-turn `Leave` folds the hero.
- No Protocol v1 changes: `ProcessAgent` and bot executables are untouched.

### Privacy and trust boundaries

- Targeted play messages must never be broadcast globally or sent to unauthenticated subscribers: the global `events` channel carries only public data. In-progress opponent hole cards exist only inside `poker-core` and never cross the wire; `PlayerObservation.view` uses `public_view(Some(actor))`.
- `play.subscribe`/`play.act` require the per-session token (capability). Token values stay out of logs, comments, persisted hand data, and public DTOs; never log the token. Since the BFF is localhost-only and has no accounts, this is a seat capability, not a security boundary against a local process.
- The game page and `hands.list`/`hands.get` continue to expose only completed hands. In-progress hand state is not stored in SQLite and is not readable through `hands.*`.
- On the client, only render cards supplied in `hero.hole_cards` or a completed result; never infer opponent cards from other fields.

## State, reconnect, and error behavior

- On mount `/play/:gameId`, read the token from `sessionStorage`; open the socket, call `play.subscribe`, set state from the returned snapshot, and listen for `play.updated`.
- On `connection.lost`, show a reconnecting banner and disable action controls. The server keeps the pending turn open; there is no auto-fold timeout by default. On `connection.reconnected`, re-call `play.subscribe` and restore the table and pending turn; if the session ended while disconnected, show the ended state.
- If a state snapshot carries `result`/`pending_next_hand`, show the result frame and `Next hand`; do not auto-submit actions.
- Guard against stale responses and duplicate submits with the current `request_id`; ignore snapshots for another game and ignore updates after leaving.
- Error states: missing token, unknown/expired game (`not_found`), forbidden token, malformed action (`invalid_action`), stale turn, game failed, game stopped/completed, and no registered bots. Each has explicit copy and a route back to `/play` or `/matches`.
- If the human is disconnected at a boundary, the matcher stays blocked on the gate until reconnect/continue or leave; no background bot-vs-bot continuation occurs.

## Documentation and glossary

- Save this plan at `documents/plans/Play With Bots Plan.md`.
- Update `documents/admin-ui.md` and `admin-ui/README.md` with `/play`, the setup screen, live controls, session/leave/reconnect behavior, and shared component structure.
- Update `documents/admin-bff.md` and `admin-bff/README.md` with `play.*` commands, token semantics, targeted delivery, privacy guarantees, matcher hooks, and the new stop reason.
- Update `GLOSSARY.md` with **Play session** (a game where one seat is the local human) and **Hero** if used in UI/docs, and clarify that Matches includes played sessions as single-game matches.

## Implementation phases

1. **Behavior-preserving React refactor.** Extract `useAdminSocket`, `TableModel`/`TableFrame`, generalize `PokerTable` to accept `TableModel`, extract `ChipStack`, `ActionTrail`, `HandSummaryRow`, and `BotPicker`; migrate `GameViewer`, `MatchHands`, `HandRail`, `NewGamePage`. Run existing unit/build/Playwright suites and confirm no viewer or New match regressions.
2. **Matcher + BFF play backend.** Add matcher between-hands gate/leave hook and `StopReason::PlayerLeft` with tests. Add `PlaySession`, `HumanAgent`, targeted socket delivery, `play.create`, `play.subscribe`/`unsubscribe`, `play.act`, `play.continue`, `play.leave`, shared action parsing, token checks, and live snapshot tests including privacy assertions.
3. **Play setup and entry points.** Add Play button(s), `/play` route, shared `BotPicker` usage, session settings/validation, `play.create`, token storage, and navigation to `/play/:gameId`.
4. **Live play table.** Add `liveFrame.ts`, `PlayPage`, `PlayControls`, shared `PokerTable`/`ActionTrail`/completed-hands rows, result/next-hand view, reconnect/subscribe behavior, leave flow, and accessibility/responsive polish.
5. **Verification and docs.** Add Rust, unit, and Playwright coverage; update README/docs/glossary; verify build and all existing tests.

## Verification plan

### Rust tests

- `play.create` validates registry IDs, unique IDs, 1–5 bots, stack/blind/seed bounds, creates an open-ended session regardless of any legacy `hands` value, allocates a non-colliding human player, reserves a single-game match, and returns a token once.
- `play.subscribe` returns the current snapshot and registers targeted updates; wrong token, missing game, and ended/unknown sessions return structured errors. Snapshot contains only hero hole cards during a live hand; opponent cards are absent.
- `play.act` applies fold/check/call/bet/raise_to/all_in with decimal `total`, rejects stale request IDs, duplicate submits, invalid kinds/totals, and out-of-bounds amounts, and keeps the pending turn open after validation errors.
- `HumanAgent` blocks on the pending decision; `play.continue` releases the next-hand gate; `play.leave` folds a pending turn, finishes/stops gracefully, persists the game as `stopped` with completed hands readable, and does not mark it failed.
- No in-progress hole cards appear on the global broadcast channel or in public DTOs; targeted messages are delivered only to sockets registered with the matching token.
- Existing bot-only `games.create`/`matches.create`, protocol v1 decision requests, hand persistence, and BFF tests remain unchanged.

### Frontend unit tests

- `buildLiveTableModel` maps preflop, flop/turn/river, all-in/side-pot, folded, result, and disconnected/stale states to the shared `TableModel`; hero cards are visible, absent opponent cards render face down; chip arithmetic stays `BigInt`/decimal strings.
- Legal-action control helper derives Fold/Check/Call/Bet/Raise/All-in availability and min/max validation from `legal_actions`; rejects empty/non-decimal/out-of-range totals; distinguishes `bet` vs `raise_to`.
- Shared component refactor: replay frame adapter and live frame adapter produce equivalent table render inputs for the same hand fixture.

### Playwright browser tests

- Play entry point is visible next to `+ New match`; `/play` lists registered bot groups, supports add/remove seat controls, requires at least one opponent, and starts a session.
- Real-stack game: take a seat, receive hero cards, act on each legal control (`Fold`, `Check`, `Call`, `Bet`/`Raise`, `All-in`), see bot actions update stacks/pot/board/action trail, reach a hand result, click `Next hand`, and see the next hand start.
- Privacy: before hand completion, the DOM and WebSocket messages contain the hero's hole cards but no opponent hole cards; after settlement, the result shows legitimate revealed/result state.
- Reconnect: refresh mid-turn or reconnect after a dropped socket restores the table and pending turn; `Next hand` state and ended-state copy are correct.
- Leave: leaving mid-hand folds the hero, stops the game, preserves completed hands, and the game viewer can open those hands; leaving at a result stops without starting another hand.
- Shared visual consistency: avatar/card/table markup and test IDs used by the hand viewer still pass existing viewer tests; the play table uses the same table/card/avatar components.
- Run `npm run build`, `npm run test:unit`, `npm run test:e2e`, and `cargo test --workspace` as documented.

## Acceptance criteria

- The Admin UI has a **Play** button next to **New match** and a setup screen where the user selects which registered bots to play against.
- Starting a play session opens a live table against those bots; the user can take all legal actions on their turn, see only their own cards while the hand is live, see bot actions and results, advance to the next hand, and leave gracefully.
- The live table and hand viewer share the table rendering, cards, avatars, chip stacks, action trail, and hand-summary components through a common table model; bot-group selection is shared with New match.
- Bot-only matches and the existing hand viewer continue to work unchanged; Protocol v1 bots require no changes; docs, tests, and build commands are updated.

## Decisions to confirm during review

- **Session shape:** proposed a single game per Play session (appearing as a single-game match in Matches), open-ended with no max hands, 100 BB starting stack, 1/2 blinds, editable stack, and fixed blinds.
- **Next-hand pacing:** proposed an explicit `Next hand` button with the game paused at the result; an automatic delay (for example 3 seconds) is an alternative.
- **Disconnect behavior:** proposed pausing indefinitely at a pending human turn/between-hands gate until reconnect or `Leave table`, rather than auto-check/fold after a timeout.
- **Table size:** proposed hero plus 1–5 bots (2–6 players), matching the existing viewer's 2–6 seat layout. Allow more seats later if `poker-core`/table layout supports it.
- **Leave semantics:** proposed finishing the current hand after folding the hero, then stopping with status `stopped`; an immediate abandonment/failed-status alternative is not recommended.
- **Review during play:** proposed read-only completed-hand rows during a session and full replay only after leaving, avoiding mid-session navigation that pauses the table.

## Follow-up: live table refinements

- The human hero seat is always rendered bottom-middle in the live table; viewer seating is unchanged.
- Opponent hole cards stay face-down unless the hand reaches showdown or an all-in result; fold wins reveal only the hero's cards.
- Legal action controls sit immediately under the table, and the redundant street/current-hand/pot/action-trail information row below the table is removed.
- The `Next hand` button is removed; after a brief result display the UI automatically sends `play.continue` and starts the next hand.

## Follow-up: view previous hands during play

- Add a tab-like `Live` / `History` switch in the top-left corner of the table view on `/play/:gameId`. `Live` keeps the live table and action controls; `History` opens an in-session replay of completed hands without leaving the session or unsubscribing from `play.updated`.
- Keep the live panel mounted while `History` is selected so pending hand results still auto-continue and switching back to `Live` resumes the current table immediately.
- Replay previous hands with the shared viewer building blocks: select a completed hand from the hands-played rail, load it through `hands.get`, build its timeline with `buildHandTimeline`, and render `PokerTable` plus `ReplayControls` with step, street, action-trail, and keyboard navigation.
- Keep older completed hands reachable beyond the newest 50 through `hands.list` `before_hand_number` pagination. History exposes only completed hands; in-progress opponent hole cards stay private.

## Follow-up: open-ended Play sessions

- Remove the max-hands input from `/play` and the `hands` field from the Play setup request. Play sessions continue until the user leaves the table or fewer than two players have chips.
- `play.create` creates open-ended Play sessions and ignores any legacy `hands` field; bot-only `games.create`/`matches.create` keep their configured hand limits.
- Store open-ended Play sessions with the maximum `u32` requested-hands value so Matcher keeps dealing until leave or bust, and display those games as open-ended in the Matches list and game viewer instead of showing a numeric hand cap.

## Follow-up: hero seat in post-session viewer

- After leaving or ending a Play session, the completed-hand viewer at `/games/:gameId` keeps the human (**You**) anchored in the bottom-middle seat, matching the live Play table.
- Persist the human marker on the player row (`players.kind = 'human'`), expose it as `is_human` on game snapshot participants, and pass that participant as the table's `heroPlayerId` in the viewer. Bot-only games and non-Play viewer sessions keep their existing seating.
- Verify the post-session viewer places the `You` seat bottom-middle in Playwright coverage alongside the existing viewer suite.

## Follow-up: dealer button placement

- Move the `D` dealer button off the side of the player info box onto the table-facing top/bottom edge of the seat (above bottom-half seats, below top-half seats), offset clear of hole cards and staged bet/award stacks for every seat orientation.
- Cover the dealer button placement and overlap avoidance in Playwright tests and update the UI docs.

## Follow-up: full-width play table and card layering

- Remove the completed-hands side rail from `/play/:gameId` and let the play stage span the full width; the **History** tab keeps completed-hand replay with `ArrowUp`/`ArrowDown` hand navigation.
- Stack each seat so its hole cards and seat box render in front of staged bet and award chip stacks, preventing cards from being hidden behind chips.
- Move the top and bottom seats farther from the table center and push the bottom seat's bet/award offset past its hole cards toward the center, while keeping the top seat's bet/award stack just below its player box with room clear of the community board.
- Update Playwright coverage for the removed rail, keyboard history hand selection, and card/bet layer order, plus the admin UI docs.

## Follow-up: action menu improvements

- Remove the `Min … · Max … chips` hint and the separate `All-in` button from the live action controls; all-in remains reachable as the maximum legal bet/raise total.
- Default the postflop `Bet` total to half the pot, clamped to `legal_actions.min_raise_to`/`max_raise_to`.
- Center the live action menu beneath the table.
- Cover the hidden hint/button and half-pot postflop default in unit and Playwright tests, and update the admin UI docs.

## Follow-up: POK-64 play amounts in big blinds

- Show Play setup blinds, live header blinds, announcements, table pot/bets/awards, and winner result text in big-blind units.
- Display `Call` amounts and the `Bet`/`Raise to` total input, min/max hints, quick min/max values, and validation errors in big-blind units with exact conversion back to integer-chip totals for `play.act`.

## Follow-up: POK-67 hand info in top-left of table view

- Move the live hand number, blinds, and opponent line from the page heading into the top-left corner of the table view header, alongside the Live/History tabs.
- Keep the breadcrumb, connection badge, status, and Leave table action in a compact toolbar above the table view.
- Cover the new heading placement in Playwright tests and update the admin UI docs.
