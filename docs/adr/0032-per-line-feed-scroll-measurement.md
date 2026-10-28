# ADR 0032 — Measure the scroll per line feed, not per chunk

**Status:** Accepted for iteration 140
**Date:** 2026-10-28
**Supersedes part of:** ADR 0031, decision 2

## Context

Iteration 139 replaced `history_size()`-derived row ids with a monotone id space
(`scroll_total + grid_row`) and, because a saturated ring has no counter, measured the scroll of each
PTY chunk as

```
overflow  = cursor_line_before + count('\n' in chunk) − (screen_rows − 1)
scrolled  = max(history_growth, overflow)
```

The report that followed was immediate: Python `rich` programs began showing **duplicated lines**, but
only in a tab that had been open for a long time. A fresh tab running the same command was correct.

`rich`'s `Live`/`Progress` redraws its region in place. The captured stream (a real pty, 24×80) shows
the shape precisely:

```
\x1b[2K\x1b[1A  × 7        erase the line, move the cursor up — once per region row
<row 1>\r\n … <row 7>\r    rewrite the region
```

One 2 KiB chunk of that stream carries ~15 line feeds and scrolls **zero** rows: the cursor moves up
inside the same chunk before every feed. The formula above assumes the cursor only moves down, so it
counted `cursor_row + 15 − (rows − 1)` ≈ 12–15 phantom rows per chunk and `scroll_total` ran ahead of
the grid on every redraw.

Two consequences combined into the visible defect:

1. `BlockAnchor::max_absolute_line` grows with `scroll_total`, so `end_line` stays on the live region —
   but `min_absolute_line` is a running **minimum** and freezes at its first value, so
   `start_line = min_absolute − scroll_total` marches upward past the anchor and into the scrollback.
   The running block then renders "the scrollback up to the live region".
2. `alacritty_terminal::Storage::compute_index` (`src/grid/storage.rs:220`) maps an out-of-range row
   with a single subtraction, so a row below `−history_size` silently aliases another row instead of
   panicking. The block therefore did not show *wrong* rows — it showed rows it had already emitted,
   which reads as duplication.

A fresh tab is spared because the inflated window has no scrollback to slide into: `start_line` clamps
at the top of the (short) history and the block still looks like the live region.

## Decisions

1. **The scroll is measured per line feed.** `advance()` feeds the chunk through a new
   `advance_observing_scroll`, which splits it at every `\n`, feeds the text before the feed, reads the
   cursor row where the feed applies, feeds the `\n`, and reads the row again. A line feed either moves
   the cursor down or scrolls — never neither — so "the cursor did not move" is exactly one row that
   left the top of the primary screen. This is correct on a full screen and inside a scroll region, and
   it needs no counter the emulator does not expose.
2. **`history_size()` growth stays as a lower bound.** It is exact while the ring is not saturated and it
   also catches scrolls that produce no line feed (`CSI S`), so `scrolled = max(growth, observed)`.
   An over-estimate can only come from the observed feeds, and that is the part that is now exact.
3. **The `active_block` special case disappears.** The measurement is exact for every chunk, so the
   steady-state path uses the same code as the block path instead of a cheaper, different estimate. The
   two paths can no longer disagree.
4. **The block-window math from 139 is not touched.** With an exact `scroll_total`, `min`/`max` anchors
   and the `resolve_anchor_line` fallbacks are correct as written; changing them would put the previous
   fix at risk for no gain.

## Consequences

* A redrawn live region appears once in a running block and once in the frozen block. The regression
  test `a_redrawn_live_region_does_not_repeat_its_rows` fails on the base commit (20 rows, 14 of them
  rows from before the block's own anchor) and passes after the change.
* The 139 fix still holds: `saturated_scrollback_keeps_the_running_block_output_visible` and the two
  alternate-screen tests pass unchanged, because a chunk of append-style output feeds one line at a
  time at the bottom row, which the new rule counts exactly as the old estimate did.
* Throughput does not regress. The extra work is one parser call per line, measured on a release build
  at 94 MiB of append-style output: 121.9 MiB/s (1.54M lines/s) against 121.0 MiB/s (1.53M lines/s) on
  the base commit; 20 000 in-place redraws of a 20-row region take 157 ms against 169 ms.
* Known imprecision, unchanged in direction from ADR 0031: a scroll produced without any line feed
  (`CSI S`, `ESC D`/`ESC E`) is only counted while the ring is not saturated. A feed that neither moves
  the cursor nor scrolls — the cursor parked below a `DECSTBM` region — is counted as one row. Both are
  rare next to the case this ADR fixes, and both degrade to a bounded offset rather than to a repeated
  frame.
* The `Storage` aliasing remains: any future window bug that reaches outside `[−history_size,
  screen_lines)` will still read another row's content instead of failing loudly. It is documented here
  because it turned a window bug into a plausible-looking screen.
