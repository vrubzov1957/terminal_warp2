# Iteration 43 — bounded block rendering, remote history and notifications

Date: 2026-08-03

## Scope

This iteration addresses the first large-output responsiveness pass and the connected terminal-lifecycle refinements reported after iteration 42:

- reduce repeated full-history work on the UI and projection paths;
- preserve ANSI foreground/background/bold styling and wrap long output;
- resize the real PTY as the pane geometry changes;
- restore active-tab history before the first tab switch;
- add host-scoped SSH history and platform-aware completion;
- centralize SSH events in one notification feed;
- simplify SSH host rows;
- inherit the active local CWD and insertion position for new tabs;
- intercept whole-window close while foreground processes are active;
- allow an empty Enter submission;
- add bounded per-block text/Bash/Python presentation modes.

## Rendering and projection

The normal render path no longer builds a complete selectable transcript or clones every block. A transcript is materialized only while a timeline text selection exists. Completed block rows render from references to the current snapshot.

Semantic target/IP enrichment is disabled for blocks above a bounded line threshold. Long unbroken text receives UTF-8-safe visual break points, and output rows use wrapping instead of silent clipping.

ANSI runs now retain foreground, background, inverse, faint and bold state. The application does not reclassify program log levels; the program-owned terminal attributes remain authoritative.

Projection publishing is adaptive. Prompt/command lifecycle transitions still publish immediately, while ordinary output snapshots are coalesced according to retained line count. Published snapshots clone only bounded output tails (25,000 lines total, at most 600 per block); the projection engine keeps the configured larger retention budget. This prevents every output tick from copying an entire 100,000-line history without dropping PTY bytes.

The default terminal and block retention budgets are now 100,000 logical lines, bounded additionally by an estimated 96 MiB terminal budget. The visible block tree remains bounded by materialization limits. A future fully virtualized block-row model remains necessary before claiming unlimited continuous visual scroll through every retained line.

## PTY resize

`PaneView` retains the session resize handle and tracks the last terminal dimensions. Render-time geometry changes produce a bounded resize only when rows or columns actually change. The existing terminal-view resize callback remains active for terminal capture surfaces.

## Restore lifecycle

A restored snapshot seeds the active pane immediately, including blocks, startup output, CWD and shell-integration metadata. Attaching a newly created process no longer clears the archived visual context before the first incoming snapshot. Inactive restored tabs remain lazy.

## SSH history and completion

Nexus history records and searches SSH commands under `session_template_id = ssh:<host-id>`, so remote-host history is isolated from local history and other hosts.

On an active SSH pane, a bounded background prefetch merges:

- typed Nexus history for that host;
- `.bash_history` when available through SFTP;
- `.zsh_history`, including extended-history records, when available through SFTP.

The merged newest-first list is deduplicated and capped. Missing files, unavailable SFTP and unsupported history formats degrade to Nexus DB history only.

Completion requests now carry the trusted bounded remote-platform marker. Static command specs expose Debian/Ubuntu package commands such as `apt`, `apt-get`, `apt-cache` and `dpkg` only on matching platforms; Fedora/RHEL, Arch and SUSE package-manager commands are filtered similarly. No shell completion process or TypeScript runtime is invoked per keypress.

## Notification feed and SSH sidebar

A bounded application notification feed is available from the title bar. SSH connection, forwarding, transfer and remote-edit status is routed there. Notification contents are no longer rendered as large diagnostic cards in the SSH host list.

SSH hosts render as compact full-width rows with label, status dot, edit action and a thin connection-stage indicator. Detailed failures remain in the notification feed.

## Tab and window lifecycle

A new local tab inherits the active local/project pane CWD and is inserted directly to the right of the active tab. It does not inherit an SSH remote CWD.

The application registers a GPUI window-close guard. If foreground processes exist, the normal existing per-tab confirmation is shown sequentially. Cancellation at any step aborts the whole-window close. Confirmed tabs are closed one by one before the window is removed.

## Empty Enter

Submitting an empty ready prompt sends carriage return to the PTY and creates a completed zero-exit empty block. This applies to local and Enhanced SSH native prompts. Classic terminal capture continues to route Enter directly through terminal input.

## Per-block syntax presentation

Each completed block has a lightweight presentation selector cycling through `text`, `bash` and `python`. Highlighting is a bounded lexical presentation layer over already retained text; it does not parse or execute code and does not alter other blocks.

## Deliberate limits

- Continuous GPUI virtualization of every retained output line is not complete; the visible tree remains bounded by the existing materialization policy.
- Remote shell-history import is best effort and does not attempt to source or execute the remote shell configuration.
- SSH notification progress is stage-based rather than a duration prediction.
- Per-block Bash/Python formatting is intentionally lightweight and is not an LSP or Tree-sitter integration.
- Native Rust compilation and macOS GPUI profiling remain required on the target machine.
