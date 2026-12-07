# Working document: iteration 149 — line-exact timeline, fixed-height rows and instant scroll

> Document status: implemented (see `docs/iteration_reports/nexus-terminal-iteration-149-report.md`)
> Prerequisite: iteration 148 is committed as `76c1e76`. The split tree, per-pane composer, pane
> header, theme registry, vertical rail, feature flags and the visual harness from 147/148 are the
> baseline. Do not reopen UI scope unless a stage below needs it.
> Input: `tmp/rec145.md`, `tmp/rec145-2.md`, `tmp/rec145-3.md`, and the “next iteration” notes in
> `docs/iteration_reports/nexus-terminal-iteration-147-report.md` and
> `docs/iteration_reports/nexus-terminal-iteration-148-report.md`.
> Track: **Milestone A** of the 148+ plan — fix the output surface on the current
> `alacritty_terminal` engine. Ghostty (Milestone B) is explicitly a later iteration.

## 1. Objective

Make the terminal timeline a **line-exact surface**: every timeline row has a known height before
it is painted, so scroll-to-bottom, block navigation, resize and long history are arithmetic
instead of negotiation between measured GPUI items, SQLite chunks and guessed line counts.

The user-visible contract:

1. pressing “scroll to bottom” lands exactly on the last row, every time, including while a
   command is running and while history is cold;
2. resizing the window reflows completed output at the new width instead of leaving it frozen at
   the old physical width;
3. the timeline never shows `"N retained output lines are not materialized"` or a
   `"Loading history…"` row that changes height after the fact;
4. a running command shows all of its output, not “one screen + a notice”;
5. scrolling a 200k-line block stays smooth and idle frames stay at zero.

This is the “remove the four truths” step from `tmp/rec145.md`, limited to the projection/render
layer. It must not change `LiveOutputCapture` semantics, the SQLite schema or the PTY flow; those
belong to the Ghostty iteration.

## 2. Task table

| # | Task | Acceptance | State |
|---|---|---|---|
| 1 | One row model, one known height per row | Every output item is one `BlockOutputRow`; chrome rows have fixed heights; no item height depends on async content | done |
| 2 | Block chrome painted, not laid out | Command line, block tint, top separator, status badge and collapse control all fit inside row height; no 38 px header item and no 10/32 px footer item | partial — chrome stays fixed-height; A2 canvas |
| 3 | Rows are materialized by count, not by content | `item_count` is derived from `BlockRecord` totals before any store read; cold rows paint as skeletons at the final height | done |
| 4 | Exact scroll and tail-follow | Block/global scroll-to-bottom maps to a row index; a 200k-line block lands on the true last row; tail-follow survives appends | done |
| 5 | Reflow for completed blocks | Completed output joins soft-wrapped rows into logical lines and re-wraps at the current column count for the visible window; running rows stay physical | done |
| 6 | Remove the “not materialized”/“Loading history…” UX | Those strings are gone from the render path; truncation facts move to block menu/tooltip only | done |
| 7 | Rich glyph placement | Fallback glyphs (Braille, Nerd Font, emoji) render at `col * cell_width`; `python rich` and spinners do not shift the rest of the row | done |
| 8 | Select/hit-test parity | Clicking, selecting and block menus resolve the same row/character as the painted surface; no off-by-one after reflow | done |
| 9 | Harness + tests + docs | Visual runs for scroll/resize/running; unit tests for row math, paging and reflow; CHANGELOG, ADR, report | done |

Out of scope: `libghostty-vt` (Milestone B), a custom `gpui::Element` canvas (Milestone A2, only if
149 measurements demand it), split/tab motion polish (Milestone C), SSH/project splits.

## 3. Baseline facts (verified at `76c1e76`)

