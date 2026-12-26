# Admin BFF

`admin-bff` is a localhost WebSocket service for listing and creating games and streaming public progress. It launches only server-registered bot executables and stores games through Matcher.

See `admin-bff/README.md` for configuration, protocol, timeout, and diagnostics details. It includes additive Protocol v1 public hand context (`hand`, optional bounded `previous_hands`) and has no authentication; it is intended for local use.
