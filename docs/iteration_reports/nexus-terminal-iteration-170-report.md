# Iteration 170 report: line scrolling keeps the row grid everywhere

**Project:** Nexus Terminal · **Date:** 2026-12-12 · **Working document:**
`docs/working/nexus-terminal-iteration-170-working.md`

## Status

**SUCCESS**

With smooth scrolling disabled, the timeline now behaves like Rex at every rest position: no row
is clipped at the top or bottom. The wheel was already row-quantized; this iteration closes the
remaining writers (scrollbar thumb drag, block-footer reveal, anchor restoration after a
reflow/collapse, selection auto-scroll and a zoom/font change) and the one item type whose height
was not built from whole rows (the SSH/remote startup card). The fix is architectural: the row snap
runs in the paint pass on every concrete line-mode offset, so a scroll API we do not own cannot
bypass it. Smooth mode remains pixel-based and unchanged.

## What was done

1. **Found the remaining sub-row writers — done.** A synthetic scrollbar drag reproduced the
   user's symptom: the prepainted first item started at `y = 77.5` with a 12 px row, so 1.5 px of
   the previous row was cut at the top and the last row crossed the viewport bottom. The wheel was
   already clean (`230…268`, `y = 79.0`, bottom `547.0`), which is why the defect appeared only
   "sometimes". Evidence: `tmp/visual-170-H` (before) and `tmp/visual-170-H3` (after).
2. **One paint-time snap for every entry point — done.** `maybe_snap_timeline_rows` now checks the
   concrete viewport on every paint, not only after a scheduled pass, and writes the floored
   `offset_in_item` back. Paint runs after layout applied a pending scroll, so the wheel, the
   scrollbar, GPUI's reveal APIs and `restore_timeline_scroll_anchor` all land on the row grid
   without duplicating the logic in each writer. The tail sentinel is left alone, preserving
   `FollowMode::Tail` (ADR-0047).
3. **The thumb drag is quantized at the handle — done.** `TimelineScrollbarHandle` carries the row
   pitch only in line mode and snaps `offset_in_item` inside `set_offset`; the unit test keeps a
   3 px remainder in smooth mode and requires 0 in line mode. The explicitly scheduled repaint now
   only guarantees a frame after a programmatic scroll; it no longer delays the snap by two passes.
4. **Selection auto-scroll steps whole rows — done.** `timeline_drag_edge_step` rounded the ramp
   row count, so every tick is a row multiple; the existing test now asserts `step % 18 == 0` for
   the slow, fast and downward cases.
5. **The SSH/remote startup card is whole rows — done.** The title used `mt_3`, `pt_2`, `pb_1` and
   a 9.5 px text line; banner lines used a fixed 12 px line box and `pb_3`. That is a row multiple
   only at the default pitch, and every block below the card drifted at any other font size or
   zoom. The title is now `virtual_startup_header_height` (one row of gap + a two-row card) and
   each banner line is `virtual_startup_line_height` (wrapped rows + one closing row on the last
   line), all from the live `state.row_height`. Evidence: unit test
   `iteration_170_startup_card_items_are_whole_rows_at_every_pitch` for 12, 14.5 and 17.25 px
   pitches and 1–4 wrapped rows.
