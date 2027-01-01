# Poker Hand Viewer Plan

## Goal

Replace the current hand-history list plus static detail panel with a modern, keyboard-friendly poker hand viewer for reviewing completed hands in a game (session). The viewer replays completed hands step by step, supports hand, street, and action navigation at different scales, and gives every bot a recognizable default avatar across the Admin UI.

This document is a plan only. It does not change the Admin BFF, Admin UI, matcher, or persisted data.

## Current baseline

- `/games/:gameId` loads a game snapshot through `games.get`, subscribes through `games.subscribe`, and renders game metrics, a participants panel, and a hand history section.
- Hand history is a left-side list next to a static hand detail panel. Selecting a hand shows the final board, the full event log, pot awards, and final stacks.
- Hand detail is not replayable: there is no per-action or per-street state, no board/pot/stack state between events, and no previous/next controls.
- `games.get` and `games.subscribe` return at most the latest 100 full hands (`hand_limit` clamped to 1-100) with no offset or cursor. Sessions in the local database already exceed 100 hands (some have thousands), so the current UI cannot browse a whole session.
- Public hand JSON from `matcher` contains `hand_number`, `hand_id`, `button_player_id`, `events`, `awards`, and final `stacks`. Events are sanitized public events and never contain hole cards. Board state is the latest cumulative `board_dealt` event. Starting stacks per hand are not included explicitly, but are derivable from final stacks, event contributions, and awards.
- `/games/new` gives bot groups a colored initial avatar. Game participants, hand seats, action logs, winners, and match results show names only. Avatars are not shared across views.
- The Admin UI is currently concentrated in `admin-ui/src/main.tsx` with global CSS in `admin-ui/src/style.css`. The existing routes, styles, and WebSocket client are the integration baseline.

## Scope

### In scope

- A table-centric hand replay stage with seats, stacks, button/blind markers, bet/contribution display, community cards, pot, action context, and hand result.
- A persistent hand list on the right side of the viewer on desktop, with keyboard `ArrowUp`/`ArrowDown` hand navigation.
- Small steps through the public timeline of a hand using `ArrowLeft`/`ArrowRight` and on-screen previous/next action-and-board arrow buttons.
- Normal steps between streets using on-screen previous/next street arrow buttons and street tabs, with optional `Shift+ArrowLeft`/`Shift+ArrowRight` shortcuts.
- Full session hand browsing through additive BFF hand pagination and per-hand detail reads.
- Deterministic default avatars for every bot, reused across match creation, match results, game participants, hand viewer seats, action logs, and award summaries.
- Keyboard, focus, reduced-motion, responsive, loading, empty, error, and live-update behavior for the viewer.
- Updates to tests, README, and Admin UI/BFF documentation.

### Out of scope

- Playing hands interactively or exposing private in-progress hole cards to bots. Completed-hand review reveals each seat's dealt hole cards once the hand is stored, per the follow-up below.
- Live action-by-action replay of an in-progress hand before it completes. The BFF currently commits and broadcasts a hand only on `hand.completed`; a live in-progress viewer would require a new public decision-stream contract.
- New bot strategy or protocol behavior. Bot protocol v1 remains unchanged.
- Image uploads, accounts, or remote avatar services. Default avatars are generated locally in the UI.
- Rewriting unrelated match/new-game pages. Shared avatar and API changes should be narrow and preserve their current behavior.

## UX design

### Page layout

`/games/:gameId` becomes the hand viewer.

- **Viewer header:** game number, match breadcrumb, status, compact game settings/progress, and a link back to the match. Keep the existing match/game navigation and failure display.
- **Main stage (left/center):** a responsive poker table showing the current frame of the selected hand.
- **Hand rail (right):** a sticky, independently scrollable list titled "Hands" with hand count and rows ordered by hand number ascending. On narrow screens it becomes a collapsible drawer or a panel above/below the stage, while keeping the same selection behavior.
- **Controls:** directly under or over the table, grouped as:
  - small-step controls: `Previous` and `Next` with action-step context (for example "Action 2 of 6"),
  - normal-step controls: street tabs with `Previous street` and `Next street` arrows,
  - a compact action trail showing public events grouped by street, with the current frame highlighted and clickable.
