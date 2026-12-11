# ADR-0078: An animated spring owns the horizontal tab-strip offset

**Status:** accepted
**Date:** 2026-12-12
**Iteration:** 166
**Working document:** `docs/working/nexus-terminal-iteration-166-working.md`

## Context

The tab strip must keep every tab at least 64 pt wide (the Rex measurement), let a hundred tabs
overflow the titlebar, follow trackpad and Magic Mouse horizontal wheel input, and animate the
opened, activated or middle-inserted tab fully into view. GPUI's native scroll container gives
pixel scrolling but no programmatic clamp to the tab plane, and its wheel handling also reaches
the terminal underneath. The strip already needs a custom width budget
(`fixed_width`/`available_width`/`strip_max`) to place the trailing `+` next to the corner
controls.

## Decision

The horizontal strip offset is a `SpringValue` in `crates/nexus-ui/src/motion.rs`, not a
`ScrollHandle` and not a native scroll container.

1. `scroll_active_tab_into_view` sets the spring target to the smallest offset that keeps the
   active pill fully inside the tab plane, clamped to the content limit.
2. The wheel handler reads the horizontal delta first (then the vertical one for a tilted
   gesture), calls `SpringValue::set_position` for direct manipulation and stops propagation so
   the terminal does not scroll.
3. `SpringValue::step` integrates the real frame gap in 1/60 s chunks, so a 120 Hz window and the
   600 ms visual harness settle at the same position.
4. The strip renders `left = -offset`; no layout pass depends on the animation value.

## Alternatives

- **GPUI `ScrollHandle`/scroll container.** It has no row-agnostic clamp to the tab plane, keeps
  its own wheel listener, and cannot express "keep the active pill fully visible" without
  fighting its scroll position. The wheel also bubbled to the terminal.
- **Instant jump without animation.** Cheap, but opening or middle-inserting a tab snapped the
  strip and lost the spatial relationship between the clicked and revealed tabs, which is the
  behaviour Rex avoids.
- **Animate the layout width instead of the offset.** Re-laying out every pill per frame is more
  expensive and makes text ellipsis jitter during the animation.

## Consequences

- Easier: one offset authority for wheel input, tab activation, middle insertion and the visual
  harness; the tab plane can be clamped exactly to the `+` and corner controls.
- Harder or more costly: the spring must keep integrating frame-gap-aware steps, and any future
  drag-to-scroll interaction must write through `set_position` instead of the native scroller.
- What must be maintained or verified later: `tab_strip_geometry`/width-budget tests, the wheel
  direction (positive wheel delta moves toward earlier tabs), and the middle-insertion visual
  (`tmp/visual-166-middle`).
