# Working document: iteration 164 — Rex-quality floating pane mode

> Document status: partial (three known limitations and one unverified visual in the report)
> Started: 2026-12-11 · Last updated: 2026-12-12 02:30
> This is the iteration's memory. After context compaction, re-read it in full and compare it with `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

Input: user request to bring the floating pane mode to the level shown in the Rex reference
video, using `tmp/rec145-8.md` as general advice (its author did not see this codebase). The
handoff state of iteration 163 is committed and pushed as `147c1b8`.

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Mouse isolation | A floating card never lets a background pane start text selection or scrolling while the card is being dragged or hovered; the card root occludes hit testing below it. | done | `.occlude()` on the card; `tmp/visual-164-isolation1` |
| 2 | Spatial dock placement | Dock inserts the floating leaf next to the tiled leaf under the card centre: left/right for the horizontal centre band, top/bottom near the vertical edges, nearest leaf when the centre is outside. | done | `dock_at` + `floating_dock_target`; left/right verified |
| 3 | Float/Dock motion | The card morphs between its docked and floating rectangle over roughly 170–220 ms while the surrounding tiled slot opens/closes; the PTY receives one target-width resize at `t=0` and no per-frame resize stream. | done (rewritten) | rect maps + absolute transition body (ADR-0074) |
| 4 | Header state accent | Float icon is accent-coloured while the pane floats; Maximize stays accent-coloured while maximized (already implemented). | done | float accent; zoom accent |
| 5 | Card separation | Floating card has a 1 px border and a deep shadow so it reads above the terminal background. | done | border + deep shadow + raised surface |
| 6 | Root title duplication | A pane at `/` shows one separator, not `>_ / /`; the header deduplicates title and cwd when they are the same root path. | done | `title_matches_cwd` |
| 7 | Regression tests | Pure helpers (leaf rectangles, dock side, rect interpolation, maximize/restore rect selection) and `SplitTree::dock_at` have unit tests; the full gate passes. | done | 293 nexus-ui tests alone, 297 in the full gate; `tmp/check-iter164-h.log` |
| 8 | Floating zoom | `⤢` on a floating card animates to the whole body and back to the same rectangle; maximize icon accent while zoomed. | done | `PaneTransitionKind::Zoom`; `tmp/visual-164-zoom1` |
| 9 | Header one step | A split freezes the header (settled width for a new pane) and releases once at settle; live float/dock/zoom/maximize use the card's current width every frame so controls stay inside. | done | `header_width` override; close keeps the frozen width |
| 10 | Focus behaviour | Terminal dim is instant; header chrome keeps a single-group fade. | done | `pane_reveal` vs `pane_controls_opacity` |
| 11 | Maximize animation | Tiled `⤢` grows/returns through the same rect transition; icon lit on click. | done | `Maximize`/`Restore` kinds; unit test |
| 12 | Motion robustness | Step clamp plus `cx.notify()` + `request_animation_frame()` while moving. | done | — |

States: `not started` · `in progress` · `partial (remaining: …)` · `done` · `unclear (question: …)` · `not done (reason: …)`

## 2. Initial repository state

- Branch and commit at start: `main`, `147c1b8 Iteration 163 follow-up: settle split targets in one step and keep the daemon off the UI thread`
- Uncommitted changes at start (`git status`): clean; stash empty.
- Work done by a previous contributor: iteration 163 finished, committed and pushed. It added the
  one-step target reflow for split/close and the non-blocking layout mirror/daemon. This iteration
  reuses that target-width contract for float/dock.