- **Keyboard legend:** a short visible hint (for example `Left/Right: step · Up/Down: hand · Shift+Left/Right: street`) so shortcuts are discoverable rather than hidden.

The existing metrics and participant list are condensed so the table is the focus. Participants are still visible at the table with avatars, current stacks, and status; keep the game status and match context above the viewer. The game page must still clearly distinguish queued/running/completed/stopped/failed games and legacy games without public hand records.

### Table stage

Render the table state for the selected frame:

- **Seats:** arranged around the table for 2-6 players (with a sensible fallback layout for larger seat counts). Each seat shows the shared bot avatar, display name, current stack, dealer button marker, small/big blind marker, current street contribution/bet chips, and folded or all-in state. The actor of the current frame is emphasized without relying on color alone.
- **Community board:** 0-5 cards in board order, with stable empty-card slots before streets are dealt. Cards use readable rank/suit text with red/black suit styling and accessible labels (for example "Ace of spades"). Reuse/extend the existing playing-card styling.
- **Pot:** total committed chips in the center. On the result frame show the awarded total/pot breakdown and highlight winning seats.
- **Action context:** a grouped action trail beneath the table with compact action labels (for example "Raise", "Call") whose actor and chips are visible at the seat; setup and result callouts summarize blinds or awards. Blinds are shown as preflop setup context and included in the initial pot/stacks.
- **Result frame:** show winner highlight(s), a chip stack equal to the awarded pot in front of each winning seat, final stacks, folded seats, and revealed hole cards for every seat.

All chip values, stacks, pot totals, and awards use decimal strings and `BigInt` in replay calculations; never convert chip quantities through JavaScript `number` arithmetic.

### Navigation model

Build a single canonical `HandTimeline` from a hand's public events. Replay state is derived from that timeline; controls and keyboard handlers only move a cursor over it.

#### Timeline frames

Normalize the raw public event list into ordered public frames:

1. **Preflop start:** apply `hand_started` and both `blind_posted` events, starting stacks, button, and blind markers. Board is empty and pot contains posted blinds.
2. **Voluntary action:** one frame per `action` event (`fold`, `check`, `call`, `bet`, `raise_to`, `all_in`). Apply `paid` to the actor's stack and pot, and update street contribution from `total`. Fold and all-in state is taken from the action and its adjacent `player_folded`/`player_all_in` events without creating duplicate frames.
3. **Street board reveal:** one frame when a street advances and its `board_dealt` event is applied (flop, turn, river), including runout streets after an all-in with no intervening actions.
4. **Result:** aggregate the `pot_awarded` events and `hand_completed` into the final frame with awards and final stacks.

Non-step events are consumed into the surrounding frame: `cards_dealt` is ignored for presentation, `player_folded`/`player_all_in` decorate their action, `street_advanced` pairs with `board_dealt`, and `hand_completed` pairs with the final awards. Unknown future event types must be ignored safely rather than crashing replay.

Each frame stores the derived display state: street, board, stacks, street contributions, pot, folded/all-in sets, actor/action description, awards when settled, and whether it is the result frame.

#### Hand changes

- Selecting a hand loads that hand's detail and resets the replay cursor to its first frame (preflop start).
- The right-side list is the big-step control: clicking a row or pressing `ArrowUp`/`ArrowDown` selects the previous/next hand in the session.
- Keep the selected row visible with `scrollIntoView({ block: "nearest" })`; do not add a browser history entry for each key press.
- At the first/last hand, navigation clamps and disables the corresponding direction rather than wrapping.
- The hand rail displays enough summary to browse without opening every hand: hand number, mini board/street progress, winner name(s), and pot amount. Keep existing "in progress" and "no public records" states explicit.

#### Small steps

- `ArrowLeft`/`ArrowRight` and the on-screen previous/next small-step arrow buttons move one frame in the canonical timeline.
- `ArrowRight` from the last preflop action reveals the flop frame, then advances to the first flop action; after river it reaches the result frame. This ensures every public state change is visible and nothing is skipped.
- Controls disable at the first/last frame. Show current step context (for example `Step 3 / 7 · Flop`).
- Street tabs/arrows and action-trail rows are also clickable jump targets.

