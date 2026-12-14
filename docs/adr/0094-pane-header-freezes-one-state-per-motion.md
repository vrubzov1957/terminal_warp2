# ADR-0094: A pane header keeps one layout state for a split or close motion

**Status:** accepted
**Date:** 2026-12-14
**Iteration:** 173
**Working document:** `docs/working/nexus-terminal-iteration-173-working.md`

## Context

During a split, the shrinking pane's header looked as if its text was being compacted frame by
frame, and only when the spring settled did the header show the final narrow state (name without
the path). The new pane behaved better because it was frozen at its settled width, but the existing
pane was frozen at its **pre-motion** width. Instrumenting a split (`NEXUS_SPLIT_TRACE`, 44 header
renders) showed:

- the existing pane froze at `938` while its live card fell to `467`, so its fit kept the wide
  path/chip state and its header was laid out at `max(frozen, live)`, which changed every frame;
- the fit then flipped to the narrow state when the motion finished and the frozen map cleared.

Two separate costs came from that: the axis layout re-distributed the title/path/chip row on every
frame, and `text_ellipsis` / `text_ellipsis_start` re-ran for every frame because GPUI bypasses the
text-layout cache whenever a truncation width is present.

## Decision

1. **Freeze from the settled rectangle, for every pane.** `freeze_pane_header_widths` reads
   `layout_leaf_rects` from the post-mutation split tree (the live `pane_bounds` are only a
   fallback). The width that decides the fit is therefore the width the pane will have, not the one
   it had. The visible state — path or no path, which chips — is chosen once, before the first
   animated frame, like the PTY geometry that is already published at that point.
2. **Lay the header out at the frozen width during the motion.** `layout_width = frozen` rather than
   `max(frozen, live)`. The header no longer reflows inside the moving card; the card clips it. The
   right-side block therefore lands at its final place immediately and is revealed by the card edge,
   which is the "content first, chrome last" contract this motion already follows.
3. **No truncation during the motion.** While a frozen width is set, the title and the path render
   as plain clipped text (`overflow_hidden`, `whitespace_nowrap`) without `text_ellipsis*`; the
   ellipsis returns on the settle frame. A long path can be cut without its "…" for the duration of
   the motion, which is invisible at animation speed and removes the per-frame shaping work.
4. **Live-width layout stays for pane transitions.** Float, dock, zoom and maximize move the card
   itself and have no frozen width; they keep today's behaviour so the header follows the moving
   card. A close still uses the pre-motion width as a fallback for the closing pane, which the
   settled tree cannot place.

## Alternatives

- **Keep the live layout and only disable ellipsis.** Rejected: the flex row still redistributed the
  title and path on every frame, so the text kept compacting; the state still flipped at settle.
- **Fade the header text out during the motion.** Rejected: it hides information the user is
  watching (which pane is which) for no benefit.
- **Animate the header independently to its final width.** Rejected: it adds a second timeline to
  the same motion and would still truncate text while it ran.

## Consequences

- The header is pixel-identical across the whole motion for a pane whose content is unchanged;
  `tmp/split-trace6` shows `layout=461.5` on every frame and identical crops from 5.08 s to 6.6 s.
- The header band during a motion is as wide as the frozen pane, not the live card. The remaining
  strip shows the card background, which is the same terminal background; no seam was visible in
  the captures.
- The fit thresholds are now fed with the pane's future width; a pane that will be narrow never
  shows the path for a moment.
