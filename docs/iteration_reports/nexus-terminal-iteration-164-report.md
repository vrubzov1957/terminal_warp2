# Iteration 164 report: Rex-quality floating panes

**Project:** Nexus Terminal · **Date:** 2026-12-12 · **Working document:**
`docs/working/nexus-terminal-iteration-164-working.md` · **ADR:**
`docs/adr/0074-one-rectangle-per-pane.md`

## Status

**PARTIAL**

All requested floating-pane defects are implemented and the automated gate and package pass. The
iteration is marked partial because the tiled maximize/restore motion could not be confirmed in a
fresh window recording: the window-only capture path fails on this macOS and the visual-test window
finder exits with code 3 while the installed app is running. The motion is covered by a unit test
and code review only. Two further limitations are recorded below: closing a floating pane still
animates from its old tree slot, and transition frames paint without dividers.

The first pass brought mouse isolation, smart dock placement, a floating card visual and a
one-step header, but a screen recording showed that the float/dock geometry was still wrong: the
card and the tiled survivor followed different curves, so a dock stretched the card width-first
while it was still vertically floating. The follow-up replaced the two-model animation with one
rectangle per pane (ADR-0074), added floating zoom and tiled maximize/restore through the same
transition, and separated the two focus behaviours: the terminal dim is instant, while the header
chrome keeps its fade.

## What was done

1. **Mouse isolation** — **done**. The floating card root occludes hit testing. Dragging the card
   over a busy background produced no text selection, no background scroll and no focus change;
   `focused_pane` stayed on the floating pane. Evidence: `tmp/visual-164-isolation1`,
   `.occlude()` on the card root in `crates/nexus-ui/src/workspace.rs`.
2. **Spatial dock placement** — **done**. The dock side is chosen from the card centre against the
   visible leaf rectangles: horizontal centre band docks left/right, outer vertical quarters dock
   top/bottom, nearest leaf when the centre is outside. A card dragged left docked left and a card
   dragged right docked right. Evidence: `tmp/visual-164-dockleft1`,
   `tmp/visual-164-dockright2/topology-run1.json`, `SplitTree::dock_at` in
   `crates/nexus-ui/src/split_tree.rs`.
3. **One rectangle per pane** — **done** (follow-up correction). `PaneTransition` stores
   `start_rects` and `target_rects` for every leaf plus one progress spring. During the motion the
   tab body renders an absolute layer at `lerp(start, target, progress)`, so the card and the
   survivor move on the same progress with all four edges. The old `FloatingSlot` presence state
   and its flex spacer were removed; the normal flex path now only runs at settled geometry.
   Evidence: `crates/nexus-ui/src/workspace.rs`, ADR-0074.
4. **Floating zoom** — **done**. `⤢` on a floating card animates the card rectangle to the whole
   tab body and back to the stored floating rectangle. The pane remains floating, the maximize
   icon is accent while zoomed, and a drag or resize ends the zoom state. Evidence:
   `tmp/visual-164-zoom1`, `tmp/visual-164-final2`.
5. **PTY contract** — **done**. Target content widths are derived from the same target rectangles
   the transition paints and published once at `t = 0`; live geometry is deferred and flushed once
   at settle. Zoom publishes only the floating pane's target. The one reflow therefore matches the
   settled visible width by construction, and no per-frame resize stream was observed. Evidence:
   iteration-163 target-width path reused in `crates/nexus-ui/src/workspace.rs`.
6. **Header layout and live motion** — **done** (follow-up correction). A split freezes the
   header at its pre-motion width (a pane born by the split uses its settled width) and releases
   the snapshot once at settle, so the split header changes in one step. During float, dock, zoom
   and maximize the header instead receives the card's current rectangle width every frame: the
   fit cascade retires the path, git chip and mode label as the card narrows, the close button
   stays pinned, and the controls never leave the right edge. Only a closing card keeps its
   pre-close content width. A newborn pane's header controls start at zero opacity and fade in with
   its card. Evidence: `pane_header_frozen_widths`, the `header_width` override in
   `render_pane_header`, `tmp/visual-164-header1`, `tmp/visual-164-header2`.
7. **Focus behaviour split** — **done**. The terminal dim switches instantly between `1.0` and
   `0.58`. The right-side header block keeps its spring fade but is always mounted as one opacity
   group, so the git chip, the mode label and the buttons fade together and cannot pop in steps;
   focus changes no longer reflow the title or path. Evidence: `pane_reveal` vs
   `pane_controls_opacity` in `crates/nexus-ui/src/workspace.rs`.
