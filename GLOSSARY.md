# Glossary

This glossary defines terms used across the Poker Bot Site. Use it when writing UI copy, documentation, and code comments.

## Application terms

- **Admin BFF**: The local WebSocket service in `admin-bff/` that exposes public data, launches registered bots, and streams progress. It is the transport and DTO boundary for `matcher`.
- **Admin UI**: The React interface in `admin-ui/` that talks to the Admin BFF.
- **Bot**: A player implementation that receives player-scoped observations and returns one legal poker action. Bot executables use Protocol v1 over JSON Lines.
- **Matcher** (`matcher/`): The Rust crate that coordinates multi-hand sessions, calls player agents, and persists records in SQLite. It delegates poker rules and settlement to `poker-core`.
- **Poker Core** (`poker-core/`): The rules engine and hand evaluator. It is the sole authority for Hold'em rules, legality, chips, and settlement.
- **Protocol v1**: The versioned JSON Lines contract between `matcher`/Admin BFF and bot processes.

## Match and game terminology

- **Match (UI)**: The user-facing term for a single persisted multi-hand session in the Admin UI. The UI lists matches, opens a match detail page with its hand history, and labels records with "Match". Backend and protocol records for the same session are still called games (see below).
- **Game (backend and protocol)**: A single multi-hand session persisted in the `games` table and addressed by `game_id` and `games.*` Admin BFF commands. The Admin UI presents a game as a Match.
- **Match record (storage)**: A row in the Matcher `matches` table that groups one or more games created together through `matches.create`. Each grouped game points to it through `games.match_id`.

### UI wording exceptions

The Admin UI keeps the word "games" in these two places when creating a grouped match:

- **Number of games**: The form label for the count passed to `matches.create`.
- **Start match with N games**: The submit button showing how many games the match will create.

Use "Match" everywhere else in UI copy, including navigation, headings, detail pages, loading states, empty states, and errors.

## Poker terms

- **Blind**: A forced pre-flop bet posted by the small blind and big blind seats.
- **Hand**: One completed or in-progress deal within a game, including the deck, board, actions, and awards.
- **Seat**: A player's position at a table within a game.
- **Seed**: A deterministic seed used to shuffle decks. A supplied seed is incremented for each game created in a match request.
- **Stack**: A player's chip count.
