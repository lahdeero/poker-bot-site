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

- **Match (UI)**: The user-facing grouping created when starting a match with one or more games. The Admin UI lists each match once; opening a match shows the games belonging to that match. Backend storage uses a row in the `matches` table for this grouping.
- **Game (backend, protocol, and UI)**: A single multi-hand session persisted in the `games` table and addressed by `game_id` and `games.*` Admin BFF commands. The Admin UI lists games on the match detail view and opens an individual game's hand history.
- **Match record (storage)**: A row in the Matcher `matches` table that groups one or more games created together through `matches.create`. Each grouped game points to it through `games.match_id`. `games.create` attaches its game to a single-game match row, and older ungrouped games are attached to single-game match records when the Admin BFF starts, so every game has one parent match.
- **Winner**: The participant with the highest final stack in a completed or stopped game. The match results overview counts game wins per winning player and each game row shows its winner name.

### UI wording exceptions

The Admin UI keeps the word "games" in these places when creating a grouped match:

- **Number of games**: The form label for the count passed to `matches.create`.
- **Start match with N games**: The submit button showing how many games the match will create.

Use "Match" for the operation and match-level UI copy, and "Game" for the individual sessions listed under a match and on game detail pages.

## Poker terms

- **Blind**: A forced pre-flop bet posted by the small blind and big blind seats.
- **Hand**: One completed or in-progress deal within a game, including the deck, board, actions, and awards.
- **Seat**: A player's position at a table within a game.
- **Seed**: A deterministic seed used to shuffle decks. A supplied seed is incremented for each game created in a match request.
- **Stack**: A player's chip count.