#### Normal steps

- Previous/next street arrow buttons and street tabs move to a street boundary: preflop start, flop reveal, turn reveal, river reveal, or result. The target cursor is the frame at that boundary.
- Only streets that exist for the hand are shown as targets (for example a preflop fold has only Preflop and Result); boundaries disable at the ends.
- `Shift+ArrowLeft`/`Shift+ArrowRight` may mirror the street arrows as an optional secondary shortcut. Plain arrows remain reserved for small steps and hand navigation as requested.

#### Big steps

- `ArrowUp`/`ArrowDown` move the selected hand one row earlier/later. This applies when the viewer is active and focus is not in an editable field; it must work both when focus is in the hand rail and when focus is elsewhere in the viewer.
- The hand rail supports click/tap selection as well. On hand change, load and prefetch adjacent hands so repeated key presses do not stall.
- When the selected hand changes, update the hand summary and table atomically; do not show the previous hand's board with the new hand's label.

### Keyboard handling rules

- On the viewer route, handle `ArrowLeft`, `ArrowRight`, `ArrowUp`, `ArrowDown` (and `Shift+ArrowLeft`/`ArrowRight` for streets) only when focus is not inside an editable control (`input`, `textarea`, `select`, `contenteditable`). Ignore events with `Ctrl`, `Alt`, or `Meta` modifiers.
- Call `preventDefault()` only when the viewer actually handles the key, so ordinary page scrolling and native control behavior are not broken.
- Do not trap focus. Buttons remain reachable by `Tab` and operable by `Enter`/`Space`.
- Announce selection/step changes through a polite live region (hand number, street/step) without moving focus away from the user's current control.
- When the hand rail is focused, support `Home`/`End` as optional first/last-hand jumps while keeping `ArrowUp`/`ArrowDown` behavior consistent.

## Avatars

Add one shared, deterministic default avatar system in `admin-ui` and use it everywhere a bot/player is shown.

### Identity and visuals

- Resolve identity from `player_id` plus `bots.list` metadata when available (`id`, `name`, `bot_type`). `bot_type` groups seats that use the same bot executable/configuration; a player ID identifies a specific registered seat.
- Generate a built-in avatar with no network requests or external image assets: a colored circular token with a simple deterministic glyph/pattern or short monogram, plus a small seat/badge label when needed.
- Same bot family shares a recognizable family glyph/hue, while separate seats of the same family (for example Calling Station A and B) remain distinguishable with a seat badge/secondary ring and/or deterministic shade. Different bot families should be visually distinct across the table.
- If a player is missing from the current `bots.list` (for example a historical game with an unregistered bot), fall back deterministically using the participant's name/player ID; it must not disappear, turn blank, or require the bot to be currently registered.
- Provide size variants (for example 24/32/48/64 px) and active/winner/folded states. Use an `aria-hidden` avatar next to visible name text; never use color or an icon as the sole name/status.

### Reuse

Render the shared avatar component in:

- `/games/new` bot group cards,
- match results overview and game winner rows,
- game participant roster,
- hand viewer seats, action trail actor labels, hand-rail winner summaries, and pot award rows.

Keep the existing visual language (dark felt greens, DM Sans/DM Mono, Playfair headings) and extend it with the table/avatar styles rather than introducing a UI framework.

## Data and BFF changes

The existing `games.get` hand limit is insufficient for real sessions. Add bounded, additive reads for the viewer while preserving existing commands and default behavior.

### New commands

All messages keep `protocol_version: 1`, correlated `request_id`, `response`/`error` envelopes, decimal-string IDs/chip values, and the existing localhost-only boundary.

#### `hands.list`

Payload:

```json
{ "game_id": "7", "limit": 50, "before_hand_number": 501 }
```

