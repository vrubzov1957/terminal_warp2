# Contributing

1. Read `docs/ARCHITECTURE.md` and the ADRs before changing ownership boundaries.
2. Keep GPUI types inside `nexus-ui` and `nexus-app`.
3. Do not introduce unbounded channels in PTY paths.
4. Add a deterministic fixture for every terminal-parser regression.
5. Run `./scripts/check.sh` before submitting a change.
6. Changes to shell integration require zsh and Bash tests with popular frameworks and existing hooks.
7. Any new OSC feature needs a threat analysis and explicit size limits.
