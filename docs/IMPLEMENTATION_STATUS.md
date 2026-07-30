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

## Current UI and intelligence hardening

The current source also uses the native transparent macOS titlebar with OS-owned traffic lights and resizable window bounds, provides visible cyclic Ctrl+R navigation plus read-only bash/zsh history sources, supports Up/Down prompt history with draft restoration, fixes local OSC 7 classification for Git context, and exposes right-click block actions plus an explicit selectable text mode. PATH executable completion is populated asynchronously from a bounded cache rather than through per-keystroke process execution.

The current source additionally anchors short block timelines at the bottom, provides browser-style SFTP navigation with stale-response protection, retries Git context safely across transient failures/CWD changes, and marks validated existing paths directly in the native editor. The authoritative terminal screen remains `gpui-terminal` backed by `alacritty_terminal`; the local `vte` parser is only a semantic metadata projection.

The latest input hardening starts the composer at one row, grows it to a six-row cap, restores Shift+Enter multiline insertion, keeps Ctrl+R selection inside fixed visible rows and closes the focused query with Escape. Up/Down history combines current-pane commands with the bounded in-memory history cache, while multiline drafts retain editor-owned cursor navigation. Right-click no longer starts text selection, focuses the target block and opens a pointer-anchored action menu. Development launches also pass the repository root explicitly into new local shell sessions so Git context is not lost when the macOS bundle inherits an unrelated process CWD.

## Approved optional or excluded scope

The following are not blockers because the source specifications classify them as Should/Post-MVP or explicitly exclude them:

- shell completion sidecar;
- fish/PowerShell support;
- deep SSH/tmux semantic blocks and remote filesystem browsing;
- split panes and process restoration;
- output persistence and terminal replay;
- Kitty/Sixel/iTerm image protocols;
- AI, cloud sync, plugin marketplace and JavaScript completion specs.

## SSH Manager stage

The current tree contains a functional Stage 3 foundation rather than the complete SSH Manager 1.0 scope:

- saved hosts and `~/.ssh/config` alias import;
- system OpenSSH capability discovery;
- dedicated ControlMaster broker with short private runtime sockets;
- native askpass/keychain routing;
- managed SSH tabs using the existing PTY/terminal path;
- structured SFTP directory listing and file transfer;
- transfer progress/cancellation models;
- local, remote and dynamic forwarding backend;
- remote browser and upload/download actions in the SSH sidebar.

The remaining Stage 3 product gaps include Quick Connect, full folders/tags/favorites CRUD, dedicated unknown/changed host-key dialogs, drag-and-drop upload, complete transfer retry/resume/queue UX, forwarding management UI, reconnect/sleep-wake orchestration and the full Enhanced Remote integration flow. These are not claimed as complete by this source archive.

## Release validation still required

This repository was assembled in an environment without Rust or a macOS runtime. Therefore cargo compilation, GPUI execution, PTY/TUI conformance, IME, Instruments budgets and the 24-hour soak are release gates rather than completed claims. See `VALIDATION_REPORT.md`.