- `limit` defaults to 50, clamped to 1-100.
- With no cursor, return the latest `limit` displayable hand summaries.
- `before_hand_number` returns up to `limit` summaries with `hand_number` less than the cursor (newest first internally), returned in ascending hand-number order.
- `after_hand_number` returns up to `limit` summaries with `hand_number` greater than the cursor, ascending. It supports forward prefetch after the latest loaded page.
- Response includes `hands`, `has_older`, and `has_newer`. Determine bounds with a bounded query (for example `limit + 1`), not an unbounded count.
- Each summary contains `hand_number`, `hand_id`, `button_player_id`, `board` (string array), `awards` (amount/winners IDs), `pot` (decimal string), and `final_stacks` if needed for the rail. Derive board from the latest `board_dealt` event. Never return hole cards in summary rows or debug columns.
- Rows with no `public_json` (legacy hands) are omitted consistently, and the response still reports proper bounds for displayable hands.

#### `hands.get`

Payload: `{ "game_id": "7", "hand_number": 42 }`.

Response `{ "hand": ... }` contains the canonical detail for timeline building:

- `hand_number`, `hand_id`, `button_player_id`,
- `small_blind`, `big_blind` (decimal strings),
- `starting_stacks`: `{ player_id, seat, stack }[]` in seat order,
- `board`: final board string array,
- `events`: sanitized public event list in stored order,
- `awards`: amount/winners pairs,
- `final_stacks`: `{ player_id, seat, stack }[]`.

Compute `starting_stacks` server-side or in a shared matcher/BFF helper from final stacks, event contributions, and awards; do not introduce reverse chip arithmetic in multiple UI places. For new hands this can also be included additively in persisted public hand JSON, but existing rows must remain readable through the fallback derivation. `hands.get` must return `not_found` for an unknown game/hand and `invalid_request` for malformed IDs or missing parameters.

### Existing command adjustments

- Add optional `include_hands` (default `true`) to `games.get` and `games.subscribe` so the viewer can fetch game metadata/participants without transferring up to 100 full hands. Existing clients retain current behavior.
- Keep the game snapshot's `partial`, status, participants, stacks, failure, and match fields intact.
- `games.subscribe` remains the push source. Subscribe before loading the hand page so a concurrent `hand.completed` cannot be missed; deduplicate incoming hands by `hand_number`.
- `hand.completed` pushes continue carrying the full sanitized public hand. On receipt, update/append the rail summary and invalidate that hand's detail cache; do not change the user's selected hand or current step. If the user is waiting for the first hand, show it when it arrives. Offer a non-intrusive way to jump to the newest hand rather than auto-following.
- On reconnect, re-subscribe and reconcile the game shell and loaded hand pages from fresh snapshots/reads.

### Query and ordering rules

- Order hands by `hand_number`; use the existing `hands(game_id, hand_number)` index.
- Cursor pagination uses hand numbers rather than mutable offsets from the newest hand, so new completed hands do not shift an older page.
- Keep all responses bounded and verify live game/bot-context responses omit hole cards and all responses omit executable settings, raw Rust debug strings, and private state; only completed-hand detail carries revealed hole cards.

## Client architecture and state

Split the new viewer out of the monolithic `main.tsx` instead of adding another large block to it:

- `admin-ui/src/api.ts`: add typed `HandSummary`, `HandDetail`, starting/final stack entries, and update command/event types; keep `BigInt`/string handling explicit.
- `admin-ui/src/hand/timeline.ts` (or equivalent): pure, framework-free timeline builder and frame derivation from `HandDetail`. Export typed frames, street boundaries, and helpers for previous/next frame/street/hand selection. This is the main unit-test target.
- `admin-ui/src/components/BotAvatar.tsx` (or equivalent): shared deterministic avatar; helpers for resolving `bots.list` metadata and fallback identity.
- `admin-ui/src/components/PlayingCard.tsx`, table seats, hand rail, step controls, and action trail: presentation components with accessible labels.
- `admin-ui/src/viewer/`: viewer page/controller state, data loading, caching, URL synchronization, keyboard handling.

### Data loading and caching

