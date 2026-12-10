# Working document: iteration 162 — live progress bars freeze (brew)

> Document status: in progress (wrapper + extent + late-anchor + daemon update + packaging fixes ready; build 327 and follow-up build 332 packaged; install + real brew pending; post-163 follow-up in §4.14 fixed the first-row loss and transient-prompt leak)
> Started: 2026-12-10 · Last updated: 2026-12-11 00:15
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. The wrapper, extent and late-anchor fixes are ready; the daemon update and packaging fixes are in the working tree.

## 1. Task

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Reproduce the brew shape | A six-row in-place redraw shows one live row on the Ghostty build; the same script passes on Alacritty | done | §4.3, `tmp/nexus-progress-test.rb`, `tmp/brew-nex.png` |
| 2 | Prove the root cause | The dirty report is FULL on every write because the render state is never cleaned | done | §4.4.1-§4.4.3 |
| 3 | Fix the wrapper | `ghostty_render_state_clean` is bound and called at the end of `dirty()`; a 6-row frame reports `Partial` + 6 rows | done | commit `322b9d2`, `crates/nexus-vt-ghostty/src/lib.rs` |
| 4 | Add regression tests | Two wrapper tests and one session test fail on the old code and pass on the fix | done | `dirty_tracking.rs`, `running_frame_covers_every_row_of_an_in_place_redraw` |
| 5 | Run the gate | `scripts/check.sh` exits 0 | done | §8.1 |
| 6 | Package and install | Build 318 passes 19 verifier checks, the archive exists, the installed binary hash matches `dist` | done | §8.1, `/Applications/Nexus Terminal.app` |
| 7 | Real `brew upgrade` smoke test | The installed build shows live progress rows during a real upgrade | not done (reason: needs the next installed build; follow-up) | — |
| 8 | Second layer: bottom-anchored scrolling frame | The `update_extent` bottom-row rule is implemented and the scrolling-frame test covers all six rows; the installed build is rebuilt and the corrected probe/brew are rerun | partial (code + tests done; remaining: rebuild/install, corrected probe, real brew) | §4.4.6-§4.4.8, §4.7, §8.1 |

## 2. Initial repository state

- Branch `main` at `8508faf` (iteration 161) when the iteration started; the worktree was clean.
- Installed build at start: **317**; the packaged macOS build uses `vt-ghostty`
  (`scripts/package-macos.sh:70`).
- User configuration: `vt_engine = "ghostty"`, `running_command_presentation = "persistent_composer"`,
  `max_live_lines = 20000`; Homebrew 7.0.20.
- The debug build was later rebuilt with `--features visual-test-capture,vt-ghostty` because the
  default debug binary is Alacritty.
- Build artifacts were available during the first fix; the user cleaned `target` before the
  second-layer rebuild, so that build is deferred.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-vt-ghostty/src/lib.rs` | FFI bindings and `GhosttyVt::dirty()` | Bind and call `ghostty_render_state_clean` after copying the dirty report | `dirty_tracking.rs` (Clean after consume, 6-row Partial); no sticky FULL |
| `crates/nexus-session/src/ghostty_surface.rs` | Active-block extent, `write_tracked` scroll accounting and completion snapshot | Extend `max` to the post-write bottom row on a scroll; count a scroll as history growth + trim delta (§4.7) | `running_frame_covers_every_row_of_a_scrolling_in_place_redraw`, `scrolling_output_never_steals_rows_above_the_command`, `writing_past_the_scrollback_cap_advances_the_trim_base` |
| `crates/nexus-ui/src/pane.rs` | Live frame sampling, `live_surface_output`, timeline refresh | No change | Live block attaches (`live=true`), rows paint, no stale frame |
| `crates/nexus-session/src/session.rs` | Synchronized-output framer, model worker, `freeze_surface_output` | No change | Frame batching; completion freezes the same rows the live block showed |
| `crates/nexus-terminal/src/projection.rs` | Interaction mode / block lifecycle | No change (`InlinePassthrough` is expected while running) | Not a cause; keep as context |

Pipeline for context:

```
PTY reader → synchronized-output framer (150 ms watchdog) → terminal model (Alacritty/Ghostty)
  → frame request → 60 fps gate → wakeup (capacity 1) → PaneView wakeup handler
  → GPUI frame → PaneView::render → refresh_terminal_surface_frame_for_render
  → active-block frame (Ghostty: active_block_frame_locked) → live_surface_output
  → TimelineViewportPipeline → paint
