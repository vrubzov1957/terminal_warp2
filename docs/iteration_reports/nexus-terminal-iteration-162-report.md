# Iteration 162 report: live multi-row progress bars on the Ghostty backend

**Project:** Nexus Terminal · **Date:** 2026-12-10 · **Working document:**
`docs/working/nexus-terminal-iteration-162-working.md`

## Status

**PARTIAL**

Both code layers are fixed, pinned by tests and shipped in build **324**. The packaged daemon
test then exposed a third, independent defect: every block dropped its first output rows because
the block was anchored at `cursor + 1` after the echo had already scrolled the cursor down. That
is fixed by anchoring at the last trusted `OSC 133;A` prompt row (`prompt + 1`); build **327**
contains that fix plus the two operational fixes and is ready to install. The real `brew upgrade`
smoke test remains. The manual follow-up also traced the earlier row loss and
the unreliable Ctrl+C to the diagnostic probes, not the product. Two operational fixes are
included: the GUI now retires a same-version daemon that started before the installed binary, and
packaging no longer prompts for the optional Cactus runtime unless its feature is enabled (see the
follow-up sections). A post-163 follow-up then fixed the remaining flaky first-row loss and the
transient-prompt leak; the trusted `C` boundary is now authoritative on Unix (ADR-0072).

The first defect — a missing render-state acknowledgement in the Ghostty wrapper — explained the
original one-row freeze and is fixed. The packaged build test then showed a **second layer**: on a
bottom-anchored block the first frame scrolls, the render state reports `FULL` (so the session
discards per-row damage), and `update_extent` ignored damage whenever `scrolled_rows > 0`; the
extent stopped at the rows that fit before the first scroll. That layer is now fixed too:
`update_extent` extends the extent to the post-write bottom row on a scroll, and `write_tracked`
now actually reports a scroll (it previously returned the trim delta, which is 0 on a scroll below
the scrollback cap). Two session tests and one wrapper test pin the behaviour. Build **324** (packaged after
`b8af7da`) contains both layers; the corrected probes keep all six rows live and at completion.
Details: working document §4.7, §4.10 and §8.1.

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
6. **Second layer: bottom-anchored scrolling frame** — **done and installed**.
   `update_extent` now extends `max` to the post-write bottom row when `scrolled_rows > 0`, keeping
   `min` and the completion clamp unchanged. `write_tracked` counts a scroll as
   `(history_after - history_before) + tracked_delta`, so the rule fires; the tracked-row delta alone
   was the trim count and stayed 0 below the cap. The planned `!damage_full` guard was dropped after
   `scrolling_write_reports_full_damage` showed that a scroll is always `FULL`. New tests:
   `running_frame_covers_every_row_of_a_scrolling_in_place_redraw`,
   `writing_past_the_scrollback_cap_advances_the_trim_base`,
   `scrolling_write_reports_full_damage`.