- Load the game shell (`games.subscribe` or `games.get` with `include_hands: false`) for metadata/participants, then load the required `hands.list` page and `hands.get` detail for the selected hand.
- Keep a bounded cache of loaded summary pages and hand details. Prefetch adjacent hand details/pages around the selected hand so `ArrowUp`/`ArrowDown` and rapid clicks feel immediate; do not load or render thousands of hands at once.
- Deduplicate in-flight requests and ignore stale responses after fast hand changes. Keep the previous frame visible or show a lightweight loading state while a new detail loads; never mix hands.
- Hand details for completed hands are immutable and can stay cached; live `hand.completed` updates only affect new hands and list bounds.
- Reuse the existing reconnect behavior: refresh the shell/list after reconnect and keep subscription cleanup on navigation.

### URL and state synchronization

- Use the existing game route `/games/:gameId` with query state for shareable selection, for example `/games/:gameId?hand=42&step=3`; keep `/games/:gameId/hands/:handNumber` redirecting to the canonical route so existing links keep working.
- Update the selected hand and step in the URL with replace semantics (not one history entry per arrow press), preserving the match/game navigation stack.
- On load, restore a valid hand/step; if the hand or step is missing/invalid, select the first displayable hand and clamp/normalize the step.
- Opening a game with hands selects the first displayable hand (hand 1) at its preflop start frame. If there are no displayable hands, keep the explicit empty/waiting state without showing a broken table.

### Loading, empty, error, and live states

- Running/queued games: show available completed hands and a clear "waiting for the next hand" state; the current in-progress hand is not shown until `hand.completed`.
- Completed/stopped games: show all displayable hands; legacy games with public hand rows omitted show a clear "public hand records are unavailable for this legacy game" state rather than implying the game had no hands.
- Failed games: preserve the failure banner and show any completed hands that exist.
- Hand-detail/list errors keep the shell usable with a retry action; malformed/unknown public events do not crash the timeline.

## Responsive and visual behavior

- Desktop: viewer grid with `minmax(0, 1fr)` stage and a ~300-340 px sticky hand rail; widen the viewer content area enough for the table without disturbing the rest of the Admin UI.
- Tablet/mobile: stack or collapse the rail into a drawer/panel; controls stay touch-friendly (at least ~40 px targets) and the table scales with fluid seat positions and card sizes. Keyboard shortcuts continue to work when a hardware keyboard is attached.
- Motion is subtle (selection/highlight transitions) and respects `prefers-reduced-motion`.
- Keep color contrast readable for suits, folded seats, winner highlights, and avatars; pair color with text/badges/icons.

## Implementation phases

1. **BFF read model.** Add `hands.list`, `hands.get`, `include_hands` support, `starting_stacks` derivation, sanitization tests, pagination bounds, and legacy handling. Update `admin-bff/README.md` and `documents/admin-bff.md`.
2. **Client data and timeline.** Add typed API definitions, pure timeline builder with `BigInt` state, frame/street helpers, and unit tests for normal, fold, check-down, all-in runout, and side-pot hands. Add client fetching/caching for bounded pages and hand detail.
3. **Shared avatars.** Implement the deterministic avatar component and apply it across `/games/new`, match results, game participants, hand winner rows, and future viewer surfaces. Verify historical/unregistered players fall back cleanly.
4. **Viewer shell and table.** Replace the static hand detail layout with the table stage, right-side hand rail with pagination/keyboard selection, and URL state. Preserve game header, status, failure, and empty states.
5. **Replay controls and keyboard.** Wire previous/next small-step and street controls, street tabs, clickable action trail, result frame, boundary disabling, and the keyboard mapping including editable/modifier guards.
6. **Live updates and polish.** Handle `hand.completed`, reconnects, stale-request guards, responsive drawer, reduced motion, focus/live-region behavior, and keyboard shortcut legend.
7. **Verification and docs.** Add Playwright coverage for real-stack navigation and mocked large/live fixtures, verify builds and Rust tests, and update `documents/admin-ui.md`, `admin-ui/README.md`, and glossary wording if a new term is introduced.

## Verification plan

### Admin BFF / Rust tests