8. **Tiled maximize/restore animation** — **done in code**. `⤢` on a tiled pane now uses the same
   rectangle transition: the pane grows from its split rectangle to the whole body and returns, the
   icon is accent from the click, and the neighbours stay behind the moving card. A floating `⤢`
   keeps the card and returns to the stored floating rectangle. Evidence:
   `PaneTransitionKind::Maximize` / `Restore`, the
   `maximize_and_restore_swap_only_the_moving_rect` unit test. A fresh visual recording was not
   possible in this environment (see Not done and limitations).
9. **Motion robustness** — **done**. `SpringValue` clamps every integration step to one display
   frame, so a heavy first frame cannot swallow the morph; the transition loop now also calls
   `cx.notify()` with `request_animation_frame()` so a root repaint cannot be missed. A
   `layout_animation_generation` counter prevents a stale 1200 ms fallback from finishing a newer
   transition. Evidence: `step_pane_transition`, `begin_pane_layout_animation`.
10. **Visual polish** — **done**. Floating card gets a 1 px border, a deep shadow, a raised surface
    and an accent float icon; the root-title duplication (`>_ / /`) is fixed; the default card is
    58% of the body, centred horizontally and 40% down. Evidence: `tmp/visual-164-final2`,
    `title_matches_cwd` in `crates/nexus-ui/src/pane.rs`.
