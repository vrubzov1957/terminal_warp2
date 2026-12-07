# Working document: iteration 151 — Rex-grade chrome, motion exactness and the polish list

> **Document status: IMPLEMENTED (pending commit).**
> Drafted on 2026-12-07 right after iteration 148 (`76c1e76`) and reconciled on 2026-12-07 against
> the post-150 tree (`12500c2`). Sections 1–4 came from `tmp/rec145-3.md`; section 5 is the
> maintainer request that arrived with `tmp/nex150.png` and `tmp/rex2.png`. Every request now has a
> code location and a state, so nothing is “implemented” by assumption.

## 1. Objective

Finish the Rex-like chrome and motion layer, and close the accumulated visual polish list:

- open/close without a terminal jerk, visible closing overlays, animated tab pills;
- one unified, rounded tab container (horizontal and vertical) with a colour strip instead of a
  coloured tab background;
- full-height vertical tabs that never hide navigation, including on the Settings screen;
- a macOS fullscreen layout with no traffic-light reserve;
- custom pane-header icons, a `Classic | Blocks` toggle, clickable cwd, a real split Git review;
- a command palette that owns the keyboard while it is open;
- Cactus recommendations behind a compile-time feature, like `skills` and `mascot`.

It remains a UI/motion iteration: no new terminal engine and no second output path.

## 2. Reconciled baseline (post-149/150)

| Area | State at `12500c2` | Consequence for 151 |
|---|---|---|
| Timeline | 149 row model is live in both engines | Tab/pane motion must not touch `pane.rs` paint internals beyond cursor/opacity |
| Engine | alacritty default, Ghostty opt-in; frame contract unchanged | Chrome work is engine-independent |
| Split ratio | Per-axis `SpringValue`s; PTY/grid resize frozen while `layout_animating`, flushed only at full settle (`workspace.rs:9184`, `pane.rs:5963`) | The 148-recorded completion jerk is the single deferred reflow at settle |
| Pane close | `ClosingPaneOverlay` fades over the expanded neighbour | Keep; verify overlay teardown under spam |
| Pane focus | `pane_opacity` spring `1.0 ↔ 0.58` | Keep; add hollow cursor only if the paint path allows it cheaply |
| Tab open | `tab_opacity` only (`workspace.rs:8024`); slot width is uniform and changes instantly | Needs a width-presence spring |
| Tab close | Removed instantly; no closing ghost | Needs a closing pill ghost |
| Tab colours | Whole tab background tinted (`TabColor::background`) | Replace with a bottom colour strip |
| Tab strip | `h(28 * zoom)` inside the global `.p(10)` (`workspace.rs:8071`, `13573`); fixed 92 px drag area | Needs a full-bleed 34–36 px strip, unified rounded group, fullscreen inset |
| Vertical tabs | 200 px rail + a separate 28 px compact top bar | Rail must span the full height and host the action icons |
| Settings | Renders as a full-width screen outside the tab area (`workspace.rs:13621`) | With vertical tabs, the rail disappears and the user is trapped |
| Header icons | Text glyphs `⬌ ⬍ ❐ ⤢ ×` (`workspace.rs:9606`) | Replace with project SVGs; keep fixed hit boxes |
| Mode toggle | Label says `Blocks`/`Terminal` | Rename to `Classic`/`Blocks` |
| cwd in header | Static text | Click opens the platform file manager for local tabs only |
| Command palette | `CommandState::focus` is called on open (`workspace.rs:5190`) | Pane re-asserts focus while a foreground TUI runs (`pane.rs:20588`), stealing keys |
| Git review | Opens inside the focused pane, full pane surface | Header click should create a horizontal split with the review on the right |
| Cactus tips | Always compiled, scheduled from the composer | Needs a `cactus` feature, off by default |

## 3. Request map (every item is visible in the report)