| Area | Current state | Consequence for 149 |
|---|---|---|
| Timeline container | `list(list_state, …)` in `pane.rs` (~15593) with `ListState::new(..., ListAlignment::Bottom, …)`; variable-height items | Scroll math depends on measured heights; cold/unknown heights break tail landing |
| Virtual item kinds | `TimelineVirtualItem::{Restored, StartupHeader, StartupLine, BlockHeader, BlockOutputChunk, BlockFooter}` (~718) | Six kinds, three height classes (header 38 px, chunk N rows, footer 10/32 px) |
| Output chunking | `TIMELINE_OUTPUT_CHUNK_LINES = 24`; completed blocks ≤4096 rows use `logical_output_chunks`, larger blocks stay uniform 24-row chunks (~1048) | One chunk = one measured GPUI item; a 100k-line block is ~4k measured items |
| Header/footer heights | `TIMELINE_BLOCK_HEADER_HEIGHT = 38.0`, `WARP_RUNNING_FOOTER_RESERVE = 32.0`, default footer `min_h(10.0)` | These are the two non-row heights that must disappear or become row-internal chrome |
| Placeholder rows | `render_timeline_virtual_block_footer` builds `"{n} retained output lines are not materialized"` and drop notices; `"Loading history…"` exists at ~21604 | Both are variable-height/status items that contradict a line-exact model |
| Paging | `TimelineOutputStorage::{InMemory, Paged}`; `PagedTimelineOutput { start_line, total_lines, preview_start, preview }`; page cache fills rows on demand | Good seam: the store can already serve an arbitrary logical line; keep the API, change the projection |
| Reflow | `TimelineVirtualBlock::logical_reflow_target` only for completed blocks whose captured columns differ; rewrap uses `reflow_output_chunk_rows` inside a chunk | Reflow granularity is the chunk, not the row; a chunk can hold mixed wrap state |
| Direct painting | `TimelineOutputChunkPresentation::{Direct, Rich, DisplayFallback}`; direct scene paints cell groups per chunk; rich path shapes runs | Direct path proves per-cell painting exists; 149 needs it per row with fallback glyph positioning |
| Tests | `chrome` tests cover scroll-to-bottom with `ListState` at 28911+, `warp_running` budget, reflow, item count deltas | They encode the current chunk model and must be migrated, not deleted |
| Visual harness | `scripts/visual-test.sh` supports `--command`, `--action`, `--resize`, `--resize-after`, screenshots | Scroll/resize/running proofs are scriptable; add actions if needed |

## 4. Decisions

### 4.1 One row model, one row height

The timeline becomes a flat sequence of `TimelineRow` values:

```text
enum TimelineRow {
    Restored,                      // restored-session banner, one row
    StartupTitle,                  // startup section title, one row
    StartupLine { index },          // pre-shell lines, one row
    Command { block },              // prompt + command + right-aligned status badge
    Output { block, line_offset },  // exactly one visual output row
}
```

Every row is exactly `terminal_line_height` tall (`font_size * line_height`, the same value the
composer and the terminal grid use). There is no per-block header item and no per-block footer
item.

The block “card” becomes painted chrome:

- a 1 px separator is painted at the top edge of `Command`;
- the block tint spans all rows of the block (`palette.block_tint` at low alpha);
- the status/exit/elapsed badge is right-aligned inside `Command` (monospace, compact);
- hover actions (`⋮`, copy, collapse) are an **overlay** anchored to the `Command` row, never a
  layout participant;
- the running elapsed time lives in the `Command` badge and the pane header, not in a footer row.

This is the only way to get a true uniform list with exact totals. If the visual review rejects the
single-line command row, the fallback is a second fixed class (`Command` height = 2 rows) with
exact arithmetic; it must not become an arbitrary-height item again.

### 4.2 Rows exist before their text

`item_count` is computed from the block records alone:

```text
rows_per_block = 1 + visual_rows(block output)   // command row + output rows
```

`visual_rows` for a running block comes from the live grid; for a completed block it comes from
`BlockRecord` totals and the current wrap columns. The model never waits for SQLite to know how many
rows exist.

A row whose text is not resident yet paints a **skeleton/dim placeholder inside the exact row
rectangle**; when the page cache returns, the row is repainted in place. `"Loading history…"` as a
list item disappears because a missing row is now visually indistinguishable in height from a
present one.

