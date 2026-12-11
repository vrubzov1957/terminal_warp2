# Iteration 158 report: Settings in its own window

**Project:** Nexus Terminal · **Date:** 2026-12-12 · **Working document:**
`docs/working/nexus-terminal-iteration-158-working.md` · **ADR:**
`docs/adr/0076-settings-window-second-host.md`

## Status

**PARTIAL (158-A done)**

The deferred Settings window is implemented after iterations 159/160/164. `Cmd+,`, the macOS
`Settings…` menu item and a main-window control open one real, non-modal Settings window over the
live terminal. The fallback in-window screen remains behind `NEXUS_SETTINGS_WINDOW=0`. 158-B
(contrast/force-palette policy), 158-C (fullscreen harness mode) and frame persistence are not part
of this change.

## What shipped

1. **Second host, one view.** `SettingsWindowRoot` holds `Entity<WorkspaceView>` and delegates to
   `WorkspaceView::render_settings_window`. The ~4k-line settings tree, its search/section state
   and its callbacks are reused unchanged. Both windows read one `AppConfig`, one palette and one
   set of settings notices, so theme and typography changes stay in step.
2. **Window lifecycle.** One instance; a repeat `Cmd+,` focuses it. `Done`, the back control, `Esc`
   and `Cmd+W` close only Settings. Closing the main window closes Settings. The red traffic light
   clears the stored handle so the next open is fresh. The fallback screen is forceable with
   `NEXUS_SETTINGS_WINDOW=0|false|off|no|screen`.
3. **Main-window entry.** The top bar has a sliders button (`sliders.svg`, `open-settings`) next to
   the command palette. The previous gear glyph was visually a sun and was replaced.
4. **Day/night control in Settings.** The Settings titlebar has a `☀`/`☾` control at the top right.
   It writes an explicit Light/Dark mode and never selects System; System remains only on the
   Appearance page.
5. **Switch motion.** Switches keep the classic track/thumb geometry but animate with an
   element-local seeded spring (`with_spring`). Already-on rows paint at target on the first frame;
   a click retargets only the switch subtree. Save/apply is coalesced 220 ms after the last edit so
   validation, disk write and pane re-apply do not run during the first animation frames.
6. **Saving from the Settings window.** `save_config` applies pane/font config against the workspace
   window, not the Settings window, because composer auto-grow and font fallback read the main
   window's viewport. UI font changes update the rem size of every open window.
7. **Harness.** `visual_test.py` gained `--window main|settings` and
   `--input-window main|settings`. The app writes `settings-NNNN.png` self-captures; the manifest
   contains `settings_captures` and `input_window`.
8. **Small-window polish.** The settings content uses `overflow_y_scrollbar`, so the long pages
   have a visible scrollbar. Search-result rows set `w_full`/`flex_1` on the text column, so a match
   keeps normal line lengths instead of collapsing into one-character columns.
9. **Portable window identity.** The Settings window is identified by its `AnyWindowHandle` id, not
   by its title. GPUI's `get_title` is macOS-only (the trait default returns `""` on Windows), so
   the first Windows run opened the window but wrote no `settings-*.png` and routed Settings-window
   input to the terminal. Lifecycle, config apply, capture and harness input now compare window
   ids, which is correct on every platform.
10. **Windows caption controls.** The Settings titlebar now carries the same minimize/maximize/close
    controls and draggable middle as the main window when GPUI hides the native title bar on
    Windows. macOS traffic lights are unchanged.

## Verification

