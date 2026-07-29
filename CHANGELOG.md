# Changelog

## 0.3.1 — current-3/current-4 runtime correction (2026-07-29)

- Fixed full-height pane ownership so the native composer is pinned to the bottom of the window.
- Compacted the composer and reduced its editor height while retaining multiline input.
- Replaced the unreliable `SF Mono` default with validated `Menlo` and added terminal padding.
- Fixed Enter acceptance in history/completion/file overlays.
- Moved OpenSSH control and askpass sockets to short private `/tmp` paths with explicit length validation.
- Reduced OpenSSH master readiness process churn and added visible Disconnect actions in both the SSH Manager and active managed-SSH capture header.
- Made Ctrl+C delivery explicit in terminal capture without prematurely completing nested SSH blocks.
- Set `EscapeChar=none` for Nexus-managed SSH channels so disconnect is an explicit application action.

## 0.3.0 — corrective UI/SSH reliability pass (2026-07-29)

- Moved the SSH Manager to the right and converted the timeline to Warp-like block cards.
- Structured startup output and applied the configured monospace font across terminal content.
- Added click-to-refocus for interactive/SSH capture while preserving bounded PTY queues.
- Added typed `PreparedCommand` validation, warnings, block diagnostics, signal/desync metadata, and a configurable submit watchdog.
- Enabled unwind-based release panic isolation and added pane-local projection/SSH worker crash events.
- Hardened the OpenSSH master/client path, immediate bounded stderr draining, executable discovery, non-default port propagation, and per-host failure diagnostics.

## 0.3.0 — source implementation

- Completed the bounded PTY/session control architecture and command-submit watchdog.
- Added trusted OSC 633 integration identity and shell catalog projection.
- Added per-pane ergonomics controller, typed completion broker and shared picker model.
- Added SQLite/WAL/FTS5 history, redaction, incognito mode and scoped clearing.
- Added history, filesystem and completion overlays; ghost suggestions; syntax/path/Git intelligence.
- Added tab isolation, metadata, reorder, duplicate, pin and recently-closed recovery.
- Added inline capture header, block search/copy variants, visual-history clearing and interruption.
- Added preview-before-write shell integration, uninstall support and live validated settings.
- Added accessibility roles, documentation, fuzz/stress fixtures and release validation assets.

## 0.1.0 — baseline alpha

- Initial GPUI UI, PTY runtime, semantic projection, native composer and block timeline.
