# calling-station

Minimal Rust bot implementing Protocol v1 from [`documents/bots.md`](../../documents/bots.md) and [`documents/protocol/protocol-v1.schema.json`](../../documents/protocol/protocol-v1.schema.json).
It reads one JSON Lines `decision_request` at a time from stdin and writes one `decision`
response with the matching `request_id` to stdout. Diagnostics go to stderr.

Its policy is deliberately simple: check when `observation.legal_actions.can_check` is true;
otherwise call when `can_call` is true. It does not inspect cards or raise. If neither action is
legal, it exits with a diagnostic instead of inventing an action.

Build it from this directory with:

```sh
cargo build --release
../../target/release/calling-station
```

Matcher can launch the executable directly as a subprocess. Keep stdout reserved for protocol
responses; use stderr for diagnostics.
