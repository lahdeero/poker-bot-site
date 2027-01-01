# UI Animations Plan

## Goal

Add purposeful, restrained poker-table motion to the Admin UI so live play and hand review communicate what changed without slowing down interaction: cards are dealt and flipped, chips move from stacks to bets to the pot and on to winners, the active seat reads at a glance, and hand/street transitions feel continuous. Motion must work with the existing full-snapshot live updates and discrete hand-viewer frames, stay interruptible, and disappear cleanly for users who prefer reduced motion.

This document is a plan only. It does not change the Admin BFF, matcher, poker-core, bot protocol, or persisted data.

## Current baseline

- `PokerTable` (`admin-ui/src/components/PokerTable.tsx`) is a pure presentation component shared by the live Play table, Play history tab, and completed-hand viewer. It receives one `TableModel` containing the current `TableFrame` (`stacks`, `contributions`, `pot`, `board`, `folded`, `allIn`, `actorId`, `awards`, `winners`, `isResult`).
- Live Play (`admin-ui/src/play/PlayPage.tsx`) receives full `play.updated` snapshots after each decision and rebuilds the table through `buildLiveTableModel` (`admin-ui/src/play/liveFrame.ts`). Snapshots can skip intermediate moments, and the server may emit several quickly while bots act. `PlayControls` auto-calls `play.continue` 1500 ms after a hand result appears.
- Replay (`GameViewer` and `PlayHistory`) builds `HandTimeline` frames in `admin-ui/src/hand/timeline.ts` and steps through them with `ReplayControls`, street tabs, action-trail selection, and hand selection. Frames are discrete; street transitions move staged bets into the pot and board frames reveal cards.
- `PlayingCard` renders a card face, a face-down back, or an empty slot. `ChipStack` renders the decorative chip discs and amount used for staged bets and awards.
- CSS in `admin-ui/src/style.css` already has hover/focus transitions, a loading spinner, a soft active-seat border, and a global `@media (prefers-reduced-motion: reduce)` rule that reduces CSS animation/transition durations. There is no JavaScript motion awareness, no animation engine, and no movement between table locations.
- The UI has no animation library dependency; React, React Router, and Vite are the only runtime frontend dependencies.

## Scope

### In scope

- A small motion layer for the shared `PokerTable`: card deal/reveal, staged-bet appearance, chip sweeps into the pot, pot awards to winners, active-seat emphasis, fold/all-in/winner transitions, and a result presentation.
- Replay and live motion driven by comparing the previous and current `TableModel`/frame, with separate behavior for sequential replay steps, jumps/cuts, and live snapshots.
- Motion for Play controls and result flow, hand rail/action trail updates, modal transitions, progress indicators, and tournament/standings refresh cues.
- A pure, unit-testable motion-cue planner, motion tokens in CSS, JavaScript reduced-motion handling, and documentation/tests.
- No new runtime dependencies and no protocol or backend changes.

### Out of scope

- Audio, haptics, confetti, fireworks, particle effects, 3D table cameras, or a full visual redesign.
- Animating poker rules or optimistic move previews before the server accepts a human action. Visual movement happens only from rendered state the server already sent (or the replay frame the user selected).
- Delaying, queueing, or blocking interface updates, clicks, keyboard steps, or the 1500 ms automatic next-hand request for animation timing.
- An in-app animation-settings page. The operating-system/browser `prefers-reduced-motion` preference is the contract.
- Polling or animation libraries (for example Framer Motion or GSAP). CSS transitions/keyframes plus the Web Animations API are sufficient.

## Motion language

Motion should feel like a well-run physical table: quick, quiet, and informative. The interface already uses a dark green felt, monospace data, and restrained gold/green accents; motion should not make it feel like an arcade.

### Principles