6. **Resize and fractional rows were verified — done.** After a resize to 900×703 the painted span
   is 47 × 12 px (`79.0 … 643.0`); at a 12.5 px pitch it is 37 × 12.5 (`79.0 … 541.5`). A one-frame
   measurement lag during a live resize remains (the parent padding uses the previous frame's
   container height, and the canvas requests the next frame); the settled state is clean.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/pane.rs` | modified | Paint-time row snap for every concrete line-mode offset; row pitch in `TimelineScrollbarHandle` and `set_offset` quantization; integer selection auto-scroll rows; row-span SSH startup items with `render_output_line` taking an optional row height; unit tests |
| `scripts/static-validate.py` | modified | Iteration-170 contract markers |
| `CHANGELOG.md` | modified | Iteration-170 entry above the retained history |
| `docs/adr/0086-line-mode-owns-the-row-grid-at-every-scroll-write.md` | new | The decision, the rejected variants and the invariant |
| `docs/working/nexus-terminal-iteration-170-working.md` | new | Iteration memory and evidence |
| `docs/iteration_reports/nexus-terminal-iteration-170-report.md` | new | This report |

## Key decisions

- **Quantized block grid (option A), not pixel scrolling in block mode.** The timeline already
  renders status, command, gap, output and footer bands as whole rows; the missing work was to
  cover the remaining scroll writers and the startup card, not to remove block features or the
  design's separation between blocks. Smooth scrolling remains the explicit pixel mode.
- **The row snap is one choke point in paint.** Snapping each writer separately missed the next API;
  paint sees the offset after layout and before the frame is visible, so it covers all of them.
- **The tail sentinel is not converted.** A concrete top would disable `FollowMode::Tail`; the tail
  is aligned by construction because items and the line-mode viewport are whole rows.
- **The startup card is structural, not cosmetic.** Its heights are explicit row spans at any
  font size or zoom; no clipping mask hides a partial row.
- Full reasoning: `docs/adr/0086-line-mode-owns-the-row-grid-at-every-scroll-write.md`.

### Reference implementations

- Senior review of the issue (option A vs option B, and the four checks: integer `row_h`, item
  heights divisible by `row_h`, viewport `floor(available/row_h) × row_h`, and quantized
  scrollbar/`scroll_to_bottom`). Option A was selected.
- ADR-0047 and ADR-0071: line scrolling and the single live viewport remain the contract.
- The existing iteration-154 grid check (`NEXUS_TIMELINE_DEBUG_BOUNDS=1`) is reused as evidence.

## Verification

| Check | Result | Details |
|---|---|---|
| `cargo test -p nexus-ui --lib --features lua-config` | passed | 315 tests (`tmp/test-170b.log`) |
| `cargo clippy -p nexus-ui --all-targets --features lua-config -- -D warnings` | passed | `tmp/clippy-170c.log` |
| `./scripts/check.sh` | passed | `tmp/check-170b.log`, `CHECK=0` |
| `python3 scripts/static-validate.py` | passed | iteration-170 contracts, 166 664 files, manifest `c1878e754050` |
| `visual_test.py` wheel, 4 notches | passed | `tmp/visual-170-F3`: `230…268`, first `y=79.0`, bottom `547.0`, 36 rows |
| `visual_test.py` wheel repeated 3× | passed | `tmp/visual-170-K1…K3`: all identical and aligned |
| `visual_test.py` trackpad, 10 × 7 px | passed | `tmp/visual-170-L`: 5 rows, remainder 10 px carried, `y=79.0` |
| `visual_test.py` scrollbar drag | passed | before `tmp/visual-170-H` (`y=77.5`, clipped); after `tmp/visual-170-H3` (`y=79.0`, bottom `547.0`) |
| `visual_test.py` resize to 900×703 | passed | `tmp/visual-170-I`: 47 × 12 px, `79.0 … 643.0`; top and bottom rows whole at 4× |
| `visual_test.py` fractional pitch (12.5 px) | passed | `tmp/visual-170-M`: 37 × 12.5, `79.0 … 541.5`; top and bottom rows whole |
| `./scripts/package-macos.sh` (`main` @ `998ba19`) | passed | `PKG=0`, `verify-package` 19 checks, `dist/Nexus-Terminal-macos-unsigned.zip` (41.1 MB) |
| Windows `./scripts/package-windows.sh` (via SSH, `main` @ `998ba19`) | passed | `WINPKG=0`, `verify-package` 16 checks, `dist/Nexus-Terminal-windows-portable.zip` (40.3 MiB); the bundled `nexus.exe --version` reports `nexus 0.1.159` |

**Pre-existing errors:** none; `check.sh` passed on the first run of this iteration.

**Regression tests added or extended:**

- `timeline_scrollbar_geometry_is_item_index_based` — smooth mode keeps a 3 px remainder, line mode
  snaps the same drag to 0 (both at the 25th and 26th item).
- `timeline_drag_edge_step_tracks_viewport_edges_and_ramps_with_penetration` — every ramp step is a
  whole multiple of the row.
- `iteration_170_startup_card_items_are_whole_rows_at_every_pitch` — header is three rows and every
  banner line is its wrapped rows plus the closing row at fractional pitches.

## Commands

```bash
# build the harness binary
NEXUS_LIBGHOSTTY_VT=1 ./scripts/cargo-nexus.sh build -p nexus-app \
  --features "visual-test-capture,vt-ghostty,lua-config"

