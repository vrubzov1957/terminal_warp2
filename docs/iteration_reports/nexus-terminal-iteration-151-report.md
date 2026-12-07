# Iteration 151 report: Rex-style chrome, palette focus and the polish list

**Project:** Nexus Terminal · **Date:** 2026-12-07 · **Working document:**
`docs/working/nexus-terminal-iteration-151-working.md`
**ADR:** `docs/adr/0044-rex-chrome-and-overlay-focus.md`

## Status

**PARTIAL** — every requested chrome, interaction, motion and feature-flag item is implemented and
the automated gates pass. The remaining gap is verification, not implementation: the visual harness
cannot synthesise pointer clicks or keystrokes, so the cwd click, Git split click, palette typing and
`Esc` are covered by code paths and unit/static contracts rather than an automated end-to-end
gesture. Those gaps are listed under “Not done and limitations”.

## What was done

1. **Cactus recommendations behind a feature — done.** `nexus-ui/cactus` (empty feature) and
   `nexus-app/cactus = ["nexus-ui/cactus"]`. `CACTUS_RECOMMENDATIONS` gates both
   `schedule_intent_tip` and the composer tip. Evidence: `crates/nexus-ui/src/pane.rs`.
2. **End-ellipsis for tab names — done.** `ellipsize_end` replaces tail slicing in horizontal and
   vertical labels; `text_ellipsis` still guards pixel overflow. Test:
   `tab_titles_end_with_an_ellipsis_instead_of_the_tail`.
3. **Tab strip reaches the chrome edges — done.** The root no longer pads the title area; a 40 px
   strip hosts a 30 px group with 28 px pills. Evidence: `/tmp/nexus-visual-151-chrome/chrome.png`.
4. **One rounded tab group; active pill inset; vertical rows too — done.** Group `rounded_lg` +
   `surface_muted` + 1 px border; pills are transparent until selected. Evidence: chrome, vertical
   and settings screenshots.
5. **Tab colour is a bottom strip, not the body — done.** `TabColor::strip()`; 2 px accent at the
   pill bottom, 2 px left accent on rail rows. Test:
   `custom_tab_colours_become_a_strip_not_a_background`.
6. **No traffic-light reserve in macOS fullscreen — done.** `traffic_light_inset(window, zoom)`
   returns 8 px when `window.is_fullscreen()`.
7. **Custom header icons — done.** `split-right.svg`, `split-down.svg`, `duplicate.svg`,
   `maximize.svg`, `close.svg`, `palette.svg`, `session.svg`; fixed 22 px hit boxes. Evidence:
   header in every screenshot.
8. **`Terminal` → `Classic` — done.** Toggle shows the target mode; command renamed to
   `Toggle Classic / Blocks`. Evidence: `/tmp/nexus-visual-151-classic/classic.png` (shows `Blocks`).
9. **Tab add/close animation — done.** Presence springs drive `flex_grow`; `ClosingTabGhost` shrinks
   in the removed slot; ghosts step chrome-wide. Evidence: `/tmp/nexus-visual-151-tabs/t26.png`
   (neighbour width transition before the new pill) and `t5.png` (settled two-pill strip).
10. **Split completion jerk — done, in two stages.** Deferred geometry flushes when all springs are
    within 0.4 % of target (`SpringValue::near_target`), not only at exact settle. That removed the
    late reflow but the maintainer still saw a 12 px strip flicker at the scrollbar edge. Frame
    capture plus temporary layout instrumentation proved the real cause: taffy only fills the row
    when `sum(flex_grow) >= 1.0`, and the two child springs can sum to `0.99999994`, which makes it
    subtract the gaps twice and leave a gap-sized hole. `split_grow_factors` now normalizes the
    factors to `SPLIT_GROW_TOTAL = 2.0` for both axes. Evidence: `motion.rs`,
    `workspace.rs::split_grow_factors` and its three unit tests, `/tmp/nexus-split-clean` (40
    captured split frames, zero short rows) and `/tmp/nexus-split-v` (vertical split, bottom edge
    fixed through the animation).
11. **cwd opens the system file manager — done.** Clickable cwd chip calls
    `reveal_in_file_manager`; handler is not attached for tabs with `ssh_host_id`.
12. **`Esc` closes `Cmd+P` — done.** Root `capture_key_down` closes the palette and restores terminal
    focus before the TUI sees the key.
13. **Vertical tabs stay visible on Settings — done.** Settings/Hosts render inside the rail layout.
    Evidence: `/tmp/nexus-visual-151-settings/settings.png` (rail, Settings tab selected, exit path
    visible).