- `hands.list` returns the latest page by default, older/newer pages in ascending order, correct `has_older`/`has_newer` at boundaries, clamped limits, and rejects unknown games/malformed payloads.
- Cursor paging remains stable when new hands are inserted at the end.
- `hands.get` returns starting/final stacks, board, awards, and sanitized events; unknown hand/game returns structured errors.
- Legacy rows without `public_json` are omitted without breaking bounds; responses contain no raw debug fields, and live/summary responses contain no hole cards.
- Existing `games.get`/`games.subscribe` behavior remains unchanged when `include_hands` is omitted; `include_hands: false` omits hands.

### Frontend logic tests

Test the pure timeline builder and selection helpers against fixtures covering:

- preflop fold, single-street hand, flop/turn/river check-down,
- all-in with runout streets and no actions on later streets,
- side pots/multiple awards and split winners,
- duplicated/decorative events (`cards_dealt`, `player_folded`, `player_all_in`, paired street/board events),
- stack/pot conservation at every frame and final stacks matching the hand result,
- first/last frame and first/last street boundaries, missing streets, and step clamping.

### Playwright browser tests

- Real-stack test: start a deterministic game, open the viewer, select hands in the right rail, verify table seats/avatars/board/pot/stacks update at each frame, and verify previous/next step and street controls work.
- Keyboard test: `ArrowRight`/`ArrowLeft` move one frame; `ArrowUp`/`ArrowDown` change the selected hand; `Shift+ArrowLeft`/`ArrowRight` move streets if included; shortcuts do nothing in editable controls; boundaries disable/clamp; focus remains usable.
- Pagination fixture through `page.routeWebSocket`: a session with more than 100 hands loads bounded pages, keyboard/click navigation crosses page boundaries, and rows remain sorted/selected.
- Live-update fixture: `hand.completed` while the viewer is open appends the hand without changing the current hand/step; reconnect restores state; empty/legacy/error states show explicit copy.
- Avatar consistency: the same bot/player displays the same avatar key/visual on new-match selection, game participants, hand viewer seats, and winner/award rows; historical/unregistered fallback is visible and nonempty.
- Assert completed-hand hole cards render at the seats while private event fields are stripped, and live/summary payloads do not expose hole cards.
- Build with `npm run build` in `admin-ui`; run existing Rust and Playwright suites as documented in `admin-ui/README.md`.

## Acceptance criteria

- Opening a game shows a table-based hand viewer with a right-side hand list; selecting any displayable hand (click or `ArrowUp`/`ArrowDown`) changes the table, hand header, and frame state, including in sessions with more than 100 hands.
- `ArrowLeft`/`ArrowRight` and on-screen small-step arrows move backward/forward one public action/board frame; previous/next street arrows and street tabs move by street; boundaries behave predictably.
- Each frame shows the correct public board, pot, seat stacks, folded/all-in status, actor/action context, revealed seat hole cards, and result highlight/awards.
- Every bot/player has a stable, recognizable default avatar across the Admin UI, including seats and historical/fallback players, without requiring external assets or registration.
- Live games append completed hands without disrupting the hand/step the user is viewing; running, completed, stopped, failed, legacy, empty, loading, and error states are explicit.
- Existing match, game creation, match results, and BFF clients continue to work; new BFF reads are bounded, additive, and covered by tests; docs and build/test commands are updated.

## Decisions to confirm during review

- **Initial hand/step:** this plan opens the first displayable hand at its preflop start frame; an alternative is opening the latest hand or its settled result. The selected hand/step is deep-linkable either way.
- **Street shortcut:** propose `Shift+ArrowLeft`/`Shift+ArrowRight` in addition to the required on-screen street arrows and plain-arrow small/hand navigation.
- **In-progress hand replay:** treated as out of scope because the current BFF has no public live action stream; if live hand replay is required, define a bounded sanitized live-event command/push before implementation.
- **Blind posts:** treated as preflop setup inside the first frame (visible in the action trail and as chip stacks in front of the blind seats); they are not separate small steps. They can become small steps if desired.


## Follow-up: POK-43 hand viewer polish

The user requested a follow-up polish pass after the initial viewer implementation:

