# Nexus Terminal — working doc for iteration 137 (working, not a report)

Doc status: **done.** Four rounds: single-owner relocation, wrap-aware relocation, the live frame
surface (`frame_floor`), and the drag (frame height measured to the cursor and carried across
consecutive resizes). All native gates green; both regression tests fail against the pre-fix
behaviour and pass with it.
Update after every finished step so this survives context compression.

---

## 1. Task (input, verbatim in meaning)

While a Python `rich` program is running, resizing the application window **duplicates every
line of the running block**. Warp does not duplicate. Fix it without breaking layout, rendering
or performance work.

Acceptance criteria derived from the report:

| # | Criterion | How it is checked |
|---|---|---|
| 1 | The duplication has a named, evidence-backed cause (not a guess) | §3 hypothesis table, each decided by a test/code fact |
| 2 | A running block's live output is duplicated **neither** by one resize, by repeated resizes, nor by a drag | regression tests `resize_never_stacks_a_rich_live_region`, `dragging_the_window_never_stacks_the_live_frame` (both fail before, pass after) |
| 3 | The cause is removed, not masked in the UI | fix lives in `nexus-session`'s terminal surface, where the rows are materialized |
| 4 | No regression in layout/render/optimizations | full `nexus-session` + `nexus-ui` suites; delta lineage (`changed_rows`) still published |
| 5 | Native gates stay green | §6 verification journal |
| 6 | The behavior matches Warp | §4 reference comparison |

Supplied material:

| Input | Path | Role |
|---|---|---|
| Screenshot of the duplication (3 window resizes) | `dups.png` | primary evidence |
| Second screenshot: "crooked partial duplicates" after the first pass | `dups2.png` | evidence for §3.7 |
| Third screenshot: rarer but still present, after the second pass | `dups3.png` | evidence for §3.8 |
| Warp sources | `/Users/user/Dev/warp` | architectural reference |
| Client program | `/Users/user/Dev/yt_subs_api18/client` | reproducer (`uv run tts_audio <dir> --engine edge`) |

---

## 2. Code map

| File | Role | Change |
|---|---|---|
| `crates/nexus-session/src/terminal_surface.rs` | authoritative terminal model: grid, block anchors, resize/reflow, live frames | **the bug lives here** |
| `crates/nexus-session/src/session.rs` | resize worker, PTY resize, `reflow_target_after_resize` | untouched |
| `crates/nexus-ui/src/pane.rs` | consumes `TerminalSurfaceFrame`; `live_surface_output` / `refresh_virtual_block_output` | untouched — it *replaces* its storage with the frame lines, so it cannot invent rows |
| `crates/nexus-domain/src/reflow.rs` | re-wrap of **frozen completed** blocks | untouched (a different mechanism, works on finished blocks) |

Data path: PTY bytes → `TerminalSurfaceHandle::advance` (alacritty `Term`) → block `BlockAnchor`
(absolute row extent) → `frame_for_active_block` → `PaneView` timeline.

---

## 3. Root cause

### 3.1 What the screenshot shows

`dups.png`: a running `rich` report is printed **three times**, stacked, after three window
resizes. The copies are *different renders* of the same report (timestamps differ), i.e. each
resize makes the previously rendered region become a separate, permanent copy above the live one.

### 3.2 The mechanism

> First-round reading, kept for the record. Steps 3–4 were replaced by §4.1–4.3 (the grid, not the
> carry-over, owns relocated rows); the invariant below still holds and is what round three extends.

`TerminalSurfaceHandle::resize` does:

1. `plan_reflow_carryover` — capture the block's rows **above the cursor** into a `ReflowCarryover`.
2. `state.term.resize(size)` — alacritty reflows the grid **in place**; the rows stay in the grid.
3. `relocate_reflow_extent` — re-read the captured rows from the new grid (or keep the frozen
   pre-reflow shapes when the search fails).
4. `record_relocated_capture` / `merge_frozen_capture` — store them as the block's **prefix**.
5. `anchor_block_at_cursor_locked` — re-anchor the block at the cursor, so the grid range that the
   frame renders starts *below* the carried rows.

