# Changelog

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
