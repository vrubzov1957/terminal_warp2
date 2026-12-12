# Working document: iteration 170 — line scrolling stays on the row grid

> Document status: complete (implementation, gates, report and both platform packages)
> Started: 2026-12-12 · Last updated: 2026-12-12
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

The user reports that with smooth scrolling disabled (`terminal.scroll_mode = "line"`, the default)
the timeline is "not quite like Rex": it is slightly crooked and sometimes clips a row at the top or
bottom. The task is a clean, architectural line mode, not a cosmetic mask. A senior review supplied
two options and asked for the reason the grid breaks even though block chrome was already rounded to
row heights.

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Find every remaining sub-row scroll write and non-row item height | A single concrete viewport at rest is always `offset_in_item % row == 0`; every painted item height is an exact multiple of the terminal row | done | before: a synthetic scrollbar drag left the first painted item at `y = 77.5` (row 12) and the last row past the viewport (`tmp/visual-170-H`); after: `y = 79.0`, last row bottom `547.0` (`tmp/visual-170-H3`) |
| 2 | Line mode snaps the viewport on every entry point, not only the wheel | Wheel, scrollbar thumb drag, block-footer reveal, anchor restore after reflow/collapse, selection auto-scroll and a zoom/font change all leave a whole-row offset | done | paint-time snap in `maybe_snap_timeline_rows`; scrollbar `set_offset` quantization; integer `timeline_drag_edge_step`; unit tests `timeline_scrollbar_geometry_is_item_index_based`, `timeline_drag_edge_step_tracks_viewport_edges_and_ramps_with_penetration` |
| 3 | No block element may break the row grid | The SSH startup card (title + banner lines) is an exact number of rows at any font size/zoom | done | `virtual_startup_header_height` = 3 rows, `virtual_startup_line_height` = wrapped rows + one closing row; unit test `iteration_170_startup_card_items_are_whole_rows_at_every_pitch` |
| 4 | The whole-row viewport survives resize and fractional rows | After a resize to a non-row height the painted span is `count × row`; at row 12.5 the span is still a whole number of rows | done | `tmp/visual-170-I` (resize to 900×703: 47 × 12 px, first `79.0`, bottom `643.0`), `tmp/visual-170-M` (row 12.5: 37 × 12.5, first `79.0`, bottom `541.5`) |
| 5 | Smooth mode is unchanged | `ScrollMode::Smooth` keeps the pixel offset from the thumb drag and never runs the row snap | done | unit test keeps a 3 px remainder on a smooth handle; `maybe_snap_timeline_rows` returns before snapping outside `Line` |
| 6 | Gates, docs and packages | `check.sh`, clippy, unit tests, report, CHANGELOG, ADR, macOS and Windows packages | done | `tmp/check-170b.log`, `tmp/clippy-170c.log`, 315 UI tests, report (`check_report.py` OK), packages in section 7 |

## 2. Initial repository state

- Branch and commit at start: `main` at `abca369` (iteration 169), local and Windows machines in
  sync, both trees clean.
- User-supplied material: the senior review in the request (architecture options A/B and the
  5-minute check list). No new files on disk.
