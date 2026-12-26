# Bot Development Guide

This guide describes how bots in this repository are expected to behave and where their code belongs. It applies to new bots and changes to existing bots. The versioned wire contract is defined in [the Bot Standard Structure and Matcher Protocol Plan](plans/Bot%20Standard%20Structure%20Plan.md); update that contract when a protocol change is explicitly intended.

## Where bot code belongs

- Put each player implementation in its own directory under `bots/`.
- Keep strategy and bot-specific state in the bot package. Poker rules, legal-action calculation, turn order, chip accounting, and settlement belong to `poker-core` and `matcher`.
- A bot must not depend on Matcher internals or SQLite. It should be possible to implement the protocol in any language using the wire contract alone.
- Read the existing example's [README](../bots/calling-station/README.md) and [manifest](../bots/calling-station/Cargo.toml) before creating another Rust bot. Reuse shared project dependencies and workspace conventions where practical.
- Keep `calling-station` as a small protocol example. Do not turn it into the home for unrelated strategies.

## Process and protocol behavior

Bots communicate with Matcher using Protocol v1 JSON Lines over stdin and stdout:

1. Read one complete UTF-8 JSON request line from stdin for each turn.
2. Validate that the message type and protocol version are supported.
3. Decide from the supplied current observation and return exactly one JSON response line.
4. Copy the request's `request_id` into the response and flush stdout.

The protocol fields, action encoding, and examples are documented in the protocol plan. Keep these rules in mind:

- Reserve stdout for protocol responses. Send logs, warnings, and debugging details to stderr.
- Never print banners, progress messages, or extra JSON objects to stdout.
- Treat `legal_actions` as the authoritative set of available choices and bounds. Return an action compatible with it; Matcher and `poker-core` still validate every action.
- For `bet` and `raise_to`, `total` is the resulting contribution on the current street, not the extra amount to add.
- Do not guess missing fields, invent an illegal fallback, or silently retry after an invalid request or response. Fail clearly to stderr and exit non-zero when the bot cannot process a request.
- Keep decimal-string identifiers and chip quantities as strings on the wire. Do not convert them through a floating-point representation.

Matcher may keep a bot process alive across turns. A bot can retain private strategy memory within that process, but each decision must use the fresh observation in its request and must not rely on state omitted from the protocol.

## Information boundaries

- Use only the observation provided for the acting player. It includes that player's hole cards and public game information; opponents' hole cards must remain unavailable.
- Never attempt to inspect Matcher memory, files, process arguments, or other players' data to obtain hidden state.
- Do not add authoritative engine handles, secrets, or opponent private cards to requests, logs, or persisted action data.
- Keep strategy randomness separate from Matcher deck seeding. If a protocol later provides an explicit bot seed, follow that version's rules rather than assuming deck seeds control strategy.

## Strategy and reliability

- Make the decision policy explicit and bounded by the supplied observation. Keep strategic heuristics in the bot package rather than changing shared rules to accommodate one strategy.
- Handle every legal action shape the bot claims to support. If an action cannot be represented or selected, report the problem instead of manufacturing a response.
- Keep per-turn processing finite so the bot can respond within Matcher’s configured deadline.
- Avoid requiring a separate SDK: a bot should be able to parse and emit the documented JSON directly. Helpers are fine when they do not change the wire contract.

## Build and run

Follow the package's README for its build and launch commands. For Rust packages, use the repository root workspace and lockfile. A bot executable must work when Matcher launches it directly as a subprocess; do not require an interactive shell or terminal.

When adding a bot, document its purpose, strategy, supported protocol version, build command, and launch command in that bot's README. Document configuration or runtime assumptions that another developer needs to reproduce a local run.

## Compatibility and change scope

- Preserve Protocol v1 behavior for existing bots. Add a field only if old consumers can safely ignore it and its meaning is optional.
- Changes to required fields, types, action meanings, or privacy boundaries require an explicit protocol version change and corresponding updates to Matcher, fixtures, and documentation.
- Keep transport concerns out of bot strategy and `poker-core`; Matcher owns the process adapter and validates bot output.
- If a task changes protocol behavior, update the protocol plan and relevant conformance fixtures along with the implementation.