# tests and gates
./scripts/cargo-nexus.sh test -p nexus-ui --lib --features lua-config
./scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features lua-config -- -D warnings
./scripts/check.sh

# scrollbar drag evidence (debug bounds use seconds for screenshots)
NEXUS_TIMELINE_DEBUG_BOUNDS=1 python3 scripts/visual_test.py \
  --binary target/debug/nexus-terminal --out tmp/visual-170-H3 \
  --command 'seq 1 300' --command-startup-ms 3500 --input-startup-ms 7000 \
  --input 'move:947,510' --input-delay-ms 500 --input 'drag:947,510,947,300' \
  --wait 11 --quit-after-ms 14000 --keep-home

# wheel evidence
NEXUS_TIMELINE_DEBUG_BOUNDS=1 python3 scripts/visual_test.py \
  --binary target/debug/nexus-terminal --out tmp/visual-170-F3 \
  --command 'seq 1 300' --command-startup-ms 3500 --input-startup-ms 7000 \
  --input 'scroll:480,300,0,3,lines' --input-delay-ms 250 \
  --input 'scroll:480,300,0,3,lines' --input-delay-ms 250 \
  --input 'scroll:480,300,0,3,lines' --input-delay-ms 250 \
  --input 'scroll:480,300,0,3,lines' --wait 10 --quit-after-ms 13000 --keep-home

# resize and fractional-pitch evidence
NEXUS_TIMELINE_DEBUG_BOUNDS=1 python3 scripts/visual_test.py \
  --binary target/debug/nexus-terminal --out tmp/visual-170-I \
  --command 'seq 1 300' --command-startup-ms 3500 --input-startup-ms 6500 \
  --input 'scroll:480,300,0,3,lines' ... --resize 900x703 --resize-after 9 \
  --wait 12 --quit-after-ms 15000 --keep-home
```

**Manual verification:**
1. Open a long block (`seq 1 300`), then drag the scrollbar thumb to several positions: no row may
   be cut at the top or bottom, and the thumb must not jump back when released.
2. Turn smooth scrolling off (it is the default), then wheel-scroll a trackpad slowly: the content
   moves only when a whole row accumulates, and stops on whole rows.
3. With smooth scrolling off, select text and drag past the top/bottom edge: the auto-scroll must
   move in whole rows and leave no partial line.
4. On a remote/SSH pane with a login banner, confirm the startup card and the blocks below it align
   with the terminal rows at a non-default font size.
5. Resize the window to an odd height and stop: the bottom row must settle whole, and toggling to
   smooth must not be required to fix the grid.

## Not done and limitations

none

## Notes for the next iteration

- Iteration 171 found a follow-up: item boundaries and scroll offsets were on the grid, but the
  command text and the startup title were centered inside taller bands and therefore sat at
  half-row offsets. See ADR-0087.

- The managed SSH profile on the available test host (`root@95.182.114.99`) produces no login
  banner, so the startup-card path could not be captured in a live SSH screenshot. Its row spans
  are pinned by `iteration_170_startup_card_items_are_whole_rows_at_every_pitch`.
- A live window resize can show a partial bottom row for the single frame before the measured
  container height reaches the padding calculation. The canvas requests the next frame, so every
  settled state is clean. Removing even that frame would require a second geometry owner, which
  ADR-0071 rejects.
- Line mode is now structural: item heights are whole rows, the viewport is whole rows and the
  offset is snapped in paint. Any future virtual item must use `timeline_row_span` /
  `timeline_chrome_height` (or a whole-row explicit height) or it will reintroduce the same drift;
  the startup card is the cautionary example.