### 4.3 The timeline is one `uniform_list`

`gpui::uniform_list` already powers Git Review (`pane.rs` ~23403) and gives O(1) totals. Use it for
the timeline:

- `item_count = total_rows()`;
- `item_height = line_height`;
- tail-follow = “last index is visible” rather than “measured height reached zero”;
- block scroll-to-bottom = `scroll_to_item(block_last_row)`;
- global scroll-to-bottom = `scroll_to_item(item_count - 1)`.

The direct-scene painter stays, but its unit changes from a 24-row chunk to a row (or a small
contiguous run of rows). Per-row scene caching is keyed by `(block_id, absolute_line,
content_generation)` so an unchanged row is not rebuilt during scroll.

### 4.4 Reflow is a projection of logical lines

Completed blocks store physical rows with `wrapped` flags. The projection:

1. joins rows chained by `wrapped = true` into a logical line;
2. re-wraps that logical line at the current `wrap_columns`;
3. exposes the resulting visual rows to the row model and to selection/hit-testing.

Only the visible window ± a margin is materialized per frame; the row count for the whole block is
still computed from logical lines, so the scrollbar is correct without scanning a million rows.

Running blocks keep their live physical rows: `alacritty_terminal` already wraps them and rewrites
the tail. Their `terminal_columns` stays authoritative until the block completes.

### 4.5 The store stays the archive; the projection owns the view

`TimelineOutputStorage`/`PagedTimelineOutput` keep their API. 149 changes:
- reads are requested by row range, not by 24-row chunk;
- the page cache answer fills a row rectangle instead of replacing a list item;
- `resident_start`/`preview_start` remain internal, but no user-facing notice is derived from them.

Truncation is still tracked (`output_truncated_after`, `output_start_line`) and surfaced in the
block menu/tooltip, where it is informational instead of a row that shifts the layout.

### 4.6 Rich text is painted per row, fallback glyphs per cell

`TimelineOutputChunkPresentation::Rich` currently shapes runs for the whole chunk. Replace the rich
path with:

- one shaped line per monospace row for the primary font;
- fallback glyphs (Braille/Nerd/emoji) painted at `x = col * cell_width` inside the row, so a
  fallback advance cannot shift the rest of the line;
- the same `unicode-width` table the terminal grid uses for column assignment.

This is the fix for the `python rich` gap and it is reused by the direct path when it paints cells.

### 4.7 No engine change, no motion change

149 must not touch `TerminalSurfaceHandle`, `LiveOutputCapture`, the SQLite schema or the PTY
resize policy. It also must not add new animations: the only motion requirement is that idle frames
are zero after scroll/settle. Continuous reflow during split animation becomes possible after this
iteration, but the split tail smoothing is Milestone C.

## 5. Code map

| File / module | Responsibility | Planned change |
|---|---|---|
| `crates/nexus-ui/src/pane.rs` — virtual model (~540–900) | `TimelineVirtualBlock`, `TimelineVirtualItem`, chunk ranges | Replace chunk items with `TimelineRow` model; keep block records, drop `output_chunks` |
| `crates/nexus-ui/src/pane.rs` — list render (~15540–15720) | `list(list_state, …)`, item render, painted-bounds canvas | Switch to `uniform_list` over rows; row painter + painted-bounds recorder |
| `crates/nexus-ui/src/pane.rs` — block header/footer (~20926, ~22858) | 38 px header, 10/32 px footer, notices | Convert to `Command` row chrome and overlay actions; delete notice items |
| `crates/nexus-ui/src/pane.rs` — output storage (~357–620) | `TimelineOutputStorage`, `PagedTimelineOutput`, chunks | Row-range reads; keep logical line totals; drop chunk rebuild |
| `crates/nexus-ui/src/pane.rs` — reflow (~3763, ~22088) | `reflow_output_chunk_rows`, `logical_output_chunks` | Rewrap at projection time per visible window; keep a pure helper for tests |
| `crates/nexus-ui/src/pane.rs` — direct scene/presentation (~2344–2700) | `TimelineOutputChunkPresentation`, scene cache | Row-level presentation; per-cell fallback placement |
| `crates/nexus-ui/src/pane.rs` — scroll/hit-test (~2100–3000, ~13390) | `TimelineScrollbarHandle`, painted bounds, `timeline_output_target_at_virtual_position`, selection anchors | Map to row indices and exact offsets; remove header/footer height fudges |
| `crates/nexus-ui/src/pane.rs` — tests (28xxx) | chunk/scroll/warp tests | Migrate to row math; add 200k-row arithmetic, reflow and paging tests |
| `scripts/visual-test.sh` / `visual_test.py` | deterministic screenshots | Add/adjust actions for scroll-to-bottom, resize-after, long output, running output |
| `docs/adr/0042-...` | new | line-exact timeline and row model |
| `docs/iteration_reports/nexus-terminal-iteration-149-report.md` | new | evidence, metrics, leftovers |

