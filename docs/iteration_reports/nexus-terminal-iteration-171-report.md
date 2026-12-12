# Iteration 171 report: line-mode text rows share the scroll grid

**Project:** Nexus Terminal · **Date:** 2026-12-12 · **Working document:**
`docs/working/nexus-terminal-iteration-171-working.md`

## Status

**SUCCESS**

The iteration-170 fix put every virtual item and every scroll offset on the terminal row grid, but
the recording still showed a command sliced in half at a viewport edge. The remaining cause was a
second grid inside the block header: the command text was centered in a `visual_rows + 1` band, so
its glyph rows started at `n + 0.5` rows while the clip edge stayed on whole rows. The command band
is now exactly its wrapped rows, the text starts one whole status row below the item top, and the
breathing room is one whole empty row after the command. The header keeps the same total height, so
output rows and scroll anchors do not move. The SSH/remote startup title had the same defect (a line
centered inside a two-row card) and is now a one-row title between whole-row gaps. Smooth mode is
unchanged.

## What was done

1. **Found the sub-row grid — done.** At a 14.5 px pitch every painted item was already a multiple
   (`0`, `14.5`, `43.5`) and the list viewport was `464 = 32 × 14.5` with `offset_in_item = 0`. The
   only off-grid text was the command: `justify_center` over a `visual_rows + 1` band placed the
   first command glyph row at `1.5` rows from the item top. A viewport edge at `2.0` rows therefore
   exposed the bottom half of `$ cd ..` while output rows stayed whole. The user recording confirms
   the diagnosis: the cut lines are commands (`$ cd ..`, `$ j run-package`, `$ pwd`), never output.
2. **Deterministic reproduction — done.** At the default 12 px font with 2x scaling (`row = 14.5`,
   viewport `32 × 14.5 = 464`), `seq 1 31` at the tail has one 3-row header plus 31 rows: total
   `493`, tail top `493 − 464 = 29 = 2 rows`. The old command text occupied `21.75 … 36.25`, so the
   top edge at `29` showed 7.25 px of the command. With the fix the command text ends at `29` and
   the top row is the blank gap. Evidence: `tmp/visual-171-before-command-cut.png` (user recording,
   half `$ cd ..`) and `tmp/visual-171-after-no-command-fragment.png` (this build, blank row then
   whole `1..`).
3. **The command band is on the grid — done.** `block_header_command_top` is exactly one status row;
   `block_header_command_height` is exactly `visual_rows × row`; the band is no longer centered.
   `TIMELINE_BLOCK_COMMAND_GAP_ROWS` is `1` and is applied after the command, so the header stays
   `visual_rows + 2` rows and the first output row stays where it was. Hit-testing uses the same
   `block_header_command_top`, so selection anchors still land on the first command row.
4. **The startup title is on the grid — done.** The remote/SSH card keeps its three-row height but is
   now a one-row title between a one-row top gap and a one-row bottom gap instead of a title line
   centered in a two-row card. Banner lines were already whole rows.
5. **The invariant is pinned — done.** `iteration_171_block_text_rows_start_on_the_row_grid` checks
   integer and fractional pitches (8, 10, 12, 12.5, 14, 14.5, 16, 17.25, 20) for the status row,
   every command text row, the command band, the whole header and the first output row.
