# Working document: iteration 162 — live progress bars freeze (brew)

> Document status: first fix landed; second layer under investigation · Started 2026-12-10 ·
> Updated 2026-12-10.
> Branch: `main` at `8508faf`. The fix, two regression tests, this document and the iteration
> report are the deliverables.
> This is the iteration's memory. After context compaction, re-read it in full and compare it
> with `git status`.

## 1. Symptom (final report from the user)

During `brew upgrade` the running block shows **only one line** of the multi-row download frame.
The remaining progress rows never appear while the command runs. Pressing **Ctrl+C** materializes
the bars, but they are frozen at their last values — "only then do the progress bars appear, and
they are stopped, not updating". Terminal.app and Ghostty show all rows updating smoothly.

Screenshots: `tmp/brew-nex.png` (Nexus, one bar), `tmp/brew-ghostty.png` and `tmp/brew-terminal.png`
(original Ghostty and Terminal.app, six bars). Earlier: `tmp/n-brew1..3.png`.

| Observation | Value |
|---|---|
| Build under test | `/Applications` **317** (`8508faf` + caret patch), release, `vt-ghostty` |
| Engine / layout | `vt_engine = "ghostty"`, `running_command_presentation = "persistent_composer"`, `max_live_lines = 20000` (user `config.toml`) |
| Brew version | 7.0.20 (uses the DEC 2026 + cursor-up download queue) |
| Visible rows while running | 1 (the first bar line; its own counter does repaint) |
| Rows after Ctrl+C | All rows, frozen (completion snapshot) |

## 2. What brew actually emits

Homebrew 7's `Library/Homebrew/download_queue.rb` (local install) redraws the download block with:

- `\e[?25l` hide cursor and `\e[?7s\e[?7l` save+disable auto-wrap once;
- every **50 ms** (or when a download resolves): `\e[?2026h`, then for each pending download
  `\r<status> <message>\e[K`, `\n` between rows, then `\e[0G` / `\e[N-1F` (cursor up to the first
  row), then `\e[?2026l`;
- the cursor is therefore parked on the **first bar row**, not on the last row;
- `Tty.width` is read from `$stdin.winsize`; the bar is sized to fit.

So the workload is a *multi-row in-place redraw above the cursor*, wrapped in synchronized output.
A single `\r` line is only the degenerate case.

## 3. Reproduction

The user-facing script is `tmp/nexus-progress-test.rb`:

```sh
ruby tmp/nexus-progress-test.rb full 45     # brew-exact: 6 rows, DEC 2026, cursor-up
ruby tmp/nexus-progress-test.rb notsync 45  # same rows, no DEC 2026
ruby tmp/nexus-progress-test.rb simple 45   # one row, plain "\r"
ruby tmp/nexus-progress-test.rb tall 45     # 50 filler lines, then the brew block
```

Harness run against a Ghostty-enabled build:

```sh
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh build -p nexus-app \
  --features visual-test-capture,vt-ghostty --bin nexus-terminal
python3 scripts/visual_test.py --out tmp/visual-162-ghostdebug3 \
  --binary target/debug/nexus-terminal \
  --command "/usr/bin/ruby $PWD/tmp/nexus-progress-test.rb full 20" \
  --screenshot shot=12 --wait 14 --quit-after-ms 16000
```

Important control: the **default** debug binary is built without `vt-ghostty`, so every earlier
harness run (`target/debug/nexus-terminal`) used **Alacritty** and passed. The defect is specific to
the Ghostty surface, which is what the packaged macOS build ships
(`scripts/package-macos.sh:70`). This is why the first synthetic tests could not reproduce it.

## 4. Verified root cause

### 4.1 Mechanism

`crates/nexus-session/src/ghostty_surface.rs` derives the live block extent from the engine's dirty
rows:

```rust
let (dirty, dirty_rows) = state.vt.dirty()...;
let damage_full = matches!(dirty, VtDirty::Full) || dirty_rows.len() >= rows;
...
fn update_extent(...) {
    let trust_damage_rows = !damage_full && scrolled_rows == 0;
    if trust_damage_rows { /* min/max from damaged_rows */ }
    // FULL/scroll: min = max = cursor row
}
```