| # | Request | Recon state | Planned change |
|---|---|---|---|
| 1 | Cactus recommendations behind a feature flag | Not done — always compiled | Add `nexus-ui/cactus` + `nexus-app/cactus`; gate the online state, scheduling and tip rendering |
| 2 | Long tab names truncated with an end ellipsis | Partial — `tail_tab_title` keeps the tail, no `…` | New end-ellipsis helper for tab labels; keep tail for paths |
| 3 | Tab strip still taller than the pills / dead band under them | Not done — 28 px strip inside a 10 px padded root | Full-bleed 36 px strip; 28 px pills vertically centred; content padding only |
| 4 | One rounded tab container, active tab highlighted inside; same for vertical | Not done — every tab is its own bordered block | Unified `rounded_lg` group with inset active pill; rail rows get the same treatment |
| 5 | Tab colour is a strip at the bottom, not the tab background | Not done — `TabColor::background` | Neutral pill background + 2 px colour strip (non-Standard colours) |
| 6 | No traffic-light reserve in macOS fullscreen | Not done — fixed 92 px drag area | `window.is_fullscreen()` aware inset on `target_os = "macos"` |
| 7 | Custom Split/Duplicate/Maximize/Close icons; all must work | Not done — text glyphs | Add five SVG assets, render with `gpui::svg`, fixed 22 px hit boxes |
| 8 | Rename `Terminal` toggle to `Classic` (`Classic`/`Blocks`) | Not done | Label becomes the target mode |
| 9 | No tab-add animation; tab close snaps | Not done | Width-presence spring for opening, closing pill ghost for removal |
| 10 | Split animation jumps at completion | Open (148) | Flush the deferred geometry when the springs are within 0.4 % of target, not only at settle |
| 11 | Click cwd in pane header opens the system file manager (local only) | Not done | Clickable cwd chip; `reveal_in_file_manager`; disabled for SSH tabs |
| 12 | `Esc` closes the `Cmd+P` palette | Partial — binding exists in the Command context | Keep palette focus; root capture fallback closes it |
| 13 | Vertical tabs vanish on Settings and trap the user | Not done | Render the rail for Terminal, Settings and Hosts screens |
| 14 | Vertical tabs full height, icons in the rail's first row, macOS inset only when windowed | Not done | Remove the compact top bar in vertical mode; rail header row with SSH/palette/session/new-tab |
| 15 | Palette keys leak into the foreground terminal program | Not done — focus re-assertion at `pane.rs:20588` | Pane learns that a chrome overlay owns focus and stops re-asserting |
| 16 | Git changes should split horizontally with a smaller diff on the right | Not done — full-pane review | Header git click splits, opens review in the new pane, smaller diff typography |

## 4. Motion rules (unchanged)

1. One motion module, one set of curves. `SpringValue` retargets in place; `reduce_motion` snaps.
2. Close is a snapshot, never a squeeze: remove the node, expand the neighbour, fade the overlay.
3. No ambient animation; a settled UI requests zero frames.
4. Chrome motion must not reflow the shell every frame. The PTY/grid geometry is deferred during a
   split spring and flushed while the divider is still moving, never after it stopped.
5. Tab width never depends on a per-frame `layout` refresh outside the strip.

## 5. Staged plan

### Stage 0 — Recon (done)

- Read the post-150 tree, `tmp/rex2.png`, `tmp/nex150.png`, `tmp/rec145-3.md`.
- Located every request in code (section 3).
- Confirmed the split jerk mechanism: `layout_animating` freezes the resize and the only flush runs
  when every spring is exactly settled.

### Stage 1 — Chrome skeleton (items 3–8, 13–14)

- Root layout: top bar full-bleed horizontally; 10 px padding on the content region only.
- Horizontal strip: 36 px, unified rounded tab group, 28 px pills, traffic-light inset aware of
  fullscreen, right-side action cluster.
- Vertical rail: full height, header row with the action icons, traffic-light inset only when
  windowed, tab rows as unified rounded pills, Settings/Hosts screens render inside the rail.
- Tab colours render as a bottom strip; the active pill is a neutral raised surface.
- Five SVG header icons; fixed 22 px boxes; verify every action still fires.

### Stage 2 — Interaction (items 11–12, 15–16)

- Make cwd clickable with a remote guard.
- Add `chrome_overlay_owns_focus` to `PaneView`; the workspace sets it for the palette and clears it
  on close. Add a root capture `Esc` fallback.
- Add `open_git_review_split`; header git click uses it; smaller diff typography.

### Stage 3 — Motion (items 9–10)

- Tab opening: per-tab presence spring multiplied into the flex slot; closing: a ghost pill that
  shrinks and fades in the removed slot.
- Split flush threshold at 0.4 % of target; keep the settle flush as the final authority.

### Stage 4 — Cactus flag (item 1)

- `cactus` feature on `nexus-ui` and `nexus-app`; gate `OnlineCactusState`, its fields, the
  fallback scheduler and the composer tip. Default build has no Cactus surface.

### Stage 5 — Gates, visuals, docs

