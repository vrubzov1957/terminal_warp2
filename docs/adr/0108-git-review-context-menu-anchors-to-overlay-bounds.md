# ADR-0108: Git Review context menu anchors to the overlay bounds

**Status:** accepted
**Date:** 2026-12-25
**Iteration:** 181
**Refines:** ADR-0105 (Git Review text selection, context menu and file-header links)

## Context

The Git Review right-click menu (Copy / Select all) is a child of the Git Review overlay root
(`#git-review-overlay`). Its placement subtracted `PaneView::content_bounds`, which is recorded by
a prepaint canvas inside `render_timeline`. While Git Review is open, `render()` does not build the
timeline tree (`review_surface_open`), so `content_bounds` can be `None` (a restored Git Review
pane, iteration 180) or stale after a resize or split. In that state the menu opened/clamped
against fallback `(0, 0, 360×480)` bounds, away from the pointer press position.

## Decision

1. **Record the overlay's own bounds.** `PaneView` gains
   `git_review_overlay_bounds: Rc<Cell<Option<Bounds<Pixels>>>>`, captured by a prepaint canvas
   inside `#git-review-overlay` and cleared when the review closes. The menu's parent is the
   overlay root, so its window-space bounds are the one authority for local coordinates.
2. **One pure placement helper.** `context_menu_origin(anchor, container, menu_width, menu_height,
   margin)` converts the window-space mouse-down anchor to container-local pixels, prefers
   right/below placement, flips left/above when it would overflow, and clamps both axes inside the
   container with the margin. A menu larger than the container stays at the margin.
3. **Menu uses the helper.** `render_git_review_context_menu` reads `git_review_overlay_bounds`
   (falling back to the window viewport size only for the frame before first paint) and places the
   menu at the returned local origin. Both right-click entry points (diff surface and dismiss
   layer) already store `event.position` as the window-space anchor, so no event handling changes
   are needed.

## Alternatives

- Keep using `content_bounds`: rejected; it is not painted while the review is open and is wrong
  for restored review panes and resized panes.
- Position the menu in the body coordinates (`git_review_body_bounds`): rejected; the menu is a
  child of the overlay root, not the diff body, so the two coordinate spaces differ by the header.
- Clamp to the whole window only: rejected; the menu is clipped by the pane's `overflow_hidden`, so
  clamping inside the pane keeps it visible in narrow split panes.

## Consequences

- The menu opens next to the mouse press position in normal, split and restored Git Review panes,
  and never extends past the pane/window edge.
- The placement arithmetic is unit-tested (`context_menu_origin_tracks_the_click_and_clamps_inside_the_overlay`).
- The older block context menu keeps its existing placement; it runs in the timeline where
  `content_bounds` is painted every frame.