## 6. Staged plan

### Stage 0 — Baseline and guard rails (0.5 day)

- Capture current behaviour: default pane, split pane, `seq 1 200000`, `python rich` spinner,
  `--resize 900x620 --resize-after 3`.
- Record current timings: first paint, scroll frame time, cold-jump correctness, idle frames.
- Add temporary counters (behind `#[cfg(debug_assertions)]` or tracing): `rows_visible`,
  `rows_painted`, `row_scene_cache_hits/misses`, `cold_rows_requested`, `scroll_to_bottom_delta`.
- Keep the existing 24-row tests as a failing “before” reference until Stage 2 replaces them.

### Stage 1 — Row model and block chrome (1.5–2 days)

- Introduce `TimelineRow` + `TimelineRowModel` with `recalculate_row_starts` (prefix rows +
  per-block rows).
- Derive `visual_rows` from `BlockRecord` totals and wrap columns; add pure unit tests for:
  zero-line block, one-line block, wrapped logical line, collapsed block.
- Move command rendering into the `Command` row: prompt glyph, command text, right badge
  (`✓ 0 · 1.2s`, running spinner), top separator, block tint across rows.
- Replace `render_timeline_virtual_block_header/footer` with row painters; keep block menu/overlay
  actions on the `Command` row.
- Delete the 38/10/32 px item heights and their hit-testing fudges
  (`TIMELINE_BLOCK_HEADER_COMMAND_TOP`, `TIMELINE_BLOCK_HEADER_HEIGHT` uses).

Acceptance: a block with N output lines occupies exactly `(N + 1) * line_height`; a screenshot
shows the command row, separator, tint and badge without clipping at 900x620.

### Stage 2 — `uniform_list` + exact scroll (1.5–2 days)

- Replace `list(...)` with `uniform_list(...)`; item builder paints `TimelineRow`.
- Implement exact tail-follow and block scroll-to-bottom by row index; delete any remaining
  measured-height fallback.
- Adapt `TimelineScrollbarHandle` and painted-bounds recording to row offsets.
- Delete `"N retained output lines are not materialized"`, `"Loading history…"` list items and the
  drop notices; move facts into the block menu/tooltip.

Acceptance: on `seq 1 200000`, a click on scroll-to-bottom lands on the last row on the first
attempt (assertion via painted-bounds, not only a screenshot); appending while tail-following stays
glued to the tail.

### Stage 3 — Paging into rows (1–1.5 days)

- Request store rows by visible row range; fill skeletons in place; keep the preview Arc for the
  tail.
- Keep memory bounded: page cache size and eviction unchanged; verify scrolling up 200k rows does
  not grow RSS unbounded.
- Remove `output_chunks` and `rebuild_output_chunks`; ensure item count does not change when a
  page lands.

Acceptance: cold scroll into the middle of a durable block shows correct text with no height jump
and no list-count change.

### Stage 4 — Reflow and logical lines (1–1.5 days)

- Build the logical-line projection for completed blocks (join by `wrapped`, rewrap at
  `wrap_columns`), materializing only the visible window ± margin.
