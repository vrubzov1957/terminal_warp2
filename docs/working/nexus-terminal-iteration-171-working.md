# Working document: iteration 171 — line-mode text rows on the scroll grid

> Document status: complete
> Started: 2026-12-12 · Last updated: 2026-12-12
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

Iteration 170 was reported as unfinished. The user supplied two recordings (`tmp/nex_lines_ah1.mov`
and `tmp/rex_lines_ah1.mov`) and a review: in line mode the timeline still clips a row at the top or
bottom; Rex never does. The review asked us to prove the four conditions (integer row, whole-row item
heights, whole-row viewport, quantized scroll) and to make the block geometry structurally row-based,
without touching the TUI trackpad path.

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Reproduce the remaining clip and find the sub-row source | A concrete line-mode viewport/offset and every painted item are row multiples, yet a text row is still cut | done | At 14.5 px pitch every painted height is `0/14.5/43.5` and the viewport is `464 = 32 × 14.5`; the command text alone starts at `1.5` rows because the header centers a `visual_rows + 1` band (`tmp/visual-171-A/application.log`, `tmp/visual-171-before-command-cut.png`) |
| 2 | Make every text row start at a whole-row offset | Status, command, output and startup title line boxes all start at `K × row` from the item top | done | `block_header_command_top` / `block_header_command_height`; command band is exactly `visual_rows × row`, text is not centered; startup title is one row |
| 3 | Keep the block's visual separation without off-grid padding | Header total height unchanged; breathing room is a whole row after the command | done | `TIMELINE_BLOCK_COMMAND_GAP_ROWS = 1`; `block_header_height(v,row) = (v+2) × row`; `iteration_171_block_text_rows_start_on_the_row_grid` |
| 4 | Verify line mode through every scroll writer at a fractional pitch | Wheel, small trackpad deltas, scrollbar drag and resize all leave `region % row == 0`, `offset == 0` and whole text rows | done | `tmp/visual-171-B` (7 px wheel), `tmp/visual-171-C` (thumb drag), `tmp/visual-171-D` (resize 900×703), all at row 14.5 |
| 5 | Smooth mode untouched | The new geometry only changes item content; scroll mode gating is unchanged | done | no change to `maybe_snap_timeline_rows`, the scrollbar handle or the smooth path |
| 6 | Docs and gates | ADR, CHANGELOG, working doc, report, static contracts, `check.sh` | done | ADR-0087, report `check_report.py` OK, `tmp/check-171b.log` |

## 2. Initial repository state

- `main` at `b265513` (iteration 170), local tree clean.
- The user's recordings are `tmp/nex_lines_ah1.mov` (15.2 s) and `tmp/rex_lines_ah1.mov` (6.3 s).
  Frames were extracted into `tmp/al1/` for measurement (29 px text pitch = 14.5 pt at 2x).
- Windows builder `$NEXUS_WIN_USER@$NEXUS_WIN_HOST` (`D:\dev\terminal_warp2`) remains available.

## 3. Code map

| File / module | Responsibility | What changed | What to verify |
|---|---|---|---|
| `crates/nexus-ui/src/pane.rs` (`render_timeline_virtual_block_header`) | Block header text | Command band exactly `visual_rows × row`, not centered; `mb(gap)` is one whole row | `block_header_command_height`; text row offset |
| `crates/nexus-ui/src/pane.rs` (`timeline_text_offset_at_position`) | Command hit-testing | Uses `block_header_command_top` (one status row) | selection anchors land on the first command row |
| `crates/nexus-ui/src/pane.rs` (`render_timeline_virtual_item`) | Startup title | One-row card between one-row gaps; no centered title in a two-row band | `iteration_170_startup_card_items_are_whole_rows_at_every_pitch` |
| `crates/nexus-ui/src/pane.rs` (`TIMELINE_BLOCK_COMMAND_GAP_ROWS`) | Header gap | `0 → 1`, documented as the only breathing room | header total unchanged |
| `crates/nexus-ui/src/pane.rs` (`capture_visible_range`) | Harness diagnostics | `timeline-viewport` debug line under `NEXUS_TIMELINE_DEBUG_BOUNDS` | viewport span can be asserted |
| `scripts/visual_test.py` | Harness | `--seed-config` seeds `config.toml` (needed to run at font 12 / line 1.2 instead of the default 10 / 1.2) | `pane-row`/items at row 14.5 |
| `scripts/static-validate.py` | Contracts | Iteration-171 markers and forbidden half-row strings | `python3 scripts/static-validate.py` |

## 4. Investigation

