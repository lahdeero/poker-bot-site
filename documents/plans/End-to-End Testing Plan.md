# End-to-End Testing Plan

## Goal

Verify the local Poker Bot Site from the browser boundary: a user opens the Admin UI, selects registered bots, starts a game, watches it finish through the Admin BFF, and inspects public hand history. The first slice is one deterministic Playwright smoke test that runs the real stack (Vite UI, Admin BFF, calling-station bot executable, and an isolated SQLite database).

## Current state

- `poker-core` and `matcher` have Rust tests for rules, evaluation, and orchestration.
- `admin-bff` exposes a localhost WebSocket contract and launches registered bot processes.
- `admin-ui` is a React/Vite client with no browser-level tests.
- There is no single command that proves the UI, WebSocket protocol, bot subprocess, and SQLite persistence work together.

## Scope

### In scope for this slice

- Add Playwright Test to `admin-ui` as a dev dependency.
- Add a Playwright configuration that starts the real Admin BFF and Vite dev server on dedicated localhost ports.
- Isolate test state from developer data:
  - use a dedicated `.test-tmp/` SQLite database (gitignored),
  - use a fixed seed and one game so runs are reproducible,
  - use two calling-station seats whose executable is built before the test starts,
  - reuse no existing server (`reuseExistingServer: false`) so tests never attach to a developer's running stack.
- Cover one critical browser journey:
  1. open `/games/new`,
  2. add both registered calling-station seats,
  3. set max hands to 2 and a fixed seed,
  4. start the match and confirm navigation to the new game,
  5. wait for the game to reach `completed`,
  6. confirm the hand history contains completed hands and selecting a hand shows the public board, action log, and pot awards,
  7. return to `/matches` and confirm the completed game appears in the list.
- Document how to install the browser and run the E2E command.

### Out of scope for now

- Cross-browser coverage (Firefox/WebKit), visual regression, and mobile viewport matrices.
- Match creation with multiple games, filtering/pagination edge cases, failed-bot states, reconnect behavior, and games over 100 hands.
- CI service provisioning. The plan keeps the command CI-friendly, but no pipeline is added in this slice.
- Replacing Rust unit/integration tests. Browser tests exercise only journeys that need the assembled system.

## Test architecture

### Layers

1. **Unit tests** (`cargo test -p poker-core`, `cargo test -p matcher`): pure rules, hand evaluation, persistence, and seeded orchestration.
2. **Protocol tests** (future): direct WebSocket command/error assertions against the BFF, including invalid settings, unknown bot IDs, pagination bounds, and subscription behavior.
3. **Browser E2E** (this slice): Playwright drives the React UI served by Vite through the real BFF and subprocess bots. Assertions target user-visible roles/text and public data only.

### Playwright setup

- Location: `admin-ui/playwright.config.ts` and `admin-ui/e2e/`.
- Test runner command: `npm run test:e2e --prefix admin-ui`.
- `pretest:e2e` builds `admin-bff` and `calling-station` into the shared workspace `target/debug/` so the BFF always launches the current bot executable.
- Playwright `webServer` array launches:
  - Admin BFF on `127.0.0.1:18080` with `ADMIN_BIND`, `ADMIN_DB=.test-tmp/e2e.sqlite`, and a server-owned `ADMIN_BOT_REGISTRY` pointing at the built calling-station binary.
  - Vite on `127.0.0.1:15173` with `VITE_ADMIN_WS=ws://127.0.0.1:18080/ws`.
- Dedicated ports prevent collisions with `scripts/dev.sh` (`8080`/`5173`). A stale database file is removed before the BFF starts.
- Traces are captured on first retry; retries are disabled locally by default to keep failures visible, with `CI` enabling one retry.
- Each test creates its own game and identifies it from the URL, so assertions do not depend on an empty database.

### Determinism

- Both bot seats run `calling-station`, which checks or calls and never raises. With 100 big blinds and a 2-hand limit, both players stay funded and the game stops with `requested_hands_complete`.
- The fixed seed makes the dealt cards and action log reproducible, while assertions avoid hard-coding card values unless the seed is intentionally changed.
- The test waits for explicit UI states (`completed`, two hand rows, selected hand detail) rather than fixed sleeps.
- The community board is read from the latest `board_dealt` event because each event carries the cumulative board; concatenating all events would duplicate cards.

## Running locally

```sh
cd admin-ui
npm install
npx playwright install chromium
npm run test:e2e
```

From the repository root, the same runner can be invoked with `npm run test:e2e --prefix admin-ui` after `admin-ui` dependencies are installed.

The test starts and stops the BFF and Vite automatically. On failure, inspect the Playwright HTML report (`admin-ui/playwright-report/`) and test artifacts (`admin-ui/test-results/`).

## Verification criteria for this slice

- `npm run test:e2e` passes from a clean checkout after dependencies and Chromium are installed.
- The E2E test fails if the BFF is unavailable, the bot binary cannot start, game creation breaks, or the UI stops rendering completed hand history.
- The test never writes to the developer's `poker.sqlite` and does not require ports `8080` or `5173`.
- `admin-ui/README.md` and the root `README.md` explain how to run E2E tests.

## Future work

- Add BFF protocol-level tests for every WebSocket command and error code.
- Add negative UI journeys: duplicate/invalid bot selection, malformed settings, unknown bot, BFF disconnect/reconnect.
- Add match creation and pagination coverage once the UI exposes those paths.
- Run E2E in CI with a cached Chromium install and uploaded Playwright traces/reports on failure.
- Add a small dependency-free script to seed legacy/failed games if those states need stable browser fixtures.