With `damage_full == true` on every write, the extent collapses to the cursor row. For brew the
cursor sits on the **first bar row** (after `\e[N-1F`), so the live frame only covers the rows up to
that cursor (`start=1 end=3` in the log below) and never grows. Rows below it are never part of the
frame, hence "only one line".

The dirty report was always FULL because the Ghostty wrapper never consumes the render state's
dirty flags. `crates/nexus-vt-ghostty/src/lib.rs` bound `ghostty_render_state_new/free/update/get/set`
and the row iterators, but **not** `ghostty_render_state_clean`, and `GhosttyVt::dirty()` read the
state without clearing it. The bundled header is explicit
(`target/nexus-third-party/libghostty-vt-1.0.2/include/ghostty/vt/render.h`):

- `ghostty_render_state_update`: "This consumes terminal/screen dirty state…" (lines 640-660);
- `ghostty_render_state_clean`: "Mark all dirty render-state data as consumed. This sets the global
  dirty state to …FALSE and clears every per-row dirty flag… Call this only after a complete frame
  has been rendered successfully" (lines 712-726);
- `ghostty_render_state_row_iterator_next_dirty`: dirty rows are only meaningful while the global
  state is not FALSE (lines 877-906).

Without `clean`, the first FULL report (render-state creation, first resize/clear) stays sticky.
Every later `dirty()` returns `Full` with `dirty_rows = 0`, so `update_extent` treats every ordinary
write as a full redraw.

### 4.2 Log evidence (before any change)

`tmp/visual-162-ghostdebug2/application.log` (20 s run, 255 sampled frames):

```
ghostty live block frame start=1 end=3 anchor=1 first_absolute=1 lines=3
    truncated=false cursor=3 dirty_rows=0 dirty_full=true     (249 frames)
```

Screenshot `tmp/visual-162-ghostdebug2/shot.png`: the wrapped Ruby warning plus **one** bar line
(`row1`), while `lines=3` only covered warning rows + the cursor bar row.

### 4.3 Confirmation experiment (now the shipped fix)

Added the missing FFI binding and called `ghostty_render_state_clean(self.render_state)` at the end
of `GhosttyVt::dirty()` (after reading the rows; the state is not reused afterwards). Nothing else
changed. Rerun on the same script:

```
ghostty live block frame start=1 end=8 anchor=1 first_absolute=1 lines=8
    truncated=false cursor=3 dirty_rows=6 dirty_full=false    (every frame)
nexus_ui::pane: running block live output live=true live_lines=8 ... cached_lines=8
```

Screenshot `tmp/visual-162-ghostdebug3/shot.png`: all six bars visible, counters advancing
(`t=6.6s`, rows 1-6, 55-70%). The experiment became the final change (see §7); the release-shaped
verification is `tmp/visual-162-fixed/shot.png` (six bars, `t=7.1s`).

### 4.4 Why Ctrl+C makes the bars appear

Completion uses `frame_for_completed_block`, which snapshots `anchor.min..max` from the engine grid
directly and does not depend on the live extent. So the whole block materializes once, frozen at the
last drawn values — exactly what the user sees.

### 4.5 Scope

Any command that rewrites several rows in place above the cursor is affected: brew's download queue,
multi-line `\r` meters, spinners with a status block. A single-line `\r` meter (the cursor row is the
only row) still looked fine, which is why it was not caught earlier. Alacritty is unaffected: it uses
`TermDamage` taken per advance, with no sticky render-state flags.

### 4.6 Second layer: the installed build renders 4 of 6 rows

The packaged build **318** (GUI started 08:55 local, binary hash equals `dist`) was tested with
`tmp/nexus-progress-test.rb full 45` and still showed **four** rows instead of six. The app log from
that run (`~/Library/Application Support/dev.nexus.NexusTerminal/logs/nexus.log`, 05:55Z) gives the
facts:

| Fact | Value |
|---|---|
| Blocks | `fc90bbf2` (60-byte command, running 7.2 s then interrupted), `8303b0d3` (1.6 s) |
| Block record at interrupt | `output_lines=4`, `effective_output_lines=4` on both |
| Interaction mode during the run | `InlinePassthrough` (both) |
| PTY | `pty_cols=128`, `pty_rows=31` |
| Wakeups (5 s sample during the run) | `terminal_wakeup_output=64`, `terminal_wakeup_synchronized=0` |
| Paint currency | `terminal_requested_revision = terminal_paint_revision = terminal_model_revision_after_snapshot = 226` |
| Damage / repaints | `output_damage_rows=524`, `snapshot_repaints=8`, `snapshot_output_only_updates=63` |
| Scroll | first sample `scroll_events=0`; the next 5 s sample `scroll_events=12`, `scroll_rows=19` |

