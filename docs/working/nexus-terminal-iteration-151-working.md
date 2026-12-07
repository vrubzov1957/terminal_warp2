# Working document: iteration 151 — Rex-grade motion, closing overlays and idle exactness

> **Document status: DRAFT.**
> Drafted on 2026-12-07 right after iteration 148 (`76c1e76`), before 149/150 were executed.
> Timings, states and file references below are the plan from `tmp/rec145-3.md` plus the observed
> 147/148 behaviour; they must be revalidated after the line-exact timeline (149) and, if it
> happens first, the Ghostty switch (150).
> Do not execute as-is: re-check which motion primitives exist (`SpringValue`, `closing_panes`,
> `tab_opacity`), what 149/150 changed in the paint path, and whether the split jerk still
> reproduces before writing code.

## 1. Objective

Finish the Rex-like motion layer: open/close without a terminal jerk, a visible closing overlay,
animated tab pills, a hollow inactive cursor, forgiving divider hit targets, and a hard guarantee
that all motion dies when its job is done.

This iteration is deliberately **only motion and interaction polish**. It must not add a new engine
or a second output path.

## 2. Draft rules

- Revalidate the current motion inventory before Stage 0 (grep `SpringValue`, `focus_config`,
  `split_config`, `overlay_config`, `closing_panes`, `tab_opacity`).
- Re-record the split open/close at 120 Hz and count the completion jerk; if 149 already removed it,
  delete the corresponding task instead of “fixing” a solved problem.
- Keep all timings configurable in one place; no magic numbers spread across render code.
- Respect `reduce_motion` everywhere; a snap must be visually clean, not a half-animation.

## 3. Baseline facts (as of 148 — revalidate later)

| Area | State at 148 | Consequence |
|---|---|---|
| Split ratio | Per-axis `SpringValue`s (`k≈300`, `c≈38`); PTY geometry flushed at settle; small jerk remains at completion | This is the headline follow-up recorded in the 148 report |
| Pane close | `ClosingPaneOverlay { pane, bounds, opacity }` fades above the expanded neighbour | Overlay exists; verify its timings, bounds and teardown under fast spam |
| Pane focus | `focus_config` spring moves opacity `1.0 ↔ 0.58` | Exists; needs a cursor and header-icon parity check |
| Tab open | `tab_opacity` spring fades new tabs | Tab close is still instant |
| Tab close | No closing overlay/width spring | Add pill width+opacity motion and neighbour expand |
| Cursor | Active terminal paints its cursor; inactive panes do not switch to a hollow `▯` | Rex parity gap; depends on the 149 paint path |
| Divider | 3 px painted line inside a 6 px gap | Drag target is unforgiving |
| Idle | Frames stop when springs settle | Must be asserted, not assumed |
| Scroll | 149 target: fixed-height rows; sub-pixel scroll not guaranteed by `uniform_list` | Decide whether sub-pixel needs Milestone A2 |

## 4. Decisions (tentative)

1. **One motion module, one set of curves.** Open: 180–200 ms ease-out/spring; close: 160–180 ms
   ease-out-cubic; focus/hover: 100–120 ms. `reduce_motion` snaps.
2. **Close is a snapshot, never a squeeze.** Remove the node immediately, expand the neighbour,
   fade the snapshot overlay with a small inset (0→8–12 px), destroy it at the end. Never shrink a
   live PTY to zero.
3. **The completion jerk is solved at the seam, not with a longer animation.** Candidate fixes:
   hold the final ratio for one frame before flushing geometry, retarget the spring tail, or fade
   the last frame of the snapshot overlay over the new layout. Choose by frame capture.
4. **Cursor is renderer state, not a new widget.** The active pane paints a filled cursor; inactive
   panes paint the hollow variant at the same cell. This must reuse the 149 row/cell painter.
5. **Divider hitbox grows, the line does not.** A 4–8 px invisible hit area around the 3 px line.
6. **No ambient animation.** No `.repeat()` anywhere; only event-driven finite transitions. Idle
   frame count must be zero.

## 5. Staged plan (draft)

### Stage 0 — Measure and inventory

- Record split open/close, tab open/close, pane close and focus changes at high frame rate.
- Diff the observed frames against `tmp/rec145-3.md` §1/§2 timings.
- Identify the exact frame where the split jerk occurs and what changes there (ratio, geometry
  flush, scrollbar appearance, PTY resize).
- Confirm 149’s row model did not introduce a new per-frame cost during animation.

