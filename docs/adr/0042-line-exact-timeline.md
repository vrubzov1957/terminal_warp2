# ADR 0042 — Line-exact timeline: one row per item, no placeholder rows

- **Status:** accepted (iteration 149)
- **Date:** 2026-12-07
- **Supersedes:** none
- **Related:** ADR 0041 (minimal chrome and theme registry), ADR 0039 (libghostty-vt seam), rec145 worklogs

## Context

The timeline was a `ListState` of variable-height items: a 38 px block header, 24-row output
chunks (or logical chunks up to 96 rows for small completed blocks), and a footer whose height
changed when retention notices appeared. Cold pages rendered `"Loading history…"`, and large
paged blocks appended `"N retained output lines are not materialized"` rows.

Three classes of bugs followed from that shape:

1. a cold or growing item changed its measured height after the list had already been scrolled,
   so “scroll to bottom” could stop above the true tail;
2. retention/notice rows competed with output for scroll space and looked like missing data;
3. one block could be thousands of measured GPUI items, so reflow and resize added another
   moving part to the same math.

Iteration 145 already fixed exact scroll capture and running paging; 146 removed 24-row breaks
for resident logical units. 149 removes the chunk item itself.

## Decision

### 1. One output line = one virtual item

`TimelineVirtualItem::BlockOutputChunk { line_offset, line_count }` becomes
`BlockOutputRow { line_offset }`.

Consequences:

- `visible_output_len()` (source rows) is the item count contribution of a block;
- `item_index_for_line(offset) = item_start + 1 + offset` — no chunk search;
- `item_count = rows + header + footer`, `footer_index = item_start + 1 + rows`;
- scroll anchors store a row index and remap proportionally only when reflow genuinely reshuffles
  row boundaries (tail appends use identity).

The row item still renders its own wrapped visual rows (a source line longer than the layout width
can occupy several visual rows inside one item); the item boundary never merges rows across lines.

### 2. Heights are content-independent for the chrome and deterministic for rows

- Block header stays a fixed 38 px chrome row.
- Block footer becomes a **fixed-height band** (12 px, or the 32 px running reserve). Retention,
  truncation and collapse facts move into a hover tooltip on a compact `…` badge; they are no
  longer text rows.
- A cold output row reserves exactly one line height and paints no text. When the page cache
  returns, the row is repainted in place. `"Loading history…"` is gone.
- Resident rows are already at the capture width after the pane-owned reflow pass, so their
  visual-row count is known before the first paint.

This is the change that makes `scroll_to_end` land exactly: the tail item count is known from the
byte stream, not from a measured placeholder.

### 3. `ListState` stays; `uniform_list` is deferred

`uniform_list` requires one height for every item. The timeline still has two fixed chrome
classes (38 px command header, 12/32 px footer), so a uniform list would force the block header
into one terminal row — a product change that would also invalidate the header hit-testing and
the block menu anchors.

149 therefore keeps `ListState`, removes every *unknown* height from it, and relies on the
GPUI-native bottom sentinel (`scroll_to_end`, `exact_timeline_tail_offset`) for the tail. The
acceptance is behavioural (tail lands exactly, no post-measure shift), not “the widget is
uniform”.

A custom `gpui::Element` canvas (or a true uniform row model with painted chrome) remains
Milestone A2 if measurements show that `ListState` itself is the remaining cost. It is not part
of 149.

### 4. The durable store stays the archive

`TimelineOutputStorage`/`PagedTimelineOutput` keep their API:
- `len()` is the full logical row count, so rows exist before content;
- `get()` serves resident preview rows synchronously and pages the rest from SQLite;
- filtering/search still bounds itself to the resident preview.

The store is still not the live render source; the running block reads the live surface and the
completed block reads the archive through the same projection.

### 5. Reflow stays engine/pane-owned

Completed blocks are re-wrapped by the existing pane-owned reflow pass (synchronous visible pass
plus a background pass) into physical rows at the current width. The row item no longer groups
logical units, so the transient `DisplayFallback` reflow for a not-yet-rewrapped block operates on
the single requested row; the next frame uses the rewritten record. Running rows stay physical and
are never re-wrapped by the UI.

### 6. Rich glyphs stay cell-pinned

The rich path uses the existing per-run grid fragments (`terminal_grid_fragments_for_run`) and the
transcript row renderer; the direct scene path already paints cells at integer columns. 149 did not
introduce a new shaping path, so fallback glyphs remain pinned at `column × cell_width`.

## Consequences

### Positive

- Tail landing is arithmetic, not a measurement negotiation.
- No retention/placeholder row can change the timeline height after paint.
- Scroll anchors and block navigation use one coordinate system (source rows).
- The old chunk cache, chunk rebuild and logical chunk scan are gone; the model is simpler to
  reason about and to extend for Ghostty rows.
- `seq 1 200000` shows the last line at the bottom on the first attempt.

### Negative / accepted

- `ListState` now holds one entry per output row, not per 24 rows. A 1M-line block is a 1M-entry
  SumTree; this is the main memory/CPU argument for the A2 canvas.
- Block header/footer remain fixed chrome rows, so the timeline is not literally uniform.
- A cold row that turns out to wrap to several visual rows (only possible when the block has not
  been reflowed yet) can still adjust its height once when the page lands. The normal path avoids
  it because resident rows are already at the current width.
- The legacy `NEXUS_LEGACY_TIMELINE` path keeps a separate renderer; only its notice wording
  changed.

### Follow-ups

- Milestone A2: decide from measurements whether the timeline needs a custom visible-row canvas
  (`uniform_list` or a `paint()` element) to reduce per-row SumTree and element overhead for
  million-line blocks.
- Ghostty (Milestone B) must feed the same row contract; the `VtEngine` surface widening should
  expose rows/cells, not chunks.
- Motion polish (Milestone C) can now animate split bounds without re-measuring variable items.
