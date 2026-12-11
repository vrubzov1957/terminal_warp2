# Iteration 164 report: Rex-quality floating panes

**Project:** Nexus Terminal · **Date:** 2026-12-12 · **Working document:**
`docs/working/nexus-terminal-iteration-164-working.md` · **ADR:** `docs/adr/0074-one-rectangle-per-pane.md`

## Status

**DONE** for the floating-pane scope, with three known limitations recorded below.

The first pass brought mouse isolation, smart dock placement, a floating card visual and a
one-step header, but a screen recording showed that the float/dock geometry was still wrong: the
card and the tiled survivor followed different curves, so a dock stretched the card width-first
while it was still vertically floating. The follow-up replaced the two-model animation with one
rectangle per pane (ADR-0074), added floating zoom, and separated the two focus behaviours: the
terminal dim is instant, while the header chrome keeps its fade. The full gate and package pass.

## What was done

1. **Mouse isolation** — **done**. The floating card root occludes hit testing. Dragging the card
   over a busy background produced no text selection, no background scroll and no focus change;
   `focused_pane` stayed on the floating pane. Evidence: `tmp/visual-164-isolation1`.
2. **Spatial dock placement** — **done**. The dock side is chosen from the card centre against the
   visible leaf rectangles: horizontal centre band docks left/right, outer vertical quarters dock
   top/bottom, nearest leaf when the centre is outside. A card dragged left docked left and a card
   dragged right docked right. Evidence: `tmp/visual-164-dockleft1`,
   `tmp/visual-164-dockright2/topology-run1.json`.
3. **One rectangle per pane** — **done** (follow-up correction). `PaneTransition` now stores
   `start_rects` and `target_rects` for every leaf plus one progress spring. During the motion the
   tab body renders an absolute layer at `lerp(start, target, progress)`, so the card and the
   survivor move on the same progress with all four edges. The old `FloatingSlot` presence state
   and its flex spacer were removed; the normal flex path now only runs at settled geometry.
4. **Floating zoom** — **done**. `⤢` on a floating card animates the card rectangle to the whole
   tab body and back to the stored floating rectangle. The pane remains floating, the maximize
   icon is accent while zoomed, and a drag or resize ends the zoom state. Evidence:
   `tmp/visual-164-zoom1`.
5. **PTY contract** — **done**. Target content widths are derived from the same target rectangles
   the transition paints and published once at `t = 0`; live geometry is deferred and flushed once
   at settle. Zoom publishes only the floating pane's target. The one reflow therefore matches the
   settled visible width by construction, and no per-frame resize stream was observed.
6. **Header layout and live motion** — **done** (follow-up correction). A split freezes the
   header at its pre-motion width (a pane born by the split uses its settled width) and releases
   the snapshot once at settle, so the split header changes in one step. During float, dock, zoom
   and maximize the header instead receives the card's current rectangle width every frame: the
   fit cascade retires the path, git chip and mode label as the card narrows, the close button
   stays pinned, and the controls never leave the right edge. Only a closing card keeps its
   pre-close content width. A newborn pane's header controls start at zero opacity and fade in with
   its card.
7. **Focus behaviour split** — **done**. The terminal dim switches instantly between `1.0` and
   `0.58`. The right-side header block keeps its spring fade but is always mounted as one opacity
   group, so the git chip, the mode label and the buttons fade together and cannot pop in steps;
   focus changes no longer reflow the title or path.
8. **Tiled maximize/restore animation** — **done**. `⤢` on a tiled pane now uses the same
   rectangle transition: the pane grows from its split rectangle to the whole body and returns, the
   icon is accent from the click, and the neighbours stay behind the moving card. A floating `⤢`
   keeps the card and returns to the stored floating rectangle.
9. **Motion robustness** — **done**. `SpringValue` clamps every integration step to one display
   frame, so a heavy first frame cannot swallow the morph; the transition loop now also calls
   `cx.notify()` with `request_animation_frame()` so a root repaint cannot be missed.
10. **Visual polish** — **done**. Floating card gets a 1 px border, a deep shadow, a raised surface
    and an accent float icon; the root-title duplication (`>_ / /`) is fixed; the default card is
    58% of the body, centred horizontally and 40% down.
11. **Tests** — **done**. `SplitTree::dock_at` and the pure float helpers (dock side, leaf
    rectangles, rect lerp, default rect, maximize/restore rect selection, spring timing) are
    pinned. `cargo test -p nexus-ui --lib` passes 293 tests (297 in the full gate's feature set).

## Verification

| Check | Result | Evidence |
|---|---|---|
| `scripts/check.sh` | pass (`CHECK_EXIT=0`); nexus-ui 297 tests with the gate's feature set | `tmp/check-iter164-h.log` |
| `scripts/package-macos.sh` | pass (`PACKAGE_EXIT=0`), 19 package checks | `tmp/package-iter164-e.log` |
| `cargo clippy -p nexus-ui --all-targets` | clean | before the full gate |
| Visual: split, float, zoom | diagonal 4-edge morph; zoom lands full body and returns to the same rect | `tmp/visual-164-zoom1`, `tmp/visual-164-final2` |
| Visual: dock left / right | correct side; survivor and card synchronized | `tmp/visual-164-dockleft1`, `tmp/visual-164-dockright2` |
| Visual: mouse isolation | no selection, scroll or focus leak | `tmp/visual-164-isolation1` |
| Maximize/restore rect selection | moving pane swaps to/from the body; neighbours stay | `maximize_and_restore_swap_only_the_moving_rect` |

## Not done / known limitations

- The window-only `screencapture`/ScreenCaptureKit path still fails on this macOS build
  (`SCStreamErrorDomain -3801`); demos used full-display recording. This is a system capture
  issue, not an app paint issue, and was already recorded in iteration 163.
- Closing a floating pane still animates from its old tree slot rather than from the card
  rectangle. It is outside this iteration's scope and is left as a follow-up.
- The transition layer paints the leaves without dividers for the duration of the motion. The
  divider returns on the first settled frame; with a 17 px gap already reserved, the change is a
  thin line appearing, not a geometry jump.

## Files

- `crates/nexus-ui/src/workspace.rs` — transition rect maps and body layer, zoom, header freeze,
  instant terminal dim, one-unit header fade, dock placement.
- `crates/nexus-ui/src/split_tree.rs` — `dock_at`; removed the now-unused `leaf_slot`.
- `crates/nexus-ui/src/motion.rs` — floating spring test.
- `crates/nexus-ui/src/pane.rs` — root title dedupe, diagnostic target-width getter.
- `docs/adr/0074-one-rectangle-per-pane.md` — decision.
- `docs/working/nexus-terminal-iteration-164-working.md` — iteration memory.
