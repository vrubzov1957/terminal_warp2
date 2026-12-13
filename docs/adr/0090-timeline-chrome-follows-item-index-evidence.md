# ADR-0090: Timeline chrome is driven by item-index evidence, not lazy measurement

**Status:** accepted
**Date:** 2026-12-14
**Iteration:** 172
**Working document:** `docs/working/nexus-terminal-iteration-172-working.md`

## Context

The virtual timeline stores one item per terminal row. GPUI's `ListState` measures items lazily:
an item that has never been painted contributes zero height to the `SumTree`. Iteration 149 made
rows uniform on purpose, but three reports still came from consumers that treated unmeasured or
partially measured geometry as authoritative:

1. **The scrollbar thumb drifted after a command and while scrolling.** The thumb multiplied the
   item count by an exponential moving average of only the heights that happened to be painted. A
   command that ended with a short or tall last row changed the average over the next frames; the
   thumb grew or shrank for a second or two while the content stood still. Scrolling changed which
   items were sampled, so the thumb moved in the direction of the gesture even when the item set was
   unchanged.
2. **Fast scrolling left a blank viewport and then flashed rows.** End-spliced output rows enter
   the list as `Unmeasured` with no hint. A pixel `scroll_by` across that region crosses it almost
   instantly; when the layout pass then measures the newly visible rows, the content moves and the
   remainder of the gesture lands in a different place.
3. **The command palette allowed the selection to walk off screen.** `ScrollHandle::scroll_to_item`
   is a next-prepaint request. On the first open or first filtered frame the row bounds do not
   exist yet, so the request was a no-op and the selected row disappeared below the 400 pt list.
4. **The block filter field was clipped.** The popover used an 18 pt control with 9 pt text inside
   a `rounded_md` card, and it was 296 pt wide. The input looked vertically compressed and did not
   match the other panels.

## Decision

1. **The scrollbar averages per item index.** `TimelineViewportPipeline` keeps a height sample per
   virtual item plus a running sum and count. A paint updates only the item's own sample; scrolling
   therefore cannot change the total unless the content itself changed. The sample table is cleared
   when the virtual model resets and truncated when a damage splice invalidates a suffix.
2. **Unmeasured rows get the terminal row pitch before a user scroll.** When an end splice adds
   items, the pane marks the list stale. The first wheel gesture (line or smooth mode) or selection
   drag stamps `with_uniform_item_height(row_height)` on the list before GPUI converts the delta.
   The summary height is then complete, so a pixel step crosses exactly the rows it should. Header
   and footer items are re-measured when they enter the viewport; the row pitch is the correct hint
   for the row items that dominate the list. The operation rebuilds the summary tree, so it is
   limited to the first gesture after an append batch, never to every frame.
3. **The palette reveals from painted bounds.** After the `scroll_to_item` request, the handler
   reads the row and viewport bounds that are already painted and scrolls by the exact overflow in
   either direction. `scroll_to_item` remains the fallback for frames without bounds. A pure helper
   pins the arithmetic in a unit test.
4. **The filter popover matches the other controls.** The control height is 26 pt, the text is
   10.5 pt, the card is `rounded_lg`, and the width is 268 pt in both the transcript and virtual
   block renderers.
5. **A dormant tab prefers its archived cwd.** `effective_cwd` order is live snapshot, archived
   context, spawn cwd. The restore loop also seeds an empty archive snapshot from the persisted pane
   kind, so an inactive tab that has not attached yet names its folder instead of `/` or the
   application directory on every platform.
6. **Normal output and block chrome share a compact side inset.** The timeline output inset drops
   from 20 pt to 10 pt, which is also the column budget the PTY sizing element subtracts. The virtual
   block header uses `px_1` plus 6 pt status/command bands, so its first glyph starts at the same
   10 pt as the output. The fullscreen capture surface keeps its own 12 pt inset; the TUI was not
   part of the report. The filter popover stays inside the status band, which keeps it above the
   list item that owns it; the funnel and the popover's close button remain reachable.

## Alternatives

- **Measure all timeline items up front.** Rejected: a long history would block the first frame and
  every reflow.
- **Use a fixed row height for the whole list and ignore headers/footers.** Rejected: those items
  have real, different heights. Hints are per unmeasured item and the measured ones keep their
  exact size.
- **Increase the palette list height.** Rejected: it does not fix the missing reveal when the list
  is bounded by the window.
- **Widen or shrink the filter card by eye.** Rejected: both renderers must share the constants and
  a unit test bounds them.
- **Use the spawn cwd for restored tabs.** Rejected: the process cwd is `/` or the bundle directory,
  not the user's project.

## Consequences

- The thumb is stable when content and viewport are unchanged, and moves monotonically with the
  gesture.
- Fast scrolling no longer enters an unmeasured zero-height gap; the row pitch is one frame of
  approximation for off-screen headers/footers only.
- The palette selection stays visible on keyboard navigation.
- Normal output gains the reference terminal's horizontal room without changing the fullscreen
  capture inset.
- Scroll and filter geometry is testable without a window where possible.
