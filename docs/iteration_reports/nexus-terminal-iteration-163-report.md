# Iteration 163 report: one continuous split-close animation and honest tab ellipsis

**Project:** Nexus Terminal · **Date:** 2026-12-10 · **Working document:**
`docs/working/nexus-terminal-iteration-163-working.md`

## Status

**PARTIAL**

The split-close second layout step is removed in code and pinned by tests: the animated frame now
keeps the divider that becomes the survivors' gap, and survivors reflow with the existing PTY
debounce during the motion instead of after it. The tab title is ellipsized with a real text
measurement and cached per tab. `scripts/check.sh` is green. The package build is ready; a
frame-by-frame recording of the close and the real install remain, because the visual harness
could not attach to an on-screen window in this environment.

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

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/workspace.rs` | modified | Divider rule keeps the survivors' gap; title cache + measured ellipsis; close passes `defer_pty = false` and keeps the closing pane deferred. |
| `crates/nexus-ui/src/pane.rs` | modified | New `defer_pty_resize` flag, separated from `layout_animating`; PTY queue/prepaint checks use it. |
| `CHANGELOG.md` | modified | Iteration 163 entry. |
| `docs/working/nexus-terminal-iteration-163-working.md` | modified | Implementation decision, §4.5–§4.7, verification rows. |
| `docs/iteration_reports/nexus-terminal-iteration-163-report.md` | new | This report. |
| `docs/adr/0070-split-close-single-layout-truth.md` | new | Records the single-layout-truth close decision. |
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
  avoids a new resize path.
- **Measured ellipsis with a per-tab cache.** Correctness requires the platform shaper, but
  shaping on every terminal frame would load the UI thread. The cache key is the settled slot
  geometry, so a title/resize/font change pays for one search and ordinary frames do no text work.
- **Tab-chrome animations stay out of this iteration.** The mode switch and show/hide need a
  presentation spring and a pointer/focus owner; they are independent of the close fix and are
  recorded as a follow-up.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `scripts/check.sh` | passed | `CHECK_EXIT=0` |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets` | passed | No warnings |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-ui --lib closing_dividers` | passed | `closing_dividers_leave_the_survivors_gap_in_place` |
| `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-ui --lib tab_title` | passed | 5 tests, including the measured-ellipsis regression |
| `python3 scripts/static-validate.py` | passed | 128979 files; iteration-151 chrome markers intact |
| `python3 scripts/visual_test.py --action split-down … close-pane` | failed | The debug app rendered, but the harness found no on-screen window and the app-render frames were static; the close motion could not be captured. |
| `./scripts/package-macos.sh` | passed | Build 0.1.159 (329); 19 verifier checks |

**Pre-existing errors:** none observed on the base commit.

**Fixed errors and their regression tests:**
- Interior split close inserted a 17 px divider in the settle frame — test
  `closing_dividers_leave_the_survivors_gap_in_place` (`crates/nexus-ui/src/workspace.rs`).
- Tab titles clipped the first character and the trailing `…` — test
  `tab_title_ellipsis_fits_the_measured_box` (`crates/nexus-ui/src/workspace.rs`).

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
1. Install build 329 and launch it.
2. Open one tab, `Split Down` twice, focus the middle pane, close it with the header `×`.
3. The middle card should shrink once; the two survivors and their gap should move continuously,
   with no second jump after the card disappears. Repeat with `Split Right` for parity.
4. Open a tab whose title is longer than the pill: the first character and the trailing `…` must
   stay inside the pill.
5. Switch horizontal ↔ vertical tabs and confirm the existing instant switch still works.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Frame-by-frame recording of the close | The visual harness could not attach to an on-screen window in this environment; app-render frames were static. | `tmp/visual-163-close/` |
| Animated tab mode switch and show/hide | Product/design follow-up; independent of the close fix. | Working document §6.4 |
| Real install + manual close check | Requires the user's live session; the package is ready. | `dist/Nexus Terminal.app` |

## Notes for the next iteration

- Install build 329 and verify the vertical middle close at normal speed; if a residual step is
  visible, the next measurement is the PTY `rows` value per frame (the resize is now live, so a
  step would point at the debounce boundary, not the divider).
- The title cache is keyed by tab id and one settled geometry. If the animated mode switch starts
  rendering both tab representations at once, give the cache a per-representation key.
- The tab-chrome spring design in working document §6.4 is the next animation step; it does not
  depend on this iteration's changes.
