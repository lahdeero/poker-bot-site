# Matcher

`matcher` coordinates seeded multi-hand games, calls player agents, and persists match data in SQLite. It delegates hand rules and settlement to `poker-core`.

Run the sample game with `cargo run -p matcher --example play_game`.