- **State first, motion second.** The DOM always renders the latest state immediately with final values, labels, and accessibility attributes. Animations are presentational overlays or transforms applied after render; they never gate data, focus, or controls.
- **Short and interruptible.** Typical micro-feedback is 120–220 ms, card motion 260–320 ms, chip flight 340–420 ms, and result emphasis at most about 600 ms including stagger. Every transition is cancellable when a newer state arrives.
- **Only meaningful changes move.** Deal new cards, move chips when money changes location, flip revealed cards, pulse the acting seat, and settle a result. Do not animate static layout, scrolling pages, or every hover.
- **No continuous noise.** The loading spinner remains. The acting-seat highlight may use a slow, subtle pulse; everything else runs once per state change. Avoid flashing or rapid repeated loops.
- **Accessible by default.** Ghost chips and duplicate flight elements are `aria-hidden`; existing live-region announcements and text labels remain the source of truth. Nothing communicates through motion or color alone. Reduced motion produces instant, fully readable state changes.

### Tokens

Add CSS custom properties in `admin-ui/src/style.css` and mirror the few values needed by JavaScript in one module (`admin-ui/src/motion/tokens.ts` or constants exported beside the planner) so CSS and WAAPI do not drift:

- `--motion-fast: 120ms` — hover/selection/button press feedback.
- `--motion-base: 200ms` — panel, badge, and small state transitions.
- `--motion-card: 280ms` — card deal/flip.
- `--motion-chip: 380ms` — chip flight and pot sweep.
- `--motion-award: 420ms` — pot-to-winner flight.
- `--motion-stagger-card: 40ms`, `--motion-stagger-chip: 25ms` — per-card/per-seat stagger caps.
- Easing: standard `cubic-bezier(0.2, 0.7, 0.2, 1)`, enter `cubic-bezier(0.16, 1, 0.3, 1)`, exit `cubic-bezier(0.4, 0, 1, 1)`. Avoid springy overshoot beyond a small settle scale.

### Reduced motion

- Extend the existing CSS media query to disable the new keyframes, transitions, and smooth scrolling when `prefers-reduced-motion: reduce` is set.
- Add `useReducedMotion` using `window.matchMedia("(prefers-reduced-motion: reduce)")` with change subscription and safe fallback when `matchMedia` is unavailable (for example jsdom/SSR).
- When reduced motion is active, skip Web Animations API playback and ghost-chip creation entirely, cancel any in-flight animations, and show the final state immediately. Keep existing instant state styling (active border, winner border, folded opacity).
- Treat `document.hidden` and hidden Play tabs the same way for the live table: do not run background animation; reset the motion snapshot so returning to the tab does not replay a backlog.

## Table motion design

### Motion cues

Create a pure planner, for example `admin-ui/src/poker/motion.ts`, that takes the previous motion snapshot, the current `TableModel`, a stable motion key, and a transition kind, and returns declarative cues. Keeping this pure makes the choreography testable without a browser layout.

A motion snapshot needs only the data used for diffing: hand identity, frame index/kind, board, contributions, pot, stacks, folded/all-in sets, actor, awards/winners, and result flag.

Transition kinds:

- **`initial` / `cut`**: first paint, hand/view switch, street-tab jump, reconnect snapshot, or returning to a hidden tab. Never replay past events. Apply at most a short fade/settle for newly visible content.
- **`forward`**: a sequential replay step (`Next`, `ArrowRight`, next street via sequential) or a live snapshot for the same hand. Run the full choreography below.
- **`backward`**: a sequential replay step backward. Use short reverse-friendly feedback (cards return to empty/back with a quick fade, folds un-dim, contributions restore) without elaborate pot-to-seat reverse flights.
- **`live`**: full choreography for same-hand changes; when the hand id changes, treat the new hand as a fresh deal. Live snapshots that arrive after a reconnect or initial subscribe are `initial`, not `live`.

Cue rules (computed in `BigInt` chip space, comparing previous and current frames):

