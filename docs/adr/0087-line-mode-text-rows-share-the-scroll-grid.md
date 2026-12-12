# ADR-0087 — Line-mode text rows share the scroll grid

- Status: accepted
- Date: 2026-12-12
- Iteration: 171
- Related: ADR-0042 (line-exact timeline), ADR-0047 (Rex line scrolling), ADR-0071 (live timeline
  viewport), ADR-0081 (virtual timeline), ADR-0086 (line mode owns the row grid)

## Context

ADR-0086 made every virtual item a whole number of terminal rows and snapped every concrete
line-mode scroll offset down to a row. The wheel, scrollbar and paint-time snap were verified on
the **output rows**, and those rows stayed whole. Command rows still appeared cut in half at a
viewport edge: a recording showed `$ cd ..` sliced at the top and `$ j run-package` sliced at the
bottom while the surrounding output was whole.

The cause was a second, independent grid. A block header was one status row plus a command band of
`visual_rows + 1` rows whose content was vertically centered:

```
status      [0 .. 1)
command band[1 .. 3)   visual row = 1 + visual_rows
```

`justify_center` split the extra row into half a row above and half a row below, so the command
text started at `1.5` rows from the item top instead of `1.0`. The item boundary and the scroll
offset were on the terminal row grid, but the **glyph rows inside the header were on a
half-row-shifted grid**. A viewport edge at a whole-row boundary inside that band (for example at
`2.0` rows) therefore cut the command text row (`1.5 .. 2.5`) in half, while output rows that start
at the item top were never cut. The old unit test only proved that the two halves add up to one
row; it never proved that the text itself starts on the grid.

A deterministic reproduction at the default 12 px font and 2x display (`row = 14.5 pt`,
viewport = 32 rows): `seq 1 31` at the tail has one header (3 rows) plus 31 output rows, so the
tail top is `493 − 464 = 29 pt = 2 rows`. The old command text occupied `21.75 .. 36.25`, so the
recording's top edge at `29` exposed the bottom 7.25 pt of `$ seq 1 31`. With the text on the grid,
the same edge falls in the blank gap row and shows no glyph fragment.

## Decision

1. **Every text row starts at a whole-row offset from its item top.** Line mode may clip at the
   item top/bottom and at whole-row boundaries inside an item; it must never clip at a sub-row
   text offset. This is now the invariant, not merely "the item is a row multiple".
2. **The command band is exactly `visual_rows × row`.** `block_header_command_height` has no
   `+ 1`, and the band is not centered. `block_header_command_top` is exactly one status row from
   the item top and is shared by rendering and hit-testing.
3. **Breathing room is one whole row after the command.** `TIMELINE_BLOCK_COMMAND_GAP_ROWS` is
   `1` and is applied as a trailing `mb` on the command band. The header total is unchanged
   (`status + command + gap = visual_rows + 2` rows), so output rows keep their position; the
   command text moves up by half a row onto the grid and the empty row is below it.
4. **The SSH/remote startup title is one row.** The card is a one-row title between a one-row gap
   above and a one-row gap below. It stays three rows tall but the title line box starts at a
   whole-row offset instead of being centered in a two-row band.
5. **Record the grid invariant in a unit test.** `iteration_171_block_text_rows_start_on_the_row_grid`
   checks, for integer and fractional pitches, that the status band, every command text row, the
   command band and the whole header are exact row multiples, and that the first output row starts
   on the grid. The harness debug log (`NEXUS_TIMELINE_DEBUG_BOUNDS=1`) now also prints the list
   viewport (`timeline-viewport y=… h=… item=… offset=… tail=…`) so the viewport span can be
   asserted against the same row.

## Alternatives

- **Clip/mask the half row:** rejected. It hides the symptom and still leaves a varying blank
  band; the command text remains off the row grid.
- **Keep half-row padding and snap the offset to half rows:** rejected. Half-row offsets would
  then cut output rows instead, and Rex's line scrolling is a whole-row contract.
- **Remove the gap entirely (`TIMELINE_BLOCK_COMMAND_GAP_ROWS = 0`):** rejected for looks, not for
  correctness. It is on the grid too, but the block header and the first output line lose their
  separation. One whole row gives the same total header height as the old design.
- **Pixel scrolling in block mode:** rejected in ADR-0086 and unchanged; smooth mode remains the
  explicit pixel mode.

## Consequences

- Easier: a viewport edge in line mode can only land on an item boundary or a whole-row boundary
  inside an item, and both are between text rows. The user-visible half-command disappears for
  wheel, trackpad, scrollbar, selection auto-scroll, anchor restore and resize.
- Easier: block headers keep their total height and output position, so existing scroll anchors
  and block-level measurements do not move.
- Must be maintained: any new block element that positions text inside a taller band must start
  its text at a whole-row offset. Centering text in a multi-row band is the failure mode; the
  startup title is the cautionary example.
- Test ownership: `iteration_171_block_text_rows_start_on_the_row_grid` pins the arithmetic; the
  harness captures in the iteration-171 report pin `seq 1 31` at the tail (no command fragment at
  the top) and the wheel/scrollbar paths at a 14.5 px pitch.
