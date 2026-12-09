# ADR 0057 — Floating panes are a presentation over the split tree

- **Status:** accepted (iteration 159); persistence planned for iteration 160
- **Date:** 2026-12-09
- **Related:** ADR-0040 (split panes), ADR-0045 (kind-aware splits and restore),
  `crates/nexus-ui/src/workspace.rs`,
  `docs/working/nexus-terminal-iteration-159-working.md`

## Context

The pane-header button used to duplicate a pane by creating a real split. Rex's button instead
"floats" the pane: it leaves the tiled layout, becomes a draggable card, and can be docked again.
The naive implementation would remove the leaf from `SplitTree` and keep the pane entity elsewhere,
but then focus, ids, split operations and close/restore paths all need a second code path.

## Decision

1. **The leaf stays in the split tree.** Floating is a per-tab presentation state:
   `floating_panes: HashMap<TabId, FloatingPane>` where `FloatingPane { pane_id, rect }`.
   `SplitTree` remains the single owner of pane identity, focus and ordering.
2. **The tiled renderer skips the floating leaf.** `render_split_node` takes
   `floating: Option<PaneId>`; the leaf renders an empty flex cell and its parent axis skips it
   (and its divider), so the remaining panes absorb the space. The floating card is painted
   separately above the tab body with `render_floating_pane`.
3. **Geometry is tab-local fractions of pixels for now.** The card is centered at 68% × 62%,
   clamped to 320 × 200 and to the tab body. Drag and resize use the same
   `on_drag`/`on_drag_move` mechanism as split dividers, with pure clamp helpers
   (`floating_moved_rect`, `floating_resized_rect`).
4. **Floating and maximize are mutually exclusive.** Float clears maximize; split, duplicate,
   maximize and SSH split dock the floating pane before changing the layout.
5. **Closing the floating leaf or its tab removes the presentation entry first.** The normal
   animated close path still owns the leaf.
6. **Persistence is deferred but constrained.** Iteration 160 stores fractions (not pixels) in the
   daemon-owned layout schema with `#[serde(default)]`; a missing or corrupt entry docks the pane
   instead of hiding it.

## Consequences

- Every existing split/focus/close operation keeps working because the leaf never leaves the tree.
- A floating pane can be the only visible pane in a tab; the tiled body is then empty by design.
- The card is UI-local until 160, so it is not restored after relaunch yet. This is the only
  unfinished part of the 159 floating-pane contract and is tracked in the 160 worklog.
- Geometry helpers are pure and unit-tested; rendering and pointer gestures still need the visual
  harness and a Windows run.

## Alternatives considered

- **Remove the leaf from `SplitTree` and store the pane entity in the floating map.** Rejected:
  focus, close animation and dock ordering would need a second lifecycle, and docking would have
  to guess a split slot.
- **Create a separate GPUI window for the floating pane.** Rejected for 159: it breaks tab-scoped
  focus, PTY sizing and the single-window restoration model; a card inside the tab matches Rex.