7. **Documentation** — **done**. This report, the working document and the changelog entry.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-vt-ghostty/src/lib.rs` | modified | FFI binding for `ghostty_render_state_clean`; acknowledge a consumed dirty frame in `dirty()` so FULL does not stick. |
| `crates/nexus-vt-ghostty/tests/dirty_tracking.rs` | new | Dirty-state consumption and six-row in-place redraw regressions. |
| `crates/nexus-session/src/ghostty_surface.rs` | modified | Second layer: bottom-row extent on a scroll, truthful scroll accounting in `write_tracked`, the in-place/scrolling-frame regressions, and the late-anchor fix (`last_prompt_absolute_line`; block starts at `prompt + 1`). |
| `crates/nexus-client/src/lib.rs` | modified | Same-version daemon staleness: compare the daemon's `started_at_unix_ms` with the installed daemon binary's mtime; the GUI retires it (`ReplaceOutdated`), the CLI stays idle-only. |
| `scripts/package-macos.sh`, `scripts/prepare-cactus-needle.sh` | modified | Packaging is non-interactive and skips the Cactus/Needle probe unless the `cactus` feature is enabled. |
| `docs/working/nexus-terminal-iteration-162-working.md` | new | Research record, evidence and the verified fix. |
| `docs/iteration_reports/nexus-terminal-iteration-162-report.md` | new | This report. |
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
- **The extent keys on `scrolled_rows`, not on `damage_full`.** A scroll forces a `FULL` report
  (verified by the new wrapper test), so the original `!damage_full` guard would have disabled the
  fix. `scrolled_rows` is the discriminator; the rule still never folds the whole viewport in.
- **Fix the scroll signal at its source.** Returning the trim delta as "rows scrolled" was wrong for
  every scroll below the scrollback cap. The session now adds the scrollback growth and treats a
  vanished tracked row (page-granular eviction) as a scroll, while leaving `trimmed_total`
  accounting on its previous formula.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` | passed | 2 new tests + the conformance corpus; CI runs this on macOS/Linux/Windows |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty running_frame_covers_every_row` | passed | new session regression (fails on the pre-fix code) |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` | passed | 5 unit + 2 conformance + 3 dirty tests, including `scrolling_write_reports_full_damage` |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty` | passed | 92 tests, including the scrolling-frame and scrollback-cap regressions |
| `scripts/cargo-nexus.sh fmt --all` | passed | diff formatted before the gate |
| `python3 scripts/visual_test.py --out tmp/visual-162-fixed --binary target/debug/nexus-terminal --command ".../nexus-progress-test.rb full 12"` | passed | six rows, `t=7.1s`, all counters advancing; screenshot `tmp/visual-162-fixed/shot.png` |
| `scripts/check.sh` | passed | `CHECK_EXIT=0` (static validators, `cargo fmt --check`, check, clippy `-D warnings`, full test suite) |
| `scripts/check.sh` (after the second layer) | passed | `CHECK_EXIT=0`; 82 `test result: ok` lines |
| `scripts/package-macos.sh` | passed | build **318**; `verify-package.py` 19 checks + `dist/Nexus-Terminal-macos-unsigned.zip`; installed to `/Applications/Nexus Terminal.app` |
| real-profile repro (p10k transient prompt), 3 runs × 8 commands | passed after fix | before: first `pwd` 0 lines, `❯ pwd` stored as body; after: every `pwd` 1 line, every `seq 1 6` 6, no chrome |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty --lib` | passed | 97 tests, including the Unix boundary/minimum-reset and ConPTY floor regressions |
| `scripts/check.sh` (follow-up) | passed | `CHECK_EXIT=0` (`tmp/check-162-followup2.log`) |
| `./scripts/package-macos.sh` (follow-up) | passed | `PACKAGE_EXIT=0`; build 0.1.159 (332); 19 verifier checks; no Cactus prompt |
| Installed build 318 with `nexus-progress-test.rb full 45` | failed | four of six live rows; the log's `output_lines=4` is the resident preview, the block total was 8; see §4.6 and §4.8 |
| `ruby tmp/nexus-render-probe.rb <mode> 6` (six dialects, installed build) | inconclusive | engine cursor correct in every mode (`cpr_after=…;1`); the missing rows are the old probe's summary clamp and the `tall` staircase is its raw-mode (`OPOST` off) output; see §4.7 |
| libghostty-vt 1.0.2 source study (temp checkout) | done | `wrap`/`wrap_continuation` semantics, `linefeed` keeps the column, render state becomes `FULL` on any dirty flag/scroll, `clean` clears both flag layers |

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

- **Real-world smoke test is pending.** Build **324** contains both layers and the corrected probes
  keep every row live and at completion, but one real
  `HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade` on the installed app is still the last check.
- **The probe screenshots are not evidence of missing live rows.** The old probe printed its summary
  inside the block (the completion clamp then cut the rows below it) and left the block with
  `CSI B`, which clamps at the bottom margin and overwrote the last bar. The corrected probe prints
  the prologue in cooked mode, restores the exact tty state in an `ensure`, and leaves the block
  with line feeds. Re-run on build 324: all six rows live and at completion (`full 12` and
  `sync 8`).
- **Ctrl+C was probe-specific.** Ruby 2.6's `IO#raw!` takes no arguments and always clears `ISIG`,
  so `raw!(intr: true)` was ignored and the probe consumed the interrupt byte as input. With
  `stty raw -echo isig` the same key path interrupts the probe; a cooked `sleep 30` is interrupted
  by the app too.
- `terminal_wakeup_synchronized=0` while DEC 2026 markers are emitted remains unexplained as a
  *metric*; it is not needed for the fix and did not reproduce as a cursor or frame defect.