6. **The harness can seed a non-default pitch and log the viewport — done.** `visual_test.py` gained
   `--seed-config`; `capture_visible_range` logs `timeline-viewport y=… h=… item=… offset=… tail=…`
   under `NEXUS_TIMELINE_DEBUG_BOUNDS`. This is what made the 14.5 px runs reproducible.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/pane.rs` | modified | Command band exactly `visual_rows × row` and not centered; `block_header_command_top`/`block_header_command_height`; `TIMELINE_BLOCK_COMMAND_GAP_ROWS = 1`; startup title one row; hit-testing on the row offset; viewport debug line; iteration-171 test |
| `scripts/visual_test.py` | modified | `--seed-config` copies a TOML into the isolated profile so a run can use font 12 / line 1.2 |
| `scripts/static-validate.py` | modified | Iteration-171 markers and forbidden half-row expressions |
| `CHANGELOG.md` | modified | Iteration-171 entry |
| `docs/adr/0087-line-mode-text-rows-share-the-scroll-grid.md` | new | The text-grid invariant, the deterministic example and the rejected alternatives |
| `docs/working/nexus-terminal-iteration-171-working.md` | new | Iteration memory and evidence |
| `docs/iteration_reports/nexus-terminal-iteration-171-report.md` | new | This report |

## Key decisions

- **Text rows, not only item heights, must be on the grid.** ADR-0086 made item boundaries and scroll
  offsets whole; that is necessary but not sufficient. Every text line box must start at `K × row`
  from the item top, otherwise a whole-row clip can still cut a glyph row.
- **The header total stays `visual_rows + 2` rows.** The old split padding and the new trailing gap
  have the same total, so output rows and scroll anchors do not move; only the command text moves up
  half a row onto the grid.
- **No mask and no half-row snap.** Masking hides a variable blank band; snapping to half rows would
  cut output rows instead. The designer separation is kept as one whole row.
- **Smooth mode remains the explicit pixel mode.** The new code only changes item content; it does
  not read or write scroll state.
- Full reasoning: `docs/adr/0087-line-mode-text-rows-share-the-scroll-grid.md`.

## Verification

| Check | Result | Details |
|---|---|---|
| `cargo test -p nexus-ui --lib --features lua-config` | passed | 315 tests (`tmp/test-171b.log`) |
| `cargo clippy -p nexus-ui --all-targets --features lua-config -- -D warnings` | passed | `tmp/clippy-171b.log` |
| `./scripts/check.sh` | passed | `tmp/check-171b.log`, `CHECK=0` |
| `python3 scripts/static-validate.py` | passed | iteration-171 contracts, 170 018 files, manifest `c1878e754050` |
| `seq 1 31` at tail, row 14.5 | passed | `tmp/visual-171-A`: header top `50.0`, viewport `79.0`, first output `93.5`, top row is the blank gap, heights `43.5/14.5` |
| 7 px wheel deltas, multi-block | passed | `tmp/visual-171-B`: item 74 offset 0, first `y=79.0`, every `y` and `h` is a multiple of 14.5 |
| Scrollbar thumb drag | passed | `tmp/visual-171-C`: item 78 offset 0, first `y=79.0`, every `y` and `h` is a multiple of 14.5 |
| Resize 900×703 | passed | `tmp/visual-171-D`: viewport `565.5 = 39 × 14.5`, top `151.5 = 79 + 5 × 14.5`, all item heights whole rows |
| Before/after visual | passed | `tmp/visual-171-before-command-cut.png` (half `$ cd ..`) vs `tmp/visual-171-after-no-command-fragment.png` (blank gap row, then whole `1..`) |
| macOS package (`main` @ `ea0fd6d`) | passed | `PKG=0`, `verify-package` 19 checks, `dist/Nexus-Terminal-macos-unsigned.zip` (43,088,601 bytes / 41.1 MiB) |
| Windows package (via SSH, `main` @ `ea0fd6d`) | passed | `WINPKG=0`, `verify-package` 16 checks, `dist/Nexus-Terminal-windows-portable.zip` (42,298,422 bytes / 40.3 MiB) |

**Pre-existing errors:** none; `check.sh` passed on the first run of this iteration.

**Regression tests added or extended:**

- `iteration_171_block_text_rows_start_on_the_row_grid` — status, command text rows, command band,
  whole header and first output row are exact row multiples at integer and fractional pitches.
- The iteration-170 startup test still pins the three-row card and the banner line heights.

## Commands

```bash
# build the harness binary
NEXUS_LIBGHOSTTY_VT=1 ./scripts/cargo-nexus.sh build -p nexus-app \
  --features "visual-test-capture,vt-ghostty,lua-config"

# tests and gates
./scripts/cargo-nexus.sh test -p nexus-ui --lib --features lua-config
./scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features lua-config -- -D warnings
./scripts/check.sh
python3 scripts/static-validate.py

# deterministic half-command reproduction / fix (row 14.5 at 2x)
NEXUS_TIMELINE_DEBUG_BOUNDS=1 python3 scripts/visual_test.py \
  --binary target/debug/nexus-terminal --out tmp/visual-171-A \
  --seed-config tmp/cfg-row14.toml --command 'seq 1 31' \
  --command-startup-ms 3000 --wait 9 --quit-after-ms 12000 --keep-home

# small trackpad deltas and scrollbar drag
NEXUS_TIMELINE_DEBUG_BOUNDS=1 python3 scripts/visual_test.py \
  --binary target/debug/nexus-terminal --out tmp/visual-171-B \
  --seed-config tmp/cfg-row14.toml --command 'seq 1 40' --command 'echo alpha' \
  --command 'seq 41 90' --command 'pwd' --command 'ls' \
  --input-startup-ms 10000 --input 'scroll:480,300,0,7' ... --wait 12
```

`tmp/cfg-row14.toml` sets `font_size = 12.0`, `line_height = 1.2`,
`appearance.typography_customized = true` and `scroll_mode = "line"`; without the customization flag
the config validation deliberately resets a font size above 11.5 to the default 10.

**Manual verification:**
1. In line mode scroll a block with a command and output: the command must never appear as a half
   line at the top or bottom edge; output rows stay whole.
2. Repeat with the wheel, a slow trackpad swipe, the scrollbar thumb and after a window resize.
3. Turn smooth scrolling on: pixel scrolling is still smooth and may rest on a sub-row offset.
4. On a remote/SSH pane with a login banner, confirm the startup title is a whole row and the blocks
   below it stay aligned.

## Not done and limitations

none

## Notes for the next iteration

- The managed SSH test host (`root@95.182.114.99`) still produces no login banner, so the startup
  title is pinned by the row geometry (`virtual_startup_header_height` = 3 rows, one-row card and
  `iteration_170_startup_card_items_are_whole_rows_at_every_pitch`), not by a live SSH capture.
- A live window resize can show a partial row for the single frame before the measured container
  height reaches the padding calculation; the settled state is whole-row (verified at 900×703).
- Any future block element that puts text inside a taller band must start the text at a whole-row
  offset. Centering a line in a multi-row band is the failure mode; the startup title is the
  cautionary example.
- The debug viewport line and `--seed-config` are test-only aids (gated by
  `NEXUS_TIMELINE_DEBUG_BOUNDS` and an explicit harness flag); keep them when extending the visual
  harness.
