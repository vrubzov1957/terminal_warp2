# Iteration 162 report: live multi-row progress bars on the Ghostty backend

**Project:** Nexus Terminal · **Date:** 2026-12-10 · **Working document:**
`docs/working/nexus-terminal-iteration-162-working.md`

## Status

**SUCCESS**

Homebrew's download block (six progress rows redrawn in place with synchronized output and a cursor
parked on the first row) now renders and advances while the command runs on the Ghostty engine. The
defect was a missing render-state acknowledgement in the engine wrapper, not the renderer or the
wakeup pipeline: the wrapper read Ghostty's dirty report but never cleared it, so every later write
looked like a global redraw and the live block extent collapsed to the cursor row. The fix is one
FFI binding plus one call, pinned by two wrapper tests and one session test. `scripts/check.sh` is
green.

A single-line `\r` meter never showed the bug, and Alacritty never did — which is why earlier
synthetic checks passed.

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

None.

## Notes for the next iteration

- Install the packaged build and run `HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade` once, capturing the
  pane performance sample, to close the real-world verification.
- If a genuine FULL report (resize, reflow, `clear`) is ever observed mid-block in the field, the
  cursor-bounded extent is still correct for it; only consider a defensive "unknown damage"
  fallback if a real reproducer appears — do not add it speculatively.
- If profiling later shows render-state updates dominating, the per-snapshot throwaway render states
  (`viewport_rows`, `rows_in_screen_range`) are the place to look; correctness does not depend on it.
