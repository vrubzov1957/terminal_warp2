# ADR 0037 — `libghostty-vt` is the next VT engine, not an iteration-145 rewrite

**Status:** Accepted for iteration 145; migration scheduled for iteration 146
**Date:** 2026-12-06
**Related:** `tmp/rec145-2.md`, ADR 0036

## Context

`tmp/rec145-2.md` recommends replacing the current `alacritty_terminal` + `nexus-ui` scene pipeline
with Ghostty's virtual-terminal library and moving from pixel/row scenes to a line-based renderer.
The recommendation was checked against upstream on 2026-12-06:

- `libghostty-vt` is a real, separately versioned C ABI library. Tags are `vt-X.Y.Z`; `vt-1.0.0`
  was tagged on 2026-11-06 and `vt-1.0.2` on 2026-11-24. The project documents semantic-versioning
  and ABI compatibility checks for the C surface and currently builds with Zig 0.17.
- It owns parsing, terminal state, scrollback, reflow, dirty tracking and grid references, which
  are exactly the four defects this iteration had to patch or work around.

It is therefore the strategically correct engine. The question is whether it fits iteration 145.

## Decision

Do **not** migrate in iteration 145. Replace only the parts that are cheap and local:

- `alacritty_terminal` reports exact scroll batches through the anchored patch (ADR 0036).
- The UI renders completed output by joining `wrapped` logical units at read time (ADR 0036).
- Running blocks page from the durable store and a background tab refreshes its frame on
  activation.

Schedule the `libghostty-vt 1.x` spike for iteration 146. The migration boundary is
`TerminalSurfaceHandle` (about 3.7 k lines including the Windows/SSH capture tests), not the
whole UI: `nexus-ui`, `TextareaState`, the block model, the durable store and the shell
integration stay. A first iteration-146 spike must prove, behind a feature flag, that the
library can serve a frame with the same revision/damage semantics and that the SSH and Windows
paths can be kept on the existing engine until parity is measured.

## Why not now

- The C ABI is young (three weeks between 1.0.0 and 1.0.2) and needs a build/packaging story on
  macOS and Windows (Zig toolchain, static library, `bindgen`-free headers, code signing).
- A same-iteration rewrite would touch the most failure-prone code in the product (alternate
  screen, synchronized output, resize carry-over, SSH decode) while the iteration is also
  changing capture, paging and reflow. Mixing the two would make every regression ambiguous.
- The measured defects have narrower fixes that are already implemented and tested. The engine
  migration is an investment in the next 6–12 months, not a prerequisite for correctness today.

## Consequences

- Iteration 145 remains on `alacritty_terminal 0.25.1` and carries the scroll-capture patch.
- The line-based direction is adopted incrementally: exact tail scroll, per-cell widths and
  render-time logical reflow now; a single batched `Element` canvas and a logical-line store
  format are candidates after the engine spike.
- A future migration must delete the patch and re-run the exact-capture, saturated-ring,
  `CSI S`, resize-reflow and running-paging regressions against the new engine.