1. **New hand deal** — current hand id differs from previous (live) or replay opens a frame 0 for a newly selected hand. Cue `dealHoleCards` once; stagger cards per seat.
2. **Board reveal** — current board has cards at slot indices that were empty in the previous snapshot and the transition is forward/live. Cue each newly filled board slot (for example three flop cards or one turn/river card). Do not re-animate unchanged cards.
3. **Opponent card reveal** — current result frame now supplies face-up hole cards where previous live state had face-down backs. Cue a flip only on slots that change from back to face; viewer frames already show all hole cards and do not flip on every step.
4. **Bet added or increased** — for non-result frames, a player's `contributions[id]` increased relative to previous. Cue chip movement from that seat toward its staged bet location (or a short settle into the existing bet pill when the location already existed). Do not animate `post_small_blind`/`post_big_blind` as fresh bets when they are already present in the first preflop frame; blinds are part of the initial frame.
5. **Street sweep to pot** — previous frame had staged contributions above zero; current non-result frame clears contributions or advances the board/street while pot increases by those contributions. Cue each nonzero previous staged bet to fly to the center pot, then a small pot-amount bump. Clear bets only after their flight is represented; DOM state remains the new frame throughout.
6. **Award** — previous was not a result and current is a result, or the result first appears while connected in live mode. Cue pot chips to travel from the previous staged-bet positions (or the center pot when bets were already collected) to each winning seat's award area, proportional to `awardShares` so split and side pots distribute correctly. Winners' award stacks settle with a scale/fade pop; winner seat borders get the existing gold treatment. Never sweep to the center and then to winners in a way that delays the result beyond the budget.
7. **Status changes** — newly folded seats dim/slide their cards slightly toward the seat; newly all-in seats get a brief orange settle; an actor change gives the new actor's seat a brief ring scale-in (the ongoing active pulse is CSS).
8. **Pot change without a sweep** (for example blinds at preflop start in replay) — a tiny numeric/scale settle, not a chip flight.
9. **Result idle** — keep result emphasis subtle during the existing 1500 ms window before the next live hand; no repeating celebration animation.

The planner must return no motion for unchanged snapshots and for `backward` transitions where a reverse cue would be confusing. It should be tolerant of malformed/missing players by ignoring those ids.

### Layout measurement and chip ghosts

Chip flight needs source and destination coordinates even though the table is absolutely positioned with responsive percentages and CSS custom properties.

- Add a dedicated `TableMotionLayer` overlay inside `.table-stage` (`position: absolute; inset: 0; pointer-events: none; z-index` above seats but below modal/nav; `aria-hidden="true"`). It contains temporary ghost elements, not persistent React state per animation frame.
- Mark measurable anchors with stable `data-motion-anchor` attributes or refs: each seat (`.table-seat`), each staged bet (`.seat-bet`), each award area (`.seat-award`), the pot (`.table-pot`), each board slot, and each hole-card slot.
- When a motion cue runs, batch `getBoundingClientRect()` reads once, convert to coordinates relative to the overlay, and animate lightweight ghost elements with the Web Animations API (`transform` and `opacity` only). Reuse the existing chip-disc styling inside a compact ghost bundle; do not clone the entire seat DOM.
- Real destination DOM (staged bet, award stack, pot amount) remains present in its final state. The ghost travels toward it, and a short arrival settle (scale 1.06 → 1) on the destination reads as arrival. This avoids hiding information or depending on animation completion for visibility.
- Cap ghost bundles per transition (for example at most one bundle per seat for a sweep and per award share for a result) and stagger by 25 ms. Cancel and remove all ghosts on cleanup, on a new transition, or when reduced motion becomes active. Keep total choreography inside the budgets above.
- For an award, use the award share total per winning seat to size the bundle and stagger multiple winners; the pot text remains the awarded total immediately.

### Card presentation

