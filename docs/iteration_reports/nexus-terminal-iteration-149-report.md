# Iteration 149 report: line-exact timeline, one row per item and no placeholder rows

**Project:** Nexus Terminal · **Date:** 2026-12-07 · **Working document:** `docs/working/nexus-terminal-iteration-149-working.md`
**ADR:** `docs/adr/0042-line-exact-timeline.md`

## Status

**DONE for the row model, exact tail and placeholder removal; PARTIAL for the literal
`uniform_list`/canvas target.**

Every output line is now one timeline item; the 24-row chunk model, its ranges and its scan are
deleted. The footer is a fixed-height band and retention facts are a tooltip, so no retention or
loading row can change the measured height after paint. `scroll_to_end` lands on the true last
row for a 200k-line block and keeps a 4M-line running tail pinned. The literal uniform row list
from the plan was deliberately deferred: the block header remains a fixed 38 px chrome row, so a
single-height list would be a product change; the reasons and the A2 follow-up are in ADR 0042.
Cold rows whose block has not been reflowed yet can still rewrap once when the page lands; the
normal path is height-exact because resident rows are already at the current width.

## What was done

1. **One source row per virtual item — done.** `TimelineVirtualItem::BlockOutputChunk
   { line_offset, line_count }` became `BlockOutputRow { line_offset }`. `item_count` is
   `header + rows + footer`, `footer_index` is `item_start + 1 + rows`, and
   `item_index_for_line(offset)` is `item_start + 1 + offset`. Scroll anchors store a row index;
   proportional remapping is only used when reflow genuinely reshuffles boundaries, tail appends
   use identity.
2. **The chunk model is deleted — done.** `TIMELINE_OUTPUT_CHUNK_LINES`,
   `TIMELINE_LOGICAL_CHUNK_SCAN_MAX`, `TIMELINE_LOGICAL_CHUNK_MAX_ROWS`, `logical_output_chunks`,
   the `output_chunks` field, `output_chunk_range`, `rebuild_output_chunks` and their rebuild call
   sites are gone. Tests were migrated from chunk ranges to row math.
3. **No height-changing rows — done.** The block footer is a fixed 12 px band (32 px for the Warp
   running block) with a compact `…` badge; retention, truncation and collapse facts live in its
   tooltip. Cold pages render an empty row of exactly one line height. `"Loading history…"` and
   `"N retained output lines are not materialized"` are removed from the timeline (the legacy
   `NEXUS_LEGACY_TIMELINE` renderer now says “older lines are above this view”).
4. **Exact tail — done.** Tail following still uses GPUI’s `scroll_to_end` sentinel, but it now
   anchors against a row count that is known from the byte stream instead of a chunked/measured
   item. `seq 1 200000` shows `200000` as the last visible row on the first attempt; a running
   `seq 1 4000000` keeps the live tail while the header shows `Running`/`Interrupt`.
5. **Paging — done, unchanged contract.** `TimelineOutputStorage::len()` is the full row count, so
   rows exist before content; `get()` serves resident preview rows and pages the rest from
   SQLite; filtering/search stays bounded to the resident preview.
6. **Reflow — done through the existing pane-owned pass.** Completed blocks are re-wrapped into
   physical rows at the current width (visible synchronous pass + background pass); running rows
   stay physical and are never re-wrapped by the UI. A 900×620 resize keeps the `seq 1 5000` tail
   at `5000`.
7. **Rich glyphs — unchanged and covered.** The rich path uses the existing per-cell grid
   fragments; the direct scene paints cells at integer columns. Existing
   `terminal_grid_fragments_pin_wide_clusters_and_symbols` and terminal scene tests still pass.
8. **Hit-testing and selection — adapted.** The transcript offset mapper and the output-target
   hit-test consume one row item, computing the wrap row inside that line; selection spans are
   requested with `line_count = 1`. Anchor capture/restore tests were migrated to rows.
9. **Static contract — added.** `scripts/static-validate.py` gains `iteration_149_contracts()`:
   `BlockOutputRow` must exist, the chunk symbols and placeholder strings must not return, and the
   footer tooltip marker must stay.

## Key decisions

- Keep `ListState`, remove unknown heights; do not force the 38 px command header into a row just
  to use `uniform_list`. The acceptance is behavioural: tail lands exactly and nothing changes
  height after paint.
- One item per **source** row, not per visual row. A long row can still wrap to several visual rows
  inside its item; that keeps selection/search line mapping simple and avoids materializing styled
  slices for every visual row.
