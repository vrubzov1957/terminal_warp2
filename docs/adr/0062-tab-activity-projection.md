# ADR 0062 — Tab activity is a projection of pane block lifecycle

- **Status:** accepted (iteration 159)
- **Date:** 2026-12-09
- **Related:** `crates/nexus-ui/src/pane.rs`, `crates/nexus-ui/src/workspace.rs`,
  `docs/working/nexus-terminal-iteration-159-working.md`

## Context

The tab strip needed a left-edge signal: blue while a command runs, green for a successful
background completion, red for a failed one. The pane already tracks running jobs and unread
completion attention, but the tab only rendered `background_completion_failed()`. Putting the
decision in the tab renderer would duplicate lifecycle rules and let the pill and the pane header
disagree.

## Decision

1. **One read-only projection lives on the pane.** `PaneView::tab_activity()` returns
   `TabActivity { Idle, Running, SucceededRecently, FailedRecently }` from `has_running_job()` and
   `BackgroundCompletionAttention`.
2. **Unread persists until the tab is activated.** `set_tab_active(true)` acknowledges the
   attention; the dot is not cleared by a repaint, pointer movement or another pane's completion.
3. **The tab renders the projection, not the raw flags.** Both the horizontal pill and the vertical
   rail draw a 6 px left dot: accent for running, success for a successful unread completion,
   danger for a failed one. The active tab does not show a completion dot because activation
   acknowledges it.
4. **The projection is the only cross-module contract.** Workspace code reads `TabActivity`; it
   does not inspect pane internals to decide a color.

## Consequences

- The dot and the pane header cannot disagree about running/failed state.
- A completion in a background tab stays visible until the user visits that tab, which matches the
  existing background-attention behavior.
- Adding a new activity state requires changing the enum and both renderers; the compiler enforces
  exhaustiveness.
- The projection is cheap (two field reads) and is computed during the normal tab render.

## Alternatives considered

- **Store the dot state in `WorkspaceView`.** Rejected: it duplicates lifecycle state and needs
  synchronization with the pane on every snapshot.
- **Derive the color in the renderer from `has_running_job` + exit flags.** Rejected: the rules
  would drift between the horizontal and vertical tab paths.