So the wakeup/paint pipeline is current; a fixed **four-row extent** reaches the block, and the
record keeps four lines after completion. The debug harness never reproduced this because its
blocks had free rows below them (composer footer), while the real pane is 31 rows and the block sits
at the bottom.

Two details are suspicious on their own:

- `terminal_wakeup_synchronized=0` although the script emits `\e[?2026h`/`\e[?2026l` every 50 ms.
  Either the framer is not recognizing the markers in this run (split/consumed), or the metric does
  not count what it appears to count. A frame delivered as several `Output` advances allows samples
  between the rewritten rows and the final cursor-up.
- `InlinePassthrough` is *normal* for any running command
  (`nexus-terminal/src/projection.rs::command_started` sets it), so it is not a clue by itself.
  The probe still records it per mode to make sure nothing unusual happens with the control
  (`single`).

## 5. Pipeline map (context)

```
PTY reader → synchronized-output framer (150 ms watchdog) → terminal model (Alacritty/Ghostty)
  → frame request → 60 fps gate → wakeup (capacity 1) → PaneView wakeup handler
  → GPUI frame → PaneView::render → refresh_terminal_surface_frame_for_render
  → active-block frame (Ghostty: active_block_frame_locked) → live_surface_output
  → TimelineViewportPipeline → paint
```

| Hop | Code | Status |
|---|---|---|
| Parse / sync framing | `session.rs:42, 1517-1548` | fine: brew's 50 ms DEC 2026 frames each advance once |
| Wakeup gate | `pane.rs:6727-6757` | `SynchronizedOutput` is urgent and always repaints; not the cause |
| Live frame sample | `pane.rs:15953-16010` | samples the newest revision at paint; fine |
| Live block attach | `pane.rs:16015` `live_surface_output` | verified `live=true`, `frame.block_id == block.id` |
| **Ghostty extent** | `ghostty_surface.rs:625-660, 761-825` | **defect: FULL damage clamps extent to the cursor row** |
| **Dirty consumption** | `nexus-vt-ghostty/src/lib.rs:1368-1396` | **defect: no `ghostty_render_state_clean` → sticky FULL** |
| Alacritty | `terminal_surface.rs:995-1030` | unaffected (damage taken and reset per advance) |

## 5.1 Second-layer hypotheses

| # | Hypothesis | Signature the probe can produce |
|---|---|---|
| H9 | The block's last row is the bottom PTY row, so a frame's final `\n` scrolls the screen; on a scroll `update_extent` deliberately ignores damage rows and takes only the cursor, so `max_absolute_line` stops at the cursor and the rows below never enter the extent | `tall`/brew modes lose rows, `single` and a block with free rows below keep all; `scroll_events` > 0 during the run |
| H10 | DEC 2026 is not recognized (`synchronized=0`), so a frame arrives as several advances and samples land mid-frame; partial frames keep re-clamping the extent | `sync` worse than `cpl`; DSR cursor row changes between samples within a frame |
| H11 | Rows that scroll into history are filtered out of `dirty_rows()` (`viewport_y >= 0`), so after a scroll the extent loses the top rows even though the completion snapshot could still read them | missing rows are the **top** ones; `scrollback > 0`; DSR is correct |
| H12 | `CSI N F` (CPL) vs `CSI N A` (CUU) land differently in libghostty-vt, moving the parked cursor one row off and changing which rows are rewritten | `cuu` keeps six rows while `cpl` loses rows (or vice versa) |
| H13 | `output_lines=4` is the capture/preview record, not the live frame; the UI may be right and only the frozen record is truncated | visible rows during the run differ from the frozen block; labels show different counts |

## 5.2 Probe script

`tmp/nexus-render-probe.rb` (validated in a local PTY: raw mode, DSR replies, frame loop and the
final summary all work) runs the same six-row block in six dialects and prints machine-readable
state:

