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
stale-payload guard. The full gate, package and manual install/recording remain.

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

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/workspace.rs` | modified | Divider rule keeps the survivors' gap; title cache + measured ellipsis; close passes `defer_pty = false` and keeps the closing pane deferred. |
| `crates/nexus-ui/src/pane.rs` | modified | New `defer_pty_resize` flag, separated from `layout_animating`; PTY queue/prepaint checks use it. |
| `CHANGELOG.md` | modified | Iteration 163 entry. |
| `docs/working/nexus-terminal-iteration-163-working.md` | modified | Implementation decision, §4.5–§4.7, verification rows. |
| `docs/iteration_reports/nexus-terminal-iteration-163-report.md` | new | This report. |
| `docs/adr/0070-split-close-single-layout-truth.md` | new | Records the single-layout-truth close decision. |
| `docs/adr/0071-live-timeline-viewport.md` | new | One live timeline viewport; no row floor in the scene overlay; terminal-row bottom air; divider boundary guard. |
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
1. Install build 330 and launch it.
2. Open one tab, `Split Down` twice, focus the middle pane, close it with the header `×`.
3. The middle card should shrink once; the two survivors and their gap should move continuously,
   with no second jump after the card disappears. Repeat with `Split Right` for parity. The last
   output row must stay visible during the motion and after it, with a few pixels of air above the
   composer.
4. Open a tab whose title is longer than the pill: the first character and the trailing `…` must
   stay inside the pill.
5. Drag a divider in a two- and three-pane split: the ratio must follow the pointer, with no
   panic; a stale drag after a close must do nothing.
6. Switch horizontal ↔ vertical tabs and confirm the existing instant switch still works.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Frame-by-frame recording of the close | The visual harness could not attach to an on-screen window in this environment; app-render frames were static. | `tmp/visual-163-close/` |
| Animated tab mode switch and show/hide | Product/design follow-up; independent of the close fix. | Working document §6.4 |
| Real install + manual close check | Requires the user's live session; the package is ready. | `dist/Nexus Terminal.app` |
| Balance-ratio drag parity with Rex | The boundary drag is fixed and works; exact divider-offset compensation and a snap-to-equal gesture are not implemented. | Working document §4.8 |

## Notes for the next iteration

- Install build 329 and verify the vertical middle close at normal speed; if a residual step is
  visible, the next measurement is the PTY `rows` value per frame (the resize is now live, so a
  step would point at the debounce boundary, not the divider).
- The title cache is keyed by tab id and one settled geometry. If the animated mode switch starts
  rendering both tab representations at once, give the cache a per-representation key.
- The tab-chrome spring design in working document §6.4 is the next animation step; it does not
  depend on this iteration's changes.