Every later frame renders `carried_prefix ++ grid[anchor.min .. anchor.max]`
(`frame_for_block_locked`). The invariant that keeps this loss-free is that the carried prefix and
the grid range are **disjoint**.

`rich` (and every cursor-addressed renderer) redraws its region with `cursor_up` + rewrite. That
damage makes the anchor's `min_absolute_line` grow **upward** (`advance`) back into the rows the
carry-over already owns. The grid range then re-covers the carried rows and the frame contains both
copies:

```
after resize 1: carry = 5 rows (gen0)     anchor = (5,5,5)   -> frame = gen0 + grid[5..5]   ok
after gen1 redraw:                          anchor = (0,5,5)   -> frame = gen0 + grid[0..5]  DUPLICATE
```

Measured (`repro_resize_duplicates_rich_live_region`, before the fix):

```
[after resize1] history=0 cursor_row=5 epoch=2 carry=Some((5, false))  anchor=Some((5, 5, 5, true))
[after gen1]    history=0 cursor_row=5 epoch=2 carry=Some((5, false))  anchor=Some((0, 5, 5, true))
AFTER FIRST RESIZE (11) lines: gen0-row-0..4, gen1-row-0..4, <blank>
AFTER SECOND RESIZE (16) lines: gen0, gen1, gen2 stacked
```

### 3.3 The second, larger hole

`materialize_reflow_carryover` bails out above `RELOCATION_ROW_LIMIT = 512` captured rows, so any
block with more than 512 rows of output at resize time keeps the **frozen** shapes. That path
duplicates identically. Measured (`probe_frozen_carryover_path`, 600-row log, before the fix):

```
[after resize]         carry=Some((600, false)) anchor=Some((600, 600, 600, true))
[after upward redraw]  carry=Some((600, false)) anchor=Some((582, 601, 600, true))
counts: log-599 appears 1x before, 2x after the upward redraw
```

So a fix limited to the relocation path would leave the more common case (long output) broken.

### 3.4 Hypotheses and how each was decided

| # | Hypothesis | Decisive check | Result |
|---|---|---|---|
| H1 | The UI layer appends instead of replacing rows | `refresh_virtual_block_output` assigns `cached.output = TimelineOutputStorage(source)` | **Rejected** — the UI is a pure consumer |
| H2 | `nexus-domain::reflow` (frozen completed blocks) rewraps twice | only runs for `!block.is_running()` records; a running block has no frozen record | **Rejected** |
| H3 | The carry-over and the live grid range overlap | `repro_resize_duplicates_rich_live_region` | **Accepted** (§3.2) |
| H4 | Only the relocation path is affected | `probe_frozen_carryover_path` (600 rows > `RELOCATION_ROW_LIMIT`) | **Rejected** — the frozen path duplicates too (§3.3) |
| H5 | Alacritty's own reflow duplicates rows | `Term::resize` moves rows inside one grid+history model; a bare `Term` without the carry-over does not duplicate | **Rejected** |
| H6 | The `changed_rows` delta lineage mis-renders the shrink | `changed_rows = None` after a resize (`resize_breaks_incremental_lineage_...`), so the renderer does a full walk | **Rejected** |

### 3.5 Warp reference

Warp keeps **one** content model and reflows it in place: `app/src/terminal/model/grid/resize.rs`
pushes the grid rows into `flat_storage`, calls `flat_storage.set_columns(new_cols)` (which re-wraps
them) and pops them back. Rows are **moved**, never copied, so nothing can stack. The same file
also skips reflow entirely for the alt screen / live CLI-agent TUIs "so pane resizes don't append
old frames into block scrollback" (GH #9838) — the same failure mode this iteration fixes.

Our `Term` already reflows exactly like Warp's `GridStorage`. The bug is the extra **copy** the
block layer takes on top of it.

### 3.6 Second round (real-app verification): every shrink froze a "snapshot"