## Follow-up: second layer (2026-12-10)

- Installed build **318** (GUI started 08:55, hash equals `dist`) with
  `tmp/nexus-progress-test.rb full 45`: two blocks, both preview length 4 (block totals 8);
  `pty=128x31`; `interaction_mode=InlinePassthrough`; `terminal_wakeup_output=64`,
  `terminal_wakeup_synchronized=0`; `requested = paint = model_after = 226`.
- The saved brew blocks (`open-sessions.json`, 167 and 160 rows) contain the whole fetch list but
  **no progress rows**: after the list the cursor is on the bottom row, the six-row frame scrolls,
  the render state reports `FULL`, and `update_extent` ignores damage on a scroll. The live extent
  therefore ends at the last row that fit before the first scroll (four in the observed layout) and
  completion clamps to the same extent.
- The probe screenshots (`tmp/str-r-1.png`…`str-r-3.png`) were re-read against the saved block
  records: `cpl`/`sync`/`cuu`/`slow` contain `row1` + the summary, and `tall` is a raw-mode
  staircase. Both are artifacts of the old probe; the engine cursor is correct in every mode.
- Source study (official `libghostty-vt-1.0.2` tarball, temp checkout): `GHOSTTY_ROW_DATA_WRAP=1`
  means "this row continues on the next", matching `StyledLine.wrapped`; `Terminal.linefeed` does not
  return the column unless LNM is set; any terminal/screen dirty flag (including a scroll) forces a
  full render-state rebuild and `dirty = FULL`; `ghostty_render_state_clean` clears both layers.
- `tmp/nexus-render-probe.rb` was corrected: prologue and fillers print in cooked mode before raw
  mode, the exact tty state is captured with `stty -g` and restored in an `ensure`, raw mode keeps
  `ISIG` (`stty raw -echo isig`), the summary prints below the block, and `cpr_live` is included.

## Follow-up: completion shape and Ctrl+C (2026-12-10)

Build **324** was packaged after `b8af7da` and installed. The corrected probes show all six rows
both live and in the completed block, so the remaining reports of "swallowed rows" were the old
probes:

- `CSI 6 B` (cursor down) clamps at the bottom margin and never scrolls (Ghostty
  `Terminal.zig:2561`); from the first bar it lands on the last one, and the summary overwrote
  row6. Line feeds scroll instead (`Terminal.zig:2530`).
- The progress script printed `DONE` on the row after the first bar, i.e. inside the block. The
  completion clamp ends the block at `prompt_absolute_line - 1`, so the rows below the summary are
  outside the block by design.
- Ctrl+C: Ruby 2.6's `IO#raw!` accepts no arguments and always clears `ISIG`; `raw!(intr: true)` is
  silently ignored (`stty -a` shows `-isig`). The probe consumed the interrupt byte as input.
  `stty raw -echo isig` fixes it, and the app interrupts both the probe and a cooked `sleep 30`.

Verification (visual harness, debug build with the same product code):

| Run | Live | Completed |
|---|---|---|
| `nexus-progress-test.rb full 12` | six rows | six rows + `DONE full after 12.0s`, exit 0 |
| `nexus-render-probe.rb sync 8` | six rows | six rows + `probe-done …` |
| `sleep 30` + Ctrl+C | — | `3.48 s · interrupted` |
| `nexus-render-probe.rb sync 30` + Ctrl+C | — | interrupted, six rows preserved |

New regression: `completed_frame_keeps_every_row_when_the_summary_is_below_the_block`. The
temporary trace used for the experiments was removed before the gate; `scripts/check.sh` passed
with `CHECK_EXIT=0`.

## Follow-up: first output rows and the late block anchor (2026-12-10)

The packaged daemon run (`pty=128x32`) showed every block starting late: `seq 1 40` at `2`,
`full 20` at `row3`, `sync 8` at `row2`, `tall 20` in the middle of a wrapped line. Temporary
`nexus::diag162` logs (removed before the commit) gave the exact rows:

| Block | `begin` cursor | last trusted prompt | anchor | completed frame |
|---|---|---|---|---|
| `seq 1 40` | 1 | 0 | 2 | start 2, first `2` (39 lines) |
| `full 20` | 43 | 41 | 44 | start 44, first `row3` (5 lines) |
| `sync 8` | 51 | 49 | 52 | start 52, first `row2` (6 lines) |

