# ADR-0085 — Alternate-screen presentation: edge backgrounds extend, wheel deltas accumulate

- Status: accepted
- Date: 2026-12-12
- Iteration: 169

## Context

Two TUI presentation defects had the same root shape: the terminal surface treated the grid as the
whole pane, while a full-screen program only knows whole cells.

1. **Edge padding.** The capture grid is inset by 12 px horizontally and 8 px vertically, and a
   viewport whose height is not a row multiple leaves a sub-row remainder. A TUI paints its
   `rows × columns` cells and stops, so the inset and the remainder stayed the neutral pane
   background. Rex/Ghostty fill them with the colour of the adjacent edge cells
   (`window-padding-color = extend`). The result in Nexus was a dark frame around every TUI, most
   visible below the status line.
2. **Trackpad wheel.** `forward_wheel_to_foreground` rounded each `ScrollWheelEvent` to whole rows
   and forwarded at most one SGR report. A Mac trackpad reports 1–4 px deltas at ~120 Hz, so a slow
   swipe rounded every event to zero, returned `false`, and the parent kept the gesture: the TUI
   saw nothing and the gesture could fall through to the history list. A large momentum event
   collapsed many rows into a single report, which a TUI reads as one notch — the "jumps twelve
   rows" report.

## Decision

1. Background spans on the alternate screen extend to the capture surface: row 0 reaches the top
   inset, the last row reaches the bottom (including the sub-row remainder), column 0 reaches the
   left inset and the last column reaches the right inset. Corners follow from both conditions.
   The extension is clipped to the capture surface, so it never paints over the pane header or the
   composer, and glyph origins stay on the grid.
2. The extension is gated on `alternate_screen`. The primary screen keeps the neutral inset, so
   coloured shell output never bleeds into the chrome.
3. A per-pane `WheelStepAccumulator` keeps the pixel remainder between events, emits one SGR wheel
   report per whole row, and drops the remainder on a 400 ms pause, a direction change, a horizontal
   gesture or a classic notched wheel. One event emits at most ten rows.
4. `forward_wheel_to_foreground` consumes the gesture whenever the program claims the wheel
   (alternate screen or mouse tracking), even at zero accumulated steps, so the wheel never falls
   through to the history list while a TUI owns it.

## Consequences

- A TUI whose cells reach the edges paints edge to edge like Rex; a TUI that does not paint its
  last columns keeps the corresponding neutral band, because only the cells it owns extend.
- A slow swipe advances one row per cell height instead of being swallowed; a direction change is
  immediate; a notched wheel keeps one row per notch.
- Tests: `alternate_screen_edge_backgrounds_extend_to_the_pane_surface`,
  `mouse_wheel_becomes_wheel_buttons_for_a_mouse_aware_tui`,
  `a_running_tui_claims_the_wheel_even_before_a_whole_row_accumulates` and the accumulator unit
  tests. Harness runs `tmp/visual-169-tui8` (edge paint), `tmp/visual-169-mouse3` (3 rows from ten
  4 px deltas) and `tmp/visual-169-mouse4` (0 rows after 500 ms gaps).
