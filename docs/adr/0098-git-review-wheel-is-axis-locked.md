# ADR-0098: Git Review wheel input is axis-locked and driven by one handler

**Status:** accepted
**Date:** 2026-12-18
**Iteration:** 176
**Working document:** `docs/working/nexus-terminal-iteration-176-working.md`

## Context

Git Review scrolls a virtualized `uniform_list` vertically and a wider-than-viewport diff
horizontally. The first rework of this iteration removed the manual wheel handler and wrapped the
list into the gpui-component `overflow_x_scrollbar()` container, expecting the container to own the
horizontal axis while the list kept the vertical one. That did not scroll at all: wheel events
reached the diff body (verified with a temporary log and with a real Magic Mouse), but the content
never moved. The wrapper re-parents the caller element as `content` with `flex_none().w_auto()` and
puts the scroll area into a new sibling, and the horizontal offset never advanced. Before that, the
manual handler ran *after* the list had already applied the vertical delta, so every vertical tick
was applied twice (the reported vertical jitter) and horizontal deltas were ignored whenever a
gesture carried both axes.

The user also asked that a gesture never scroll both axes at once (no diagonal movement).

## Decision

1. **One handler owns both axes.** The diff body is an outer `div` (`git-review-body`) that holds
   an inner horizontally scrollable container (`git-review-unified-horizontal`) with the list, and
   a transparent, occluding surface (`git-review-wheel-surface`) in front of the list. The surface
   receives wheel and mouse-down events and calls `handle_git_review_wheel`.
2. **The list's own wheel listener stays inactive.** Because the surface occludes the list hitbox,
   `Hitbox::should_handle_scroll` is false for the list, so its native listener cannot apply a
   second vertical delta. Vertical movement is applied through the list's own
   `UniformListScrollHandle` → `base_handle` offset; horizontal movement through the pane's
   `git_review_horizontal_scroll: ScrollHandle`.
3. **No native wheel listener on the horizontal container.** The container uses
   `overflow_hidden().track_scroll(&handle)`: the offset is applied and clamped by GPUI, but since
   neither axis is `Overflow::Scroll` the native scroll listener contributes nothing, so no tick is
   applied twice and a vertical wheel is never remapped onto the horizontal axis.
4. **Axis lock.** `GitReviewScrollGesture` keeps the axis of the current gesture: a new gesture
   (first event, `TouchPhase::Started`, or more than 28 ms since the previous event) picks the
   dominant axis; inside a gesture the axis switches only when the other axis is larger, at least
   1.9× stronger and at least 6 px. Exactly one axis is applied per event, so diagonal swipes move
   the diff either sideways or along the file, never both.
5. **The horizontal scrollbar stays draggable.** The gpui-component scrollbar layer is added after
   the surface, so its hitbox stays in front of the occluding surface.
6. **Cost.** The handler is O(1) per wheel event (two handle reads, one clamped write, one
   `notify`); no per-row work and no re-layout beyond the virtual list's normal frame.

## Consequences

- Wheel speed equals the platform delta (1:1); no extra multiplier is applied.
- A gesture that starts vertical keeps scrolling vertically even if a small sideways component
  appears, which is what makes the diff feel like an editor preview instead of drifting diagonally.
- Rows are display-only, so occluding the list hitbox removes no interaction; click-to-focus moved
  to the surface.