- `fmt`, workspace clippy, `skills`/`mascot` clippy, `cactus` clippy, tests, static validation.
- Visual set: horizontal tabs (default, many tabs, colour strip), vertical tabs, vertical tabs on
  Settings, fullscreen, custom icons, git split, palette open/typing, end-ellipsis.
- Update CHANGELOG, ADR 0044 (chrome/motion contract), iteration report.

## 6. Acceptance checklist

- [ ] The tab strip reaches the window edge; pills are vertically centred with no dead band.
- [ ] All tabs live in one rounded container; the active pill is inset; no per-tab borders.
- [ ] Custom tab colours appear as a bottom strip, never as the tab background.
- [ ] Long tab names end with `…` and never slide under `×`.
- [ ] New tabs grow in; closed tabs shrink out; no snap at either end.
- [ ] A split spring has no visible jump when the divider stops.
- [ ] macOS fullscreen has no left traffic-light reserve.
- [ ] Five header actions have custom icons and all work.
- [ ] The mode toggle reads `Classic`/`Blocks`.
- [ ] Clicking cwd opens the file manager for local tabs and does nothing for SSH.
- [ ] `Esc` closes the palette; typing goes to the palette even when a TUI is running.
- [ ] Vertical tabs stay visible on Settings and Hosts; the rail spans the full height; icons live
      in its first row.
- [ ] Git changes open a horizontal split with the review on the right, smaller text.
- [ ] Cactus is absent from the default build and present with `--features cactus`.
- [ ] Idle frames remain zero; `reduce_motion` snaps every transition.

## 7. Verification plan

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

scripts/cargo-nexus.sh fmt --all
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features cactus -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-151-chrome \
  --command 'seq 1 5' --screenshot chrome=5 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-151-vertical \
  --action toggle-vertical-tabs --screenshot vertical=5 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-151-settings \
  --action toggle-vertical-tabs --action open-settings --screenshot settings=6 --wait 4
