# ADR 0028 — The reflowed grid is the single owner of running-block rows

**Status:** Accepted for iteration 137
**Date:** 2026-10-16

## Context

When a window resize reflows the grid while a program with an in-place redraw loop (a `rich` Live
region, a progress panel, any full-width TUI) keeps running, every line of its output duplicated:
each resize stacked one more full-width "snapshot" of the region above the live one (`dups.png`).
Warp does not duplicate under the same load.

The block layer kept **two owners** for the same rows. On resize, `plan_reflow_carryover` captured
the still-resolvable extent off the pre-reflow grid, and when the relocation search failed the
capture was frozen as a prefix rendered on top of the grid range. Two mechanisms then conspired to
make the relocation fail on every shrink of padded output:

1. **The excluded cursor row continues a captured logical line.** The plan deliberately stops at
   `cursor - 1` (the cursor row may hold the in-flight partial line). A narrowing reflow wraps the
   captured lines and can make the excluded row the wrap continuation of the last captured logical
   line, or pull its head up under the capture. The scanned window's logical sequence was then
   "expected + one cut-off unit" or "expected with the bottom unit cut mid-line" — never the exact
   sequence the search demanded.
2. **A wrap split inside a padding run loses materialized blanks.** Row materialization drops each
   row's trailing unpainted cells. When a wrap point lands inside the blank run that pads a line to
   its right border — which every box-drawing TUI emits — the concatenated logical text of the
   re-wrapped rows is *shorter* than the pre-reflow text (measured: an 80-column padded line
   re-materialized as 60 characters after one wrap). Text-exact comparison can therefore never
   survive a wrap of padded output, for any program.

Both failure modes are program-independent: the first freeze happens on the first shrink that
wraps, and each subsequent resize appended another frozen stale-width copy because the frozen
prefix moved the seam and the next plan re-captured the remaining resolvable range.

A third mechanism survived both: the resize re-wraps the live region **in place**, inflating its
physical height, while the program keeps addressing it by the shape of its **own** last render.
`rich`'s `LiveRender.position_cursor()` moves up by `self._shape[1] - 1`, and `rich` has no
`SIGWINCH` handler, so that height is the pre-resize one; the program's next erase stops at the top
of the frame it still believes in. alacritty keeps the cursor on its screen row, so the newly
created head is pushed **above** the cursor — orphaned in the grid, above the frame the program is
about to rewrite. Because the block extent grew upward with damage, every post-resize frame rendered
that orphan above the live one (`dups2.png`).

A fourth mechanism only appears during an actual **drag** (`dups3.png`), which no earlier test
modelled: they all applied one resize per chunk and inspected the frame immediately after it. A drag
inverts both assumptions. The UI resizes once per frame (60–120 Hz) while the program refreshes a few
times a second, so many resizes land against one stale frame, and a resize can land *inside* a
refresh, between the program's erase run and its rewrite. Two properties of the resize path then
defeat the frame-floor prediction: on a widening step the extent's sticky maximum lags the cursor by
one row (the frame shrinks upward and leaves its old bottom row behind), so a height measured as
`max - min + 1` is one row too large; and a second resize arriving before the program writes
re-measures that height off an extent the first reflow already inflated. Either one puts the floor
above the program's real frame top, after which the frame never supersedes the remnant and each
refresh stacks another copy. A faithful replay of a real `rich` drag stacked up to 61 copies over 66
refreshes.

## Decisions

1. **The reflowed grid is the single owner** whenever it can still resolve the block's rows. On
   relocation success the block extent is re-pointed at the relocated grid rows and the
   grid-owned copy is never rendered (`record_relocated_capture` keeps it only for the
   alternate-screen crash freeze, where `Term::grid()` is unreachable). This is Warp's model:
   rows move, nothing stacks.
2. **Relocation matching is wrap-aware and whitespace-normalized.** `relocation_units_match`
   accepts, beyond exact equality, two continuation shapes — the bottom unit is a proper prefix of
   the planned one, or the planned sequence is followed by one extra cut-off unit — and only when
   the window's bottom row is wrap-continued (the physical proof the excluded cursor row
   participates in that unit). Sequences are compared after collapsing blank runs
   (`relocation_unit_key`): the only content a re-wrap can lose between two materializations is
   unpainted blanks, so collapsing them makes the comparison exact across any number of re-wraps
   while the full-sequence requirement still forces foreign content to reproduce the whole block
   to hijack a match.
3. **The frozen fallback stays for genuinely unresolvable captures** (> `RELOCATION_ROW_LIMIT`,
   rows that left the retained window, alt screen) and its prefix is clamped behind
   `seam_absolute` so the grid can never re-cover it. Freezing is a data-preservation path, not a
   rendering path for rows the grid still owns.
