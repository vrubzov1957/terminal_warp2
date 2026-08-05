# Cold scroll shaped-row cache design

Date: 2026-08-05
Iteration: 54

## Goal

Remove the first-pass "viscous" upward scroll and reduce scroll/output CPU without lowering frame cadence, dropping terminal data, or replacing GPUI list virtualization.

## Evidence and root cause

The supplied runtime sample reports roughly 0.1 ms average `PaneView::render` and roughly 0.001 ms steady-state model synchronization while CPU remains high during scrolling. Those timers stop before GPUI layout, text shaping, glyph preparation, and paint. The current fast output path also expands one ANSI line into multiple nested `Div` text children. The fact that the same transcript becomes smooth after it has been traversed is consistent with cold text/glyph/layout work rather than transcript-model reconstruction.

## Architecture

The variable-height GPUI `ListState`, authoritative terminal snapshot, and bounded 256-item viewport window remain unchanged. The viewport pipeline gains a second bounded cache keyed by virtual item index containing GPUI `ShapedLine` values for ordinary single-row output. A cache miss aggregates the existing ANSI runs into one `SharedString` and one `Vec<TextRun>`, shapes exactly once through `WindowTextSystem`, records the cost, and stores the result. Cache invalidation, shrink, and resident-window recentering prune logical items and shaped rows together.

Fast rows are painted through a GPUI canvas as one shaped line, including foreground, background, inverse, bold, faint, italic, underline, and strikethrough decorations. Selection, search, semantic targets, syntax highlighting, wrapped rows, and hover-sensitive output continue to use the existing rich element path.

## Geometry preparation

A single grapheme traversal produces both terminal hard-wrap ranges and the one-row-fit decision. This removes the duplicate Unicode segmentation/width pass currently performed for each cold viewport item while preserving tab stops, newlines, zero-width marks, emoji clusters, and exact-width behavior.

## Periodic-work budget

The same runtime sample contains quiet intervals with approximately one workspace render per second despite zero terminal snapshot updates. Source tracing found two independent periodic consumers outside the pane renderer: an 8 Hz mascot state/animation loop and a 5 Hz full workspace topology signature. This iteration caps the decorative mascot loop at 2 FPS and changes the topology cadence to 500 ms. The terminal and persistence semantics are unchanged; the trade-off is that workspace chrome/persistence may observe a semantic pane change up to 300 ms later than before. A future event-driven persistence wakeup remains preferable once pane-level semantic revision signals exist.

## Diagnostics

Pane performance samples add shaped-cache occupancy, hit/miss/eviction counts, shape sample count, average shape time, and maximum shape time. This closes the current observability gap between fast Rust tree construction and expensive downstream GPUI text work.

## Safety and boundedness

No dependencies are added. The shaped cache is constrained by the same 256-item resident window and is cleared on typography changes or structural resets. PTY byte flow, snapshot publication, terminal state ownership, selection semantics, and alternate-screen behavior are untouched.