- Give board slots and hole-card slots stable keys per position rather than per card value so empty → face and back → face are transitions on the same element. Keep `data-testid`, accessible card labels, 4-color suit classes, and existing sizes intact.
- Implement card motion as CSS classes or WAAPI on the card wrapper: a dealt card rises/fades slightly from the table center or seat with a small rotation settle; a revealed card flips around its vertical axis (a simple scaleX/rotateY turn using `backface-visibility`) or a short face-in spin if 3D transforms fight absolute seat transforms. The final face is always readable immediately; avoid animating layout size.
- In live mode, the hero's face-up cards deal first, opponent backs follow; on showdown, only opponents' backs flip to their revealed faces. In replay, selecting a hand or stepping forward through board frames animates only newly appearing cards; jumping streets cuts with a quick fade.
- Respect `prefers-reduced-motion` by rendering cards with no transform/keyframe animation.

### Seat and pot treatment

- Keep the current active border, folded opacity, all-in border, winner border, and status badges; add short settle transitions and an optional slow breathing glow on `.table-seat.seat-active .seat-box` via a pseudo-element or box-shadow animation that does not shift layout.
- Animate the pot readout with a small scale bump when its value increases because bets swept in; avoid counting numbers up because tests and users should see the exact final big-blind value immediately.
- Folded markers and badges can fade/slide in with the existing colors; do not delay their text.
- On result, highlight winners with the existing gold seat treatment and award chip stack; optionally add a single soft gold ring pulse on the winning seat border (once, not looping).

## Movement wiring by surface

### Shared `PokerTable`

- Accept optional presentation inputs such as `motionKey`, `motionMode` (`live` | `replay`), `transition` (`initial` | `cut` | `forward` | `backward` | `live`), and `active` (false when a hidden Play tab is not visible).
- Keep `TableModel` and all existing props/classes/test ids intact. Animation state lives in a hook such as `useTableMotion` plus `TableMotionLayer`; callers do not need to manage individual chip positions.
- Store the previous snapshot in a ref keyed by motion key. On each committed render, compute the cue plan before updating refs, run visual effects in an effect after paint, and cancel previous WAAPI animations/ghosts when a new plan starts. Handle React Strict Mode double-invocation without duplicate ghosts (idempotent cancel/cleanup or guard by key).
- Expose a small `data-motion` state attribute on `.table-stage` only if useful for debugging/tests (for example the active cue name), but never make core styling or test semantics depend on animation state.

### Live Play (`PlayPage`, `PlayControls`, `PlayHistory`)

- Build a stable live motion key from `game_id`, current `hand_id`, action count, street/board length, and whether a result is present. A new `hand_id` is a new deal; multiple action snapshots on the same hand animate the latest diff.
- When snapshots arrive rapidly (for example several bots acting before browsers paint), do not queue a backlog. Cancel/replace the current animation and animate from the last rendered snapshot to the latest snapshot. If many actions are coalesced, skip intermediate chip flights and show the newest state with a brief settle rather than replaying stale movements.
- On `connection.reconnected` or a fresh `play.subscribe` snapshot, treat the first state as `initial`/`cut` and reset the motion snapshot so reconnects do not animate old history.
- Pass `active={viewMode === "live" and not document.hidden}`; switching to History cancels live animations, and returning to Live starts from the current state without replay.
- Keep `PlayControls` behavior and timings unchanged. Add only short entrance/pressed feedback, a subtle pending state on the submitted action button, and a reveal transition for the result panel. The 1500 ms `play.continue` timer remains exactly 1500 ms and is never extended by animation; all result choreography finishes comfortably inside it.
- Do not preview a move before the server confirms it. A Fold/Call/Raise click may animate the pressed button, but seat/chip changes wait for the returned snapshot.

### Completed-hand viewer and Play History replay

- Pass `motionMode="replay"` and a motion key from hand id plus frame index. `GameViewer` and `PlayHistory` know how navigation happened:
  - `Previous`/`Next`, `ArrowLeft`/`ArrowRight`, or action-trail adjacent selection → `forward` or `backward`.
  - Street tabs, street jumps (`Shift+Arrow`), hand rail selection, `ArrowUp`/`ArrowDown`, URL restore, and initial load → `cut` (hand changes may still run a short deal if desired, but stay within the cut budget and never replay earlier actions).