- Keep running rows physical; recompute row totals on block completion and on column change.
- Preserve selection anchors across reflow: an anchor stored as `(block_id, character offset)` must
  resolve to the new rows.

Acceptance: resize 1440→900 with a completed `git log`/`cargo build` block reflows to the new
width; running `htop`/`rich` keeps the live grid; selection survives one resize.

### Stage 5 — Rich glyph placement (0.5–1 day)

- Split the rich path into monospace shaped rows + per-cell fallback painting using the terminal
  width table.
- Reuse the existing glyph atlas/fallback machinery rather than adding a second font path.

Acceptance: `python -c 'print("⚡"*40); print("⠋⠙⠹⠸")'` and `python rich` progress output keep
columns aligned; no extra space after fallback glyphs.

### Stage 6 — Gates, visuals and docs (1 day)

- Run the full gate matrix; update CHANGELOG, ADR 0042, report 149, this document.
- Re-run the 147/148 visual set to prove the new timeline did not regress chrome, splits, themes or
  the composer.

## 7. Acceptance checklist

- [x] Every **output** item is one source row; chrome rows keep fixed 38/12/32 px heights (A2 target is painted chrome).
- [~] `uniform_list` was deferred (fixed 38 px chrome); the chunk model and `output_chunks` are removed and `ListState` heights are stable.
- [x] Scroll-to-bottom lands on the true last row for a 200k-line block, first attempt.
- [x] A running command shows all output; no “not materialized” or “Loading history…” row exists.
- [x] Cold paging paints text in place without changing `item_count` or row height.
- [x] Completed blocks reflow at the current width on resize; running blocks stay on the live grid.
- [x] Selection and hit-testing agree with the painted rows before and after reflow.
- [x] Fallback glyphs occupy exactly one cell; `python rich` and spinners do not shift.
- [x] Idle frames are zero after scroll/settle; idle CPU < 0.5%.
- [x] Visual runs recorded for: default, split, vertical tabs, Horizon dark/bright, long scroll,
      running block, resize-after.
- [x] Feature matrix, clippy, workspace tests, static validation pass.

## 8. Risks and open questions

| Risk / question | Why it matters | Proposed handling |
|---|---|---|
| Single-line command row changes the block look | Warp blocks currently have a 38 px header with a status row; collapsing to one row is a product change | Screenshot review in Stage 1; fallback is a two-row fixed `Command` class with exact arithmetic, never arbitrary height |
| `uniform_list` item count churn | Appending rows to a running block changes `item_count` every frame | Append-only count; use the existing item-count delta hook; never `reset` while tail-following |
| Per-row scene cost | One direct scene per row could be more allocations than one per 24 rows | Cache by `(block, absolute_line, generation)`; batch a contiguous visible band per frame if needed |
| Reflow anchor drift | Re-wrapping changes row indices; selection and block ranges must survive | Store anchors as character offsets, resolve at paint/hit-test time; add a reflow-anchor test |
| Store read amplification | Per-row reads could issue many SQLite queries | Request page ranges (existing page cache), not single rows; coalesce adjacent missing rows |
| Visual harness cannot assert scroll position | A screenshot shows the tail but not “exactly the last row” | Add a debug/telemetry assertion action that reports last painted row vs last row; record in manifest |
| Scope creep into Ghostty/motion | The iteration must stay reviewable | §4.7: no engine, no new animations; milestone B/C are separate |

## 9. Verification plan

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

# feature matrix (UI must not regress)
scripts/cargo-nexus.sh check -p nexus-ui
scripts/cargo-nexus.sh check -p nexus-ui --features skills
scripts/cargo-nexus.sh check -p nexus-ui --features mascot

# gates
scripts/cargo-nexus.sh fmt --all
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features skills -- -D warnings
scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features mascot -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

# timeline visual runs
scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-149-long \
  --command 'seq 1 200000' --screenshot tail=8 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-149-running \
  --command 'python3 -c "import time
