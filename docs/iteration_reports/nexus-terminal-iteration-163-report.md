# Iteration 163 report: one continuous split-close animation and honest tab ellipsis

**Project:** Nexus Terminal · **Date:** 2026-12-10 · **Working document:**
`docs/working/nexus-terminal-iteration-163-working.md`

## Status

**PARTIAL**

The split-close second layout step is removed in code and pinned by tests: the animated frame now
keeps the divider that becomes the survivors' gap, and survivors reflow with the existing PTY
debounce during the motion instead of after it. The tab title is ellipsized with a real text
measurement and cached per tab. A post-163 review (`tmp/rec145-6.md`) then found the remaining
terminal-canvas defects: a second, row-quantized height clipped the last row and moved the content
when a spring settled, and the divider drag panicked on a two-pane split. Both are fixed and
pinned: the list and the direct scene now share one live bottom (ADR-0071), the last row keeps half
a terminal row of air above the composer, and the divider carries the boundary index with a
stale-payload guard.

Build 332 then froze for roughly two minutes while the user recorded the horizontal split. The
freeze and the late `128 → 85 → 69 → 59` resize stream were diagnosed from live samples and the
daemon log. The follow-up is implemented: split/close now publish one tree-derived target width and
reflow the PTY once at `t = 0`; the layout mirror runs off the GPUI thread; the daemon handles pane
spawn and wait on a worker pool; helper ssh is bounded; and the UI records frame stalls.

A second freeze while recording the window was captured live. It was **not** an app deadlock: the
main thread was idle, workers were waiting, panes were still painting, and the perceived freeze
ended when the system `screencapture` process exited. Two window recordings and a later
`SCStreamErrorDomain -3801` consent failure are in the system log. The App Nap assertion tried in
the first follow-up build was therefore removed again; §4.9.11 and the report's "Not done" table
record the capture-pipeline limitation. The full gate and package are green; a real frame recording
of the new build remains.

## What was done

1. **Record the close-animation defect** — **done** (previous research iteration). Evidence:
   `tmp/ani-v-1.png`…`tmp/ani-v-3.png`, working document §4.1.
2. **Map the split-close pipeline** — **done**. File/line map: working document §3.
3. **Explain the vertical/horizontal asymmetry** — **done**. The divider pop is axis-independent;
   the extra vertical step is the deferred PTY `rows` change and the whole-row list pin. Working
   document §4.4.
4. **Compare with the Rex reference** — **done**. Working document §6, §9.1.
5. **Propose a fix and its tests** — **done**. Working document §6.
6. **Implement the split-close fix** — **done**. `closing_divider_factor` takes the child count and
   keeps the survivors' gap; `PaneView` separates row-snap suppression from PTY deferral, so a
   close reflows survivors live while the closing card stays frozen. Evidence:
   `closing_dividers_leave_the_survivors_gap_in_place`, `scripts/check.sh`.
7. **Describe animated show/hide of the tab chrome** — **done** (design only, deferred). Working
   document §6.4.
8. **Describe the animated horizontal ↔ vertical switch** — **done** (design only, deferred).
   Working document §6.4.
9. **Mark feasible vs needs-design** — **done**. Working document §6.4 verdicts.
10. **Fix the tab title clipping** — **done**. `tab_title_layout` shapes the candidate through
    `Window::text_system()`, `ellipsize_tab_title_with` binary-searches the fitting prefix, and the
    result is cached per tab by title/slot/font. Evidence:
    `tab_title_ellipsis_fits_the_measured_box`, `tab_titles_stay_readable_and_never_empty_at_narrow_widths`.
11. **Normalize report filenames** — **done**. Six reports renamed with `git mv`; all references in
    `docs/` updated; no short-prefix filename remains.
12. **Remove the post-163 last-row clip and settle jump** — **done**. The list always follows the
    live card height; the direct scene clips to the list's own viewport bottom instead of a
    row-floored container height. ADR-0071 and working document §4.8.
13. **Add terminal-row bottom air** — **done**. `TIMELINE_BOTTOM_AIR_ROWS = 0.5` on the timeline
    container; line scrolling still snaps to whole rows and the PTY still uses
    `rows = floor(usable_height / row)`. Visual evidence `tmp/visual-163-fix2`.
