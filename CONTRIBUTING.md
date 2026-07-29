# Contributing

Nexus Terminal treats terminal correctness as a higher priority than visual behavior.

Before submitting a change:

1. Keep GPUI types inside `nexus-ui` and the composition root.
2. Do not expose mutable terminal state to the UI thread.
3. Do not add unbounded channels or blocking I/O to an input/render callback.
4. Bind every asynchronous prompt result to session ID, request ID and editor generation.
5. Never execute completion, preview or path text.
6. Add unit tests for state transitions and a regression fixture for terminal/protocol changes.
7. Run `./scripts/check.sh` and `python3 scripts/static-validate.py` on macOS.
8. Update `docs/REQUIREMENTS_TRACEABILITY.md` when a requirement changes state.

Changes to GPUI, `gpui-terminal`, `alacritty_terminal`, `portable-pty`, SQLite schema or shell integration require a dedicated review section explaining compatibility and rollback.
