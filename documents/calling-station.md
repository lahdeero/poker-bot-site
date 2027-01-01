# Calling Station

`bots/calling-station` is the minimal Protocol v1 JSON Lines reference bot in Rust. It checks when possible and otherwise calls; it never reads cards or raises. It exists as a small example of the process contract, not as a strategy target.

- Source: `bots/calling-station/src/main.rs`
- Tests: `bots/calling-station/tests/protocol_context.rs` (legacy and public-context request handling)
- Build: `cargo build -p calling-station --release`
- Run: `target/release/calling-station`

Keep stdout for protocol messages and send diagnostics to stderr. See [`bots.md`](bots.md) for the bot contract.
