# Admin UI

`admin-ui` is the React admin interface for the Admin BFF. It lists matches, opens a match to show a results overview of who won and how many games, lists its games with each game's winner name, shows public hand history per game, and starts matches with registered bots (the local dev script registers both `calling-station` and `aggressive-70` seats); see [`GLOSSARY.md`](../GLOSSARY.md) for match/game terminology.

See `admin-ui/README.md` for local development and build instructions. The UI does not add authentication or poker rules.