```

Frame captures for the split spring come from `NX_VISUAL_TEST_CAPTURE_INTERVAL_MS` defaults; the
report links the before/after frame dirs.

## 8. Risks

| Risk | Handling |
|---|---|
| Root padding removal shifts every overlay | Overlays are absolute against the root; verify palette/tab menu/SSH prompt positions |
| Unified strip breaks tab drag hit-testing | Keep the same slot widths and `on_drag`; only the visual background moves into the group |
| Vertical rail restructure breaks Settings controls | Render Settings inside the same flex row it already expects; only wrap it |
| Palette focus guard regresses TUI input | Guard is tied to an explicit overlay flag set only while the palette/menus are open |
| Cactus cfg-gating leaves orphan imports | `cactus` clippy gate and the default workspace clippy both run |
| Split flush too early looks like a mid-animation wrap | Threshold is 0.4 %; measure frames; keep the exact-settle flush |

## 9. Report / ADR needs

- ADR 0044: chrome contract — unified tab group, colour strip, vertical rail ownership, overlay
  focus, split flush threshold, Cactus feature.
- Iteration 151 report: request-by-request table, screenshots, gate results, honest gaps.
- CHANGELOG: chrome, motion, palette focus, Git split, Cactus flag.

## 10. Implementation record (2026-12-07)

Every request is implemented in the working tree; gates and evidence are in the iteration report.

| # | Result | Code |
|---|---|---|
| 1 | Done | `cactus` feature in `nexus-ui`/`nexus-app`; `CACTUS_RECOMMENDATIONS` gates scheduling and the composer tip |
| 2 | Done | `ellipsize_end` for horizontal/vertical tab labels |
| 3 | Done | full-bleed 40 px strip, 30 px group, 28 px pills; content padding only around panes |
| 4 | Done | one `rounded_lg` group with inset active pills; vertical rows share the same shape |
| 5 | Done | `TabColor::strip()` painted as a 2 px bottom accent; no coloured tab body |
| 6 | Done | `traffic_light_inset(window, zoom)`; 8 px when fullscreen or non-macOS |
| 7 | Done | `split-right/split-down/duplicate/maximize/close.svg`, rendered through `action_icon` in 22 px hit boxes |
| 8 | Done | header toggle reads `Classic` in blocks mode, `Blocks` in classic mode; palette command renamed |
| 9 | Done | per-tab presence springs for opening; `ClosingTabGhost` shrinks removed pills in place |
| 10 | Done | deferred PTY/grid flush when springs are within 0.4 % of target (`SpringValue::near_target`) |
| 11 | Done | clickable cwd chip; `reveal_in_file_manager`; guarded by `ssh_host_id` |
| 12 | Done | root-level capture closes the palette on `Esc` |
| 13 | Done | Settings and Hosts render inside the vertical rail layout |
| 14 | Done | full-height rail, header action row (session/hosts/palette/new tab), macOS top inset only while windowed |
| 15 | Done | `chrome_overlay_owns_focus` on `PaneView`; workspace syncs it from `command_palette_open` |
| 16 | Done | `open_git_review_split` creates a right split and opens the review via `open_git_review_at`; diff rows 19 px, 9.5 px text |
| + | Done | gpui-component theme synced from the product palette (`apply_component_theme`), so the palette follows Horizon/Horizon Bright and its border/accent |

### Known implementation notes

- The tab group is content-sized inside the strip; adding a tab briefly lets the existing tab absorb
  the empty track before the new presence grows. It reads as a width transition, not a snap.
- Vertical tab opening/closing currently fades via the same presence map only in the horizontal
  strip; the rail renders rows directly. Ghosts are stepped chrome-wide so they cannot leak.
- The Git split click path cannot be driven by `scripts/visual_test.py` (it has no pointer clicks);
  verification is compile + unit review of the split/review contract, with the visual evidence for
  splits coming from the existing split action.

## 11. Verification record

| Command | Result |
|---|---|
| `scripts/cargo-nexus.sh fmt --all -- --check` | passed |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | passed |
| `clippy -p nexus-ui --features cactus/skills/mascot` | passed |
| `scripts/cargo-nexus.sh test -p nexus-ui` | 236 passed |
| `scripts/cargo-nexus.sh test --workspace` | passed |
| `python3 scripts/static-validate.py` | passed, 121635 files |
| visual: default chrome | `/tmp/nexus-visual-151-chrome/chrome.png` |
| visual: vertical tabs | `/tmp/nexus-visual-151-vertical/vertical.png` |
| visual: vertical tabs + Settings | `/tmp/nexus-visual-151-settings/settings.png` |
| visual: split | `/tmp/nexus-visual-151-split/settled.png` |
| visual: palette (Horizon) | `/tmp/nexus-visual-151-palette2/palette.png` |
| visual: palette (Horizon Bright) | `/tmp/nexus-visual-151-palette-bright4/initial.png` |
| visual: new tab | `/tmp/nexus-visual-151-tabs/t5.png` |

## 12. Follow-up: split end-flicker root cause (post-commit)

The commit `1641653` shipped the near-target PTY flush, but the maintainer still saw the split
"not deciding on its position" with two or three jumps and a 12–24 px empty strip right of the right
pane. The visual harness cannot record a 200 ms spring at 60 Hz in the debug build, so the
investigation used the self-capture frames plus temporary `NEXUS_SPLIT_DEBUG` instrumentation of:

- each pane's card/body bounds,
- the split slots and their `flex_grow` weights,
- the divider bounds and the split container bounds.

### Evidence

- Bad frames had slot widths summing to 913 px in a 940 px container: `452.0 + 461.0`,
  `456.5 + 456.5`, `439.5 + 473.5` — always exactly 12 px short.
- The 12 px equals the two 6 px row gaps. taffy 0.13 only distributes all free space when
  `sum(flex_grow) >= 1.0`; below that it multiplies the initial free space by the sum and subtracts
  the gaps again, leaving the remainder at the end of the row.
- The two independent child springs converge to `0.5 + 0.5`, which in `f32` is repeatedly
  `0.99999994`. That is the entire trigger; no stale styles were involved.

### Fix

- `split_grow_factors(weights)` scales the factors to `SPLIT_GROW_TOTAL = 2.0`, preserving the
  animated ratio and guaranteeing the full-fill branch. The raw weights are never passed to
  `flex_grow`. Applies to both axes and to 3+ children.
- The empty SSH connection overlay placeholder became `absolute().inset_0()`; a placeholder for an
  overlay must never be a flex sibling of the pane tree.
- Three unit tests cover the threshold (including `0.49999994 + 0.50000006`), ratio preservation and
  degenerate inputs.

### Verification

- Three instrumented split runs: 58 rendered frames, zero frames with a short row.
- `/tmp/nexus-split-clean`: 40 captured horizontal-split frames, the right card's border is at the
  container edge in every frame.
- `/tmp/nexus-split-v`: vertical split, the bottom card border stays at the window edge in every
  captured frame, including the mid-animation frame.
- Frame cadence during capture (~100 ms) is the self-capture cost of `render_to_image` + PNG encode
  in the debug build, not the interactive frame rate; removing the instrumentation restored the
  normal cadence.