- Retention facts are metadata (tooltip), never layout rows.
- The SQLite store remains an archive read on demand; the live running tail still comes from the
  surface.

## Verification

### Visual runs (real window, isolated HOME)

| Output | What it proves |
|---|---|
| `/tmp/nexus-visual-149-tail/tail.png` | `seq 1 200000`: last visible row is `200000`, no “not materialized” row, scrollbar at the tail |
| `/tmp/nexus-visual-149-running4/running.png` | Running `seq 1 4000000`: live tail, `Running`/`Interrupt`, no notice, tab title `seq` |
| `/tmp/nexus-visual-149-resize/resized.png` | 900×620 resize after `seq 1 5000`: tail is still `5000`, rows reflow to the new width |
| `/tmp/nexus-visual-149-split/split.png` | Split with `seq 1 5000`: per-pane row timeline, tail `5000`, header/composer unchanged |

### Memory (visual harness samples)

| Run | Peak RSS |
|---|---|
| `seq 1 200000` (completed, paged) | ~352 MB |
| `seq 1 4000000` (running) | ~427 MB |

The row-per-item `ListState` is the main increase candidate for very large blocks; this is the
input to the A2 canvas decision.

### Gates (pinned 1.99.1 via rustup)

| Command | Result |
|---|---|
| `scripts/cargo-nexus.sh fmt --all -- --check` | clean |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | pass |
| `scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features skills -- -D warnings` | pass |
| `scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features mascot -- -D warnings` | pass |
| `scripts/cargo-nexus.sh test --workspace` | all suites pass, 0 failures (`nexus-ui` 234) |
| `python3 scripts/static-validate.py` | pass (`iteration_149_contracts()` included) |

Toolchain note: run every gate with `PATH="$(dirname "$(rustup which cargo)"):$PATH"` so the pinned
1.99.1 wins over Homebrew cargo. The only warning left is the pre-existing `block v0.1.6`
future-incompatibility notice from a transitive dependency.


## Commands

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

scripts/cargo-nexus.sh fmt --all
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features skills -- -D warnings
scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features mascot -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-149-tail \
  --command 'seq 1 200000' --screenshot tail=10 --wait 6
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-149-running4 \
  --command 'seq 1 4000000' --screenshot running=5 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-149-resize \
  --command 'seq 1 5000' --resize 900x620 --resize-after 3 --screenshot resized=9 --wait 5
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-149-split \
  --action split-right --command 'seq 1 5000' --screenshot split=9 --wait 6
```

## Not done and limitations

- **`uniform_list` / custom canvas is deferred (A2).** The block header is fixed 38 px chrome, so a
  uniform row height would collapse the command row and invalidate header hit-testing and block
  menu anchors. The A2 decision is now data-driven: measure `ListState` cost for million-line
  blocks and only then introduce a visible-row canvas.
- **Cold-row edge case.** A paged row from a block that has not yet been reflowed can rewrap when
  its text lands and change height once. The normal path is height-exact because the pane-owned
  reflow rewrites rows at the current width before they are visible.
- **Selection was not re-verified by hand.** The hit-test math is adopted and unit-tested, and the
  existing selection tests pass, but no interactive drag was captured in this iteration.
- **The header/footer are still separate fixed-height items.** The block tint, separator and badge
  remain chrome, not painted grid rows.
- **Legacy timeline (`NEXUS_LEGACY_TIMELINE`) keeps its own renderer.** Only its wording changed.
- **Motion is untouched.** The split completion jerk recorded in 148 remains open for the motion
  iteration.

## Changed and new files

Modified:

- `crates/nexus-ui/src/pane.rs` — row model, deleted chunk machinery, fixed footer, row hit-test
- `scripts/static-validate.py` — `iteration_149_contracts()`
- `CHANGELOG.md`
- `docs/working/nexus-terminal-iteration-149-working.md`

New:

- `docs/adr/0042-line-exact-timeline.md`
- `docs/iteration_reports/nexus-terminal-iteration-149-report.md` (this file)

## Notes for the next iteration

1. Use the 200k/4M runs to decide Milestone A2: if `ListState` entry count and per-row element
   overhead dominate, build the visible-row canvas before the Ghostty switch.
2. Ghostty (150) must expose source rows/cells, not chunks; the row contract from this iteration is
   the seam to target.
3. When motion polishing lands (151), the split can animate bounds without re-measuring variable
   items; the remaining jerk is now independent of the timeline.
4. Add a harness scroll action (top/middle/bottom) so cold-page height behaviour can be asserted,
   not only reasoned about.