14. **Fix the divider-drag panic and keep the ratio drag** — **done**. The divider payload carries
    the boundary index (`child_index - 1`) and child count; `split_drag_fraction` removes the
    divider pixels so the divider follows the pointer, and `resize_flexes_at_boundary` validates
    both slots and ignores a stale payload. Unit tests and `tmp/visual-163-drag2`.
15. **Capture and explain the build-332 two-minute freeze** — **done** (diagnosis). Live app and
    daemon samples, thread states, the data tree and logs are in `tmp/hang-ah4-001513/`. The main
    thread was idle in the AppKit event wait (no mutex deadlock); the daemon log shows the resize
    storm; the unfreeze coincides with the unbounded remote-helper ssh attempt ending. Working
    document §4.9.
16. **Design and implement one-step target reflow** — **done** (code + tests). Final leaf widths
    are computed from the split tree before the first spring frame; a horizontal close uses a
    post-removal clone; vertical close keeps the live row path; `sync_pty_dimensions` applies the
    target once and ignores the animating viewport. Tests
    `split_axis_child_widths_match_the_renderer_flex_contract` and
    `split_axis_child_widths_use_the_post_removal_equal_share`.
17. **Remove the synchronous layout mirror from the UI thread** — **done**. `layout_sync_tick`
    issues `GetLayout` / `MutateLayoutBatch` on the background executor, keeps revision events
    queued while a reply is in flight, and applies the result with `update_in`.
18. **Remove daemon head-of-line blocking** — **done**. `CreateOrAttachPane` and `WaitPane` run on
    an 8-thread worker pool; `WaitPane` uses an exit condvar; `create_or_attach` is serialized per
    key. The real-daemon lifecycle tests pass.
19. **Bound the remote-helper worker** — **done**. `BatchMode`, `RequestTTY=no`,
    `ConnectTimeout=10`, server-alive probes, a 20 s per-command cap, a 60 s per-pass start budget
    and per-host `duration_ms` logging.
20. **Make the next freeze observable** — **done, then narrowed**. A frame heartbeat and watchdog
    log `ui_stall` after 750 ms without paint (above the idle cursor-blink cadence). An
    `NSProcessInfo` App Nap assertion was first added, but the next incident showed the app kept
    painting during the perceived freeze; the assertion was removed as unproven.
21. **Diagnose the second freeze while recording a window** — **done** (observation). The app was
    alive and painting; two system `screencapture` recordings of the Nexus window bracket the
    event, and the app log resumes when the recorder exits. A later attempt failed with
    `SCStreamErrorDomain -3801` (capture consent). Recorded in working document §4.9.11.
22. **Fade the pane header controls with focus** — **done** (follow-up correction). A per-pane
    `pane_controls_opacity` spring drives split/float/maximize/close buttons to zero when a split
    moves focus away and back to full when a close gives focus to a survivor; the block stays
    mounted while the opacity is above `0.001`, so the buttons fade instead of popping. Hover uses
    the same fade. Recorded in working document §4.9.12.
