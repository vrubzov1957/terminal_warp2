# ADR-0086 — Line mode owns the row grid at every scroll write

- Status: accepted
- Date: 2026-12-12
- Iteration: 170
- Related: ADR-0042 (line-exact timeline), ADR-0047 (Rex line scrolling), ADR-0071 (live timeline
  viewport), ADR-0081 (virtual timeline), ADR-0085 (alternate-screen edges and wheel deltas)

## Context

Line scrolling was already the default and the wheel already quantized its step to whole terminal
rows. The timeline's virtual items were already whole-row bands: the status/command/gap chrome is
built from `timeline_row_span`, an output row is `n × row_height`, a collapsed footer is zero, a
details footer is one row and the running reserve is rounded up by `timeline_chrome_height`. A
frame from iteration 154 shows only 0, 12 and 36 px item heights at a 12 px pitch.

Users still saw the timeline "slightly crooked" and occasionally showing a half row at the top or
bottom. The remaining defects were outside the wheel and outside the block chrome:

1. A **scrollbar thumb drag** maps pointer travel to a pixel content offset. That offset reached
   `ListState` unquantized, so a drag could leave `offset_in_item` at 1.5 px. The first painted item
   then started above the viewport and the last row crossed the bottom edge.
2. **Block-footer reveal**, **anchor restoration** after a reflow/collapse and **zoom/font changes**
   write a logical offset through GPUI list APIs or copy a previously captured one. Even when the
   value originated on the grid, a row-pitch change invalidates the old numeric offset.
3. **Selection auto-scroll** multiplied the row by a fractional edge penetration, so every
   auto-scroll tick wrote a fractional number of rows.
4. The **SSH/remote startup card** used raw 3/2/1 paddings and a fixed 12 px line box. That happened
   to be a row multiple at the default 12 px pitch and shifted every block below at any other font
   size or zoom.

Two architectural routes were considered:

- **A. Quantized block grid:** every block element is `K × row`, the viewport is `N × row`, and
  every scroll position is `M × row`.
- **B. Pixel scrolling in the card/block mode:** keep the pixel document and only guarantee a clean
  bottom when pinned to the tail.

## Decision

1. **Choose A.** The block model already satisfies it for local panes, so the missing work is to
   cover the remaining writers and the one raw-height element, not to remove block features or the
   design's separation between blocks.
2. **Run the row snap in the paint pass on every concrete line-mode offset.** `maybe_snap_timeline_rows`
   no longer waits for a scheduled pass before checking; every frame compares
   `logical_scroll_top().offset_in_item` with `snap_scroll_offset` and writes the floored value back.
   Paint runs after layout applied any pending scroll, so this is the one choke point that covers
   the wheel, the scrollbar, GPUI reveal APIs and anchor restoration without duplicating the logic.
   The tail sentinel (`item_ix >= item_count`) is left untouched: `FollowMode::Tail` keeps the
   bottom of the last item on the bottom edge and, because items and the line-mode viewport are
   whole rows, its top is already aligned.
3. **Quantize the scrollbar handle.** `TimelineScrollbarHandle` receives the row pitch only in
   `ScrollMode::Line` and snaps `offset_in_item` inside `set_offset`. The thumb drag and the content
   therefore use the same grid, and smooth mode keeps its pixel remainder.
4. **Round the selection auto-scroll ramp.** `timeline_drag_edge_step` rounds the interpolated row
   count before multiplying by `row_height`, so every auto-scroll tick is a whole number of rows.
5. **Express the startup card in row spans.** The title is `virtual_startup_header_height` = three
   rows (one row of top gap plus a two-row band); each banner line is
   `virtual_startup_line_height` = its wrapped visual rows plus one closing row on the last line.
   The line box and every visual row use the live `state.row_height`, so the card stays on the grid
   at any font size or zoom.

## Alternatives

- **Mask the edge rows cosmetically (clip or hide a partial row):** rejected. It leaves a 1–11 px
  blank band that changes size, and a masked row still shifts every following row off the grid.
- **Pixel scrolling in block mode (option B):** rejected. It would make the default mode
  visibly different from Rex at every rest position, while the block model already allows a clean
  row grid. It remains available as the explicit Smooth setting.
- **Snap each writer separately:** rejected. There are several GPUI list APIs and config paths; each
  new one would need to remember the contract. The paint pass makes the contract structural.
- **Quantize the list height instead of its parent padding:** rejected by ADR-0071; the list must
  follow the live card height so the scene overlay and the list share one bottom edge. The existing
  `line_mode_list_bottom_padding` expresses the whole-row viewport without a second geometry owner.

## Consequences

- Easier: every rest position in line mode is on the row grid, including after a thumb drag, a
  block reveal, a reflow and a zoom or font change. A single unit test covers the handle and the
  auto-scroll ramp, and one harness run covers each interaction.
- Easier: the remote startup card can no longer shift the block grid at a non-default pitch.
- Harder or more costly: one repaint is requested after a programmatic scroll (the same pass that
  snaps, requested explicitly) and the snap check runs on every paint while line mode is active —
  two pixel comparisons and, in the common case, a no-op.
- Must be maintained: `timeline_scrollbar_geometry_is_item_index_based` pins the smooth/line
  difference; `timeline_drag_edge_step_tracks_viewport_edges_and_ramps_with_penetration` pins the
  integer ramp; `iteration_170_startup_card_items_are_whole_rows_at_every_pitch` pins the startup
  card; the harness evidence in the iteration report pins the visual result.

## Follow-up (iteration 171)

Whole-row items and whole-row scroll offsets were necessary but not sufficient. The block header
still centered its command text in a `visual_rows + 1` band, and the startup card centered its title
in a two-row band, so those *text* rows ran at `n + 0.5` rows while the clip edge ran at whole rows.
A viewport edge could therefore still cut a command or the startup title in half. ADR-0087 puts every
text line box at a whole-row offset from its item top; the item heights and scroll offsets described
here are unchanged.
