# Project guide for agents

## Project structure

- Start with [`documents/README.md`](documents/README.md) for the current project overview, repository map, data model, change locations, and commands.
- Current project documentation lives in the `documents/` root (`documents/admin-bff.md`, `documents/admin-ui.md`, `documents/matcher.md`, `documents/poker-core.md`, `documents/bots.md`, `documents/calling-station.md`). Protocol artifacts live under `documents/protocol/`.
- `documents/plans/` contains **initial work documents only**. Plans record the original design/work intent before or during implementation and may become stale; they are not the current contract. Put any needed new plan there before implementation work that needs a plan, and put the final current documentation in the `documents/` root (or the appropriate package README for run/build details).
- See [`GLOSSARY.md`](GLOSSARY.md) for shared project terminology, especially the distinction between UI "Match" wording and backend "game" records.
- `poker-core/` is the deterministic Texas Hold'em rules engine and hand evaluator.
- `matcher/` coordinates seeded multi-hand matches and SQLite persistence; it depends on `poker-core`.
- `bots/` contains protocol-speaking player executables. `bots/calling-station/` is the minimal check-or-call example; `bots/aggressive-70/`, `bots/pbs-1/`, and the external adapters have their own READMEs and verification notes.
- Bot authors and agents must follow [`documents/bots.md`](documents/bots.md) for bot structure, protocol behavior, privacy boundaries, and compatibility expectations.
- `admin-bff/` is the local WebSocket service that runs registered bot processes and exposes public game data, Play sessions, and tournaments.
- `admin-ui/` is the React admin UI for the BFF.
- The root `Cargo.toml` defines a workspace for the Rust packages. Use the root `Cargo.lock` for dependency resolution.

## Working guidance

- Commit completed work before marking a task done. Stage only the files changed for the task (leave unrelated dirty files untouched), use a concise message ending in (AI) such as "Updated README.md (AI)", and verify the commit exists.
- Do not leave finished work uncommitted in the workspace.
- Keep rules and hand evaluation in `poker-core`; keep multi-hand orchestration and persistence in `matcher`; keep strategy and bot protocol behavior under `bots`; keep transport/DTOs in `admin-bff` and presentation in `admin-ui`.
- Read a package's README and manifest before changing it.
- Keep the JSON Lines contract between bots and Matcher compatible unless the task explicitly changes it.
- When implementation or structure changes, update the current documentation in the `documents/` root instead of leaving only a plan or package notes. Plans in `documents/plans/` stay as initial work documents.
- Treat generated build output, dependency caches, and toolchains as local files, not project source; root `.gitignore` excludes these directories.