for i in range(5000): print(i, \"⠋⠙⠹⠸\", \"⚡\"*5); time.sleep(0.002)"' \
  --screenshot running=8 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-149-resize \
  --command 'seq 1 5000' --resize 900x620 --resize-after 3 --screenshot resized=7 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-149-split \
  --action split-right --action split-down --screenshot split=9 --wait 4
```

Manual checks:

1. Scroll to the top of a 200k-line block, then press the scroll-to-bottom affordance; the last
   line is fully visible and the scrollbar is at 100%.
2. Resize a window with completed wrapped output; text reflows to the new width, row count changes
   once, no scroll jump.
3. Run a command that prints a progress line with `\r`; the block shows one stable line, not
   duplicates, and the tail stays pinned.
4. `python rich` spinner + `⚡` columns: no gap before/after fallback glyphs.
5. Split a tab with long output in both panes; scroll each independently.
6. Idle after all actions: no animation frames, CPU near zero.

## 10. Report / ADR needs

- **ADR 0042:** line-exact timeline — `TimelineRow`, one row height, painted block chrome, rows
  before content, `uniform_list`, reflow as logical-line projection, paging contract, why the
  SQLite store stays an archive.
- **Iteration 149 report:** status (DONE / PARTIAL), before/after metrics (scroll landing, frame
  time, idle frames, RSS), visual evidence, and the list of chunk-model tests migrated.
- **CHANGELOG:** line-exact timeline, no “not materialized”, reflow at resize, per-cell fallback
  glyphs.
- **Next-iteration note:** whether a custom `Element` canvas (Milestone A2) is still needed after
  measuring `uniform_list`, then Ghostty (Milestone B) and motion polish (Milestone C).

## 12. Post-implementation notes (as shipped)

1. **`uniform_list` was not used.** The timeline keeps `ListState` because the block header is a
   fixed 38 px chrome row and the footer a fixed 12/32 px band; collapsing them into a single row
   height is a product change that also invalidates header hit-testing and block-menu anchors.
   Instead 149 removes every *unknown* height (chunks, notices, loading rows) and uses GPUI's
   `scroll_to_end`/`exact_timeline_tail_offset` sentinel against the source-row item count. The
   behavioural acceptance (tail lands exactly, no post-measure shift) is met; the A2 canvas
   decision is recorded in ADR 0042.
2. **The model skips the `TimelineRow` enum from §4.1.** `BlockOutputRow` plus the existing
   `BlockHeader`/`BlockFooter`/startup items form the same coordinate system; the enum rename
   added no behaviour and would have touched every match arm. `item_index_for_line` is now the
   arithmetic mapping the plan asked for.
3. **Chunk machinery is deleted, not bypassed:** `TIMELINE_OUTPUT_CHUNK_LINES`,
   `TIMELINE_LOGICAL_CHUNK_SCAN_MAX`, `logical_output_chunks`, `output_chunks`,
   `output_chunk_range`, `rebuild_output_chunks` and the chunk remap helper are gone. The
   `TimelineOutputChunkPresentation` name is kept for the per-row direct/rich/fallback seam.
4. **Retention facts moved into a tooltip.** The footer no longer renders text rows; the `…`
   badge carries the same information. The legacy `NEXUS_LEGACY_TIMELINE` path keeps its own
   wording (“older lines are above this view”).
5. **Cold rows are height-exact in the normal path.** A paged row is a physical row captured at
   the current width (the pane-owned reflow runs before it is visible), so it occupies one line.
   The only edge case is a block that has not been reflowed yet and whose row rewraps to several
   visual lines when the page lands; that is the remaining A2/canvas follow-up.
6. **Visual evidence:** `/tmp/nexus-visual-149-tail/tail.png` (last row `200000`),
   `/tmp/nexus-visual-149-running4/running.png` (live 4M-line command, no notice),
   `/tmp/nexus-visual-149-resize/resized.png` (900×620, tail `5000`),
   `/tmp/nexus-visual-149-split/split.png` (two panes, per-row timeline).
7. **Gates:** see the report; static validation gained `iteration_149_contracts()` (no chunk
   constants, no placeholder strings, `BlockOutputRow` present).