23. **Lay out the pane header once per motion** — **done** (follow-up correction). The header used
    the live pane width every spring frame, so the name, path and chips reflowed during a split.
    The pre-motion view width is frozen at motion start and the header is clipped while the card
    moves; the snapshot is dropped at settle, so the header re-lays out once at the end while the
    terminal content reflowed at `t = 0`. Recorded in working document §4.9.13.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/workspace.rs` | modified | Divider rule keeps the survivors' gap; title cache + measured ellipsis; tree-derived target widths for split/close/restore; background layout mirror; header-control focus fade. |
| `crates/nexus-ui/src/pane.rs` | modified | `layout_target_content_width`; one target resize with stable rows; settle comparison diagnostic; `defer_pty_resize` remains the queue flag. |
| `crates/nexus-ui/src/heartbeat.rs` | new | Frame heartbeat + `ui_stall` watchdog (750 ms threshold). |
| `crates/nexus-app/src/main.rs` | modified | Starts the UI stall watchdog once per process. |
| `crates/nexus-daemon/src/main.rs` | modified | Slow-request worker pool for spawn/wait; exit condvar; per-key spawn lock. |
| `crates/nexus-client/src/remote.rs` | modified | Bounded helper ssh options, per-command cap, per-pass budget, duration logging. |
| `CHANGELOG.md` | modified | Iteration 163 entry, including the follow-up. |
| `docs/working/nexus-terminal-iteration-163-working.md` | modified | Implementation decision, §4.5–§4.7, §4.9 (freeze + follow-up), verification rows. |
| `docs/iteration_reports/nexus-terminal-iteration-163-report.md` | modified | This report. |
| `docs/adr/0070-split-close-single-layout-truth.md` | new | Records the single-layout-truth close decision. |
| `docs/adr/0071-live-timeline-viewport.md` | new | One live timeline viewport; no row floor in the scene overlay; terminal-row bottom air; divider boundary guard. |
| `docs/adr/0073-settled-split-target-and-nonblocking-daemon.md` | new | One-step tree-derived PTY target, background layout mirror, daemon worker pool, bounded helper, freeze watchdog. |
| `scripts/static-validate.py` | modified | The iteration-154 contract now checks the ADR-0071 markers instead of the removed row-viewport names. |
| `docs/iteration_reports/nexus-terminal-iteration-{156D,156E,156FG,156K,161,162}-report.md` | renamed | Normalized report filenames. |
| `docs/working/*.md`, report bodies | modified | References to the renamed reports updated. |

## Key decisions

- **Option B instead of the snapshot overlay (Option A).** ADR-0070:
  `docs/adr/0070-split-close-single-layout-truth.md`. Removing the second layout state by
  keeping the correct divider and reflowing survivors live is a local change to the existing
  spring/tree path; it does not add a second render of the pane entity, an absolute overlay, or a
  new session-lifetime rule. The visible post-settle step is removed; the frozen content clip of
  the closing card stays, as before.
- **Two pane flags, not one.** `layout_animating` means "row snapping is suppressed and the list
  follows the live height". `defer_pty_resize` means "queue geometry until settle". Split-open and
  maximize-restore need both; close needs only the first. This keeps the existing debounce and
  avoids a new resize path. ADR-0071 later made the list always live, so the unused
  `layout_animating` flag was removed and `defer_pty_resize` remains.
- **Measured ellipsis with a per-tab cache.** Correctness requires the platform shaper, but
  shaping on every terminal frame would load the UI thread. The cache key is the settled slot
  geometry, so a title/resize/font change pays for one search and ordinary frames do no text work.
- **Tab-chrome animations stay out of this iteration.** The mode switch and show/hide need a
  presentation spring and a pointer/focus owner; they are independent of the close fix and are
  recorded as a follow-up.
- **One live bottom instead of a row-quantized viewport.** The list and its direct scene overlay
  must agree on the bottom edge; a second, floored height was the cause of the clipped last row
  and the settle jump. Row orientation remains in the scroll offset and PTY `rows`, not in a
  second clip. ADR-0071 explains the trade-off.
- **Half a row of air, not an arbitrary pixel inset.** `0.5` of a terminal row keeps the last
  output line visually separated from the composer without breaking the row grid at different
  font sizes and zoom levels.
- **Divider index is a boundary, not a child.** The old raw child index made a two-pane split read
  `flexes[2]`; the fix passes `index - 1`, removes the divider pixels from the pointer fraction,
  and validates the pair so any stale payload is a no-op.
- **The PTY follows the split tree during motion, not the animated rectangle.** The final flexes
  and the fixed divider spans are known before the first frame, so a split/close publishes one
  target width, reflows once, and clips the already-final wrap while the card moves. This is the
  Rex contract and removes a full-history reflow per intermediate spring frame. A vertical close
  stays on the live row path because height is not part of the target contract yet.
- **No daemon request may run on the GPUI thread.** The layout mirror is the only frequent RPC;
  it now runs on the background executor with one request in flight and a latest-wins diff on the
  next tick. The daemon remains authoritative and conflict handling is unchanged.
- **The per-client daemon loop is a read loop.** Shell bootstrap and pane-exit waits are queued to
  a fixed worker pool; responses carry the request id. This preserves per-request concurrency while
  removing the stall that made resize/close wait behind a slow shell.
- **The watchdog replaces point-in-time guesswork, not the event loop.** A heartbeat plus a
  750 ms threshold catches a real stall while ignoring the roughly 500 ms cadence of an idle
  blinking cursor. An App Nap activity assertion was tried and removed: the next incident showed
  the app was painting while the window was being recorded by system `screencapture`, so a
  lifetime power assertion would be an unproven behavioural change. The observation is recorded,
  not hidden.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `scripts/check.sh` | passed | `CHECK_EXIT=0` |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets` | passed | No warnings |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-ui --lib closing_dividers` | passed | `closing_dividers_leave_the_survivors_gap_in_place` |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-ui --lib tab_title` | passed | 5 tests, including the measured-ellipsis regression |
| `python3 scripts/static-validate.py` | passed | 141962 files; iteration-151 chrome markers intact |
| `python3 scripts/visual_test.py --action split-down … close-pane` | failed | The debug app rendered, but the harness found no on-screen window and the app-render frames were static; the close motion could not be captured. |
| `python3 scripts/visual_test.py --command "seq 1 30" --action split-down` | passed | `tmp/visual-163-fix2/app-0048…0052.png`: line 30 stays visible on the animated frames and the settled frame; no post-settle shift |
| `python3 scripts/visual_test.py … --input drag:480,282,480,430` | passed | `tmp/visual-163-drag5`: divider moved down, no panic; the exact fraction is unit-tested |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-ui --lib split_tree` | passed | 11 tests, including three divider-boundary regressions |
| `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; build 0.1.159 (330); 19 verifier checks; no Cactus prompt |
| `cargo test -p nexus-ui --lib` | passed | 287 tests, including the two new `split_axis_child_widths_*` tests |
| `cargo test -p nexus-daemon --tests` | passed | Layout unit tests and 7 real-daemon lifecycle tests with the worker pool |
| `cargo clippy -p nexus-ui -p nexus-daemon -p nexus-client -p nexus-app --all-targets` | passed | No warnings |
| `scripts/check.sh` | passed | `CHECK_EXIT=0` for all features after the follow-up; log `tmp/check-iter163-followup.log` |
| `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; build 0.1.159 (332) rebuilt with the follow-up; 19 verifier checks |
| live `sample`/`ps`/data capture during the second freeze | captured | `tmp/hang-iter163b-005120/`: main thread idle, workers waiting, panes and sessions intact |
| system-log correlation (`screencapture`, `tccd`, `replayd`) | captured | Nexus window captured twice (52286, 70409); app log resumes when `screencapture` exits at 21:51:15.768 |
| controlled `screencapture -v -l72363 -V8` | failed | `SCStreamErrorDomain -3801`: screen-capture consent/terms declined or not key |
| `cargo clippy -p nexus-app -p nexus-ui --all-targets` | passed | No warnings after removing the App Nap assertion and raising the threshold |
| `scripts/check.sh` (second run) | passed | `CHECK_EXIT=0`; log `tmp/check-iter163-followup2.log` |
| `./scripts/package-macos.sh` (second run) | passed | `PACKAGE_EXIT=0`; build 0.1.159 (332) without the App Nap assertion; 19 verifier checks |
| `scripts/check.sh` (header-control fade) | passed | `CHECK_EXIT=0`; log `tmp/check-iter163-followup3.log`; static contract keeps `show_controls`/`active \\|\\| hovered` |

**Pre-existing errors:** none observed on the base commit.

**Fixed errors and their regression tests:**
- Interior split close inserted a 17 px divider in the settle frame — test
  `closing_dividers_leave_the_survivors_gap_in_place` (`crates/nexus-ui/src/workspace.rs`).
- Tab titles clipped the first character and the trailing `…` — test
  `tab_title_ellipsis_fits_the_measured_box` (`crates/nexus-ui/src/workspace.rs`).
- The direct terminal scene clipped the last output row on fractional-height spring frames and
  shifted when the explicit row height returned — test
  `scene_overlay_keeps_the_live_list_bottom_instead_of_flooring_rows`
  (`crates/nexus-ui/src/pane.rs`).
- Dragging a two-pane divider moved the wrong pair and panicked on `flexes[index + 1]` — tests
  `resizing_the_only_divider_moves_the_first_two_children`,
  `resizing_an_interior_divider_keeps_the_prefix_fixed`,
  `resizing_clamps_to_the_minimum_and_ignores_a_stale_boundary`
  (`crates/nexus-ui/src/split_tree.rs`).
- The divider lagged the pointer by the divider pixels — test
  `split_drag_fraction_removes_the_divider_pixels` (`crates/nexus-ui/src/workspace.rs`).
- A horizontal split/close resized the PTY against every animating spring frame, reflowing the whole
  history (`128 → 85 → 69 → 59`) — tests `split_axis_child_widths_match_the_renderer_flex_contract`
  and `split_axis_child_widths_use_the_post_removal_equal_share` (`crates/nexus-ui/src/workspace.rs`).

## Commands

```bash
# checks
scripts/check.sh

# targeted tests
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-ui --lib closing_dividers
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-ui --lib tab_title

# package
./scripts/package-macos.sh
```

**Manual verification:**
1. Install the follow-up build and launch it.
2. Open one tab with 200+ completed blocks, `Split Right`, then close one pane. The daemon log must
   contain exactly one `columns` value per pane at the start of the motion and none after the first
   spring frame; the window must never log `ui_stall`.
3. Open one tab, `Split Down` twice, focus the middle pane, close it with the header `×`.
4. The middle card should shrink once; the two survivors and their gap should move continuously,
   with no second jump after the card disappears. Repeat with `Split Right` for parity. The last
   output row must stay visible during the motion and after it, with a few pixels of air above the
   composer.
5. Open a tab whose title is longer than the pill: the first character and the trailing `…` must
   stay inside the pill.
6. Drag a divider in a two- and three-pane split: the ratio must follow the pointer, with no
   panic; a stale drag after a close must do nothing.
7. Use a 2 s `.zshenv` profile and split repeatedly: typing, resize and close must stay responsive
   while the shell starts.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Frame-by-frame recording of the close and the new target reflow | The visual harness could not attach to an on-screen window in this environment; app-render frames were static. The target logic is unit-tested, but the one-`columns`-per-pane claim needs a real run. | `tmp/visual-163-close/`, working document §4.9.10 |
| Animated tab mode switch and show/hide | Product/design follow-up; independent of the close fix. | Working document §6.4 |
| Real install + manual close check | Requires the user's live session; the package is ready. | `dist/Nexus Terminal.app` |
| Balance-ratio drag parity with Rex | The boundary drag is fixed and works; exact divider-offset compensation and a snap-to-equal gesture are not implemented. | Working document §4.8 |
| Height target for vertical splits | Width is the user-visible Rex gap; rows still use the existing deferred/debounced path until the composer footer height is measured exactly. | Working document §4.9.5 step 6 |
| System window-recording freeze | The app stays alive and painting; the recording is performed by macOS `screencapture`/ScreenCaptureKit, and the later attempt failed with the capture-consent error `-3801`. App-side workaround is display recording; a renderer-level fix would require changing the third-party GPUI Metal layer and is not justified by one incident. | Working document §4.9.11 |

## Notes for the next iteration

- Install the follow-up build and verify the horizontal split/close at normal speed. If a residual
  settle shift appears, the debug line `split target width differs from settled viewport` reports
  the exact pixel delta, which points at the 2 px card-border constant.
- If the two-minute freeze recurs, the `ui_stall` warning plus `screencapture`/`screencaptureui`/
  `replayd` and `SCStreamErrorDomain` in the system log will show whether it is the capture pipeline
  again. A WindowServer/SkyLight stall still needs `spindump` for the same interval.
- Window recording of this GPU-rendered window is not reliable on macOS 26/27 in this environment.
  Record the display (`screencapture -v -D1` or the full-screen picker), and accept the capture
  consent dialog before blaming the app; the app sample and heartbeat stay healthy during capture.
- The daemon `WaitPane` worker blocks one pool thread per active wait. If many CLI waits ever
  coexist, replace the condvar wait with a completion callback instead of enlarging the pool.
- Install build 329 and verify the vertical middle close at normal speed; if a residual step is
  visible, the next measurement is the PTY `rows` value per frame (the resize is now live, so a
  step would point at the debounce boundary, not the divider).
- The title cache is keyed by tab id and one settled geometry. If the animated mode switch starts
  rendering both tab representations at once, give the cache a per-representation key.
- The tab-chrome spring design in working document §6.4 is the next animation step; it does not
  depend on this iteration's changes.
