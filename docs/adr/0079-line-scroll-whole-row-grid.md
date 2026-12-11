# ADR-0079: The line-scroll timeline is a whole-row grid

**Status:** accepted
**Date:** 2026-12-12
**Iteration:** 166
**Working document:** `docs/working/nexus-terminal-iteration-166-working.md`

## Context

Iteration 154 established whole-row scrolling, and iteration 165 clipped the classic capture
surface to whole rows. The virtual timeline still had two independent fractional gaps:

1. the list viewport height was whatever the flex layout produced, so `height % row_height` left
   the last visible row cut in half at the bottom;
2. several timeline items could grow by a fraction of a row: output rows used `min_h(row_height)`
   (an underline border or a fallback-font line box could add a pixel or two), and the block
   header split its command padding into two separately device-pixel-snapped `py` halves.

Hiding the partially visible row after measuring item bounds would need a per-frame intersection
test, a black strip that changes height, and fragile selection/scroll interactions. The
architectural fix used by Rex and classic terminals is to quantize the coordinate system itself.

## Decision

In line-scroll mode the timeline is a whole-row grid:

1. **Every timeline item is a whole number of rows.** Output and command rows use an explicit
   `h(row_height)` instead of `min_h`; the block header is one status row plus an explicit
   `(command_visual_rows + 1) * row_height` command band (the extra row holds the half-row air
   above and below, split by `justify_center`); the footer is 0, 1 or a row-rounded reserve; the
   direct scene chunk is `visual_row_count * row_height`; the loading row is one row.
2. **The list viewport is a whole number of rows.** A prepaint canvas records the full height of
   the virtual-list container (the padding box is parent-driven, so it does not feed back into
   the calculation). Render adds `(usable % row_height)` to the existing bottom air, so the list
   viewport becomes `floor(usable / row_height) * row_height`. The sub-row remainder is blank air
   above the composer, not a cut row.
3. **Smooth mode is unchanged.** It keeps pixel scrolling and the fractional viewport; the
   quantization is gated on `ScrollMode::Line`.
4. **The capture surface keeps its existing paint clip.** `capture_whole_row_height` already
   stops the last row from being painted there; the new rule applies to the virtual timeline,
   which is the surface with blocks and item heights.

## Alternatives

- **Measure item bounds every frame and hide the partial row.** Rejected: it keeps the fractional
  geometry, adds a strip whose height changes with the scroll phase, and complicates hit testing,
  selection and the direct-scene overlay.
- **Paint a background mask over the bottom remainder.** Rejected: the mask must match the
  selected/failed block tint under it, and it would also cover the scrollbar and the tail
  affordance.
- **Only fix item heights, not the viewport.** Rejected: whole items still get cut when the
  viewport is not a row multiple; this was the visible bottom-row cut in the 166 screenshots.
- **Only fix the viewport, not item heights.** Rejected: one item that grows by a pixel shifts
  every following item off the grid, which is the "floating rows" report.

## Consequences

- Easier: the visible top and bottom are always row boundaries, so the wheel step, selection
  anchors, the scrollbar estimate and the direct-scene row pitch all agree; there is no
  per-frame clipping logic.
- Harder or more costly: every new timeline item type must be authored as a row multiple; the
  header command band needs the wrapped visual-row count before rendering; a new item with
  arbitrary vertical padding can reintroduce the drift.
- What must be maintained or verified later:
  `iteration_166_line_mode_viewport_is_quantized_to_whole_rows` (padding math) and
  `iteration_165_capture_clips_to_whole_rows_only_in_line_mode` (capture surface), plus the
  visual checks `tmp/visual-166-rows7` (tail) and `tmp/visual-166-rows8`/`-rows9` (scrolled,
  block header, emoji row).
