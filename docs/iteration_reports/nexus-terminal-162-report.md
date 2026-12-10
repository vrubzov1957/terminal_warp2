# Iteration 162 report: live multi-row progress bars on the Ghostty backend

**Project:** Nexus Terminal · **Date:** 2026-12-10 · **Working document:**
`docs/working/nexus-terminal-iteration-162-working.md`

## Status

**PARTIAL**

The first defect — a missing render-state acknowledgement in the Ghostty wrapper — is fixed and
pinned by tests, and it explains the original one-row freeze. The packaged build test then showed a
**second layer**: the installed app renders four of six rows (record `output_lines=4`) and brew's
frames still do not stay live. The wakeup/paint pipeline is current (paint revision equals the model
revision), and the block extent is where the remaining four-row limit appears. The investigation is
recorded in the working document (§4.6, §5.1) with a six-dialect probe script for the installed
build. No further code change was made: the working tree was cleaned and the next build is
expensive, so the probe data comes first.

The wrapper fix itself is correct and stays: a single-line `\r` meter never showed the bug,
Alacritty never did, and the debug harness now renders all six rows.

## What was done

1. **Reproduce with Homebrew's real protocol** — **done**. Brew 7's
   `Library/Homebrew/download_queue.rb` redraws with `DEC 2026`, one `\r`-rewritten row per
   download, then `CSI N F` back to the first row every 50 ms. `tmp/nexus-progress-test.rb`
   reproduces that exactly (`full`, `notsync`, `simple`, `tall`). A Ghostty-enabled build
   (`--features visual-test-capture,vt-ghostty`) shows one bar line; the default debug build is
   Alacritty and passes, which explains the earlier false-negative.
2. **Root cause** — **done**. `crates/nexus-vt-ghostty/src/lib.rs` bound the render-state update
   but not `ghostty_render_state_clean`, and `GhosttyVt::dirty()` never acknowledged the frame.
   `render.h` documents that the global and per-row dirty flags persist until that call. With the
   state stuck on FULL, `ghostty_surface.rs::update_extent` (which correctly treats FULL and scrolls
   as "cursor-bounded") collapsed the live extent to the cursor row on every write. Before:
   `dirty_full=true`, `dirty_rows=0`, `start=1 end=3` for a six-row frame, one visible bar.
3. **Fix** — **done**. Declared `ghostty_render_state_clean` and called it at the end of
   `GhosttyVt::dirty()` after copying the dirty kind and rows, surfacing a failure as
   `GhosttyError`. After: `dirty_full=false`, `dirty_rows=6`, `start=1 end=8`, six bars with
   counters advancing (`tmp/visual-162-fixed/shot.png`).
4. **Regression tests** — **done**.
   `crates/nexus-vt-ghostty/tests/dirty_tracking.rs` asserts that an acknowledged frame is `Clean`,
   and that a six-row in-place rewrite reports `Partial` plus all six rows; the `vt-ghostty` CI job
   runs it on macOS, Linux and Windows. The session test
   `running_frame_covers_every_row_of_an_in_place_redraw` asserts the active-block frame spans all
   three rewritten rows; it fails on the pre-fix code.
5. **No temporary instrumentation shipped** — **done**. The diagnostic logging used during the
   investigation (`ghostty advance`, `ghostty live block frame`, pane live-output log) was removed
   before the fix was applied; the diff contains only the fix, tests and docs.
