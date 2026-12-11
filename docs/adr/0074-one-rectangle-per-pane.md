# ADR-0074: Float, dock, zoom and maximize animate one rectangle per pane

**Status:** accepted
**Date:** 2026-12-11
**Iteration:** 164

## Context

Iteration 164 first animated a float/dock by combining two independent models: the floating card
followed an explicit `FloatingRect` lerp, while the tiled slot opened or closed through a
`presence` factor applied to the flex weights of the split tree. Both used the same progress
value, so they looked synchronized in unit tests, but the curves were different: the flex share
is `weight / sum(weights)`, not linear, and a dock restructured the tree before the first frame.
A screen recording showed the result: during Dock the card stretched horizontally to the target
half while it was still vertically floating, the survivor had already moved to its final half,
and the header changed in three steps (focus fade, width re-layout, chip pop).

The reference implementation does not animate flex around an overlay. It keeps one rectangle per
pane and morphs the four edges together.

A later review in the same iteration extended the decision to tiled maximize/restore, a live header
width during motion and a guard against stale fallback timers (points 4 and 6–8).

## Decision

1. **One progress spring and two rectangle maps per motion.** Before the first frame, compute
   `start_rects` (exactly what is visible now) and `target_rects` (exactly what will be visible
   after the action) for every leaf, in tab-body space. `layout_leaf_rects` and
   `layout_leaf_rects_skipping` are the single geometry truth; they already mirror the renderer's
   divider spans and card borders.
2. **The transition frame is an absolute body.** While a float, dock or zoom is in flight, the
   tab body renders every leaf at `lerp(start, target, progress)`. The moving pane is painted last
   so it stays above its neighbours; only it carries the lifted card chrome, and its shadow fades
   with the motion so the last frame is already the normal tiled card. The normal flex path and
   its springs are untouched outside those roughly 200 ms.
3. **The split tree is restructured once, before the first frame.** A dock calls `dock_at` and a
   float leaves the leaf in its old slot; the rect maps are captured from the resulting trees.
   The insertion side is chosen from the moving card centre against the visible leaf rectangles:
   the horizontal centre band docks left/right, the outer vertical quarters dock top/bottom, and
   the nearest leaf is used when the centre is outside. There is no per-frame slot presence state
   to keep in sync with the card.
4. **Zoom stays a floating pane; maximize reuses the same rectangles.** `⤢` on a floating card
   animates its rectangle to the whole tab body and back to the stored `restore_rect`. The pane is
   never re-parented into the tiled maximized layout, so the return trip always lands on the same
   coordinates and the float icon keeps its accent. A tiled `⤢` uses the same transition kinds
   (`Maximize` / `Restore`) between its split rectangle and the body; the target maximized state is
   set on the click so the icon lights immediately and the neighbours stay behind the growing card.
   A drag or resize ends the zoom state.
5. **PTY geometry follows the iteration-163 contract and the same rectangles.** The target content
   width of every leaf is derived from `target_rects` and published once at `t = 0`; live geometry
   is deferred for the motion and flushed once at settle. Zoom publishes only the floating pane's
   target. The one reflow cannot disagree with the settled visible width.
6. **Live geometry gives the header its live width.** During float, dock, zoom and maximize the
   header is laid out and its fit cascade is evaluated at the card's current rectangle width on
   every frame, so the right block and the close button can never leave a shrinking card. A closing
   card is the one exception: it keeps its pre-close content width so the dying terminal does not
   collapse into a strip. Splits keep the iteration-163 contract (pre-motion width, settled width
   for a new leaf) and re-lay out once at settle.
7. **Focus is instant; the header chrome still fades.** The terminal dim switches between `1.0`
   and `0.58` in one frame, as in the reference. The right-side header block keeps its spring
   fade, but it is always mounted and fades as one opacity group, so the git chip, the mode label
   and the buttons can never appear or disappear in separate steps and focus changes do not reflow
   the title or path.
8. **The motion cannot be swallowed by a slow first frame.** `SpringValue` clamps every integration
   step to one display frame, and the transition loop calls both `window.request_animation_frame()`
   and `cx.notify()` while it is moving, so a heavy event/first frame cannot jump the progress to
   `1.0` or skip a repaint.

## Alternatives

- **Animate flex weights plus a slot presence factor:** rejected. The share curve differs from the
  card lerp, and the tree changes structure on dock; the two halves can visibly detach.
- **Keep the flex path for survivors and animate only the card absolutely:** rejected for the same
  reason. Both the survivor and the card have to follow one progress with all four edges.
- **Animate with a generic GPUI animation/tween:** rejected. The existing `SpringValue` already
  clamps the first step and retargets without restarting, which is what a second click during the
  motion needs; a second animation engine would add state and frame work for no visible gain.
- **Implement zoom as dock + maximize:** rejected. It loses the floating rectangle and makes the
  return trip depend on the tiled layout.

## Consequences

- Easier: one transition state, one progress, no presence bookkeeping in the axis renderer; the
  hot flex path is smaller and only runs at settled geometry.
- Easier: body and card geometry can be checked against the same `layout_leaf_rects` helpers.
- Harder or more costly: transition frames allocate and paint an absolute layer for all leaves;
  this is limited to the ~200 ms motion and does not affect normal frames.
- Must be maintained: `floating_*` tests pin the default rectangle, the dock side and the rect
  lerp; `maximize_and_restore_swap_only_the_moving_rect` pins that only the moving pane swaps
  between its split rectangle and the body; `floating_spring_crosses_the_morph_in_about_200_ms`
  pins the motion window; `SplitTree::dock_at` tests pin the tree move. The header-width contract
  lives in `render_pane_header` and the transition body. A future animated split/close can reuse
  the same rect-map layer if the flex contract stops being useful.