4. **No content is dropped to fix a duplicate, and no per-frame cost is added.** The scan loop is
   the same O(window) walk it was (window ≤ `2·captured rows + 32`), normalization is linear per
   step, and the success path renders straight from the grid with the row memo intact.
5. **The live frame surface is owned by the program, not by the reflowed grid.**
   `BlockAnchor::frame_floor` records the top row of the program's own last render at every resize
   (`cursor - pre_reflow_extent_height + 1`, read before the reflow moves anything). The first chunk
   whose damage reaches that floor proves the program re-rendered the whole region, so the extent's
   sticky maximum is superseded and the top is re-derived from the program's own write; the
   carry-over prefix the previous resize parked there is retired in the same step. The floor is
   consumed once, and it only supersedes when damage actually reaches it, so a program that rewrote
   part of its region — or later grows a larger frame — is unaffected. The frozen-prefix seam clamp
   becomes conditional on a frozen prefix existing; without one it is a stale coordinate from the
   reflow that produced the carry-over, and clamping to it drags a live frame's start up over
   content the program already rewrote.
6. **Warp's mechanism is not reproducible here, so Nexus matches its invariant instead.** Warp calls
   `grid.resize(reflow = false, …)` for a live CLI-agent grid (`app/src/terminal/model/grid/resize.rs`,
   GH #9838), so the orphan is never created. alacritty 0.25.1 exposes no `reflow = false` path, so
   Nexus cannot suppress the orphan; it refuses to **render** it. The invariant both keep is the
   same: the current frame is never painted twice, and never becomes a second, permanent copy of
   itself. The orphan rows that remain in the raw grid are unreachable while a block is active,
   because the UI paints the block's extent (`frame_for_active_block`) rather than the raw viewport.
7. **The floor is derived from the program's own frame height, and that height outlives a single
   resize.** The program addresses its region as `cursor - own_height + 1`, so the height must be
   measured **to the cursor**, not to the extent's sticky maximum: on a widening step the frame
   shrinks upward and leaves its old bottom row behind, so `max - min + 1` over-reports by exactly
   one, which puts the floor one row above the program's real frame top and stops the supersede of
   decision 5 from ever firing again. And because a drag resizes once per UI frame while a program
   refreshes a few times a second, several resizes land against one stale frame; `BlockAnchor::frame_height`
   therefore carries the height across them, since the extent a previous reflow left is already
   inflated and re-measuring it would report the reflowed height. Both are cleared together with the
   floor on supersede, after which `min_absolute_line` *is* the program's frame top and re-measuring
   is correct again.

## Consequences

- Resizing a window while a live region redraws renders each generation exactly once, at the
  current width, straight from the reflowed grid — verified against the recorded byte stream of a
  real `rich` run (80×24 → 90×28 → 70×22) and by a program-agnostic padded-line shrink chain
  (80 → 66 → 52 → 44) that relocates at every step.
- Content is never lost: rows the grid cannot resolve stay frozen verbatim above the seam; rows it
  can resolve render from the grid itself.
- The stale-width shapes of a genuine freeze are bounded and disappear as soon as the program
  rewrites the region; they cannot accumulate because each relocation now resolves ordinary
  wrapped content.
- After a resize the running block renders the program's current frame exactly once, even while the
  raw grid still holds the orphaned head the reflow created above it. Verified against the recorded
  byte stream of a real `rich` run across four resizes
  (`post_resize_rich_redraw_replaces_the_reflowed_frame_instead_of_stacking_it`), which fails
  against the previous behaviour with the exact reported shape.
- The residual orphan in the raw grid is not a Nexus defect and is not user-visible in block mode:
  a bare alacritty `Term` fed the same bytes accumulates the same copies (measured: 1 / 2 / 3 panel
  titles after chunks 0 / 2 / 4).
- A whole drag keeps the live frame single-copy. Verified against a capture generated by a real
  `rich.live.Live` under a sweeping width (`tests/fixtures/rich-live-drag-capture-137.py`), replayed
  in eight variants: both sweep directions, a resize landing inside a refresh (between rich's erase
  run and its rewrite), and 1-, 2- and 7-column steps so several resizes land between two refreshes.
  Before decision 7 the same replay stacked up to 61 copies of the panel over 66 refreshes; the two
  failure modes were a single-row error on the widening leg and a floor collapsed to the top of the
  grid when resizes outran the program.
- The invariant is what carries the guarantee, not the mechanism: a terminal that reflows in place
  can still honour "the current frame never becomes scrollback", as long as it re-derives the frame
  boundary from the program's own write rather than from the reflowed grid.