```sh
ruby ~/Dev/terminal_warp2/tmp/nexus-render-probe.rb single 6   # control: one row
ruby ~/Dev/terminal_warp2/tmp/nexus-render-probe.rb cpl    6   # rows + CR/LF + CSI 5 F, no DEC 2026
ruby ~/Dev/terminal_warp2/tmp/nexus-render-probe.rb sync   6   # brew-exact (DEC 2026)
ruby ~/Dev/terminal_warp2/tmp/nexus-render-probe.rb cuu    6   # rows + CSI 5 A instead of F
ruby ~/Dev/terminal_warp2/tmp/nexus-render-probe.rb slow   6   # brew-exact at 5 Hz
ruby ~/Dev/terminal_warp2/tmp/nexus-render-probe.rb tall   6   # 28 filler lines, then brew-exact
```

Each run ends with a line such as

```
probe-done mode=sync frames=112 pty=128x31 cpr_before=25;1 cpr_after_first=25;1 cpr_after=25;1
```

and leaves the six labelled rows (`row1`..`row6`) frozen in the completed block. The labels show
**which** rows are lost; `cpr_*` shows whether the engine's cursor is where the frame expects it.

After each run, the block lifecycle line and the pane sample in `nexus.log` add
`output_lines=`, `terminal_wakeup_synchronized=`, `scroll_events=`, and the interaction mode.

## 6. Hypotheses: what was ruled out

| # | Hypothesis | Verdict |
|---|---|---|
| H1 | `Output` wakeups dropped by the tail gate | Not the cause: brew sends `SynchronizedOutput`, which is always urgent. |
| H2 | Running block not attached to the live surface | Falsified by the pane log: `live=true`, matching `block_id`. |
| H3 | Empty `changed_rows` delta leaves a stale prepared row | Not the cause: Ghostty frames publish `changed_rows = None` (full replace), and the UI had 8 live lines in the experiment. |
| H4 | Ghostty damage reporting miss for in-place writes | **Confirmed**, in a stronger form: damage is reported, but its consumption is wrong (sticky FULL), so it is ignored. |
| H5 | Live frame too expensive at brew scale | Not the cause in this reproduction; the frame was 3 rows and painted at 20 Hz. Remains a separate scale question for 100+ bottles. |
| H6 | Output store / capture stalls the model | No: frames advanced at the shell's 20 Hz cadence and revisions changed. |
| H7 | Presentation/vsync stalls | No: the visible single row did repaint. |
| H8 | Brew changes cadence per terminal | No: the same script shows the same bytes; Ghostty/Terminal render them. |

## 7. Fix implemented

1. **Bind and call `ghostty_render_state_clean` — done.** `crates/nexus-vt-ghostty/src/lib.rs`
   declares `fn ghostty_render_state_clean(state: GhosttyRenderState) -> GhosttyResult;` and
   `GhosttyVt::dirty()` calls it after the dirty kind and rows have been copied, surfacing a
   non-success as a surface error. The comment records the contract: the render state owns the
   dirty flags and the global FULL state persists until the frame is acknowledged.
2. **Regression tests — done.**
   - `crates/nexus-vt-ghostty/tests/dirty_tracking.rs`:
     `dirty_state_is_consumed_between_reads` (second read after one write must be `Clean`) and
     `in_place_multi_row_rewrite_reports_every_row` (brew-shaped frame reports `Partial` plus all
     six rewritten rows). CI runs this file in the `vt-ghostty` job on macOS, Linux and Windows.
   - `crates/nexus-session/src/ghostty_surface.rs`
     `running_frame_covers_every_row_of_an_in_place_redraw`: the active-block frame after a
     three-row in-place rewrite contains all three rewritten rows. This one fails on the old code.
3. **Telemetry guard — deliberately skipped.** The regression tests pin the contract; a counter
   would add code without a consumer. The existing `dirty_full` log line was removed with the rest
   of the temporary instrumentation, as requested.
4. **Acceptance evidence — done** for the synthetic brew protocol on the Ghostty-enabled build
   (`tmp/visual-162-fixed/`). The full workspace gate is recorded in the report.
5. **Defensive fallback — not added.** With the API contract honored, FULL is rare and legitimate
   (resize, reflow, clear) and the cursor-bounded extent is correct there.

Risks / must not break:

- Row-memo invalidation (`invalidate_damage`) now sees real partial rows; FULL still happens on
  resize/reflow and clears context via `sync_context`.
