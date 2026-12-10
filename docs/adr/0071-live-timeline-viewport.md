# ADR-0071: One live viewport for the timeline and its direct scene

- **Status:** accepted
- **Date:** 2026-12-10
- **Iteration:** 163 (polish pass)
- **Related:** ADR-0042 (line-exact timeline), ADR-0047 (line scrolling), ADR-0070
  (split-close single layout truth), `tmp/rec145-6.md`

## Context

After the iteration-163 split-close fix the motion itself became continuous, but a frame-by-frame
review (`tmp/rec145-6.md`) still showed two defects:

1. The last output row disappeared on frames whose card height was not an exact multiple of the
   terminal row, and the content could shift when an animation settled.
2. Dragging a split divider panicked immediately. The divider payload carried a raw child index,
   while `resize_axis_to` treats it as the boundary before that child and indexes
   `flexes[index + 1]`. In a two-pane split (boundary before child 1) that reads `flexes[2]` and
   panics.

The first defect came from two different heights for one surface. During an animation the virtual
list followed the live card height, but the direct terminal scene overlay was clipped to a
whole-row floor of the *container* height. On a 423.5 px viewport the list bottom-pinned to 423.5
while the overlay stopped at 420, so a bottom row that needed 8.5 px was dropped entirely. When
the animation settled, the list switched back to an explicit row-quantized height, and the
bottom-pinned content moved by the remainder — the visible end-of-motion jump.

ADR-0047 chose the whole-row viewport so line scrolling always rests on a row boundary and the
sub-row remainder becomes a bottom inset. That contract is still wanted; the mistake was applying
it to a second geometry owner while the list itself was live.

## Decision

Give the timeline one geometry truth and keep the row contract at the scroll/resize layer:

1. The virtual list always fills the live card height (`flex_1`); it no longer switches to an
   explicit row-quantized height when an animation settles.
2. The direct scene overlay clips to the list's own `viewport_bounds().bottom()` in the same
   frame, intersected with the outer content mask. It no longer floors that bottom to whole rows.
   The list already lays out items on the row grid, so its real bottom is the correct clip.
3. Line-oriented scrolling stays row-based: wheel steps and programmatic scrolls snap
   `ListOffset::offset_in_item` with `snap_scroll_offset`, and PTY rows stay
   `floor(usable_height / row_height)`. No pixel scroll model was introduced.
4. The timeline gets half a terminal row of bottom air between the last output row and the
   composer. The air is expressed as `TIMELINE_BOTTOM_AIR_ROWS = 0.5`, not as an arbitrary pixel
   value, so the row grid and the PTY `rows` calculation stay consistent at every font size and
   zoom level.
5. A split divider drag carries the boundary index (`child_index - 1`) and the axis child count.
   `split_drag_fraction` removes the divider pixels before comparing the pointer with a flex
   prefix, so the divider centre follows the cursor instead of lagging by
   `index * 17 px + 8.5 px`. `resize_axis_to` validates both flex slots and treats a stale payload
   as a no-op instead of panicking.

## Alternatives

- **Keep the explicit row height and animate the remainder at settle:** rejected because it adds a
  second motion at the exact moment the first one is supposed to end; the user reported that
  moment as the jump.
- **Keep the row floor only during animation:** rejected because the list is live during
  animation, so the floor clips the bottom-pinned row on every fractional frame. The overlay and
  the list would still disagree.
- **Snapshot/overlay the last terminal frame during motion:** rejected in ADR-0070 for the same
  visible result and a larger ownership change.
- **Quantize the whole list to rows during animation:** rejected because the terminal content
  would advance only when a row boundary is crossed, which reads as a stutter against the smooth
  card motion.
- **Clamp the divider drag to the old index:** rejected because the boundary pair is the only
  correct target; a raw child index resizes the wrong pair on three-child axes and panics on two.

## Consequences

- Easier: the list and its scene overlay share one bottom edge, so the last row stays glued to the
  card for the whole spring and after it; there is no settle state to reconcile.
- Easier: the divider pair is explicit; stale drag payloads can no longer crash the app.
- Easier: the row contract lives in the scroll offset and PTY rows, where it belongs, instead of
  in a second clipped height.
- Harder or more costly: at rest a fractional card height can leave a partially visible row at
  the top of the viewport during smooth scrolling; that is normal terminal behaviour and is
  bounded by the row grid. Line mode still snaps rest positions to whole rows.
- Must be maintained: `terminal_scene_viewport_bottom` is pinned by
  `scene_overlay_keeps_the_live_list_bottom_instead_of_flooring_rows`; the pointer-to-child-fraction
  mapping is pinned by `split_drag_fraction_removes_the_divider_pixels`; divider boundary behaviour
  is pinned by `resizing_the_only_divider_moves_the_first_two_children`,
  `resizing_an_interior_divider_keeps_the_prefix_fixed` and
  `resizing_clamps_to_the_minimum_and_ignores_a_stale_boundary`.