- Remote SSH host `root@203.0.113.10` is available with the local `~/.ssh` keys; the Windows
  builder is `$NEXUS_WIN_USER@$NEXUS_WIN_HOST` (`D:\dev\terminal_warp2`).

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-ui/src/pane.rs` (`maybe_snap_timeline_rows`) | Resting viewport position | Run the snap in paint on every concrete offset in line mode; keep the tail sentinel untouched | scrollbar/reveal/anchor/zoom paths settle on the grid |
| `crates/nexus-ui/src/pane.rs` (`TimelineScrollbarHandle`) | Scrollbar thumb ↔ `ListState` mapping | Carry the row pitch and line-mode flag; quantize `offset_in_item` from a thumb drag | unit test: smooth keeps 3 px, line snaps to 0 |
| `crates/nexus-ui/src/pane.rs` (`timeline_drag_edge_step`) | Selection auto-scroll ramp | Round the row count so each tick is a whole number of rows | unit test asserts `step % row == 0` |
| `crates/nexus-ui/src/pane.rs` (`render_timeline_virtual_item`, `render_output_line`) | Remote/SSH startup card | Title band = 3 rows including the gap; each banner line = wrapped rows + one closing row; render rows at `state.row_height` | `virtual_startup_*` unit test |
| `crates/nexus-ui/src/pane.rs` (`line_mode_list_bottom_padding`) | Whole-row list viewport | Read-only: already correct when the container height is known | resize run `tmp/visual-170-I` |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | The wheel is already snapped, so the occasional clip comes from a different scroll writer | Drive a synthetic scrollbar drag and log prepainted item bounds (`NEXUS_TIMELINE_DEBUG_BOUNDS=1`) | confirmed | the drag left `offset_in_item` at 1.5 px; the first item started above the viewport and the last row was cut |
| H2 | Some virtual items are not whole rows | Review the item renderers and inspect logged heights | partly confirmed | local block header/output/footer are whole rows; the SSH startup title and banner lines used raw 3/2/1 paddings and a 12 px line box, so remote panes drifted |
| H3 | The block chrome still has "air" between blocks | Review header/footer construction | rejected | status, command and gap bands are already `timeline_row_span`, so no design change (option B) is needed |
| H4 | The viewport itself can be fractional | Resize to 900×703 and inspect the painted span | confirmed only transiently | `line_mode_list_bottom_padding` makes the settled list a whole number of rows; one frame after a size change the measurement catches up |
| H5 | Selection auto-scroll writes pixels | Read `timeline_drag_edge_step` | confirmed | the ramp multiplied the row by a fractional penetration; rounding the row count makes every tick a row multiple |

### Reference implementations

- Senior review: option A (quantized block grid, every element `K × row`, viewport `N × row`, scroll
  `M × row`) versus option B (pixel scrolling in block mode). Option A was chosen because the
  timeline already renders every item as whole rows; only a few writers bypassed the grid.
- ADR-0047 and ADR-0071: line scrolling and the live viewport contract stay in force.

## 5. Work plan

- [x] Step 1 — Reproduce the sub-row phase with a synthetic scrollbar drag.
- [x] Step 2 — Run the row snap in paint for every concrete line-mode offset.
- [x] Step 3 — Quantize the scrollbar handle and the selection auto-scroll ramp.
- [x] Step 4 — Make the SSH startup card a whole number of rows at any pitch.
- [x] Step 5 — Verify wheel, trackpad, scrollbar, resize and fractional-row scenarios.
- [x] Step 6 — Gates, docs, report and packages.

## 6. Decisions, risks, must-not-break

- **Paint-time snap is the single choke point.** Scroll writes come from the wheel handler, the
  scrollbar handle, GPUI reveal APIs and anchor restoration. Snapping each writer separately missed
  the next one; the paint pass sees the applied offset and covers all of them.
- **Tail sentinel stays untouched.** Converting it to a concrete item top disables `FollowMode::Tail`
  (ADR-0047). The sentinel is aligned because items and the line-mode viewport are whole rows.
- **Smooth mode must stay pixel-based.** The snap is gated on `ScrollMode::Line`; the scrollbar handle
  only quantizes when it was constructed with a pitch.
- **Startup card redesign is structural, not cosmetic.** Heights are explicit row spans; the card
  stays a two-row band with one row of top gap and a one-row closing gap.
- **Do not reintroduce a second geometry owner.** The list keeps the live card height; only its
  wrapper padding (already in place) expresses the whole-row viewport.
- **Risk: one transient frame after a live resize.** The padding uses the previous frame's measured
  container height; the canvas requests a repaint, so the settled state is clean. The user-reported
  clipping at rest is gone.

## 7. Verification log

| Date | Check | Result | Evidence |
|---|---|---|---|
| 2026-12-12 | `cargo test -p nexus-ui --lib --features lua-config` | pass | 315 tests (`tmp/test-170b.log`) |
| 2026-12-12 | `cargo clippy -p nexus-ui --all-targets --features lua-config -- -D warnings` | pass | `tmp/clippy-170c.log` |
| 2026-12-12 | harness wheel, 4 notches | pass | `tmp/visual-170-F3`: first item `230` at `y=79.0`, bottom `547.0`, scroll rows 36 |
| 2026-12-12 | harness wheel repeated 3× | pass | `tmp/visual-170-K1…K3`: all at `230…268`, `y=79.0`, bottom `547.0` |
| 2026-12-12 | harness trackpad, 10 × 7 px | pass | `tmp/visual-170-L`: 5 rows, remainder carried, aligned |
| 2026-12-12 | harness scrollbar drag, before/after | pass | before `tmp/visual-170-H`: first `y=77.5`; after `tmp/visual-170-H3`: `y=79.0`, bottom `547.0` |
| 2026-12-12 | harness resize to 900×703 | pass | `tmp/visual-170-I`: 47 × 12 px, first `79.0`, bottom `643.0` |
| 2026-12-12 | harness fractional row (12.5) | pass | `tmp/visual-170-M`: 37 × 12.5, first `79.0`, bottom `541.5` |
| 2026-12-12 | `./scripts/check.sh` | pass | `tmp/check-170b.log`, `CHECK=0` |
| 2026-12-12 | static validation | pass | iteration-170 contracts in `scripts/static-validate.py` |
| 2026-12-12 | `./scripts/package-macos.sh` at `998ba19` | pass | `PKG=0`, 19 verify checks, `dist/Nexus-Terminal-macos-unsigned.zip` (41.1 MB) |
| 2026-12-12 | Windows `./scripts/package-windows.sh` at `998ba19` (via SSH) | pass | `WINPKG=0`, 16 verify checks, `dist/Nexus-Terminal-windows-portable.zip` (40.3 MiB), `nexus.exe --version` → `nexus 0.1.159` |

## 8. Current state

- All six task rows are implemented, tested and visually verified.
- Both platform packages are built from `998ba19`; the docs commit that follows does not change
  package code. Local and Windows trees are at `998ba19` before the docs commit.

## 9. Change log (this iteration)

- 2026-12-12 — Diagnosed the occasional clip as a scrollbar/auto-scroll sub-row phase and a startup
  card with raw-height chrome; implemented the paint-time row snap, handle quantization, integer
  auto-scroll rows and row-span startup items; verified wheel, trackpad, thumb drag, resize and a
  fractional row pitch. `check.sh` passed, and both packages were built from `998ba19`.
