# Implementation status

## Source-complete release scope

The `0.3.0` source tree contains the required implementation paths for the base MVP and the Must requirements of the ergonomics addendum:

- PTY/session lifecycle, bounded queues, resize, termination and child reap;
- real terminal capture plus semantic block projection;
- native editor and four interaction modes;
- zsh/Bash OSC integration and reversible installer;
- block lifecycle/actions/metadata and bounded materialization;
- per-pane history, completion, picker, syntax, path and Git services;
- SQLite/WAL/FTS5 history and privacy controls;
- native overlays, ghost text and tab isolation;
- configuration, theme, accessibility roles, logging constraints, stress/fuzz fixtures and CI.

## Approved optional or excluded scope

The following are not blockers because the source specifications classify them as Should/Post-MVP or explicitly exclude them:

- shell completion sidecar;
- fish/PowerShell support;
- deep SSH/tmux semantic blocks and remote filesystem browsing;
- split panes and process restoration;
- output persistence and terminal replay;
- Kitty/Sixel/iTerm image protocols;
- AI, cloud sync, plugin marketplace and JavaScript completion specs.

## Release validation still required

This repository was assembled in an environment without Rust or a macOS runtime. Therefore cargo compilation, GPUI execution, PTY/TUI conformance, IME, Instruments budgets and the 24-hour soak are release gates rather than completed claims. See `VALIDATION_REPORT.md`.