6. **Documentation** — **done**. This report, the working document and the changelog entry.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-vt-ghostty/src/lib.rs` | modified | FFI binding for `ghostty_render_state_clean`; acknowledge a consumed dirty frame in `dirty()` so FULL does not stick. |
| `crates/nexus-vt-ghostty/tests/dirty_tracking.rs` | new | Dirty-state consumption and six-row in-place redraw regressions. |
| `crates/nexus-session/src/ghostty_surface.rs` | modified | Session regression: the live frame after an in-place rewrite covers every rewritten row. |
| `docs/working/nexus-terminal-iteration-162-working.md` | new | Research record, evidence and the verified fix. |
| `docs/iteration_reports/nexus-terminal-162-report.md` | new | This report. |
| `CHANGELOG.md` | modified | Iteration 162 entry. |

## Key decisions

- **Fix at the engine-wrapper boundary, not in the extent logic.** `update_extent` is correct to
  distrust damage after a genuine FULL report (resize, reflow, clear) or a scroll; the bug was that
  ordinary writes were misreported as FULL. Adding a heuristic in the session layer would hide the
  contract violation and keep the wrong dirty signal.
- **Acknowledge at the end of `dirty()`.** The render state has no other reader, the rows are copied
  before the call, and the session consumes the report in the same locked step, so the frame is
  complete when it is acknowledged. This matches `render.h` ("call only after a complete frame has
  been rendered successfully").
- **No telemetry counter or defensive fallback.** The regression tests pin the behavior; a counter
  or an "unknown damage" fallback would add code without a consumer.
- **No ADR.** This is a contract bug fix inside the Ghostty surface described by ADR-0043; no
  architecture decision changed.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` | passed | 2 new tests + the conformance corpus; CI runs this on macOS/Linux/Windows |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty running_frame_covers_every_row` | passed | new session regression (fails on the pre-fix code) |
| `python3 scripts/visual_test.py --out tmp/visual-162-fixed --binary target/debug/nexus-terminal --command ".../nexus-progress-test.rb full 12"` | passed | six rows, `t=7.1s`, all counters advancing; screenshot `tmp/visual-162-fixed/shot.png` |
| `scripts/check.sh` | passed | `CHECK_EXIT=0` (static validators, `cargo fmt --check`, check, clippy `-D warnings`, full test suite) |
| `scripts/package-macos.sh` | passed | build **318**; `verify-package.py` 19 checks + `dist/Nexus-Terminal-macos-unsigned.zip`; installed to `/Applications/Nexus Terminal.app` |
| Installed build 318 with `nexus-progress-test.rb full 45` | failed | four of six rows; block record `output_lines=4`; pane paint revision current; see working document §4.6 |
| `ruby tmp/nexus-render-probe.rb <mode> 6` (six dialects) | not run | prepared and validated in a local PTY; awaiting runs in the installed app |

**Pre-existing errors:** none found. One `scripts/check.sh` attempt failed with
`No space left on device` while writing an rmeta file; after freeing build artifacts the same gate
passed with `CHECK_EXIT=0`, so it was environmental, not a code failure.

**Fixed errors and their regression tests:**

- Ghostty live block extent collapses to the cursor row after a multi-row in-place redraw —
  `dirty_state_is_consumed_between_reads`,
  `in_place_multi_row_rewrite_reports_every_row`,
  `running_frame_covers_every_row_of_an_in_place_redraw`.

## Commands

```bash
# regression tests (staged libghostty-vt)
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty \
  running_frame_covers_every_row

# visual reproduction against a Ghostty build
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh build -p nexus-app \
  --features visual-test-capture,vt-ghostty --bin nexus-terminal
python3 scripts/visual_test.py --out tmp/visual-162-fixed --binary target/debug/nexus-terminal \
  --command "/usr/bin/ruby $PWD/tmp/nexus-progress-test.rb full 12" \
  --screenshot shot=10 --wait 12 --quit-after-ms 14000

# full gate
scripts/check.sh

# package and install (macOS, Ghostty)
scripts/package-macos.sh
```

**Manual verification:**

1. Run `ruby tmp/nexus-progress-test.rb full 45` in the packaged terminal.
2. Watch the block while it runs: six rows show different bars and all counters advance.
3. Press Ctrl+C: the block completes with the last frame preserved (expected).
4. Optionally repeat with real `HOMEBREW_NO_AUTO_UPDATE=1 brew fetch --force node python@3.13` and
   confirm the download rows update live.

## Not done and limitations

- **Second layer is open.** On the installed build the block still exposes only four of six rows
  (`output_lines=4`). The evidence points at the live extent when the block sits on the last PTY
  rows / frames are not delivered atomically (`terminal_wakeup_synchronized=0` while the script
  emits DEC 2026). Hypotheses H9-H13 and the discriminating probe are in the working document.
- The six probe runs on the installed app, the `nexus.log` samples, and the eventual second fix
  are follow-ups; packaging a second build was intentionally deferred.

## Follow-up: second layer (2026-12-10)

- Installed build **318** (GUI started 08:55, hash equals `dist`) with
  `tmp/nexus-progress-test.rb full 45`: two blocks, both `output_lines=4`; `pty=128x31`;
  `interaction_mode=InlinePassthrough`; `terminal_wakeup_output=64`,
  `terminal_wakeup_synchronized=0`; `requested = paint = model_after = 226`; `scroll_events=12`
  in the following sample.
- The block sits on the bottom rows of a 31-row PTY, so a frame's final LF can scroll; on a scroll
  the extent intentionally ignores damage and takes only the cursor. That is the leading hypothesis
  (H9), followed by non-atomic DEC 2026 delivery (H10) and history rows missing from `dirty_rows`
  (H11).
- `tmp/nexus-render-probe.rb` (validated in a local PTY) runs `single`, `cpl`, `sync`, `cuu`,
  `slow`, `tall`, labels rows 1-6, prints DSR cursor samples and leaves the frozen block for a
  screenshot.

## Notes for the next iteration

- Install the packaged build and run `HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade` once, capturing the
  pane performance sample, to close the real-world verification.
- If a genuine FULL report (resize, reflow, `clear`) is ever observed mid-block in the field, the
  cursor-bounded extent is still correct for it; only consider a defensive "unknown damage"
  fallback if a real reproducer appears — do not add it speculatively.
- If profiling later shows render-state updates dominating, the per-snapshot throwaway render states
  (`viewport_rows`, `rows_in_screen_range`) are the place to look; correctness does not depend on it.