| Check | Result | Evidence |
|---|---|---|
| `./scripts/check.sh` | passed | `CHECK_EXIT=0`; fmt/clippy/tests; log `tmp/check-iter158-e.log` |
| `cargo test -p nexus-ui --lib --features lua-config iteration_158` | passed | 1 test for the env switch |
| `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; log `tmp/package-iter158-d.log` |
| `scripts/static-validate.py` | passed | `iteration_158_contracts()`; workspace manifest `c1878e754050` |
| `cargo fmt --all --check`, `cargo metadata --locked`, `git diff --check` | passed | clean after the final edits |
| Settings window opens from `open-settings` | passed | `tmp/visual-158-final-settings/initial.png` |
| Settings window on Windows | passed | `tmp/visual-win-158c/initial.png`; 29 self-captures, caption controls visible |
| Day/night toggle + light theme | passed | `tmp/visual-158-light2/app-captures/settings-0119.png`; moon icon and light palette |
| Terminal repaints in light theme | passed | `tmp/visual-158-live2/app-captures/app-0188.png` after resize |
| Done closes only Settings | passed | `tmp/visual-158-final-close`; log `closed the Settings window`, main capture continues |
| Esc closes only Settings | passed | `tmp/visual-158-close1`; app captures continue to the last frame |
| Switch spring cadence | passed | development probe: 12 frames in ~200 ms (≈60 fps) |
| Keyboard shortcuts page in the window | pending re-capture | the same render tree; previous pass in `tmp/visual-160-settings7` |

## Limits and deferred work

- **Frame persistence.** The window opens centered at 980×720 with a 760×520 minimum. Remembering
  the last frame needs a small window-state schema; it was not folded into `AppConfig` in this
  change. This is the only open 158-A acceptance item.
- **158-B** (WCAG-aware text contrast and force-theme-palette) and **158-C** (fullscreen harness
  mode) are not started.
- **Window finder.** The host-level macOS window probe remains flaky (`SCStreamErrorDomain -3801`);
  the harness selects Settings captures, not the external screenshot, so the visual gate does not
  depend on Screen Recording permission.
- **SettingsView extraction / Entity<SettingsStore>** is not required by the shipped design. It
  stays a refactor option if a third host appears.

## Windows check

The same commits were pulled on `192.168.3.60` (`D:\Xeon\dev\terminal_warp2`) and verified
there. A plain `cargo` invocation uses a stale patched
`target/nexus-third-party/alacritty_terminal-0.25.1` on that machine, so every command goes through
`./scripts/cargo-nexus.sh`, which re-runs the patch preparation first.

| Check | Result |
|---|---|
| `git pull --ff-only origin main` | up to date at `3bba03e` |
| `./scripts/cargo-nexus.sh check -p nexus-app` | passed (`CHECK_OK`, log `check-win-158c.log`) |
| `./scripts/cargo-nexus.sh test -p nexus-ui --lib -p nexus-keymap -p nexus-config` | passed (`TEST_OK`, log `test-win-158c.log`) |
| `./scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture` | passed (`BUILD_OK`) |
| Settings window renders | 29 `settings-*.png` self-captures; `tmp/visual-win-158c/initial.png` |
| Done closes only Settings | log `closed the Settings window`; the main window kept capturing (48 further `app-*.png`) |
| Caption controls | minimize / maximize / close drawn in the Settings titlebar |

The Windows harness runs from the interactive console session through `PsExec -i 1`, because an
SSH login lives in session 0 and cannot host a visible GPUI window.

Two Windows-only defects surfaced during this check and were fixed in the same iteration:

- **Window identity.** GPUI's `window_title()` returns `""` on Windows (the platform `get_title`
  implementation is macOS-only). The first run produced no `settings-*.png`, Settings-targeted
  input went to the terminal, and `save_config` could pick the Settings window as the main one.
  Lifecycle, save, self-capture and harness input now compare `AnyWindowHandle::window_id()`.
- **Caption controls.** `appears_transparent` maps to `hide_title_bar` on Windows, so the Settings
  window had no minimize/maximize/close controls. It now appends the same
  `windows_caption_buttons` as the main window, and the empty titlebar middle is a native drag
  area. macOS traffic lights are unchanged.

## Files

| File | Change |
|---|---|
| `crates/nexus-ui/src/workspace.rs` | `SettingsWindowRoot`, `open_settings_window`, `render_settings_window`, lifecycle, day/night titlebar control, top-bar entry, seeded switch spring, debounced save |
| `crates/nexus-ui/assets/icons/sliders.svg` | new monochrome settings glyph |
| `crates/nexus-app/src/main.rs` | Settings self-capture by title |
| `scripts/visual_test.py` | `--window`, `--input-window`, `settings-*` captures |
| `scripts/static-validate.py` | `iteration_158_contracts()` |
| `docs/adr/0076-settings-window-second-host.md` | accepted decision |
| `docs/working/nexus-terminal-iteration-158-working.md` | implementation and verification record |
| `CHANGELOG.md` | iteration entry |