After the first fix shipped, the app still duplicated on **every resize after the first**. A
faithful replay of the recorded byte stream (80×24 → 90×28 → 70×22, fixture
`tests/fixtures/rich-live-resize-capture.txt`) isolated the mechanism — the first **shrink**:

1. The reflow wraps the 90-column panel rows at 70 columns; the region grows (6 → 12 physical
   rows) and alacritty keeps the cursor's screen row, pushing the region top into history
   (`history` 0 → 6).
2. `plan_reflow_carryover` captures `[anchor.min .. cursor-1]` — it **excludes the cursor row** by
   design (in-flight partial line).
3. `relocate_reflow_extent` scanned rows above the cursor and required an **exact** logical-sequence
   match. Two reflow facts make that impossible for wrapped content, for *any* program that pads
   lines to a right border (rich, htop, vim statuslines — every full-width TUI):
   - the excluded cursor row can be the **wrap continuation** of the last captured logical line,
     so the window legitimately holds the expected sequence **plus one cut-off unit** (the wrapped
     bottom border in the repro) — or its bottom unit **cut mid-line**;
   - the wrap point can land **inside a padding run**, and row materialization drops trailing
     unpainted cells, so the concatenated logical text of the re-wrapped rows is *shorter* than the
     pre-reflow text (measured: a 80-char padded line re-materialized as 60 chars after one wrap).
4. The search failed → frozen fallback → a stale-width copy of the panel froze **above** the live
   grid, and each subsequent resize appended another one — exactly the "snapshots" stacking of
   `dups.png`. Measured replay (before this second fix): `relocated=false`,
   `carry: frozen_rows=5`, frame `yt_subs_api x4` after the second resize's bytes.

### 3.7 Third round (second real-app report): the reflowed frame head is orphaned

The user ran the app again: *"стало кажется еще хуже — также дублируется, но теперь кривые частичные
дубликаты"* (`dups2.png`). Every test was green, because they all inspected the frame **immediately
after `resize`** and never **after the program's post-resize redraw**. Replaying the real 5-chunk
capture (`tests/fixtures/rich-live-resize-capture-real.txt`, 80×24 → 90×28 → 70×22 → 110×30 →
60×20) and dumping the frame at both moments named the mechanism.

`rich`'s `LiveRender.position_cursor()` (`rich/live_render.py`) moves the cursor up by
`self._shape[1] - 1` — the height of **its own last render**. `rich` has no `SIGWINCH` handler and no
resize re-layout (grep for `SIGWINCH|signal|resize` in `live.py` / `console.py` finds nothing), so
that height is the pre-resize one. The resize, however, re-wraps the region **in place**: every
full-width panel row that no longer fits wraps into two physical rows, so the region's physical
height inflates, and alacritty — which keeps the cursor on its screen row — pushes the newly created
head **above the cursor**, into history. The program's next erase therefore reaches only up to the
top of the frame it still believes in, and the inflated head stays **orphaned** in the grid above
it.

Measured on the real capture (frame after the redraw):

```
[fixture] resize 2 -> 70x22:  AFTER redraw title_count=2   (was 2 before this round's fix)
[fixture] resize 3 -> 110x30: AFTER redraw title_count=2
[fixture] resize 4 -> 60x20:  AFTER redraw title_count=4
  G  -4: ╭──────────────── yt_subs_api ────────────────   <- orphaned reflowed head (8/94)
  G  -3: ──────────────────╮
  G  -2: │ ⠙ ━━━╺━━━ (8/94) | 8s
  G  -1:                  │
  G   0: ╭──────────────── yt_subs_api ────────────────   <- the live frame (12/94)
  G   1: │ ⠸ ━━━━━╺━ (12/94) | 12s
  G   2: │   ──── OK: file-12.txt
  G   3: ╰──────────────────────────╯
```

The extent had grown **upward** over the orphan (`min_absolute_line` = 0, the reflowed head) because
`advance` treats damage as proof the block owns every row it reaches, so the frame rendered orphan +
live frame — the "crooked partial duplicates" of `dups2.png`.