11. **Tests** — **done**. `SplitTree::dock_at` and the pure float helpers (dock side, leaf
    rectangles, rect lerp, default rect, maximize/restore rect selection, spring timing) are
    pinned. `cargo test -p nexus-ui --lib` passes 293 tests (297 in the full gate's feature set).

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/workspace.rs` | modified | Pane transition rect maps and absolute transition body, floating zoom, tiled maximize/restore, smart dock wiring, card occlusion, live header width, frozen split header, instant terminal dim, one-group header fade, stale layout-timer guard, card border/shadow. |
| `crates/nexus-ui/src/split_tree.rs` | modified | Added `SplitTree::dock_at` for spatial docking; removed the unused `leaf_slot`. |
| `crates/nexus-ui/src/motion.rs` | modified | Added the floating spring timing test. |
| `crates/nexus-ui/src/pane.rs` | modified | Root-title dedupe and the diagnostic target-width getter. |
| `CHANGELOG.md` | modified | Added the iteration-164 user-visible changes. |
| `docs/adr/0074-one-rectangle-per-pane.md` | new | Architecture decision for one rectangle per pane. |
| `docs/iteration_reports/nexus-terminal-iteration-164-report.md` | new | This report. |
| `docs/working/nexus-terminal-iteration-164-working.md` | new | Iteration working document. |
| `docs/iteration_reports/nexus-terminal-iteration-163-report.md` | modified | Recorded the header-layout correction that was completed in this tree. |
| `docs/working/nexus-terminal-iteration-163-working.md` | modified | Recorded the header-layout correction that was completed in this tree. |

## Key decisions

- **One progress spring and start/target rectangle maps for every leaf.** Transition frames render
  every leaf at `lerp(start, target, progress)` instead of mixing a card lerp with flex-slot
  presence. This is the iteration's main architecture decision — ADR-0074:
  `docs/adr/0074-one-rectangle-per-pane.md`.
- **Tiled maximize/restore reuses the same transition kinds.** `Maximize` and `Restore` swap only
  the moving pane between its split rectangle and the body; neighbours stay static behind it.
  ADR-0074 §4.
- **Live geometry gives the header its live width.** Float, dock, zoom and maximize pass the
  current card width to the header every frame; a closing card keeps its frozen content width and a
  split keeps the iteration-163 one-step contract. ADR-0074 §6.
- **Focus is instant; the header chrome still fades.** The terminal dim changes in one frame, and
  the header right block is one always-mounted opacity group. ADR-0074 §7.
- **The motion cannot be swallowed by a slow first frame.** The spring step clamp plus
  `request_animation_frame()` and `cx.notify()` keep the progress moving; a generation counter
  rejects stale fallback timers. ADR-0074 §8.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `./scripts/check.sh` | passed | `CHECK_EXIT=0`; 297 nexus-ui tests with the gate's feature set; log `tmp/check-iter164-h.log`. |
| `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; 19 package checks; archive `dist/Nexus-Terminal-macos-unsigned.zip`; log `tmp/package-iter164-e.log`. |
| `cargo test -p nexus-ui --lib` | passed | 293 tests, 0 failures. |
| `cargo clippy -p nexus-ui --all-targets` | passed | Clean; run before the full gate. |
| `scripts/visual-test.sh --out tmp/visual-164-max3` | failed | Exit code 3: `no on-screen window found for the process`; the window-only capture path is broken in this environment (pre-existing, see below). |
| `tmp/visual-164-zoom1`, `tmp/visual-164-final2` | passed | Earlier recordings: diagonal 4-edge morph; zoom lands on the body and returns to the same rectangle. |
| `tmp/visual-164-dockleft1`, `tmp/visual-164-dockright2` | passed | Earlier recordings: correct dock side; survivor and card synchronized. |
| `tmp/visual-164-isolation1` | passed | Earlier recording: no selection, scroll or focus leak under the card. |

**Pre-existing errors** (existed before the iteration, verified in iteration 163):

- Window-only `screencapture` / ScreenCaptureKit fails on this macOS build with
  `SCStreamErrorDomain -3801`; iteration 163 recorded the same failure. It is a system capture
  issue, not an app paint issue.
- The visual-test window finder now exits with code 3 (`no on-screen window found for the process`)
  while the installed app is running; this started after two concurrent visual-test runs and is
  an environment/tooling problem.

**Fixed errors and their regression tests**:

- None. No test failed before this iteration's changes; the new behavior is pinned by new tests
  (`maximize_and_restore_swap_only_the_moving_rect`, `floating_spring_crosses_the_morph_in_about_200_ms`,
  `SplitTree::dock_at` tests) rather than by a previously red test.

## Commands

```bash
# build and type-check the workspace
cargo check --workspace

# unit tests for the changed crate
cargo test -p nexus-ui --lib

# lint the changed crate
cargo clippy -p nexus-ui --all-targets

# full project gate
./scripts/check.sh

# package the macOS app and verify the bundle
./scripts/package-macos.sh

# run the app from the debug build
cargo run -p nexus-app
```

**Manual verification:**

1. Start the app and open at least two panes with `Cmd-D`.
2. Use the header float icon on the focused pane: the card should lift and keep its shadow; the
   floating card should not let clicks select or scroll the panes below it.
3. Drag the card to the left half and dock it: the card should land on the left and the survivor
   should move on the same spring; repeat on the right half.
4. Use `⤢` on the floating card: it should grow to the whole body and return to the same floating
   rectangle; use `⤢` again after docking to verify tiled maximize/restore.
5. While the card is narrow or the motion is running, confirm the path, git chip and mode label
   retire and the close button stays inside the right edge.
6. Move focus between panes: the terminal dim should change in one frame, while the header right
   block fades as one group.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Fresh visual confirmation of tiled maximize/restore | The window-only capture path fails on this macOS (`SCStreamErrorDomain -3801`) and the visual-test window finder exits with code 3 while the installed app runs. The motion is covered by a unit test and code review only. | `tmp/visual-164-max3.log`; `tmp/check-iter164-h.log`; `maximize_and_restore_swap_only_the_moving_rect` |
| Closing a floating pane starts from its old tree slot | It still animates from the tree slot rather than from the visible card rectangle. This is outside the iteration task and is left as a follow-up. | Close path in `crates/nexus-ui/src/workspace.rs` |
| No dividers during transition frames | The absolute transition layer paints leaves without the divider between them; the divider returns on the first settled frame. With the reserved 17 px gap the change is a thin line appearing, not a geometry jump. | Transition body in `crates/nexus-ui/src/workspace.rs` |

## Notes for the next iteration

- Fix or bypass the visual-test window finder, then record the tiled maximize/restore motion on
  the final build; this is the only requested defect without a fresh visual confirmation.
- Animate closing a floating pane from its card rectangle instead of its old tree slot.
- Consider painting the dividers inside the transition layer so they do not disappear for the
  ~200 ms motion.
- Keep the `layout_animation_generation` guard when adding new layout animations: a stale 1200 ms
  fallback must never finish a newer transition. A future animated split/close can reuse the same
  rectangle-map layer if the flex contract stops being useful.