- Do not gate repaints by scroll position; keep `SynchronizedOutput` urgent.
- Alternating screen, selection, search, Windows/Linux (ConPTY + same Ghostty build) unaffected.
- No change to completion snapshots; bars must stay frozen after completion.

## 8. Work plan (research iteration)

- [x] Map the pipeline and the wakeup/render gates in code.
- [x] Run the 20 Hz synthetic meter; record that the basic path is live (Alacritty).
- [x] Confirm the packaged macOS build uses `vt-ghostty` (release feature) and the user config pins Ghostty.
- [x] Read brew's actual redraw protocol (`download_queue.rb`, `utils/tty.rb`).
- [x] Build a Ghostty-enabled debug binary and run the visual harness against it.
- [x] Reproduce the defect: one visible bar line, `dirty_full=true`, extent clamped to the cursor.
- [x] Verify the fix with a temporary `ghostty_render_state_clean` call; all rows live.
- [x] Confirm the fix in the visual harness on a Ghostty-enabled build (six bars live).
- [x] Apply the fix in source, add wrapper and session regression tests; both pass.
- [x] Remove all temporary instrumentation (no debug logging left in the diff).
- [x] Update this document, write the iteration report and the changelog.
- [x] Run `scripts/check.sh` (result in the report).
- [x] Package with `scripts/package-macos.sh` (build 318, 19 verifier checks) and install to
  `/Applications/Nexus Terminal.app`.
- [ ] Real `brew upgrade` smoke test on the installed build — follow-up.
- [ ] Second layer: collect probe runs on the installed build, choose H9-H13, fix, re-run the gate.
  Do not rebuild until the probe data is in (target was cleaned; the build is expensive).

## 9. Open questions (answered)

1. Reproduced on **317** release: yes, `tmp/brew-nex.png`.
2. Engine/layout: `ghostty`, `persistent_composer`, `max_live_lines = 20000`.
3. View position: bottom (only one bar rendered; the rest never reached the frame, so scrolling is irrelevant).
4. The defect reproduces in a deterministic synthetic run; no display/vsync dependency.
5. Screen recording is no longer needed for diagnosis; keep one for the before/after record.

## 10. Verification

| Command | Result |
|---|---|
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` | passed: 2 new tests + the conformance corpus |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty running_frame_covers_every_row` | passed (fails on the pre-fix code) |
| `python3 scripts/visual_test.py ... --command ".../nexus-progress-test.rb full 12"` on a Ghostty build | passed: six bars live in `tmp/visual-162-fixed/shot.png` |
| `scripts/check.sh` | see the report (recorded there) |

## 11. References

- `crates/nexus-session/src/ghostty_surface.rs:625-660` (`active_block_frame_locked`), `:761-825`
  (`update_extent`), `:855-960` (`snapshot_range`), `:1368-1396` (dirty in wrapper).
- `crates/nexus-vt-ghostty/src/lib.rs:286, 1368-1460` (FFI + `dirty()`), `:774-854`
  (`viewport_rows`, `rows_in_screen_range`).
- `target/nexus-third-party/libghostty-vt-1.0.2/include/ghostty/vt/render.h:640-726, 877-906`.
- `crates/nexus-ui/src/pane.rs:15953-16060` (frame refresh + `live_surface_output`), `:16037-16240`
  (`refresh_virtual_block_output`), `:6727-6757` (wakeup gate).
- `crates/nexus-session/src/session.rs:42-44, 1517-1548, 1660-1707`.
- `crates/nexus-domain/src/config.rs:185-191, 255-278`; `scripts/package-macos.sh:70`.
- `/opt/homebrew/Library/Homebrew/download_queue.rb:120-300`, `utils/tty.rb:100-190`.
- New tests: `crates/nexus-vt-ghostty/tests/dirty_tracking.rs`,
  `crates/nexus-session/src/ghostty_surface.rs` (`running_frame_covers_every_row_of_an_in_place_redraw`).
- Evidence: `tmp/brew-nex.png`, `tmp/brew-ghostty.png`, `tmp/brew-terminal.png`,
  `tmp/visual-162-ghostdebug2/`, `tmp/visual-162-ghostdebug3/`, `tmp/visual-162-fixed/`,
  `tmp/nexus-progress-test.rb`.