- Motion must not change frame derivation or URL state. Rapid key repeats cancel the prior animation and render each selected frame immediately; the last selected frame is always fully legible.
- `ReplayControls`/`ActionTrail` gain short active-item and smooth-auto-scroll polish using reduced-motion-aware `scrollTo` behavior; no navigation logic changes.

### Non-table surfaces

Keep these secondary and fast so the table remains the focus:

- **Play tabs and result/control panels** (`PlayPage`, `PlayControls`): 120–160 ms opacity/translate settle when switching Live/History (hidden panels still use `hidden` semantics) and when replacing controls with the result or game-over panel.
- **Hand rail / match hands / action trail**: animate newly added completed-hand rows with a single background highlight fade; transform active indicators; avoid animating list reordering.
- **Bots directory modal** (`BotsPage` in `admin-ui/src/main.tsx`): fade backdrop and scale/translate dialog 150–180 ms; keep Escape/backdrop close and focus behavior exactly as today.
- **Matches / tournament progress**: transition progress bar fill and status badge updates briefly; highlight new pairings/results or updated standings rows once on live refresh. Do not use FLIP reordering for standings unless simple; a subtle row highlight is enough.
- **Loading/errors/forms**: keep the existing spinner; optionally fade/slide inline errors and setup preview changes 120–150 ms. Do not animate inputs while typing or delay validation messages.
- **Navigation/route changes**: no full-page transition overlay. Only local component/highlight motion; routes still render immediately.

## Interaction with existing behavior and tests

- All current `data-testid`, `data-*` markers, class names used by Playwright, accessible names, keyboard shortcuts, URL state, and focus behavior remain unchanged.
- Animations are visual-only and must not use `display: none`, `visibility: hidden`, or delayed mounting/unmounting for cards, amounts, controls, or results. Tests and screen readers see final content immediately; Playwright's visibility assertions continue to pass.
- Ghost flight and temporary classes must clean up on unmount, route change, view-tab switch, rapid interruption, and reduced-motion change; verify no stray DOM or active animations remain after navigation.
- No new timers gate application behavior. Any effect cleanup/timeouts are animation-only and cancelled with the animation. The existing Play auto-continue timer and result semantics are untouched.
- Existing tests run with normal motion; optionally add a dedicated Playwright case using `page.emulateMedia({ reducedMotion: "reduce" })` to confirm core live/viewer flows remain complete and usable without motion. Avoid brittle assertions that depend on an animation being mid-flight.

## Proposed file changes

New files:

- `admin-ui/src/poker/motion.ts` — pure motion snapshot/cue planner and motion-key helpers (`BigInt` comparisons, transition kinds, award distribution).
- `admin-ui/src/hooks/useReducedMotion.ts` — media-query hook with subscription and SSR/jsdom fallback.
- `admin-ui/src/hooks/useTableMotion.ts` (or `admin-ui/src/components/TableMotionLayer.tsx` plus a hook) — previous-snapshot ref, cue execution, batched rect measurement, WAAPI ghost creation/cancellation.
- `admin-ui/tests/motion.test.ts` — unit tests for the planner and motion keys.

Updated files:

- `admin-ui/src/style.css` — tokens, keyframes, card/seat/pot/tab/modal/progress motion classes, extended reduced-motion rules.
- `admin-ui/src/components/PokerTable.tsx` — motion overlay/anchors and motion props; keep rendering semantics unchanged.
- `admin-ui/src/components/PlayingCard.tsx` — stable slot presentation hooks/classes for deal/flip; no behavior change.
- `admin-ui/src/components/ChipStack.tsx` — shared chip visuals usable by ghost bundles (extract pure chip markup if needed).
- `admin-ui/src/play/PlayPage.tsx`, `PlayControls.tsx`, `PlayHistory.tsx` — live motion key/active state, tab/panel/result feedback, replay integration.
- `admin-ui/src/viewer/GameViewer.tsx` — pass replay motion key and transition kind from navigation.
- `admin-ui/src/components/ActionTrail.tsx`, `admin-ui/src/viewer/HandRail.tsx`, `MatchHands.tsx` — active/insertion/scroll polish.
- `admin-ui/src/main.tsx` — Bots modal and matches/progress polish as scoped above.
- `admin-ui/src/tournaments/TournamentPage.tsx`, `TournamentsPage.tsx` — progress/update highlight polish.
- `admin-ui/e2e/play.spec.ts` / `viewer.spec.ts` (or a small new spec) — reduced-motion sanity and any motion-visible markers chosen for verification.
- `admin-ui/README.md`, `documents/admin-ui.md` — document animation behavior, reduced-motion support, and testing notes.