**Bare-alacritty control** (same bytes into a `Term` with no Nexus block layer) shows the orphan is
produced by the reflow plus the program's stale erase depth, not by the block layer:

```
[bare] after chunk 0 (80x24): history=0 titles=1
[bare] after chunk 2 (70x22): history=4 titles=2
[bare] after chunk 4 (60x20): history=6 titles=3
```

**Warp's answer** is not to create the orphan at all: `GridHandler::resize_storage`
(`app/src/terminal/model/grid/resize.rs:58-84`) calls `self.grid.resize(false, …)` for a live
CLI-agent grid — `reflow = false` — so the visible storage is resized **in place** and no row is
pushed into `flat_storage`: *"so pane resizes don't append old frames into block scrollback before
the app redraws (GH #9838)"*. alacritty 0.25.1 exposes no `reflow = false` path (`Term::resize`
always reflows the primary grid), so Nexus cannot suppress the orphan; it must refuse to **render**
it.

That is safe because the UI paints a running block from `frame_for_active_block`
(`crates/nexus-ui/src/pane.rs:13918`) — the block's own extent — and never the raw grid viewport
while a block is active. An orphan outside every extent is invisible; an orphan inside the extent is
the duplicate.

---

### 3.8 Fourth round (third real-app report): the drag, and why every earlier test missed it

The user ran the app again: *"кажется немного постабильнее, в меньшем количестве случаев дубликаты
есть, но все таки есть — смотри dups3.png, но до warp не дотягиваем — там надежно все работает"*.

Every test in §3.6/§3.7 shared a modelling error that made them all green: they applied **one resize
per chunk** and inspected the frame **right after `resize`** (or right after a *single* following
redraw). A drag is the opposite. `pane.rs` calls `resize` once per GPUI frame (60–120 Hz) while rich
refreshes ~6–8 times a second, so **many resizes land against one stale frame** — and a resize can
also land *inside* a refresh, between rich's erase run and its rewrite.

The first attempt at a faithful capture was still wrong, and the way it was wrong is worth recording:
the generator wrote rich's own bytes verbatim, and rich emits a bare `LF` per line, relying on the
tty's `ONLCR` to turn it into `CRLF`. The committed real capture
(`rich-live-resize-capture-real.txt`) has `CRLF` on **every** line (chunk 0: `LF=15 CRLF=15`), so the
bare-`LF` stream was not what the emulator ever sees — it produced a staircase and inflated the frame
to 22 rows on the first refresh, which looked like a spectacular regression and was purely a fixture
artifact. `rich-live-drag-capture-137.py` now translates `LF` → `CRLF`, and the capture is
reproducible byte-for-byte.

Replaying the corrected 66-refresh drag (width sweeps 110 → 46 → 110, two refreshes per step) against
the code of §3.7:

```
[drag] refresh   1 width  110: titles=2 lines=22
[drag] refresh  14 width   82: titles=15 lines=211
[drag] refresh  33 width   46: titles=30 lines=579
[drag] refresh  65 width  110: titles=61 lines=761
[drag] worst title_count=61 at refresh 65
```

**61 stacked panels.** Two separate mechanisms were feeding it, both in the floor the supersede rule
of §3.7 depends on. The floor was `cursor_after_reflow - height + 1` with
`height = max_absolute_line - min_absolute_line + 1`, and each of the two properties below breaks that
height:

**(a) The widening leg — the sticky maximum lags the cursor by one row.** Widening shrinks the frame
upward: rich moves up by its previous (taller) height, so it over-shoots one row above the new frame
top, and the frame's old bottom row is left behind as the extent's sticky maximum. So
`max - min + 1` reports the program's height **plus one**. The floor therefore lands one row *above*
the program's real frame top, `reached_min_output <= floor` is never true, and the frozen prefix
accumulates instead of being retired:

```
[trace] damaged_min=Some(154) cursor_abs=165 reached_min=154 floor=153 -> keep   (step 36)
[trace] damaged_min=Some(142) cursor_abs=153 reached_min=142 floor=141 -> keep   (step 38)
      [38] hist=142 cursor=11 anchor=(142,153,153,Some(141)) carry=Some((25,153,25))
      frame: rows 0..12 = the previous 54-wide panel, rows 13..25 = the live 58-wide panel
```

Every other step of the sweep fired `SUPERSEDE` with `reached_min == floor`; only the widening steps
were off by exactly one — which is why the residual duplicate was rare and always on the way back up,
matching `dups3.png`.

**(b) Several resizes between two program frames — the height is re-measured off an inflated extent.**
When a second resize arrives before the program writes, the extent has already been reflowed once, so
`cursor - min + 1` now reports the **reflowed** height (16 rows for a frame the program still believes
is 8). The floor collapses to the top of the grid and the supersede can never fire again:

```
[drag] step 2 at 106x30 (split=false, drag_step=2) rendered "yt_subs_api" 2 times
      rows 0..7  = the previous 110-wide frame re-wrapped at 106 (4 logical rows -> 8)
      rows 8..15 = the live frame
```

**Why Warp is reliable, and what that means here.** Warp is reliable because it never creates the
orphan: `resize_storage` (`app/src/terminal/model/grid/resize.rs:58-84`) calls
`self.grid.resize(false, …)` — `reflow = false` — for the live grid, so a width change truncates the
visible storage in place, every row keeps its index, and the program's stale `position_cursor` still
lands on its own frame top. Its spec is explicit that this is a **scope** decision, not a global
policy (`specs/tui-output-redraw/TECH.md`): *"Warp should not globally adopt this for all
primary-screen blocks … the fix should be scoped to active CLI-agent frame redraws"*, with the
invariant *"visible rows should enter `flat_storage` only when they represent historical block
output"*. alacritty 0.25.1 has no such path (`Term::resize` always reflows the primary grid), so
Nexus cannot suppress the orphan and must instead honour the same invariant from the other side:
re-derive the frame boundary from **the program's own write**, and keep that derivation valid for
every shape a real drag takes — both sweep directions and consecutive resizes.

---

## 4. Fix

Root cause: **the carry-over keeps a second copy of rows the reflowed grid already owns, and the
live frame renders that copy on top of the grid range once the anchor extent grows back up into
it.**

Change (`terminal_surface.rs` only):

1. On a resize where the reflowed grid **does** resolve the block's captured rows
   (`relocate_reflow_extent` succeeds), stop copying them: re-point the block anchor at the
   relocated grid range (`absolute_line`/`min_absolute_line` = the relocated first row,
   `max_absolute_line` = the cursor row). The grid is then the single source for that content, so
   no later frame can stack a stale copy. This is Warp's model.
2. Rows that an **earlier** geometry change genuinely could not resolve stay the frozen prefix
   above the relocated range — they are kept, not dropped (no data loss).
3. `ReflowCarryover` gains `seam_absolute`: the absolute grid row where the frozen prefix ends.
   `frame_for_block_locked` clamps the grid range start up to that seam, so the grid can never
   re-cover the frozen prefix. This closes the same class of overlap on the fallback path
   (>512-row captures, unmatched relocations) without dropping any content.
4. `BlockAnchor` gains `prefix_truncated`, so the "rows in front of the capture were dropped"
   report survives the copy being dropped.

Second round (`terminal_surface.rs` only):

5. `relocate_reflow_extent` accepts the two legitimate continuation shapes via
   `relocation_units_match`: beyond exact equality, the bottom unit may be a **proper prefix** of
   the planned one or the planned sequence may be followed by **one extra cut-off unit** — both
   only when the window's bottom row is wrap-continued (the physical proof the excluded cursor row
   participates in that unit). Everything else still must match exactly.
6. Sequence comparison runs on a **whitespace-normalized** form (`relocation_unit_key`): blank-run
   collapsing. The only content a re-wrap can lose between two materializations is unpainted
   blanks, so this makes the comparison exact across any number of re-wraps (the shrink chain
   80→66→52→44 now relocates at every step) while the full-sequence requirement keeps the
   false-positive guard: foreign content still has to reproduce the whole block to hijack the
   match. The scan's overrun guard gains one max-unit of slack for the extra continuation unit.