- Remove redundant board-frame text such as "Turn dealt", since the community board already makes the street explicit. Board frames render without a callout description; the action trail labels board frames by their cards instead of "dealt" wording.
- Stage street bets as physical chip stacks in front of each contributing player, with the chip amount displayed next to the stack. A bettor's and caller's stacks remain visible until the street closes; the next street reveal frames combine those pending stacks into the center pot. Blinds start as staged bets in front of the blind seats. The pot value excludes pending street bets so chips are not double-counted, and conservation holds as `stacks + pending bets + pot`.
- Show every seat's hole cards all the time for completed-hand review. Matcher records each player's revealed hole cards on the completed `HandSummary`; persisted public hand JSON and `hands.get` expose a sanitized top-level `hole_cards` array (`{player_id, cards}`); live game snapshots, bot observations, `hands.list` summaries, and `previous_hands` still omit hole cards. Older stored hands without persisted `hole_cards` recover the exact dealt cards deterministically from the stored game seed, hand number, button, and starting stacks, so every completed hand shows face-up hole cards; face-down placeholders remain only as a defensive fallback for unreadable data.
- Verification: Rust unit tests cover `hands.get` hole-card pass-through and private-field stripping; timeline unit tests cover pending bets, pot combination, hole-card parsing, and no "dealt" board descriptions; Playwright checks staged chip stacks, their combination into the pot, revealed seat hole cards, and absence of "dealt" text.


## Follow-up: POK-43 stack units and pot sorting

- Show completed-hand hole cards face up for every seat, including older stored hands that predate persisted `hole_cards`: `matcher::revealed_hole_cards` reconstructs the deterministic seeded deal from the game seed, hand number, button, and starting stacks; `hands.get` uses it when stored hole cards are absent.
- Replace raw chip labels such as "STACK 10" with big-blind units such as `5 BB` for seat stacks, the starting-stack metric, and participant stack readouts (BigInt arithmetic, up to two decimal places).
- Add hand-rail sorting by pot size (largest first) alongside hand-number order, with keyboard hand navigation following the active sort.

## Follow-up: POK-43 remove action narration and space bet chips

- Remove sentence-style action narration such as "Aggressive 70 A raises to 6" from the table callout and action trail; the acting seat, staged chip stack, and pot show the action. Action-trail items use compact verbs ("Raise", "Call", "Check", "Fold", "Bet", "All-in") with the actor avatar.
- Increase the staged-bet chip offset from the seat box so the chip stack and amount sit a little clear of the player box for every seat angle.

## Follow-up: POK-43 reserve board and pot layout

- Reserve fixed layout space for the community board row and the table callout slot so the board cards and pot do not shift when action frames, calls/bets, or board frames appear during replay.
- Remove preflop blind narration such as "Preflop start · Aggressive 70 A small blind 1 · G5 A big blind 2" from the table callout and action trail; blind markers and staged chips show those positions. Only the result callout keeps descriptive text.
- Remove the center pot-award info box ("POT 1 · 384 · Aggressive 70 A"); on the result frame each winning seat shows a gold chip stack with the awarded amount instead.
- Shift the table's vertical seat ellipse slightly so the top player sits higher and their staged bet chips clear the community board row.
- Widen the player info box into two columns: the player identity spans the full top row, then larger face-up hole cards sit on the left with stack amount and dealer/blind/status markers in a right-hand column aligned to the card row height.
- Default the game hand rail to pot-size descending order instead of hand number.
- Add a View hands link on the match view to `/matches/:matchId/hands`, aggregating hands from all games in the match with pot-size default sorting, bounded per-game loading, older-hand pagination, and links into the game viewer.

## Follow-up: POK-64 convert all amounts to big blinds

- Format every displayed poker amount in big-blind units (for example `2 BB`, `0.5 BB`) using the shared BigInt formatter, not raw chip counts: table pot, staged street bets, award stacks, action-trail pot/bets, hand-rail pot values, result/action callouts and announcements, viewer blinds and participant chip deltas, and match-hand rows.
- Expose each match game's `small_blind`/`big_blind` in `matches.list`/`matches.get` game rows so aggregated match hands can format their pots in the same units.
- Keep backend protocol payloads, persistence, and action request totals in integer chips; only the UI presentation and play-control inputs are in big blinds.