No changes to `admin-bff/`, `matcher/`, `poker-core/`, `bots/`, or bot protocol.

## Implementation phases

1. **Foundation.** Add motion tokens, reduced-motion hook and CSS extensions, pure motion planner plus unit tests, and the `TableMotionLayer` anchored inside `PokerTable` with no visible flight yet (verify existing suite).
2. **Core table motion.** Implement card deal/reveal, active/fold/all-in settles, staged bet entry, street-to-pot sweep, and pot-to-award flights. Wire live snapshots and replay forward/backward/cut transitions. Confirm result timing stays inside the 1500 ms auto-next window.
3. **Controls and secondary polish.** Add Play result/tab/pending feedback, hand rail/action trail updates, modal transitions, and progress/tournament refresh highlights with the same reduced-motion and interruption rules.
4. **Verification and tuning.** Run unit tests, TypeScript build, and Playwright; tune durations/stagger against real live bot speed; verify rapid stepping, split/side pots, all-in runouts, reconnects, hidden tabs, mobile widths, and reduced-motion mode; remove any motion that causes jank or test instability.

## Verification plan

- Unit tests (`npm run test:unit`) cover planner cues for: first preflop frame, action bet increase, street sweep into pot, board flop/turn/river reveal, live result award including split and side pots, fold/all-in/actor changes, new hand deal, unchanged snapshot, backward transition, and reconnect cut. Verify zero-cue results for non-changes and no `Number` chip arithmetic.
- `npm run build` verifies TypeScript with the new props/hooks.
- Existing Playwright suite (`npm run test:e2e`) passes unchanged for viewer replay, live Play, auto next hand, privacy, history, tournaments, bots, and mocked flows. Add focused checks that no ghost layer remains after transitions/navigation and that a reduced-motion browser context completes core live/viewer flows with the same final content.
- Manually check with real bots: live betting and raises, all-in runout, fold wins, showdown reveals, split/side pots, automatic next hand, leave/reconnect, viewer forward/backward/street/hand jumps, and mobile layout around 375–700 px. Verify no layout jump as cards/ghosts animate.
- Toggle OS reduced motion and confirm cards, chips, pot, awards, tabs, and modal change instantly with no ghost layers or running table animations.

## Acceptance criteria

- Live Play and replay show clear, restrained animations for card deals/reveals, staged bets, street sweeps into the pot, pot awards, active seat emphasis, fold/all-in states, and result settlement.
- The table always reflects the latest server snapshot or selected replay frame immediately; animations never block controls, keyboard navigation, focus, or the automatic next-hand flow, and interrupted/rapid transitions leave no stale ghosts or wrong state.
- Split/side-pot awards distribute chip motion to the correct winning seats, and folded/winner/all-in/active states remain understandable without relying on motion.
- Motion respects `prefers-reduced-motion` in both CSS and JavaScript, pauses/skips for hidden tabs, and leaves accessibility labels/live announcements unchanged.
- No new runtime dependencies or backend/protocol changes are introduced; performance stays smooth using transform/opacity animations and bounded ghost elements.
- Unit, build, and Playwright verification is documented and passing, and `admin-ui/README.md` plus `documents/admin-ui.md` describe the motion behavior and reduced-motion support.
