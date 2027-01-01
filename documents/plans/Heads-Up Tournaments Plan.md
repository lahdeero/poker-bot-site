# Heads-Up Tournaments Plan

## Goal

Add a **Tournaments** link to the top navigation next to **Matches**, **Bots**, **Play**, and **+ New match**, and let the local user start a heads-up Swiss tournament across registered bots. The user chooses which bots attend (all registered bots by default), the tournament type (Swiss, the only supported type for now), and the number of rounds.

## Current baseline

- `admin-bff/src/main.rs` exposes bot-only matches/games, Play sessions, and public reads over one WebSocket protocol. Games are started as background workers and stored in SQLite through `matcher::SqliteRepository`.
- The Admin UI header (`admin-ui/src/components/Layout.tsx`) links to Matches, Bots, Play, and `+ New match`.
- Existing `BotPicker` groups registered bot seats and supports add/remove controls. The Matches page shows matches and links to game hand viewers.

## Scope

### In scope

- Header **Tournaments** link and `/tournaments` setup/archive page plus `/tournaments/:tournamentId` detail page.
- Setup form with bot attendance defaulting to every registered bot, a tournament type selector defaulting to **Swiss**, and an **Number of rounds** field (1–100, default 3).
- New BFF commands: `tournaments.create`, `tournaments.list`, and `tournaments.get`, plus global `tournaments.changed` broadcasts.
- Heads-up Swiss pairing only: one bot per opponent per round, a bye for odd fields, no immediate rematches when avoidable, deterministic seeds, and games persisted through the existing matches/games/hands tables so every tournament game opens in the existing hand viewer.
- Tournament persistence tables for tournament configuration, entrants, and pairings. Tournaments run in a background thread that creates one match per pairing, waits for each round to finish, and updates progress until all rounds complete.
- Standings derived from completed games: 1 point per win or bye, 0.5 per draw, with Buchholz and net-chip tiebreaks.
- Docs, glossary, unit tests for pairing/standings/validation, and Playwright coverage against the real stack.

### Out of scope

- Non-heads-up tables, non-Swiss formats, brackets, rebuys, blinds escalation, or prize payouts.
- Resuming an in-progress tournament after a BFF restart; interrupted queued/running tournaments are marked failed.
- Bot protocol changes or changes to existing matches/games DTOs.

## API

- `tournaments.create` accepts optional `bot_ids` (defaults to every registered bot when omitted or empty), optional `format` (or `type`, default `"swiss"`; only Swiss accepted), optional `rounds` (1–100, default 3), and optional game overrides `hands` (default 20), `initial_stack` (default `"200"`), `small_blind`/`big_blind` (defaults `"1"`/`"2"`), and `seed`. At least two unique registered bots are required. Returns `{accepted, tournament_id, status}`.
- `tournaments.list` returns newest-first tournament summaries with entrants, standings, round progress, and game counts. `tournaments.get` accepts `tournament_id` and returns the same summary plus round-by-round pairings, results, and links to `game_id`/`match_id`.
- Tournament games use deterministic seeds from `seed + (round - 1) * 1000 + board index` and are normal stored games/matches, so scores and hand review reuse existing persistence and routes.

## Verification

- `cargo test -p admin-bff` covers Swiss pairing/byes/rematches, standings math, and creation validation.
- `cd admin-ui && npm run build && npm run test:unit` checks TypeScript and pure helpers.
- `cd admin-ui && npx playwright test e2e/tournaments.spec.ts` runs real-stack checks for navigation, default field, setup, completion, archive, and odd-field byes/rematch avoidance.