7. `freeze_unresolvable_capture`/`merge_frozen_capture`/`bound_carryover_lines` unchanged — the
   fallback remains for genuinely unresolvable captures (> `RELOCATION_ROW_LIMIT`, left the
   retained window, alt screen), where the seam clamp keeps the frozen prefix single-owner.

Third round (`terminal_surface.rs` only) — the live frame surface:

8. `BlockAnchor::frame_floor` records, at every resize, the top row of the live frame **as the
   program believes it**: `cursor_absolute - pre_reflow_extent_height + 1`, read before the reflow
   moves anything. That is where the program's own last render started, i.e. exactly the row its
   next `position_cursor()` will reach — not the reflowed head.
9. `advance` consumes it: when a chunk's damage reaches that floor (`reached_min_output <= floor`)
   the program has re-rendered the whole region, so the extent's sticky maximum is **superseded** —
   the extent top is re-derived from the program's own write
   (`min_absolute_line = reached_min_output`, and `absolute_line` is raised to match, because
   `resolve_anchor_line` starts the frame at `min(absolute_line, min_absolute_line)`). The floor is
   consumed once, so it can never shrink a later, genuinely larger frame.
10. The same chunk retires the carry-over prefix (`carry.frozen_rows = 0`): the previous frame's
    remnant the last resize parked there is superseded by the program's own frame. `carry.lines` is
    kept — it is still the only copy of rows that left the retained window, and the alternate-screen
    crash freeze reads it.
11. `frame_for_block_locked`: the seam clamp now applies **only when a frozen prefix exists**
    (`frozen_rows > 0`). A carry-over with nothing frozen holds a stale coordinate from the reflow
    that produced it, and clamping to it dragged the frame's start back up over rows the program had
    already rewritten (observed during diagnosis: `resize 3 -> 110x30` rendered `title_count = 0` —
    only a stray alignment row survived).

Fourth round (`terminal_surface.rs` only) — making the §4.8 floor survive a real drag:

12. The floor's height is now measured **to the cursor**, not to the extent's sticky maximum:
    `pre_reflow_cursor_absolute - min_absolute_line + 1`. The program addresses its frame as
    `cursor - own_height + 1`, and on a widening step the sticky maximum is one row below the cursor
    (the frame shrank upward and left its old bottom row behind), so `max - min + 1` over-reports by
    exactly one — enough to put the floor one row above the program's frame top, after which
    `reached_min_output <= floor` is never true again and the frozen prefix accumulates. Fixes §3.8(a).
13. `BlockAnchor::frame_height` records that height, and a resize **reuses** it while a floor is
    already armed, i.e. while the program has not written since the last resize. In that window the
    program's own idea of the height is unchanged but the extent *has* been reflowed, so re-measuring
    off it reports the inflated height and the floor collapses to the top of the grid. A drag resizes
    once per UI frame against a program refreshing a few times a second, so this is the common case.
    Cleared together with `frame_floor` on supersede, so the next resize re-measures from a
    post-redraw extent — where `min` *is* the program's frame top. Fixes §3.8(b).

The height, not the floor, is what has to be carried: the floor is a row and the reflow moves rows,
while the program's frame height is a property of the program and does not change until it writes.

Root cause, not symptom mask: the Nexus-side defect is that the block's extent top was taken from
the **grid** (which the reflow had inflated) instead of from the **program's own write**. Round
three fixes exactly that. The orphan rows that remain in the raw grid are alacritty's reflow
behaviour, which a stock terminal and Warp's own reflow path produce too; Nexus now clips them at
the frame boundary instead of painting them.

Performance: the scan is the same O(window) loop it was (unit normalization is linear per step,
window ≤ `2·rows + 32`); the success path still renders straight from the grid with the row memo
intact — no per-frame cost added anywhere.