```

| Hop | Code | What to check |
|---|---|---|
| Parse / sync framing | `session.rs:42, 1517-1548` | fine: brew's 50 ms DEC 2026 frames each advance once |
| Wakeup gate | `pane.rs:6727-6757` | `SynchronizedOutput` is urgent and always repaints; not the cause |
| Live frame sample | `pane.rs:15953-16010` | samples the newest revision at paint; fine |
| Live block attach | `pane.rs:16015` `live_surface_output` | verified `live=true`, `frame.block_id == block.id` |
| **Ghostty extent** | `ghostty_surface.rs:625-660, 761-825` | **defect: FULL damage clamps extent to the cursor row** |
| **Dirty consumption** | `nexus-vt-ghostty/src/lib.rs:1368-1396` | **defect: no `ghostty_render_state_clean` → sticky FULL** |
| Alacritty | `terminal_surface.rs:995-1030` | unaffected (damage taken and reset per advance) |

## 4. Hypotheses and checks

### 4.1 Symptom (final report from the user)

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

### 4.2 What brew actually emits

Homebrew 7's `Library/Homebrew/download_queue.rb` (local install) redraws the download block with:

- `\e[?25l` hide cursor and `\e[?7s\e[?7l` save+disable auto-wrap once;
- every **50 ms** (or when a download resolves): `\e[?2026h`, then for each pending download
  `\r<status> <message>\e[K`, `\n` between rows, then `\e[0G` / `\e[N-1F` (cursor up to the first
  row), then `\e[?2026l`;
- the cursor is therefore parked on the **first bar row**, not on the last row;
- `Tty.width` is read from `$stdin.winsize`; the bar is sized to fit.

So the workload is a *multi-row in-place redraw above the cursor*, wrapped in synchronized output.
A single `\r` line is only the degenerate case.

### 4.3 Reproduction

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

### 4.4 Verified root cause

#### 4.4.1 Mechanism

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

#### 4.4.2 Log evidence (before any change)

`tmp/visual-162-ghostdebug2/application.log` (20 s run, 255 sampled frames):

```
ghostty live block frame start=1 end=3 anchor=1 first_absolute=1 lines=3
    truncated=false cursor=3 dirty_rows=0 dirty_full=true     (249 frames)
```

Screenshot `tmp/visual-162-ghostdebug2/shot.png`: the wrapped Ruby warning plus **one** bar line
(`row1`), while `lines=3` only covered warning rows + the cursor bar row.

#### 4.4.3 Confirmation experiment (now the shipped fix)

Added the missing FFI binding and called `ghostty_render_state_clean(self.render_state)` at the end
of `GhosttyVt::dirty()` (after reading the rows; the state is not reused afterwards). Nothing else
changed. Rerun on the same script:

```
ghostty live block frame start=1 end=8 anchor=1 first_absolute=1 lines=8
    truncated=false cursor=3 dirty_rows=6 dirty_full=false    (every frame)
nexus_ui::pane: running block live output live=true live_lines=8 ... cached_lines=8
```

Screenshot `tmp/visual-162-ghostdebug3/shot.png`: all six bars visible, counters advancing
(`t=6.6s`, rows 1-6, 55-70%). The experiment became the final change (see §6.1); the release-shaped
verification is `tmp/visual-162-fixed/shot.png` (six bars, `t=7.1s`).

#### 4.4.4 Why Ctrl+C makes the bars appear

Completion uses `frame_for_completed_block`, which snapshots `anchor.min..max` from the engine grid
directly and does not depend on the live extent. So the whole block materializes once, frozen at the
last drawn values — exactly what the user sees.

#### 4.4.5 Scope

Any command that rewrites several rows in place above the cursor is affected: brew's download queue,
multi-line `\r` meters, spinners with a status block. A single-line `\r` meter (the cursor row is the
only row) still looked fine, which is why it was not caught earlier. Alacritty is unaffected: it uses
`TermDamage` taken per advance, with no sticky render-state flags.

#### 4.4.6 Second layer: the installed build renders 4 of 6 rows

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

#### 4.4.7 Probe runs: the missing rows are probe artifacts, the staircase is raw mode

The user ran the six probe dialects on the installed build (screenshots `tmp/str-r-1.png` …
`tmp/str-r-3.png`, 09:08 local). The saved block records in
`open-sessions.json` are the ground truth, because they contain the exact frozen rows:

| Block | Command | Frozen rows | What the rows are |
|---|---|---|---|
| `single` | `ruby $R single 6` | 1 | the one `\r` meter row |
| `cpl` | `ruby $R cpl 6` | 2 | `row1` + `probe-done` |
| `sync` | `ruby $R sync 6` | 2 | `row1` + `probe-done` |
| `cuu` | `ruby $R cuu 6` | 2 | `row1` + `probe-done` |
| `slow` | `ruby $R slow 6` | 6 | `row1`, `probe-done`, one blank, `row4`–`row6` |
| `tall` | `ruby $R tall 6` | 44 | 28 filler lines as one continuous staircase, `row1`, `probe-done` |

**Artifact 1: the old probe printed its summary inside the block.** It printed
`"\nprobe-done …"` while the cursor was parked on `row1` (the first row of the meter). In every
mode except `slow` the summary landed on `row2` and the cursor stopped there, so
`update_extent`/completion legitimately ended the block on the summary row: rows 3–6 were never part
of the block. In `slow` the screen had room for `row4`–`row6` *below* the summary, so they remained
visible as stray terminal rows outside the block. That is exactly the `row1, summary, blank, 4–6`
picture in `str-r-1.png`; it is not a hole and not the product.

**Artifact 2: the `tall` staircase is the probe's own raw mode.** The old probe called
`$stdin.raw!` *before* it printed the prologue and the filler lines. Raw mode clears `OPOST`, so the
line discipline no longer expands `\n` to CR/LF; libghostty-vt's `Terminal.linefeed` deliberately
moves down and keeps the column (it also has a `linefeed` mode that adds the carriage return, which
is off unless a program enables it). The stored rows match this arithmetic exactly:

| Observation | Value |
|---|---|
| `probe mode=tall pty=128x32 rows=6` | 33 characters |
| first filler row starts at column | 33 |
| print `filler` (6) → next `filler 01` starts at | 39 |
| 60-character filler rows | start at 39, 99, 31 (after wrap), 91, 23, … — +60 each, modulo 128 |

When the terminal wraps, the engine sets `wrap=true` on the row that continues and
`wrap_continuation=true` on the next row (`src/terminal/Screen.zig:3847`, `src/terminal/c/row.zig`).
`GHOSTTY_ROW_DATA_WRAP = 1` is the first flag — the same convention as `StyledLine.wrapped` — and the
stored `tall` preview marks exactly the rows that wrapped. **The `wrapped`-flag hypothesis is
therefore ruled out**; the staircase is not a reflow bug, it is the probe's text laid out by a
terminal that had `OPOST` off.

What does remain true from the probe:

- The engine cursor is correct in every mode: `cpr_after = 9;1`, `14;1`, `19;1`, `24;1`, `27;1`
  (and `cpr_before` on the current cursor row), so `CSI N F` / `CSI N A` and DEC 2026 are handled.
- `single` (control) keeps its one row, as expected.
- Therefore the probe screenshots cannot be used to count live rows; only a run with the summary
  below the block can.

#### 4.4.8 The real brew layer: a scrolling frame carries no usable damage

The two interrupted `brew upgrade` blocks in `open-sessions.json` are the real-world evidence:

| Block | Rows | Tail of the frozen output |
|---|---|---|
| `brew upgrade` (interrupted) | 167 | the `==> Fetching downloads for: …` list, wrapped at 128, then `q^C^C` |
| `brew upgrade` (interrupted) | 160 (total 293) | the same list, then `^C`, `One sec, cleaning up...` |

The progress bars are **not in either block at all**. After the fetch list the cursor is on the
bottom row of the 31/32-row PTY; brew then draws its six-row progress block there, so the last rows
of every frame force the screen to scroll. A scroll makes the render state report `dirty = FULL`
(the library rebuilds every captured row and sets all row dirty bits, but the session maps `FULL`
to "no rows"), and `update_extent` deliberately ignores damage rows whenever
`scrolled_rows > 0`. The extent therefore only ever grows from frames that did **not** scroll.
With the block starting three or four rows above the bottom, the rows that fit before the first
scroll (four of six) are the ones the user sees; the rest never enter `max_absolute_line`, so they
are absent from the live frame *and* from the completion snapshot (which clamps to the same
extent). That is the brew freeze.

One metric needs a correction: the `output_lines=4` line in the 05:55Z log is the **resident
preview** length; the block record itself had `output_total_lines=8` (six progress rows plus the
four traceback lines Ruby printed on Ctrl+C). It reports the preview, not the whole block.

### 4.5 Second-layer hypotheses

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H9 | The block's last row is the bottom PTY row, so a frame's final `\n` scrolls the screen; on a scroll `update_extent` deliberately ignores damage rows and takes only the cursor, so `max_absolute_line` stops at the cursor and the rows below never enter the extent | `tall`/brew modes lose rows, `single` and a block with free rows below keep all; `scroll_events` > 0 during the run | The saved brew blocks contain the fetch list but no progress rows; the cursor sits on the bottom row; the next pane sample shows scroll events | supported |
| H10 | DEC 2026 is not recognized (`synchronized=0`), so a frame arrives as several advances and samples land mid-frame; partial frames keep re-clamping the extent | `sync` worse than `cpl`; DSR cursor row changes between samples within a frame | `cpr_after` is on the first bar row in every mode; `sync` and `cpl` behave the same | rejected |
| H11 | Rows that scroll into history are filtered out of `dirty_rows()` (`viewport_y >= 0`), so after a scroll the extent loses the top rows even though the completion snapshot could still read them | missing rows are the **top** ones; `scrollback > 0`; DSR is correct | No top-row loss is visible; the missing rows are below the cursor | rejected as primary |
| H12 | `CSI N F` (CPL) vs `CSI N A` (CUU) land differently in libghostty-vt, moving the parked cursor one row off and changing which rows are rewritten | `cuu` keeps six rows while `cpl` loses rows (or vice versa) | `cuu` and `cpl` are identical once the summary artifact is removed | rejected |
| H13 | `output_lines=4` is the capture/preview record, not the live frame; the UI may be right and only the frozen record is truncated | visible rows during the run differ from the frozen block; labels show different counts | `output_lines` is the resident preview (4); the block total was 8 | partially true (metric only) |

Verdicts after the probe and the source study:

- **H9 — supported.** It is the only hypothesis that explains the real brew blocks: the progress
  rows never enter the frozen output because every frame that draws them scrolls.
- **H10 — ruled out.** DEC 2026, `CSI F` and `CSI A` all leave the engine cursor exactly on the
  first bar row (`cpr_after=…;1`); `sync` and `cpl` behave the same.
- **H11 — ruled out as the primary cause.** No top-row loss is visible; the missing rows are below
  the cursor.
- **H12 — ruled out.** `cuu` and `cpl` are identical once the summary artifact is removed.
- **H13 — partially true for the metric only.** `output_lines` reports the resident preview (4),
  while the block total was 8; it does not explain the missing live rows.
- **The `wrapped`/reflow hypothesis (added later) — ruled out.** See §4.4.7; the flags are correct
  and match `GHOSTTY_ROW_DATA_WRAP` semantics.

### 4.6 Probe script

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

### 4.7 Second-layer fix (implemented)

The precise gap was in `update_extent` (`crates/nexus-session/src/ghostty_surface.rs`): on a scroll
the extent was allowed to grow only from the cursor, although a scroll proves that the write reached
the bottom row. The implemented rule:

```rust
// A write that scrolled necessarily reached the bottom row. A bottom-anchored in-place frame
// (Homebrew's six-row download queue) scrolls while it rewrites its own rows and then parks the
// cursor back on the first one; the cursor alone stops at the top of the frame.
if scrolled_rows > 0 {
    let bottom = trimmed_total
        .saturating_add(i64::try_from(history).unwrap_or(i64::MAX))
        .saturating_add(i64::from(self.vt.rows()).saturating_sub(1));
    max = max.max(bottom);
}
```

Two findings changed the original plan:

1. **The planned `!damage_full` guard would have made the rule dead code.** A scroll changes the
   viewport pin, which forces the render state to `FULL`; the new wrapper test
   `scrolling_write_reports_full_damage` pins that. The rule therefore keys only on
   `scrolled_rows`.
2. **`scrolled_rows` was always 0 on a scroll.** `write_tracked` tracked the bottom row in
   `GHOSTTY_POINT_TAG_SCREEN`, which is absolute (history included), so a scroll does not move it;
   the value it returned was the *trim* delta. The fix counts a scroll as
   `(history_after - history_before) + tracked_delta`, and treats a vanished tracked row
   (page-granular eviction) as evidence of a scroll. Trim accounting keeps its previous formula, so
   `trimmed_total` behaviour is unchanged.

Why the bottom row and not the whole viewport: the old "fold the viewport" bug made a short block
own every blank row to the bottom. The bottom row is different — a scroll proves the frame wrote
through it. `min` keeps the existing rule (`scrolled_rows == 0`), which avoids adopting the fetch
list as the block's start.

Validation added: `running_frame_covers_every_row_of_a_scrolling_in_place_redraw` fills the
viewport, writes a six-row in-place frame that scrolls five rows and parks the cursor back on the
first row, and asserts that both the live frame and the completed block contain all six rows. It
fails without the extent rule.

Still pending for the iteration: rebuild/install the packaged app, rerun the corrected probe and run
one real `HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade`.

Probe changes already made (diagnostic only, no product code):

- The prologue and fillers are printed **before** `raw!`, so the tty keeps `OPOST`/ONLCR.
- The exact tty state is captured with `stty -g` and restored in an `ensure` block, so an
  interrupted run cannot leave the shell in raw mode.
- The summary is printed below the block (`ESC[0G ESC[6B`) and includes `cpr_live`.
- `tmp/nexus-progress-test.rb` still prints `DONE` inside the block on exit; do not use its final
  rows as evidence for the extent. The probe above is the authoritative one.

### 4.8 Hypotheses: what was ruled out

| # | Hypothesis about the cause | How checked | Result | Conclusion |
|---|---|---|---|---|
| H1 | `Output` wakeups dropped by the tail gate | Code path + log | brew sends `SynchronizedOutput`, which is always urgent | not the cause |
| H2 | Running block not attached to the live surface | Pane log | `live=true`, matching `block_id` | rejected |
| H3 | Empty `changed_rows` delta leaves a stale prepared row | Ghostty frame log | `changed_rows = None` (full replace); the UI had 8 live lines | not the cause |
| H4 | Ghostty damage reporting miss for in-place writes | Dirty report + frame extent | damage is reported, but its consumption is wrong (sticky FULL) | **confirmed** (in a stronger form) |
| H5 | Live frame too expensive at brew scale | Frame size / cadence | 3 rows painted at 20 Hz | not the cause in this repro; scale question remains |
| H6 | Output store / capture stalls the model | Model revision / cadence | frames advanced at 20 Hz and revisions changed | rejected |
| H7 | Presentation/vsync stalls | Repaint observation | the visible single row did repaint | rejected |
| H8 | Brew changes cadence per terminal | Same bytes on Ghostty/Terminal | identical script output | rejected |

### 4.9 Previously open questions (answered)

1. Reproduced on **317** release: yes, `tmp/brew-nex.png`.
2. Engine/layout: `ghostty`, `persistent_composer`, `max_live_lines = 20000`.
3. View position: bottom (only one bar rendered; the rest never reached the frame, so scrolling is irrelevant).
4. The defect reproduces in a deterministic synthetic run; no display/vsync dependency.
5. Screen recording is no longer needed for diagnosis; keep one for the before/after record.

### 4.10 Completion-shape experiments (manual test follow-up)

The installed build **324** (packaged after `b8af7da`) shows six live rows for both scripts. The
rows missing at completion are a **probe artifact**, not a product defect:

- `nexus-render-probe.rb` left the block with `CSI 6 B`. Ghostty's `cursorDown`
  (`Terminal.zig:2561`) clamps at the bottom margin and **never scrolls**, so from the first row it
  lands on the last bar and the summary overwrites row6. `linefeed` (`Terminal.zig:2530`) is the
  operation that scrolls.
- `nexus-progress-test.rb` printed `DONE` on the row after the first bar, i.e. *inside* the block.
  `frame_for_completed_block` ends the block at `prompt_absolute_line - 1`
  (`ghostty_surface.rs:552-559`); rows below the prompt are not block output, so the block ended at
  `DONE`.
- Ctrl+C: Ruby 2.6's `IO#raw!` takes **no arguments** and always clears `ISIG`; `raw!(intr: true)`
  is silently ignored (verified with `stty -a`: `-isig`). The probe therefore turned the Ctrl+C
  byte into program input and never saw `SIGINT`. `stty raw -echo isig` keeps `ISIG` on; with it the
  harness Ctrl+C interrupts the probe (`interrupted`, `Interrupt` backtrace, rows preserved). A
  cooked-mode control (`sleep 30`) was interrupted through the same key path, so the product's
  interrupt path is correct.

Controlled session experiments (all in `ghostty_surface.rs`):

| Shape | Completed frame | Verdict |
|---|---|---|
| Probe as written (`CSI 6 B` + summary) | rows 1-5 + summary | row6 overwritten by the summary; probe artifact |
| Progress script as written (`\nDONE` on row2) | row1 + `DONE` | the prompt clamp ends the block at the summary; rows below are outside the block by design |
| Corrected shape (six line feeds, then summary) | all six rows + summary | **product correct**; new regression test |

Verified with the corrected probes on the debug build (`target/debug/nexus-terminal`: the same
product code as build 324, plus the temporary trace):

| Run | Live frame | Completed block |
|---|---|---|
| `nexus-progress-test.rb full 12` | six rows | six rows + `DONE full after 12.0s`, exit 0 |
| `nexus-render-probe.rb sync 8` | six rows | six rows + `probe-done …` |

The old shapes still reproduce the artifact: `CSI 6 B` lands on the last bar, and `\nDONE` from the
first row overwrites row2. Both match Ghostty's `cursorDown`/`linefeed` semantics; they are not
Nexus block-clamp defects.

New regression: `completed_frame_keeps_every_row_when_the_summary_is_below_the_block`.

Probe fixes (local `tmp/`, not committed): both scripts leave the block with line feeds instead of
`CSI B`, so the summary is printed below the last bar; the render probe enters raw mode with
`stty raw -echo isig` so Ctrl+C still delivers `SIGINT`.

### 4.11 First output rows swallowed by a late block anchor (packaged daemon)

The packaged build (daemon backend, `pty=128x32`) still dropped the first rows of every block:
`seq 1 40` started at `2`, `full 20` at `row3`, `sync 8` at `row2`, and `tall 20` in the middle of
the wrapped `Fetching downloads` line. The temporary `nexus::diag162` logs (removed before the
commit) showed why:

| Block | `begin` cursor | last trusted prompt | anchor | completed frame |
|---|---|---|---|---|
| `seq 1 40` | 1 | 0 | 2 | start 2, first `2` (39 lines) |
| `full 20` | 43 | 41 | 44 | start 44, first `row3` (5 lines) |
| `sync 8` | 51 | 49 | 52 | start 52, first `row2` (6 lines) |

`begin_block` anchored at `cursor + 1`, assuming the cursor was still on the prompt/command row.
The composer writes the command into the shell's line editor, so by the time the semantic
projection creates the block the echo and the first output rows have already scrolled the cursor
down. The trusted `C` marker could not correct it: the submit floor was already `cursor + 1`, and
`reanchor` only moves the anchor down (`candidate.max(floor)`).

Fix: `GhosttySurfaceState::last_prompt_absolute_line` records every trusted `OSC 133;A` prompt.
`begin_block` anchors at `prompt + 1` (the first output row) and uses the same row as the floor.
The `C` marker can still move the anchor down for shells that echo the command on a separate line.
The prompt row is consumed when the block starts, so a queued command submitted before the next
`A` marker falls back to the cursor instead of reusing a stale row. It is also invalidated on
resize (absolute ids rebased) and when it falls below the trim base. This keeps the Warp-style
block chrome: the prompt/echo row is never output, and the completion clamp still ends the block
at the next prompt.

Verified on the daemon backend at `pty=128x31` (`--daemon`, two commands):

- `seq 1 40` → 40 stored lines, first `1`;
- `sync 8` → 10 stored lines: the Ruby warning (2), `probe mode=…`, `row1`…`row6`, `probe-done`.

Regression tests: `block_keeps_the_first_output_row_when_begin_runs_after_the_echo`,
`block_keeps_the_prompt_out_when_the_marker_precedes_the_echo`.

The packaged run also exposed a separate operational trap: the GUI attached to a daemon started
at 08:52 while the installed daemon binary was from 19:31. The client compares only semver and
protocol, so an old daemon survives an app update and masks the session fixes. The daemon was
stopped for the test; a build-id/started-at staleness check is the follow-up (client-server parity
with Rex).

### 4.12 Daemon update detection (client/server parity)

The packaged test exposed a second, operational defect: the GUI attached to a daemon process that
started at 08:52 while the installed daemon binary was from 19:31. `DaemonInspection::is_outdated`
compared only the protocol and the semver, and both were `4` / `0.1.159`, so the old process
survived the app update and masked every session fix. Rex avoids this by versioning its server
bundle and starting the matching build.

Fix: `DaemonInspection` now carries the daemon's `started_at_unix_ms` (already present in
`Welcome` and `ServerStatus`, so no protocol change). A same-version daemon is outdated when it
started before the installed daemon binary's mtime. The GUI keeps its `ReplaceOutdated` policy
(stop and respawn, then restore the daemon-owned layout); the CLI keeps `IdleOnly` and refuses to
kill a busy daemon. The retirement logs `retiring an outdated daemon (older protocol, version, or binary)` with
the pid, start time and version. The pure predicate is pinned by
`daemon_started_before_the_installed_binary_is_outdated`.

This is deliberately the smallest correct check: it cannot downgrade a daemon that started after
the installed binary, and it does not require a new wire field. A build-id field can replace the
mtime heuristic later if package installers ever preserve mtimes.

### 4.13 Non-interactive packaging

`scripts/package-macos.sh` called `prepare-cactus-needle.sh` unconditionally, so a default package
(the `cactus` feature is off) still asked the Cactus license question and could acquire the
optional runtime. The call is now gated by `bundle_feature_enabled cactus`, and the helper is
invoked with `NEXUS_CACTUS_NONINTERACTIVE=1` and stdin from `/dev/null`. With the feature off,
packaging never probes, prompts or stages the runtime; with it on, a missing cache prints the
explicit `NEXUS_ACCEPT_CACTUS_LICENSE=1` setup command and the build continues without local
command tips.

### 4.14 Trusted `C` boundary and the first output rows (post-163 follow-up)

Field report after build 331: roughly one command in ten lost one or two first output rows
(`ping` showed `seq=1` first, `PWD` sometimes froze with no body), and the first block of a fresh
pane could contain Powerlevel10k's transient prompt line (`❯ pwd`) as its first output row.

Reproduced on the real profile: Powerlevel10k with `TRANSIENT_PROMPT=always`, a two-line prompt and
the managed `.zshenv` integration, with an isolated Nexus data directory and `HISTFILE` redirected
out of the user's history. A temporary `nexus::diag164` trace (removed before the commit) recorded
the begin anchor, the trusted `A` row, the `C` cursor, the extent and the frozen range. Three runs
of eight commands were enough to capture both shapes:

| Run / block | `begin` cursor | last `A` | anchor/floor | `C` cursor | min before freeze | frozen frame |
|---|---|---|---|---|---|---|
| r1 first `pwd` (old) | 2 | none | 3 | 2 | 3 | start 3, end 2 → **0 lines** |
| r2 first `pwd` (old) | 2 | 0 | 1 | 2 | 1 | first `❯ pwd`, then the path |
| clean run (new) | 2 | 0 | 1 | 2 | 2 | first `/Users/user/Dev/terminal_warp2` |

Mechanism:

1. `A` is the **first** prompt row. On a two-line prompt the input line sits lower, so `prompt + 1`
   is inside the prompt; the old confirmation kept the earlier minimum and folded `❯ pwd` into the
   block.
2. The first command after startup can be submitted before any trusted `A` (instant prompt), so
   `begin_block` falls back to `cursor + 1`. When a transient prompt redraw puts the real output row
   above that fallback, `absolute = candidate.max(floor)` refuses to move up and the block starts
   below its own first row. The completion clamp then produced `start > end`, and `pwd` had no body.
3. Windows ConPTY is the opposite case: `C` can arrive before the echoed rows, so the submit floor
   is still required there.

Fix (ADR-0072):

- On Unix, the cursor at trusted `OSC 133;C` is the first output row. Confirmation sets
  `absolute_line` to that cursor without clamping and resets the block minimum to it, so prompt
  chrome above `C` never enters the frozen body.
- The surface carries `boundary_clamps_to_submit_floor`; `spawn_session` sets it from
  `markers_precede_screen_rows(pane_kind)`. Only Windows ConPTY local shells keep the submit floor.
- The pre-`C` anchor remains a guess for the running frame; `C` corrects the extent before the
  command writes its first output row.

Verification:

- three fresh real-profile runs × eight commands after the fix: every `pwd` block stores exactly one
  line, every `seq 1 6` stores six, no `❯`/prompt chrome in any block, no zero-line block;
- `nexus-session` with `vt-ghostty`: 97 tests pass, including
  `unix_confirmed_boundary_can_move_above_the_submit_anchor`,
  `confirmed_boundary_drops_the_transient_prompt_from_a_multi_line_prompt`,
  `unix_marker_can_move_above_the_submit_anchor`; the ConPTY tests now enable the floor explicitly;
- the temporary trace is removed from the diff.

## 5. Work plan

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
- [x] Trace the first-row loss on the packaged daemon backend; anchor the block at the last
  trusted `A` prompt row instead of `cursor + 1`.
- [x] Retire a same-version daemon that started before the installed binary (GUI
  `ReplaceOutdated`, CLI `IdleOnly`).
- [x] Keep packaging non-interactive and skip the Cactus runtime unless the feature is enabled.
- [ ] Real `brew upgrade` smoke test on the installed build — follow-up.
- [x] Study libghostty-vt 1.0.2 sources in a temp checkout: `wrap`/`wrap_continuation`,
  `Terminal.linefeed`, render-state FULL-on-scroll, `ghostty_render_state_clean`.
- [x] Explain the probe screenshots: summary-inside-block clamp and raw-mode staircase are probe
  artifacts; the `wrapped` flag is correct.
- [x] Identify the remaining brew cause: a scrolling frame reports FULL and `update_extent` drops
  every damage row, so bottom-anchored progress rows never enter the extent.
- [x] Fix the probe (cooked prologue, exact tty restore, summary below the block).
- [ ] Implement the `update_extent` bottom-row rule, add the scrolling-frame session test, run
  `scripts/check.sh`, rebuild and re-test brew. Deferred until the user allows another build.

## 6. Decisions, risks, must-not-break

### 6.1 Decisions implemented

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
6. **Extend the extent to the post-write bottom row on a scroll — done.** The rule fires only when
   `scrolled_rows > 0`; it never folds the whole viewport in and never changes `min`. The
   scrolling-frame session test fails on the old code and passes now.
7. **Make `scrolled_rows` truthful — done.** A scroll is now counted from the scrollback growth plus
   the tracked-row (trim) delta; a vanished tracked row counts as a scroll. `trimmed_total` keeps the
   previous formula, so no trim behaviour changed in this iteration.
8. **Do not gate the rule on `!damage_full` — decided from evidence.** A scroll is reported as
   `FULL` (new wrapper test), so that guard would disable the fix. The scroll flag alone is the
   correct discriminator.

### 6.2 Risks / must not break

- Row-memo invalidation (`invalidate_damage`) now sees real partial rows; FULL still happens on
  resize/reflow and clears context via `sync_context`.
- Do not gate repaints by scroll position; keep `SynchronizedOutput` urgent.
- Alternating screen, selection, search, Windows/Linux (ConPTY + same Ghostty build) unaffected.
- No change to completion snapshots; bars must stay frozen after completion.

## 7. Open questions

- **Is the installed build fixed?** The code and tests are done (§4.7); the packaged app still has
  to be rebuilt and installed, then the corrected probe (`sync` with free rows and `tall` at the
  bottom) rerun before claiming the defect closed. Cautious option: verify on the debug build first
  and keep the release packaging as the last step.
- **When can the real brew test run?** `HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade` on the next installed
  build, keeping the pane performance sample; there is no automated substitute for the real queue.
  Cautious option: run it on a disposable formula set, not the user's full upgrade queue.
- **Do we need to explain `terminal_wakeup_synchronized=0`?** It stays 0 while DEC 2026 markers are
  emitted; it is not needed for the fix. Cautious option: leave it as a metric and do not change the
  framer unless a frame defect reproduces.

## 8. Verification log

### 8.1 Executed checks

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-10 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` | passed | 2 new tests + the conformance corpus |
| 2026-12-10 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty running_frame_covers_every_row` | passed | fails on the pre-fix code |
| 2026-12-10 | `python3 scripts/visual_test.py ... --command ".../nexus-progress-test.rb full 12"` on a Ghostty build | passed | six bars live in `tmp/visual-162-fixed/shot.png` |
| 2026-12-10 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` | passed | adds `scrolling_write_reports_full_damage`; 5 unit + 2 conformance + 3 dirty tests |
| 2026-12-10 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty` | passed | 92 tests, including the new scrolling-frame and scrollback-cap regressions |
| 2026-12-10 | `scripts/check.sh` | passed | `CHECK_EXIT=0` after the second-layer changes; 82 `test result: ok` lines |
| 2026-12-10 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty` | passed | 93 tests, including the corrected-completion regression |
| 2026-12-10 | `python3 scripts/visual_test.py ... --command ".../nexus-progress-test.rb full 12"` | passed | live `tmp/verify-full/initial.png` and completed `tmp/verify-full/done.png`: six rows + `DONE`, exit 0 |
| 2026-12-10 | `python3 scripts/visual_test.py ... --command ".../nexus-render-probe.rb sync 8"` | passed | live `tmp/verify-sync/initial.png` and completed `tmp/verify-sync/done.png`: six rows + `probe-done` |
| 2026-12-10 | `python3 scripts/visual_test.py ... --command "sleep 30" --input key:ctrl-c` | passed | block shows `3.48 s · interrupted`; the app's interrupt path works in cooked mode |
| 2026-12-10 | `python3 scripts/visual_test.py ... --command ".../nexus-render-probe.rb sync 30" --input key:ctrl-c` | passed | after `stty raw -echo isig` the probe is interrupted (`Interrupt` backtrace, six rows preserved) |
| 2026-12-10 | `scripts/check.sh` (after removing the trace) | passed | `CHECK_EXIT=0`; 82 `test result: ok` lines |
| 2026-12-10 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty` | passed | 95 tests, including the two late-anchor regressions |
| 2026-12-10 | `python3 scripts/visual_test.py --daemon ...` (debug app + daemon, pty 128x31) | passed | `seq 1 40` 40 lines first `1`; `sync 8` 10 lines starting with the Ruby warning |
| 2026-12-10 | `scripts/check.sh` (final, after the late-anchor fix) | passed | `CHECK_EXIT=0` |
| 2026-12-10 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-client --lib` | passed | 18 tests, including `daemon_started_before_the_installed_binary_is_outdated` |
| 2026-12-10 | `bash -c ... bundle_feature_enabled cactus` | passed | `cactus` is off by default and on only when `NEXUS_BUNDLE_EXTRA_FEATURES` names it; packaging skips the license probe when off |
| 2026-12-10 | `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; build 0.1.159 (327); 19 verifier checks; no Cactus/license prompt |
| 2026-12-10 23:40 | real-profile repro, 3 runs × 8 commands (debug app + daemon, p10k transient prompt) | passed after fix | before: first `pwd` 0 lines and `❯ pwd` in the body; after: every `pwd` 1 line, every `seq 1 6` 6 lines, no chrome |
| 2026-12-10 23:45 | `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty --lib` | passed | 97 tests, including the Unix boundary/minimum-reset and the ConPTY floor regressions |
| 2026-12-10 23:52 | `scripts/check.sh` | passed | `CHECK_EXIT=0` after the trusted-boundary change (`tmp/check-162-followup2.log`) |
| 2026-12-11 00:15 | `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; build 0.1.159 (332); 19 verifier checks; no Cactus prompt |

## 9. Step log

- 2026-12-10 — Reproduced the one-row brew block on the Ghostty build; traced it to the missing
  `ghostty_render_state_clean`; added the binding, the two wrapper tests and the session test;
  `scripts/check.sh` green; packaged build 318 and installed it. Commit `322b9d2`.
- 2026-12-10 — Installed build 318 still showed four of six rows. Recorded the log facts and the
  six-dialect probe; commit `b21aaac`.
- 2026-12-10 — Re-read the probe screenshots against `open-sessions.json` and the official
  libghostty-vt 1.0.2 sources: the missing rows are the old probe's summary clamp and the `tall`
  staircase is its raw-mode output; the real second layer is the scrolling-frame extent. Commit
  `3e2bcda`.
- 2026-12-10 — Restructured this worklog to the nine mandatory iteration sections (Task, Initial
  repository state, Code map, Hypotheses and checks, Work plan, Decisions, Open questions,
  Verification log, Step log); content preserved, internal references renumbered.
- 2026-12-10 — Implemented the second layer: extend the extent to the post-write bottom row on a
  scroll, and fix `write_tracked` so a scroll is actually reported (history growth + trim delta).
  Added `running_frame_covers_every_row_of_a_scrolling_in_place_redraw`,
  `writing_past_the_scrollback_cap_advances_the_trim_base` and
  `scrolling_write_reports_full_damage`; the crate suites and `scripts/check.sh` pass.
- 2026-12-10 — Manual test on installed build **324** (packaged after `b8af7da`): six live rows
  confirmed. The rows missing at completion were reproduced in session experiments and traced to
  the probes, not the product: `CSI B` clamps at the bottom (Ghostty `cursorDown`), and the
  progress script printed `DONE` inside the block, so the prompt clamp ended the block there.
  Added `completed_frame_keeps_every_row_when_the_summary_is_below_the_block`.
- 2026-12-10 — Fixed both probes to leave the block with line feeds, then found the Ctrl+C
  failure: Ruby 2.6's `IO#raw!` ignores `intr:` and always clears `ISIG`, so the probe consumed the
  Ctrl+C byte instead of receiving `SIGINT`. `stty raw -echo isig` fixes it; the same key path
  interrupts a cooked `sleep 30`, proving the product side is correct. Verified the corrected
  probes in the visual harness: `full 12` and `sync 8` keep all six rows live and at completion.
- 2026-12-10 23:55 — Post-163 field report: flaky first 1-2 output rows and a transient prompt
  line in the block. Reproduced on the real Powerlevel10k profile; the temporary `diag164` traces
  showed `C` at the true output row while the submit floor sat below it and the minimum kept the
  prompt row. Made the Unix `C` cursor authoritative, reset the block minimum at confirmation, and
  kept the submit floor only when the backend declares marker-before-rows (ConPTY). Three fresh
  runs store every block correctly; ADR-0072, tests and docs updated.
- 2026-12-10 — Packaged diagnostic run (daemon backend, `pty=128x32`): `seq 1 40` started at `2`,
  `full 20` at `row3`, `sync 8` at `row2`. The `nexus::diag162` logs showed `begin_block` anchoring
  at `cursor + 1` after the echo had already advanced the cursor, so the first output rows fell
  below the submit floor. Anchored the block at the last trusted `A` prompt row (`prompt + 1`);
  added the late-anchor and early-marker regressions; verified on the daemon backend at 128x31
  (`seq 1 40` 40 lines first `1`; `sync 8` 10 lines including the service line and all six rows).
- 2026-12-10 — Added the client/server update check (daemon start time vs installed daemon binary
  mtime; GUI `ReplaceOutdated`, CLI `IdleOnly`) and made packaging skip the Cactus probe unless the
  feature is enabled. `scripts/check.sh` is green, `nexus-client` tests pass, and
  `./scripts/package-macos.sh` produced build 0.1.159 (327) with 19 verifier checks and no Cactus
  prompt.
- Next: install build 327 with the old daemon stopped, launch once, rerun the probes and one real
  `HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade`.

### 9.1 References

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
  `crates/nexus-session/src/ghostty_surface.rs` (`running_frame_covers_every_row_of_an_in_place_redraw`,
  `running_frame_covers_every_row_of_a_scrolling_in_place_redraw`,
  `writing_past_the_scrollback_cap_advances_the_trim_base`).
- `GhosttyRenderStateRowId` / `GHOSTTY_RENDER_STATE_ROW_DATA_ID` (`render.h`) is the stable row
  identity that could replace the `trimmed_total + screen_y` arithmetic in a later iteration; Rex
  embeds the same libghostty-vt 1.0.2 ABI (see the iteration report follow-up).
- Evidence: `tmp/brew-nex.png`, `tmp/brew-ghostty.png`, `tmp/brew-terminal.png`,
  `tmp/visual-162-ghostdebug2/`, `tmp/visual-162-ghostdebug3/`, `tmp/visual-162-fixed/`,
  `tmp/nexus-progress-test.rb`, `tmp/nexus-render-probe.rb`, `tmp/str-r-1.png`…`str-r-3.png`,
  `~/Library/Application Support/dev.nexus.NexusTerminal/open-sessions.json`.
- Source checkout used for the semantics (downloaded release tarball, not part of the repo):
  `libghostty-vt-1.0.2.tar.gz` from `release.files.ghostty.org/libghostty-vt/1.0.2/`;
  `src/terminal/Screen.zig:3847` (`wrap`), `src/terminal/c/row.zig:22-28`,
  `src/terminal/render.zig:988-1000, 1403` (FULL on any dirty flag/scroll),
  `src/terminal/render.zig:1488` (`clean` clears global and row flags),
  `src/terminal/Terminal.zig:2530` (`linefeed` keeps the column unless LNM is set).