| # | Question | Method | Result |
|---|---|---|---|
| H1 | Are item heights or viewport still off the grid? | Run `seq`/multi-command timelines at row 12 and row 14.5 with `NEXUS_TIMELINE_DEBUG_BOUNDS=1` | No: heights are `14.5`, `43.5`, `0`; viewport `464 = 32 × 14.5`; first visible top offset `0` |
| H2 | Where can a half row still appear? | Walk every timeline item renderer and measure text line-box offsets | Header command band: `justify_center` over `visual_rows + 1` rows puts the command text at `1.5` rows |
| H3 | Does that explain the recording? | Compare the recording's cut lines with the geometry | Yes: the cut lines are commands (`$ cd ..`, `$ j run-package`, `$ pwd`); output/status rows were whole |
| H4 | Deterministic reproduction | `seq 1 31` at tail, viewport 32 rows, row 14.5 | total = `43.5 + 31 × 14.5 = 493`; tail top = `29`; old command text `21.75 … 36.25` leaves a 7.25 px half-command at the top; new text ends at `29` and the top row is the blank gap |
| H5 | Does the fix keep the visual rhythm? | Compare the header total and output start | total unchanged (`visual_rows + 2` rows); command moves up half a row, one blank row below it |

## 5. Work plan

- [x] Step 1 — Reproduce the half command at row 14.5 and locate the sub-row text offset.
- [x] Step 2 — Put the command band and hit-testing on the row grid; add the whole-row gap.
- [x] Step 3 — Put the startup title on the row grid.
- [x] Step 4 — Add the grid unit test and the viewport debug line.
- [x] Step 5 — Verify wheel, small trackpad deltas, scrollbar and resize at 14.5.
- [x] Step 6 — ADR, CHANGELOG, static contracts, report, gates and packages.

## 6. Decisions and risks

- **The invariant is about text rows, not only item heights.** ADR-0086 guarantees whole-row items
  and offsets; a text row that starts at `n + 0.5` can still be cut. ADR-0087 adds the second half.
- **No half-row padding anywhere in a block.** The old unit test asserting `half + half == row` was
  the wrong check; it proved the band height, not the text position. The new test checks the text
  offsets explicitly.
- **Header height is preserved.** The command gap moved from split padding to one trailing row, so
  output rows and scroll anchors do not move.
- **The startup card keeps three rows.** The title card is one row instead of a centered two-row
  card; the item height and the banner rows are unchanged.
- **Smooth mode is still the explicit pixel mode.** Nothing in the new code reads or writes the
  scroll state.

## 7. Verification evidence

| Date | Check | Result | Evidence |
|---|---|---|---|
| 2026-12-12 | `cargo test -p nexus-ui --lib --features lua-config` | pass | 315 tests, `tmp/test-171b.log` |
| 2026-12-12 | `clippy -p nexus-ui --all-targets --features lua-config -- -D warnings` | pass | `tmp/clippy-171b.log` |
| 2026-12-12 | `seq 1 31` at tail, row 14.5 | pass | `tmp/visual-171-A`: header top `50.0`, viewport `79.0`, first output `93.5`, heights `43.5/14.5`, top row is the blank gap |
| 2026-12-12 | 7 px wheel deltas, multi-block | pass | `tmp/visual-171-B`: item 74 offset 0, first `y=79.0`, all `y % 14.5 == 0`, all `h % 14.5 == 0` |
| 2026-12-12 | Scrollbar thumb drag | pass | `tmp/visual-171-C`: item 78 offset 0, first `y=79.0`, all grid-aligned |
| 2026-12-12 | Resize 900×703 | pass | `tmp/visual-171-D`: viewport `565.5 = 39 × 14.5`, content bottom-aligned, top `151.5 = 79 + 5 × 14.5` |
| 2026-12-12 | Before/after visual | pass | `tmp/visual-171-before-command-cut.png` (half `$ cd ..`) vs `tmp/visual-171-after-no-command-fragment.png` (blank gap row, then whole `1..`) |
| 2026-12-12 | `./scripts/check.sh` | pass | `tmp/check-171b.log`, `CHECK=0` |
| 2026-12-12 | macOS package at `ea0fd6d` | pass | `PKG=0`, 19 verify checks, `dist/Nexus-Terminal-macos-unsigned.zip` (41.1 MiB) |
| 2026-12-12 | Windows package at `ea0fd6d` (via SSH) | pass | `WINPKG=0`, 16 verify checks, `dist/Nexus-Terminal-windows-portable.zip` (40.3 MiB) |

## 8. Current state

- Code commit `ea0fd6d`; docs follow-up `86fd761` records the text-row note in ADR-0086 and the 170
  report. Both platform packages were built from `ea0fd6d`; the docs commit does not change code.
- `./scripts/check.sh` passed (`CHECK=0`); both trees are clean after the final pull.