Addendum (build hygiene, same iteration): the 8 `deprecated std::usize` warnings came from
gpui-component 0.5.1's own `use std::{…, usize}` module imports (`highlighter.rs`, `diagnostics.rs`).
There is no cargo-native way to silence lints of a path-patched dependency from the consumer side,
so the existing semantic-input patcher gained an idempotent step that drops the two import lines
(`usize::MIN/MAX` then resolve to the primitive type's associated constants — semantically a
no-op). The patch-fingerprint stamp regenerates the vendored copy automatically; `cargo check -p
gpui-component` is now warning-free under both the pinned 1.97.1 and Homebrew 1.99 toolchains.

Not touched: alacritty `Term`, the resize worker, the UI, the frozen-block reflow, the
`changed_rows` delta lineage, phase labels, and every existing validator marker.

---

## 5. Plan and status

| # | Step | Status |
|---|---|---|
| 0 | Recon: reproduce, locate, compare with Warp | ✅ done (§3) |
| 1 | This working doc | ✅ done |
| 2 | `relocate_reflow_extent`: return the relocated first row instead of a copy | ✅ done |
| 3 | `resize`: re-point the anchor on relocation success; keep the frozen prefix otherwise | ✅ done |
| 4 | `ReflowCarryover::seam_absolute` + clamp in `frame_for_block_locked` | ✅ done |
| 5 | `BlockAnchor::prefix_truncated` | ✅ done |
| 6 | Regression tests (rich redraw, repeated resizes, >512-row frozen path) | ✅ done |
| 7 | Real-app verification round: replay the recorded byte stream, isolate the shrink freeze | ✅ done (§3.6) |
| 8 | Wrap-aware relocation: continuation shapes + whitespace normalization | ✅ done (§4.5–4.6) |
| 9 | Regression tests: real-capture replay, program-agnostic padded shrink chain | ✅ done |
| 10 | Gates: fmt, check, clippy, tests, validators | ✅ done (§6) |
| 11 | ADR 0028, CHANGELOG, MANIFEST, report | ✅ done |
| 12 | Third round recon: replay the real 5-chunk capture, dump the frame **after** the redraw | ✅ done (§3.7) |
| 13 | Bare-alacritty control: prove the orphan is reflow + stale erase depth, not the block layer | ✅ done (§3.7) |
| 14 | `BlockAnchor::frame_floor` + supersede rule in `advance` + conditional seam clamp | ✅ done (§4.8–4.11) |
| 15 | Regression test `post_resize_rich_redraw_replaces_the_reflowed_frame_instead_of_stacking_it` (fails before, passes after) | ✅ done |
| 16 | Remove the three diagnostic probes and re-run every gate | ✅ done (§6) |
| 17 | Fourth round recon: build a faithful drag capture from real `rich` (`rich-live-drag-capture-137.py`), replay it, measure | ✅ done (§3.8) |
| 18 | Fix the floor height: measure to the cursor; carry `frame_height` across consecutive resizes | ✅ done (§4.12–4.13) |
| 19 | Regression test `dragging_the_window_never_stacks_the_live_frame` — 8 variants (both sweep legs, resize inside a refresh, 1/2/7-column steps), fails before, passes after | ✅ done |
| 20 | Remove the diagnostic probe + traces, relocate the generator into `tests/fixtures/`, re-run every gate | ✅ done (§6) |

---

## 6. Verification journal

Toolchain: the pinned rustup toolchain (Homebrew `cargo` 1.99.0 on `PATH` resolves past
`rust-toolchain.toml`):
`export PATH="/Users/user/.rustup/toolchains/1.97.1-aarch64-apple-darwin/bin:$PATH"`.