`begin_block` used `cursor + 1` as the anchor and floor. The composer writes the command into the
shell's line editor, so the echo and the first output rows are already on screen when the semantic
block is created; `cursor + 1` therefore skips them. The `C` marker cannot correct it because the
floor is already above the real output row.

The fix records the last trusted `OSC 133;A` prompt row and anchors at `prompt + 1`, which is the
first output row in the common shells. The `C` confirmation still moves the anchor down when a
shell echoes the command on a separate line. The prompt row is invalidated on resize and when it
falls below the trim base. The Warp-style block chrome is preserved: the prompt/echo row is never
output, and the completion clamp still ends the block at the next prompt.

Verified on the daemon backend at `pty=128x31`:

- `seq 1 40` → 40 stored lines, first `1`;
- `sync 8` → 10 stored lines: Ruby warning (2), `probe mode=…`, `row1`…`row6`, `probe-done`.

Regression tests: `block_keeps_the_first_output_row_when_begin_runs_after_the_echo`,
`block_keeps_the_prompt_out_when_the_marker_precedes_the_echo`. `nexus-session` has 95 passing
tests.

A separate operational trap: the GUI attached to a daemon started at 08:52 while the installed
daemon binary was from 19:31. The client compares only semver/protocol, so an old daemon survives
an app update and masks the session fixes. The daemon was stopped for the test; a build-id or
started-at staleness check is the follow-up (Rex-style client/server update).

## Follow-up: daemon update detection and packaging (2026-12-10)

The packaged test attached to a daemon started at 08:52 while the installed daemon binary was
from 19:31. `is_outdated` compared only protocol and semver, so the old process survived the app
update and masked the session fixes. `DaemonInspection` now carries the daemon's
`started_at_unix_ms` (already in `Welcome`/`ServerStatus`, no protocol change); a same-version
daemon that started before the installed daemon binary is retired. The GUI keeps
`ReplaceOutdated` (stop, respawn, restore layout), the CLI keeps `IdleOnly`, and the retirement
logs `retiring an outdated daemon (older protocol, version, or binary)`. Test:
`daemon_started_before_the_installed_binary_is_outdated`.

Packaging called `prepare-cactus-needle.sh` unconditionally, so a default package still asked the
Cactus license question and could acquire the optional runtime. The call is now gated by
`bundle_feature_enabled cactus` and runs with `NEXUS_CACTUS_NONINTERACTIVE=1` and stdin from
`/dev/null`. With the feature off, packaging never probes or prompts; with it on, a missing cache
prints the explicit setup command and the build continues without local command tips.

Verification: `nexus-client` lib tests (18) pass; the packaging feature gate was checked in bash;
`./scripts/package-macos.sh` completes with `PACKAGE_EXIT=0`, produces build 0.1.159 (327), passes
all 19 verifier checks, and prints no Cactus/license prompt (the runtime is skipped when the
feature is off).

## Follow-up: trusted `C` boundary and the flaky first rows (post-163, 2026-12-10)

The user reported that roughly one command in ten still lost its first one or two output rows
(`ping` started at `icmp_seq=1`; `pwd` sometimes froze with no body), and that the first block of a
fresh pane could show Powerlevel10k's transient prompt (`❯ pwd`) as output.

Reproduced with the real Powerlevel10k profile (`TRANSIENT_PROMPT=always`, two-line prompt, managed
`.zshenv` integration) and an isolated Nexus profile. Temporary `nexus::diag164` traces (removed
before the commit) showed two shapes:

| Run / block | `begin` cursor | last `A` | anchor/floor | `C` cursor | min before freeze | frozen frame |
|---|---|---|---|---|---|---|
| r1 first `pwd` | 2 | none | 3 | 2 | 3 | start 3, end 2 → 0 lines |
| r2 first `pwd` | 2 | 0 | 1 | 2 | 1 | first `❯ pwd`, then the path |

Root cause: `A` names the first prompt row, not the input row of a multi-line prompt, so the old
minimum kept prompt chrome; and the first command can be submitted before any `A`, where the
fallback `cursor + 1` can sit below the real output row. The old confirmation refused to move above
the submit floor, so the block started below its first output row. ConPTY has the opposite order
(marker before rows) and genuinely needs that floor.