- `repo_recon.py` output: `tmp/recon-164.md`.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-ui/src/workspace.rs` | Tab layout, split tree rendering, floating card, header | Add `occlude`, smart dock, one rect transition per pane, live header width, maximize/restore, accent/shadow/dedupe | Unit tests for pure placement/rect helpers; `cargo test -p nexus-ui` |
| `crates/nexus-ui/src/split_tree.rs` | Recursive split tree and flex model | Add `dock_at` that moves an existing leaf next to a target with equal shares | Tree unit tests |
| `crates/nexus-ui/src/motion.rs` | Spring helpers | Reuse `SpringValue`; no new animation engine | `cargo test -p nexus-ui motion` |
| `crates/nexus-ui/src/pane.rs` | Pane view, target width, PTY sizing | No structural change expected; the existing target-width path is the contract | Existing split target tests |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | Click-through and background selection happen because the floating card root is not an occluding element, so the background pane also receives the mouse-down that starts the drag. | Inspect `render_floating_pane`; compare with other overlays in the same file that call `.occlude()`. | confirmed by code: overlays use `.occlude()`, the floating card does not | Add `.occlude()` to the card root and keep the header drag on the card. |
| H2 | Dock ignores position because `dock_floating_pane` only drops the presentation entry and leaves the leaf in its original tree slot. | Read `dock_floating_pane` and `toggle_floating_pane`. | confirmed | Compute the target leaf and insertion side from the visible tiled rectangles, then move the leaf with a tree operation. |
| H3 | Float/Dock stutters because the old slot disappears in one frame and every pane reflows with no target width. | Read the axis renderer: the floating child is skipped with `continue`, and no target widths are published on toggle. | confirmed in the first pass | The first pass animated a slot-presence factor; ADR-0074 replaced it with per-pane start/target rectangles and one progress, and target widths are now derived from those rectangles. |
| H4 | `>_ / /` is two independent fields: the pane title falls back to `/` at the filesystem root and the cwd chip also prints `/`. | Read `tab_directory_name` and the header children. | confirmed: root has no `file_name()` and the cwd chip is unconditional | Return `/` as the directory name once and suppress the cwd chip when it equals the title. |

## 5. Work plan

- [x] Step 1 — Add pure helpers: general axis child spans, leaf rectangles, dock placement, rect lerp.
- [x] Step 2 — Add `SplitTree::dock_at` and its tests.
- [x] Step 3 — Add the float/dock transition state and target-width publication.
- [x] Step 4 — Wire smart dock into the Float header toggle; isolate the card with `occlude`.
- [x] Step 5 — Accent, border/shadow and root-title dedupe.
- [x] Step 6 — Tests, `scripts/check.sh`, package, docs (ADR, CHANGELOG), report.
- [x] Step 7 — Follow-up: replace slot presence with per-pane start/target rectangles and an absolute
  transition body, so all four edges of the card and the survivor move on one progress.
- [x] Step 8 — Follow-up: floating zoom, one-step header width freeze, instant terminal dim with a
  single-group header fade.
- [x] Step 9 — Follow-up after the video review: live header width during float/dock/zoom/maximize,
  tiled maximize/restore through the same rectangle transition, `cx.notify()` in the moving frame,
  and a generation guard for stale layout-fallback timers.

Markers: `[ ]` not started · `[~]` partial (state what remains) · `[x]` done

## 6. Decisions, risks, must-not-break

- Decision: one geometry transition per active tab, driven by a single `SpringValue` progress.
  Every leaf gets explicit `start_rects` and `target_rects`; transition frames render
  `lerp(start, target, progress)` in an absolute body, and the flex path only renders settled
  geometry. There is no slot-presence model. ADR-0074.
- Decision: a tiled `⤢` uses the same `PaneTransitionKind::Maximize` / `Restore` transition as
  float and dock, swapping only the moving pane's rectangle; the target maximized state is set on
  the click so the icon lights immediately. ADR-0074 §4.
- Decision: live motion passes the current card width to the header each frame (minus the painted
  border), so controls stay inside; a split keeps the one-step frozen header and a closing card
  keeps its pre-close content width. ADR-0074 §6.
- Decision: the terminal focus dim is instant, while the always-mounted header right block keeps a
  single-group opacity fade. ADR-0074 §7.
- Decision: `SpringValue` clamps each step to one display frame; the transition loop requests a
  frame and notifies the root; `layout_animation_generation` rejects stale 1200 ms fallbacks.
  ADR-0074 §8.
- Decision: the PTY keeps the iteration-163 contract: publish one target content width at `t=0`,
  defer live geometry for the motion, flush rows once at settle. No per-frame resize.
- Decision: smart placement is used for the explicit Float/Dock toggle only. Internal callers that
  dock before split/maximize keep the leaf in its existing slot to avoid surprising tree moves.
- Risk: transition frames allocate and paint an absolute layer for every leaf; this is limited to
  the roughly 200 ms motion and does not affect normal frames. The header width must subtract the
  painted card border(s), and a stale fallback timer must not finish a newer transition (generation
  guard).
- Must not break: split open/close motion, maximize restore, persisted layout (same schema),
  terminal focus/ids during float, mouse interaction inside the floating pane.

## 7. Open questions

- Question: should releasing a dragged card on a screen half dock it automatically? → resolved: no;
  keep explicit Dock. The placement decision is applied to the Dock action only.
- Question: should the floating default size be 58% or the current 68%×62%? → resolved: 58% of the
  body in both axes, as in the reference recommendation; the persisted rect is restored as is.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-11 04:05 | `python3 .../repo_recon.py .` | passed | `tmp/recon-164.md`; clean tree at `147c1b8` |
| 2026-12-11 21:10 | `cargo test -p nexus-ui --lib` | passed | 293 tests |
| 2026-12-11 21:20 | `cargo clippy -p nexus-ui --all-targets` | clean | — |
| 2026-12-11 22:30 | `tmp/visual-164-isolation1` | passed | drag over background: no selection/scroll/focus leak |
| 2026-12-11 22:45 | `tmp/visual-164-zoom1` | passed | diagonal 4-edge morph; zoom full body and back |
| 2026-12-11 23:00 | `tmp/visual-164-dockright2` | passed | right dock; synchronized survivor/card |
| 2026-12-12 02:05 | `scripts/check.sh` | pass (`CHECK_EXIT=0`) | `tmp/check-iter164-h.log`; 297 nexus-ui tests |
| 2026-12-12 02:10 | `scripts/package-macos.sh` | pass (`PACKAGE_EXIT=0`) | 19 package checks; `tmp/package-iter164-e.log` |
| 2026-12-12 02:15 | `scripts/visual-test.sh --out tmp/visual-164-max3` | failed | exit 3, `no on-screen window found for the process`; pre-existing capture/tooling limitation |
| 2026-12-12 00:05 | `tmp/visual-164-final2` | passed | zoom in then out returns to the floating rect |

## 9. Step log

- 2026-12-11 04:10 — Recon complete, working document created. Next: pure geometry helpers.
- 2026-12-11 20:30 — First implementation (dock side, card lerp, slot presence, header freeze,
  card visual) passed the gate, but a recording showed the card and the survivor following
  different curves: a dock stretched the card width-first.
- 2026-12-11 22:30 — Replaced the two-model animation with per-pane `start_rects`/`target_rects`
  and an absolute transition body; removed `FloatingSlot` and the flex spacer. Added floating
  zoom. The body and card now share one progress on all four edges.
- 2026-12-11 23:00 — Split the focus behaviours: instant terminal dim, single-group header fade,
  always-mounted header block. New panes freeze their header at the settled rectangle width.
- 2026-12-11 23:30 — Gate, package, ADR-0074, report and CHANGELOG updated. Working tree ready
  for review; the iteration-163 header-layout correction is included in this working tree.
- 2026-12-12 01:30 — Video review follow-up: live header width for float/dock/zoom/maximize so the
  right block cannot leave the card; tiled maximize/restore routed through the same rectangle
  transition; `cx.notify()` added to the moving frame. The pure rect selection is pinned by a new
  test (293 total).
- 2026-12-12 02:10 — Final full gate (`tmp/check-iter164-h.log`, `CHECK_EXIT=0`) and package
  (`tmp/package-iter164-e.log`, 19 checks, archive created) pass on the final code. Working tree is
  ready for review; nothing committed.
- 2026-12-12 02:30 — Documentation brought to the iteration standard: the report now has the
  required sections and honest PARTIAL status (maximize visual not captured because the window
  capture/tooling path fails), ADR-0074 covers maximize, live header width and the motion guard.
  `check_report.py` reports no contradictions.
