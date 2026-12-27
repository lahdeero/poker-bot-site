# Hand UUID Identifier Plan

## Goal

Give every stored poker hand a unique UUID that is persisted in SQLite and shown in the
Admin UI hand viewer.

## Design

- Add a `uuid` text column to the Matcher `hands` table with a unique index.
- Generate a UUID v4 for each completed hand when it is recorded, keep the existing
  `core_hand_id` / `hand_id` values for Protocol v1 compatibility, and include `uuid` in
  stored and live public hand JSON.
- Backfill existing hand rows during `SqliteRepository` migration so legacy databases gain
  stable unique UUIDs without losing stored hand data.
- Carry the database `uuid` through Admin BFF `games.get`, `hands.list`, `hands.get`, and
  `hand.completed` payloads.
- Show the selected hand UUID in the hand viewer header and attach it to hand-rail rows as
  a data attribute.

## Verification

- Matcher integration tests cover unique UUIDs across games, UUID/public JSON agreement,
  and legacy row migration/backfill idempotence.
- Admin BFF tests cover `uuid` in list, detail, snapshot, and stored-row precedence.
- Admin UI unit/build checks and Playwright coverage verify the UUID is rendered and changes
  when selecting another hand.
