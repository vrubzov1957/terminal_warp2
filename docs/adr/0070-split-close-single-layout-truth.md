# ADR-0070: Keep one layout truth during an animated split close

**Status:** accepted
**Date:** 2026-12-10
**Iteration:** 163

## Context

The animated pane close kept the closing leaf in the split tree with a zero flex target and
collapsed both dividers around it. `SplitTree::remove` then removed the leaf and re-divided the
survivors. For an interior close the post-removal tree still needs one 17 px divider between the
two survivors, so the settle frame inserted a gap that did not exist during the motion — the
visible second layout step described in `docs/working/nexus-terminal-iteration-163-working.md`
§4.1–§4.4.

The same settle frame released the deferred PTY geometry. On the vertical axis that changes
`rows`, which pins the timeline to whole rows and adds a second, axis-specific step. Horizontal
closes only change `cols`, so they looked smooth.

## Decision

Keep the existing spring/tree architecture and make the last animated frame identical to the
post-removal tree:

1. `closing_divider_factor` takes the child count and collapses only the divider that actually
   disappears. An interior close keeps the divider before the closing child (it becomes the
   survivors' gap) and collapses only the one after it.
2. `PaneView` separates two concerns that were previously one flag:
   `layout_animating` suppresses row snapping and lets the list follow the live height;
   `defer_pty_resize` queues PTY geometry until settle. Split-open and maximize-restore set both.
   A pane close sets only the first, so survivors use the existing 40 ms PTY debounce during the
   motion and the vertical row change is part of the animation. The closing card keeps its frozen
   content and its own PTY deferred.

The Rex-style snapshot overlay (working document §6.1, Option A) is not used in this iteration: it
needs a second render of the pane entity, an absolute overlay and a session-lifetime rule, for the
same visible result. It remains an option if the frozen-content clip becomes the next problem.

## Alternatives

- **Snapshot overlay + immediate leaf removal (Option A):** rejected for now because it is a
  larger ownership change (overlay rendering, snapshot lifetime, session termination at click
  time) and the divider/PTY fix already removes the post-settle step.
- **Remove the leaf one frame before the settle frame without fixing the divider rule:** rejected
  because the last animated frame would still differ from the next tree.
- **Apply the PTY resize only after the close (status quo):** rejected because it keeps the
  vertical whole-row step that the user reported.

> **Follow-up (ADR-0071):** once the timeline list became always live, the separate
> `layout_animating` row-snap flag had no reader and was removed. `defer_pty_resize` remains the
> only pane animation flag; the close still clears it while split-open and maximize-restore set it.
>
> **Follow-up (ADR-0073):** a live recording showed that clearing `defer_pty_resize` still made a
> close follow the animating rectangle. Horizontal split/close now publish one tree-derived target
> width and reflow the PTY once at the start; only the vertical close keeps the live debounced row
> path.

## Consequences

- Easier: the close path stays inside the existing `SplitTree`/spring/PTY-debounce architecture;
  a 1–2 person team can reason about one animation state and one resize policy.
- Easier: the same flag split also documents why split-open should not reflow the shell while a
  close should.
- Harder or more costly: a close now sends several debounced PTY resizes instead of one deferred
  flush. The 40 ms debounce bounds the rate; if shell churn appears, the next lever is the
  debounce, not a return to the deferred flush.
- Must be maintained: `closing_divider_factor` is pinned by
  `closing_dividers_leave_the_survivors_gap_in_place`; the flag semantics are documented at the
  `PaneView` field and `set_layout_animating`.
