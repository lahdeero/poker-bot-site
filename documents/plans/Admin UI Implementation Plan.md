# Admin UI Implementation Plan

## Scope

Implement the first local React admin client described in `Admin UI Plan.md`. The client uses the existing Admin BFF v1 WebSocket protocol and does not add backend commands or poker logic.

## Work sequence

1. Add an independent `admin-ui/` Vite + React + TypeScript package with lightweight routing and a typed WebSocket client.
2. Implement recent game listing, status filtering, offset pagination, lifecycle summaries, and empty/loading/error states.
3. Implement game details, participant stacks, ordered public hand summaries, hand detail, and explicit latest-100 history messaging.
4. Implement bot selection and validated asynchronous game creation, preserving input on errors and navigating to the queued game.
5. Add responsive accessible styling and document local development/build instructions in `admin-ui/README.md` and the root README if present.
6. Build the frontend to verify integration and compilation; do not introduce backend behavior or claim end-to-end live-server verification unless a configured BFF is available.

## Key constraints

- Use only the versioned `/ws` contract documented in `admin-bff/README.md`.
- Keep IDs and chip quantities as decimal strings; avoid arithmetic through JavaScript `number`.
- Render public history only; never use or expose hole cards.
- Subscribe only after the initial game snapshot, then unsubscribe and clean up on navigation. Reconnect with a fresh snapshot.
- Keep BFF deployment local-only; the browser provides bot IDs, never executable configuration.