14. **Full-height vertical rail with the actions in its first row — done.** No compact top bar; rail
    header has session launcher, Hosts/SSH, palette, new tab; macOS windowed mode gets a 28 px top
    inset, fullscreen does not. Evidence: `/tmp/nexus-visual-151-vertical/vertical.png`.
15. **Palette keys no longer leak to a running TUI — done.** `chrome_overlay_owns_focus` is synced
    from `command_palette_open` before the pane paints and disables the focus re-assertion.
16. **Git Review opens as a horizontal split — done.** `open_git_review_split` splits right and calls
    `PaneView::open_git_review_at(root)` (the source pane already knows the repository root). Diff
    typography is smaller by default (row 19 px, text 9.5 px).
17. **Palette follows the theme (added mid-iteration) — done.** `apply_component_theme` maps the
    product `Palette` into gpui-component colors and tokens at startup and on theme switch; the
    palette element also receives the product background/foreground/border. Evidence:
    `/tmp/nexus-visual-151-palette2/palette.png` (Horizon) and
    `/tmp/nexus-visual-151-palette-bright4/initial.png` (Horizon Bright, readable key badges).

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/workspace.rs` | modified | Full-bleed strip, unified group, colour strip, presence springs, closing tab ghosts, vertical rail, screen layout, git split, cwd click, overlay focus sync, Esc capture, end ellipsis |
| `crates/nexus-ui/src/pane.rs` | modified | `chrome_overlay_owns_focus`, `open_git_review_at`, `git_repository_root`, Cactus gate, smaller diff typography |
| `crates/nexus-ui/src/theme.rs` | modified | `apply_component_theme` for gpui-component colors/tokens |
| `crates/nexus-ui/src/motion.rs` | modified | `SpringValue::near_target` for the early split flush |
| `crates/nexus-ui/src/workspace.rs` | modified | Follow-up: `split_grow_factors`/`SPLIT_GROW_TOTAL` keep the split layout above taffy's partial-fill threshold; the empty SSH overlay placeholder is absolute |
| `crates/nexus-ui/src/actions.rs` | modified | Palette command renamed to `Toggle Classic / Blocks` |
| `crates/nexus-ui/src/lib.rs` | modified | Re-export `apply_component_theme` |
| `crates/nexus-ui/Cargo.toml` | modified | `cactus` feature |
| `crates/nexus-app/Cargo.toml` | modified | `cactus` feature forwarding |
| `crates/nexus-app/src/main.rs` | modified | Sync component theme after the startup theme setup |
| `crates/nexus-ui/assets/icons/*.svg` | new | Seven action icons (split, duplicate, maximize, close, palette, session) |
| `scripts/static-validate.py` | modified | `iteration_151_contracts()` guard |
| `docs/adr/0044-rex-chrome-and-overlay-focus.md` | new | Decisions and consequences |
| `docs/working/nexus-terminal-iteration-151-working.md` | modified | Reconciled with the post-150 tree and updated with the implementation record |
| `CHANGELOG.md` | modified | Iteration 151 entry |

## Key decisions

- Full-bleed chrome with padded content, one tab group, colour as a strip — ADR 0044.
- Vertical rail owns all screens and the window height — ADR 0044.
- Overlay focus ownership is explicit on the pane, not inferred from the window — ADR 0044.
- Split geometry flushes near the target instead of at settle — ADR 0044.
- Product palette is pushed into gpui-component on every theme change — ADR 0044.
- Cactus is a compile-time feature with an inert state machine when off — ADR 0044.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `scripts/cargo-nexus.sh fmt --all -- --check` | passed | clean |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | passed | no warnings |
| `scripts/cargo-nexus.sh clippy -p nexus-ui --features cactus -- -D warnings` | passed | feature compiles |
| same with `skills`, `mascot` | passed | unchanged feature combinations |
| `scripts/cargo-nexus.sh test -p nexus-ui` | passed | 236 tests |
| `scripts/cargo-nexus.sh test --workspace` | passed | all suites, 0 failures |
| `python3 scripts/static-validate.py` | passed | 121635 files, `iteration_151_contracts()` |
| `NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh …` | passed | see evidence table below |
| Pointer click on cwd / Git summary | not run | the harness injects actions, not mouse clicks |
| Keystroke typing in the palette and `Esc` | not run | the harness has no key injection; covered by the root capture and focus-ownership contract |

**Pre-existing errors:** none introduced. `block v0.1.6` future-incompatibility warning is pre-existing.

**Fixed errors and their regression tests:** the palette focus theft is fixed in the pane guard; the
early split flush is covered by `near_target` plus the existing split tests.

### Visual evidence

| Capture | Result |
|---|---|
| `/tmp/nexus-visual-151-chrome/chrome.png` | full-bleed strip, unified group, custom icons, `Classic` |
| `/tmp/nexus-visual-151-vertical/vertical.png` | full-height rail, action row, two tabs |
| `/tmp/nexus-visual-151-settings/settings.png` | vertical rail + Settings, no trap |
| `/tmp/nexus-visual-151-split/settled.png` | horizontal split with independent headers |
| `/tmp/nexus-visual-151-tabs/t26.png`, `t5.png` | tab width transition and settled two-tab group |
| `/tmp/nexus-visual-151-palette2/palette.png` | palette on Horizon (product surface/border/accent) |
| `/tmp/nexus-visual-151-palette-bright4/initial.png` | palette on Horizon Bright, readable key badges |
| `/tmp/nexus-visual-151-classic/classic.png` | classic mode, toggle reads `Blocks` |

## Commands

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

scripts/cargo-nexus.sh fmt --all -- --check
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-151-chrome \
  --screenshot chrome=6 --wait 5
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-151-vertical \
  --action toggle-vertical-tabs --action new-tab --screenshot vertical=7 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-151-settings \
  --action toggle-vertical-tabs --action open-settings --screenshot settings=7 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-151-palette-bright4 \
  --action set-theme-horizon-bright --action open-command-palette --wait 7
```

**Manual verification:**
1. Click the cwd chip in a local pane — Finder opens that folder; repeat on an SSH tab — nothing opens.
2. Run a fullscreen TUI, press `Cmd+P`, type — text lands in the palette, `Esc` closes it and the TUI
   resumes receiving keys.
3. Click the Git summary — the pane splits and the right side shows the diff with smaller text.
4. Enter fullscreen on macOS — the strip starts at the window edge with no traffic-light band;
   toggle vertical tabs — the rail starts below the menu bar with a top inset.
5. Add and close tabs repeatedly — pills grow/shrink, no snap; a closed pill fades where it was.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Pointer-driven flows (cwd, Git pill, icon buttons) automated | Harness dispatches actions, not clicks | `scripts/visual_test.py` |
| Palette typing/`Esc` end-to-end | No key injection in the harness | `render()` capture + `chrome_overlay_owns_focus` |
| Split end-flicker regression as an automated layout assertion | The harness cannot inject a 120 Hz layout sequence; the threshold is unit-tested and frame-captured instead | `split_grow_factors` tests, `/tmp/nexus-split-clean` |
| Vertical split mid-animation frame-by-frame proof | Self-capture tops out at ~10 fps in the debug build | `/tmp/nexus-split-v` (bottom edge fixed at y=1178 in every captured frame) |
| Tab colour strip screenshot | No scripted tab-colour assignment | `TabColor::strip` unit test |
| Vertical row add/close width animation | Rail renders rows directly; ghosts settle but rows snap | ADR 0044 consequences |
| Fullscreen inset exercised | Harness runs a windowed window | `traffic_light_inset` reads `window.is_fullscreen()` |
| Cactus code fully removed from the default binary | State machine stays compiled but inert | `CACTUS_RECOMMENDATIONS` |

## Follow-up after commit 1641653

The maintainer reported that the split still "could not decide on its position" at the end: two or
three jumps and a 12–24 px empty strip to the right of the right pane. Temporary instrumentation of
the pane bounds, split slots, divider and container showed the split container declaring 940 px while
the two slots only claimed 913 px. The gap equals the row gaps, which is taffy's partial-fill branch:
`sum(flex_grow) = 0.99999994` makes taffy multiply the initial free space by the sum and subtract the
gaps again. The fix normalizes every split axis' grow factors to a fixed total, so the layout always
takes the full-fill branch while the animated ratio is unchanged. The empty SSH overlay placeholder
was also made absolute so a non-visible overlay can never participate in the row.

## Notes for the next iteration

- Add pointer/key injection to the visual harness so cwd, Git split and palette focus become
  end-to-end regressions instead of code-path checks.
- Consider moving the tab-colour strip into a shared `tab_pill` element used by the rail and the
  strip; the rail currently duplicates geometry.
- The tab group is content-sized; with many tabs the active tab can be clipped at the group edge.
  A real horizontal scroller (or a min-width floor) is the next chrome follow-up.
- Iteration 152 (SSH/project splits + restore) can now reuse `open_git_review_split`'s pattern for
  side-by-side review panes.
