# Bots Directory Plan

## Purpose

Add a top-level **Bots** directory next to **Matches** so local users can browse every registered bot as a player-style card and inspect a bot's profile, record, and recent matches.

## BFF protocol

- Extend `ADMIN_BOT_REGISTRY` entries with an optional `description` string. Keep existing registries valid when the field is absent.
- Include `description` in `bots.list` responses alongside the existing `id`, `name`, `player_id`, and opaque `bot_type`.
- Add `bots.get` accepting `bot_id`. It returns:
  - `bot`: the `bots.list` DTO for that bot.
  - `stats`: `games` (games the bot's `player_id` participated in across all stored match records) and `wins` (completed or stopped games where the bot tied for the highest final stack, matching `winners` semantics).
  - `recent_matches`: at most five matches containing the bot, newest first by `created_at` then `match_id`, each with `match_id`, `status`, `requested_games`, `created_at`, `finished_at`, and that bot's `games` and `wins` in the match.
- Unknown bot IDs return `unknown_bot`; malformed or missing `bot_id` returns `invalid_request`.

## Admin UI

- Add `Bots` to the top navigation directly next to `Matches`, and route `/bots` to the directory page.
- Render all registered bots as player-style cards with the shared deterministic `BotAvatar`, name, group/type context, and brief description. Missing descriptions show safe fallback copy.
- Clicking a card opens an accessible modal (`role="dialog"`, `aria-modal`, labelled heading, Escape/backdrop/close controls) that loads `bots.get` and displays the full description, games played, wins, and links to the five most recent matches (`/matches/:matchId`).
- Include loading, error/retry, and empty recent-match states. Keep cards keyboard-operable and responsive.

## Registry descriptions and docs

- Add short descriptions for the baseline and optional bots in `scripts/dev.sh` and the Playwright registry.
- Update Admin BFF/Admin UI READMEs, protocol documentation, glossary, and mock backend/e2e coverage.

## Verification

- Rust unit tests cover `bots.list` descriptions, `bots.get` stats/win rules, recent-match limit/order, and errors.
- Playwright covers navigation, cards, descriptions, modal details, recent match links, close controls, and a real-stack `bots.get` load.
- Run `cargo test -p admin-bff`, `npm run test:unit`, `npm run build`, and the relevant Playwright specs.