| Command | Result |
|---|---|
| `bash scripts/native-rust-gates.sh` (fmt + check + clippy + workspace tests, pinned 1.97.1) | **PASS** — exit 0, 0 errors, 52 suites |
| `bash scripts/cargo-nexus.sh test -p nexus-session --lib --all-features` | **PASS** — 66 passed, 0 failed |
| `bash scripts/cargo-nexus.sh test --workspace --all-features` | **PASS** — 685 passed |
| `bash scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** — no warnings (only third-party future-incompat notes) |
| `cargo fmt --all -- --check` | **PASS** |
| `MANIFEST.sha256` (all 733 entries re-hashed) | **PASS** — 0 mismatches |
| `python3 scripts/static-validate.py` | **FAIL, exit 1**, single pre-existing failure: iteration-22 mascot marker `current.face != next.face`. The validator reads `crates/nexus-ui/src/workspace.rs`, which is byte-identical to `HEAD` (`git status` clean) and holds `current.face == next.face`; the marker was refactored in an earlier iteration, so this fails at `HEAD` by construction |
| `tests/fixtures/rich-live-drag-capture-137.py` regeneration | **PASS** — byte-identical to the committed capture |

Falsification of the third-round fix (the decisive check):

| Command | Result |
|---|---|
| new regression test, fix in place | **PASS** |
| new regression test, `frame_floor` recording disabled | **FAILS** with `resize 2 to 70x22 rendered "yt_subs_api" 2 times` and the exact `dups2.png` shape (orphaned wrapped head above the live panel) |
| three diagnostic probes removed, full suite | **PASS** — 65 tests |

Falsification of the fourth-round fix (both halves, separately):

| Command | Result |
|---|---|
| drag test, fix in place | **PASS** — all 8 variants |
| drag test, floor height reverted to the sticky maximum (`max - min + 1`) | **FAILS** at `drag step 38 at 58x30 (split=false, drag_step=0)`, `"yt_subs_api" 2 times` — the widening leg of §3.8(a) |
| drag test, only the `frame_height` reuse disabled | **FAILS** at `drag step 2 at 106x30 (split=false, drag_step=2)`, `"yt_subs_api" 2 times` — the consecutive-resize case of §3.8(b) |
| drag test with the whole fix removed | **FAILS** from `drag step 1`; measured `worst title_count=61` over the 66-refresh sweep |

---

## 7. Decisions, risks, must-not-break

* **Do not clamp in the relocated case.** The grid holds the *current* content there, so the grid
  must win; clamping would show a stale region forever. The clamp is only for the frozen prefix,
  which the grid cannot resolve.
* **Never drop content to fix a duplicate.** The frozen prefix is kept in full; the relocation
  failure means the grid genuinely may not hold those rows.
* **The frame surface is re-derived from the program's write, not from the reflowed grid.** The
  floor only supersedes the extent when the chunk's damage actually reaches it, so a program that
  only rewrote part of its region keeps its larger extent; and it is consumed once, so it can never
  shrink a later, genuinely larger frame. This is what makes the rule a root-cause fix rather than a
  clamp that hides the symptom.
* **Carry the program's frame height, not the floor.** The floor is a row and a reflow moves rows; the
  program's frame height is a property of the program and does not change until it writes. That is
  why a drag needs `frame_height` to survive consecutive resizes, and why it is cleared together with
  the floor: once the program has written, `min_absolute_line` *is* its frame top and re-measuring is
  correct again.
* **The seam clamp is conditional.** It is a frozen-prefix guard, not a general frame clamp; applied
  without a frozen prefix it drags a live frame's start up over content the program already
  rewrote.
* Must not break: `dragging_the_window_never_stacks_the_live_frame`,
  `post_resize_rich_redraw_replaces_the_reflowed_frame_instead_of_stacking_it`,
  `resize_preserves_streamed_output_of_running_block`,
  `streaming_output_follows_a_widened_grid_without_stale_clipping`,
  `widening_unwraps_pre_resize_wrapped_history_like_a_real_terminal`,
  `resize_between_log_phases_still_freezes_full_pre_tui_output`,
  `resize_breaks_incremental_lineage_until_the_next_frame_rebuilds`,
  `resize_without_active_block_stays_loss_free_for_the_next_lifecycle`.
* `prepare`-time contracts: the phase labels, the 5 s warm-up policy, the alt-screen force-leave,
  and the `max_live_lines` retention budget all stay as they are.