### Stage 1 — Split completion and close overlay

- Implement the chosen jerk fix; prove with a frame-by-frame capture at 120 Hz.
- Harden `ClosingPaneOverlay`: snapshot bounds, neighbour expansion, overlay teardown, rapid
  open→close→open spam must not leave a stale overlay or a zombie session.
- Double-click divider restores 50/50 (160 ms); dragging snaps directly to the pointer.

### Stage 2 — Tab pills

- Spring width slot on open and close (180–200 ms / 160–180 ms), opacity in parallel.
- Fixed 28–30 px pill height, 4–6 px gaps, hover background, `×` only on hover/active.
- Text clipped with `min_w_0 + overflow_hidden + text_ellipsis`; never slides under `×`.
- Closing overlay for the removed pill (width collapse + fade) with neighbour expansion.

### Stage 3 — Focus, cursor and header icons

- Active pane: filled cursor; inactive: hollow outline at the same cell.
- 120 ms opacity transition for content, header icons and border.
- Header icons at fixed reserve width; inactive 0.20–0.25, hover to 0.90 without shifting text.

### Stage 4 — Divider, scroll and idle

- Divider hit area 4–8 px; cursor changes to col/row resize.
- Decide sub-pixel scroll: if `uniform_list` snaps by row, document it or add a light canvas shim
  (only if 149’s plan allows).
- Add an idle assertion: after motion settles, `request_animation_frame` count is 0 for 1 s and
  CPU < 0.5%.

### Stage 5 — Gates, visuals, docs

- Spam tests: 10× Split/Close, 10× tab add/close, focus ping-pong.
- Visual set: split open mid-animation, split close overlay, tab close overlay, focus transition,
  hollow cursor, divider hover.
- Update CHANGELOG, ADR, report; close the “split jerk” follow-up in the 149/150 reports.

## 6. Acceptance checklist (draft)

- [ ] Split open/close has no completion jerk in a 120 Hz capture.
- [ ] Closing pane shows the fading snapshot over the expanding neighbour; no PTY squeeze.
- [ ] 10 rapid split/close cycles leave no stale overlays, panes or sessions.
- [ ] Tab add/close animate width+opacity; titles never overlap `×`.
- [ ] Inactive pane shows a hollow cursor; focus transition is ~120 ms.
- [ ] Divider drag is forgiving; double-click restores 50/50.
- [ ] Idle frames = 0 and CPU < 0.5% one second after any motion.
- [ ] `reduce_motion` snaps all of the above with no half-states.
- [ ] Visual evidence and frame captures recorded in the report.

## 7. Risks

| Risk | Why it matters | Handling |
|---|---|---|
| Frame-capture tooling | “Jerk” is subjective without frames | Use the visual harness + a short screen capture; compare frames at completion |
| Closing overlay + live session | Overlay holds an `Entity<PaneView>` | Terminate the session immediately, keep only the visual snapshot; bound overlay lifetime |
| Cursor painting depends on 149 | If rows are painted by shaped text, hollow cursor is awkward | Reuse the row/cell painter; if unavailable, defer cursor to the canvas milestone |
| Springs during heavy output | Animation frames compete with output repaint | Measure; if needed, pause non-critical springs while a block is flooding |
| Scope creep | Motion iteration can grow into a UI rewrite | Only the items above; new visual ideas go to the next working doc |

## 8. Verification plan (draft)

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

scripts/cargo-nexus.sh fmt --all
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-151-split-open \
  --action split-right --screenshot open=3 --wait 2
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-151-close \
  --action split-right --action close-pane --screenshot close=4 --wait 2
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-151-tabs \
  --action new-tab --action new-tab --action close-tab --screenshot tabs=5 --wait 2
```

## 9. Replan triggers

- 149 leaves variable-height rows or a custom canvas pending → cursor/sub-pixel scroll move to that
  work; keep split/tab/overlay here.
- 150 replaces the paint path → re-measure before coding any cursor work.
- The jerk is caused by the PTY resize policy rather than the renderer → fix it in the 149/engine
  seam and reduce this document to overlays/tabs/focus.

## 10. Report / ADR needs (draft)

- ADR 0044 (number to confirm): motion contract — timings, close-as-snapshot, idle guarantee,
  cursor policy.
- Iteration 151 report: frame evidence, spam-test results, idle measurements.
- CHANGELOG: closing overlays, animated tab pills, hollow cursor, idle exactness.