Fix (ADR-0072):

- On Unix, the cursor at trusted `OSC 133;C` is the first output row. Confirmation adopts it
  without the submit-floor clamp and resets the block minimum, so rows above `C` (prompt, echo,
  transient prompt) are never output.
- Only marker-before-rows backends keep the floor. `TerminalSurfaceHandle` carries
  `boundary_clamps_to_submit_floor`; `spawn_session` sets it from
  `markers_precede_screen_rows(pane_kind)`, so Windows ConPTY local shells behave as before.
- The pre-`C` anchor remains a guess for the running frame; `C` corrects it before output.

Changed files: `crates/nexus-session/src/terminal_surface.rs`,
`crates/nexus-session/src/ghostty_surface.rs`, `crates/nexus-session/src/session.rs`, the new
`docs/adr/0072-trusted-output-boundary.md`, and the iteration documents.

Verification: three fresh real-profile runs × eight commands stored every `pwd` as one line and
every `seq 1 6` as six, with no `❯` chrome and no zero-line block. `nexus-session` with
`vt-ghostty` passes 97 tests, including `unix_confirmed_boundary_can_move_above_the_submit_anchor`,
`confirmed_boundary_drops_the_transient_prompt_from_a_multi_line_prompt` and
`unix_marker_can_move_above_the_submit_anchor`; the ConPTY tests now enable the floor explicitly.
`scripts/check.sh` passes; build **332** packages with all 19 verifier checks and no Cactus prompt.

Residual limitation: an asynchronous prompt repaint that emits rows **after** `C` cannot be
distinguished from command output by grid rows alone. The observed adapter chain does not do that;
if a shell does, the block start would need a shell-supplied final boundary.

## Notes for the next iteration

- Package the late-anchor fix, install it with the daemon stopped, and run
  `HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade` once, capturing the pane performance sample. The
  corrected probes already pass on the daemon backend at `pty=128x31`.
- The same-version daemon staleness check is implemented (started-at vs binary mtime). A build-id
  field can replace the mtime heuristic later if package installers ever preserve mtimes.
- If a genuine FULL report (resize, reflow, `clear`) is ever observed mid-block in the field, the
  cursor-bounded extent is still correct for it; only consider a defensive "unknown damage"
  fallback if a real reproducer appears — do not add it speculatively.
- If profiling later shows render-state updates dominating, the per-snapshot throwaway render states
  (`viewport_rows`, `rows_in_screen_range`) are the place to look; correctness does not depend on it.

## Follow-up: second layer implemented (2026-12-10)

- `update_extent`: on `scrolled_rows > 0`, `max` grows to `trimmed_total + history + rows - 1`
  (the post-write bottom row). `min` and the `scrolled_rows == 0` in-place rule are unchanged.
- `write_tracked`: a scroll is now `(history_after - history_before) + tracked_row_delta`; a tracked
  row that vanished (page-granular eviction) counts as a scroll. `trimmed_total` keeps the previous
  formula, so trim accounting did not change in this iteration.
- The planned `!damage_full` guard was removed: a scroll changes the viewport pin and forces
  `FULL`, which `scrolling_write_reports_full_damage` now pins.
- New tests: `running_frame_covers_every_row_of_a_scrolling_in_place_redraw` (live + completed
  frame keep all six rows), `writing_past_the_scrollback_cap_advances_the_trim_base` (the tail
  survives page-granular eviction), `scrolling_write_reports_full_damage`.
- Reference data extracted from the installed apps (not part of the repo): Ghostty **1.4.0**
  defaults (`tmp/ghostty-1.4.0-defaults.txt`), and Rex **1.0.0**, which embeds the libghostty-vt
  **1.0.2** ABI as JSON (`tmp/rex-libghostty-abi-1.0.2.json`) and its JSON-RPC API docs
  (`tmp/rex-api-docs-raw.txt`). The ABI confirms the unused `GhosttyRenderStateRowId` /
  `GHOSTTY_RENDER_STATE_ROW_DATA_ID` stable row identity, a possible future replacement for the
  `trimmed_total + screen_y` arithmetic; Rex's `.snap` files are sealed (`REXSEAL`), so they are not
  readable directly.
