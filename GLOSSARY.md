# Glossary

This glossary defines terms used across the Poker Bot Site. Use it when writing UI copy, documentation, and code comments.

## Application terms

- **Admin BFF**: The local WebSocket service in `admin-bff/` that exposes public data, launches registered bots, and streams progress. It is the transport and DTO boundary for `matcher`.
- **Admin UI**: The React interface in `admin-ui/` that talks to the Admin BFF and includes the match archive, hand viewer, and local Play-with-bots flow.
- **Hand viewer**: The table-centered replay UI on a game page that steps through completed hands by action/board frame and street, with a right-side hand rail for switching hands. It shows each seat's revealed hole cards for the completed hand, stages street bets as chip stacks in front of players, combines those bets into the pot when the next street is dealt, displays stacks in big-blind units, and can sort hands by pot size.
- **Bot**: A player implementation that receives player-scoped observations and returns one legal poker action. Bot executables use Protocol v1 over JSON Lines.
- **Bot directory**: The Admin UI `/bots` page opened by the top-bar **Bots** link. It lists every registered bot as a player-style card with the shared deterministic avatar and brief registry description; opening a card shows a modal profile loaded by `bots.get` with the full description, games played, wins, and up to five recent match links.
- **Tournament**: The Admin UI `/tournaments` page opened by the top-bar **Tournaments** link. Users select attending registered bots (everyone by default), the tournament type (Swiss only for now), and the number of rounds. A tournament plays heads-up Swiss pairings with byes for odd fields; every pairing creates a normal stored match/game, and `/tournaments/:tournamentId` shows derived standings and round-by-round results.
- **Matcher** (`matcher/`): The Rust crate that coordinates multi-hand sessions, calls player agents, and persists records in SQLite. It delegates poker rules and settlement to `poker-core`.
- **Poker Core** (`poker-core/`): The rules engine and hand evaluator. It is the sole authority for Hold'em rules, legality, chips, and settlement.
- **Protocol v1**: The versioned JSON Lines contract between `matcher`/Admin BFF and bot processes.
- **Play session**: A single game started from the Admin UI `/play` flow where one seat is the local human (**You**) and the other seats are selected registered bots. Play sessions use the same matcher, poker-core rules, SQLite persistence, match rows, completed-hand storage, and hand viewer as bot-only games. The browser holds a per-session capability token in `sessionStorage`; the Admin BFF delivers human-only table snapshots over a targeted `play.*` channel, and in-progress opponent hole cards never cross the wire.
- **Hero**: The human seat in a Play session (displayed as **You**), always anchored in the bottom-middle seat in the live table and the post-session completed-hand viewer. The hero sees their own hole cards while a hand is live; opponents' cards are revealed only when a showdown or all-in result is shown.

## Match and game terminology

- **Match (UI)**: The user-facing grouping created when starting a match with one or more games. The Admin UI lists each match once; opening a match shows the games belonging to that match. Backend storage uses a row in the `matches` table for this grouping.
- **Game (backend, protocol, and UI)**: A single multi-hand session persisted in the `games` table and addressed by `game_id` and `games.*` Admin BFF commands. The Admin UI lists games on the match detail view and opens an individual game's hand history.
- **Match record (storage)**: A row in the Matcher `matches` table that groups one or more games created together through `matches.create`. Each grouped game points to it through `games.match_id`. `games.create` and `play.create` attach their game to a single-game match row, and older ungrouped games are attached to single-game match records when the Admin BFF starts, so every game has one parent match. The Matches archive therefore includes completed, stopped, or in-progress Play sessions as single-game matches.
- **Winner**: The participant with the highest final stack in a completed or stopped game. Every matches list row and the match results overview list every player in the match with their game wins (zero included, the match winner with the most game wins ranked first), and each game row shows its winner name.

### UI wording exceptions

The Admin UI keeps the word "games" in these places when creating a grouped match:

- **Number of games**: The form label for the count passed to `matches.create`.
- **Start match with N games**: The submit button showing how many games the match will create.

Use "Match" for the operation and match-level UI copy, and "Game" for the individual sessions listed under a match and on game detail pages.

## Poker terms

- **Blind**: A forced pre-flop bet posted by the small blind and big blind seats.
- **Hand**: One completed or in-progress deal within a game, including the deck, board, actions, and awards. Each stored hand has a database-persisted UUID shown in the hand viewer.
- **Seat**: A player's position at a table within a game.
- **Seed**: A deterministic seed used to shuffle decks. A supplied seed is incremented for each game created in a match request.
- **Stack**: A player's chip count.
