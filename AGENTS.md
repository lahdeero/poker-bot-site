# Project guide for agents

## Project structure

- See [`GLOSSARY.md`](GLOSSARY.md) for shared project terminology, especially the distinction between UI "Match" wording and backend "game" records.

- `poker-core/` is the deterministic Texas Hold'em rules engine and hand evaluator.
- `matcher/` coordinates seeded multi-hand matches and SQLite persistence; it depends on `poker-core`.
- `bots/` contains protocol-speaking player executables. `bots/calling-station/` is the minimal check-or-call example.
- Bot authors and agents must follow [`documents/bots.md`](documents/bots.md) for bot structure, protocol behavior, privacy boundaries, and compatibility expectations.
- `admin-bff/` is the local WebSocket service that runs registered bot processes and exposes public game data.
- `admin-ui/` is the React admin UI for the BFF.
- `documents/plans/` stores project plans and design notes. Always save plans there and update the relevant existing plan when appropriate.
- The root `Cargo.toml` defines a workspace for the Rust packages. Use the root `Cargo.lock` for dependency resolution.

## Working guidance

- Add (AI) to commits. For example "Updated README.md (AI)".
- Keep rules and hand evaluation in `poker-core`; keep multi-hand orchestration and persistence in `matcher`; keep strategy and bot protocol behavior under `bots`; keep transport/DTOs in `admin-bff` and presentation in `admin-ui`.
- Read a package's README and manifest before changing it.
- Keep the JSON Lines contract between bots and Matcher compatible unless the task explicitly changes it.
- Add or update a plan in `documents/plans/` before implementation work that needs a plan.
- Treat generated build output, dependency caches, and toolchains as local files, not project source; root `.gitignore` excludes these directories.
