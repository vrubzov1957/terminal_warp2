# Iteration 158 — post-flip cleanup, performance and the deferred Settings window

> **Document status: PARTIAL — 158-A implemented 2026-12-12 after iterations 159/160/164; 158-B,
> 158-C and frame persistence remain deferred.** Written 2026-12-08 while closing iteration 154 so
> the fallback decisions and the deferred Settings window are not lost between reports.
> Roadmap: `docs/working/nexus-terminal-roadmap-152-158.md`.
> Predecessors: `nexus-terminal-iteration-153-working.md` (A2/logical-line triggers),
> `nexus-terminal-iteration-154-working.md` (Settings fallback and contrast candidates), ADR 0046,
> ADR 0047.
>
> **159 is planned separately** in `nexus-terminal-iteration-159-working.md`. 158 stays the
> cleanup/perf gate and keeps 158-A; 159 carries the interface polish, localization, floating
> panes and shortcut settings. 159 writes its settings pages behind the `SettingsView` boundary so
> 158-A remains a move, not a rewrite, whichever iteration runs first. The recommended execution
> order is 159 before the remaining 158 work; 158-A may run before 159's settings stage.

## 1. Why this iteration exists

158 was defined as the cleanup/perf pass after the Ghostty flip and the Rex-feel pass. It is
**primarily** cleanup: close the budgets and regressions named by the 153/154 reports, retire
temporary seams and finish harness coverage. It also carries exactly **one feature that 154
deliberately deferred**: the separate Settings window. 154's Stage 2 gate said that extracting the
~17k-line `render_settings` tree into a second entity/window was more than its budget; the fallback
screen shipped instead. That exception is written down here (158-A) instead of being hidden under
“cleanup”, so a future developer can see why the current Settings is an in-window screen and what
replacing it actually involves. The goal is not to redo the 154 visual design — it is to reuse it
in a real window and keep the terminal visible behind it.

The rule remains: do not pull new product ideas into 158. Pull an item only when a report names it,
or when it is in the ledger below with an explicit gate.

## 2. Deferred ledger

| Item | Source | Current state after 154 | Where it lands | Gate |
|---|---|---|---|---|
| Separate Settings OS window | 154 Stage 2 decision, ADR 0047 | full-window `WorkspaceScreen::Settings`; `Cmd+,` opens it; no tab | **158-A** | 154 budget; the extraction is a real multi-window refactor |
| “Improve text contrast” and “Force theme palette” | 154 theme plan; recorded as 158 candidates | not implemented; `Palette` reads the active theme directly | **158-B** | needs a contrast policy and tests over all 44 themes |
| A2 visible-row canvas / logical-line store | 149 ADR 0042, 153 report | `ListState` stays the only scroll model; 153 budgets pass | conditional | only if a later measurement exceeds the frame/scroll budget |
| Fullscreen traffic-light inset in the harness | 151 report, roadmap table | no fullscreen harness mode | **158-C** | needs a fullscreen launch/capture mode |
| 256-color palette and Display P3 theme tokens | 154 theme plan | sRGB source hex + standard xterm cube only | unscheduled | only on a concrete fidelity request; needs schema/color-space work |
| Tab-group overflow with many tabs | 151/152 reports | content-sized strip + shrink; no dedicated overflow affordance | conditional | only if a real many-tab capture shows clipping |
| Row snapping for drag scroll and keyboard paging | 154 known limitation | wheel gestures snap; drag/paging stay pixel-based | candidate 158-D | feel, not correctness; decide after the Settings window |

## 3. 158-A — separate Settings window

### Current behaviour (what 154 actually shipped)

- Entry: `Cmd+,` → `OpenSettings` → `WorkspaceView::open_settings_action` →
  `WorkspaceView::open_settings` sets `screen = WorkspaceScreen::Settings`.
- The same main window swaps from tabs/panes to the settings shell; `Done`, the back control and
  `Esc` call `close_settings` → `show_terminal`.
- State lives on `WorkspaceView`: `settings_section`, `settings_notice`, `settings_search`,
  `theme_light_scroll`, `theme_dark_scroll`, `terminal_font_search`, the font-picker flags and the
  shell-integration installer state. The render code is
  `render_settings` / `render_settings_content` / `render_theme_rail` /
  `render_terminal_typography` in `crates/nexus-ui/src/workspace.rs`.
- Config lives on `WorkspaceView.config: AppConfig`; `save_config` validates, writes and re-applies
  to open panes synchronously. Themes are global (`nexus_domain::theme`,
  `nexus_ui::theme::Palette`); `apply_component_theme` and the window-appearance observer already
  keep the palette in sync.
- The visual harness captures one window per pid by picking the largest layer-0 window; a second,
  smaller Settings window would be invisible to that selector until 158-A adds one.

### Code map

| Concern | Current location |
|---|---|
| Screen enum / entry | `crates/nexus-ui/src/workspace.rs` `WorkspaceScreen`, `open_settings`, `close_settings`; `crates/nexus-ui/src/actions.rs` `OpenSettings`, `cmd-comma` |
| Settings render tree | `crates/nexus-ui/src/workspace.rs`: `render_settings`, `render_settings_content`, `render_settings_search_results`, `render_theme_rail`, `render_terminal_typography`, `appearance_mode_card` |
| Settings state | `WorkspaceView` fields: `settings_section`, `settings_notice`, `settings_search`, `theme_light_scroll`, `theme_dark_scroll`, `terminal_font_search`, `terminal_font_picker_open`, integration state |
| Config + save/apply | `crates/nexus-domain/src/config.rs` (`AppConfig`), `WorkspaceView::config`, `WorkspaceView::save_config` |
| Themes / palette | `crates/nexus-domain/src/theme.rs`, `crates/nexus-ui/src/theme.rs` (`Palette`, `apply_component_theme`) |
| Theme asset / generator | `assets/themes/nexus-themes.json`, `scripts/port-rex-themes.py` |
| Harness | `scripts/visual_test.py` `window_for_pid` (largest window), `--input` dispatch in `crates/nexus-app/src/main.rs` |
| Reference | `tmp/rex_settings/3.png` |

### Target (Rex)

A real second macOS window with its own titlebar and traffic lights, opened over the terminal. The
terminal stays visible and usable behind it (non-modal unless a modal decision is made below), the
window can be moved/resized independently, and theme/config changes apply live to both windows.
Reference: `tmp/rex_settings/3.png`.

### Recommended design

1. **One settings UI, two hosts.** Extract the settings render tree and its UI-local state into
   `SettingsView` (`crates/nexus-ui/src/settings_view.rs`). It takes a host abstraction (trait or
   `Entity<SettingsStore>`) for config reads/writes, font-picker opening, shell-integration actions
   and notices. The in-window screen and the OS window both render this same view, so the fallback
   cannot fork into a second UI.
2. **Single config source.** Introduce `Entity<SettingsStore>` (or move `AppConfig` + `save_config`
   into a store the workspace already owns) with `read`, `update`, `save`, and a change
   subscription. `WorkspaceView` subscribes and applies validated config to panes; `SettingsView`
   reads the same store. This removes the current “local copy + workspace callback” ambiguity and
   makes external changes (theme observer, config reload) visible in both windows.
3. **Window lifecycle.** Keep `Cmd+,`; the action focuses an existing settings window or opens one
   via `cx.open_window`. `Done`/`Esc` close only that window; closing the main window closes it;
   closing Settings never quits the app. Remember the last frame; keep one instance.
4. **Fallback stays.** `WorkspaceScreen::Settings` remains the no-window/headless/test path (and
   should stay forceable with an env switch) but renders the extracted `SettingsView`.
5. **Harness.** Add `--window settings` (or a window-title selector) to `scripts/visual_test.py` and
   an input-target flag so clicks/scrolls go to the settings window. Without this, 158-A has no
   visual gate; this is phase 0, not an afterthought.

### Phases (each independently shippable)

0. **Harness selector:** enumerate windows per pid, choose by title/size, expose `--window`, and
   make screenshots/input target the selected window. Prove it on the current in-window screen.
1. **Extract `SettingsView`:** move render methods and UI-local state; keep the in-window screen
   behaviour identical. No config-store refactor yet: pass a read-only config snapshot plus
   callbacks through a narrow host trait, so phase 3 can replace the snapshot with a subscription
   without touching the render code again.
2. **Open the second window** behind a feature flag (`settings-window` or env), with the in-window
   screen as fallback. `Cmd+,`, Done/Esc, one-instance focus and close-on-main all work.
3. **Move config to the shared store**, subscribe both views, apply live; delete the duplicated
   settings listeners from `WorkspaceView`.
4. **Polish:** frame persistence, minimum size, titlebar/traffic-light inset, keyboard focus, macOS
   fullscreen/Space behaviour, accessibility labels, and a final visual/interaction pass.
5. **Default the flag on** only after the harness captures both windows and the normal build uses
   the second window.

### Acceptance criteria

- `Cmd+,` opens exactly one settings window; a second invocation focuses it.
- The terminal remains visible and receives output/typing behind the non-modal window (or the
  chosen modal behaviour is documented and tested).
- Theme switching, mode switching and typography apply to both windows live.
- Closing the main window closes Settings; closing Settings leaves the terminal running.
- Window frame/size is remembered across launches; no duplicate windows after rapid `Cmd+,`.
- The in-window fallback still works with the env switch and in headless tests.
- Harness evidence: terminal + settings window captured separately, theme switch, close/reopen.
- `cargo fmt`, workspace check/test/clippy `-D warnings`, static `iteration_158_contracts()`
  (window id/entry point, no Settings tab, config-store markers, harness selector).

### Risks and open questions

- **Borrowing:** the current render methods take `&mut self` and use `cx.listener(Self::…)` on every
  control. Extracting them is mechanical but touches thousands of lines; phase 1 must be a
  behaviour-preserving move, not a rewrite.
- **Config ownership:** dual copies are the main correctness risk. Decide the store in phase 3
  before wiring the second window; do not ship two sources of truth.
- **Modal vs non-modal:** Rex keeps the terminal behind the window; whether the terminal accepts
  input while Settings is open must be decided explicitly. Recommended: non-modal window, keyboard
  focus follows the focused window.
- **Spaces/fullscreen:** a second window on another Space is exactly what broke the 154 synthetic
  wheel targeting; the harness selector must be robust to it.
- **App activation policy:** closing the last visible window must not leave a windowless app that
  cannot be reactivated; verify the `Cmd+Q`/dock/menu paths.
- **Effort:** 1–2 iterations. Phase 1 (extraction) is the bulk; phase 2 is small once the harness
  can see the window.

## 4. 158-B — contrast helpers

Two Rex settings recorded as 158 candidates in the 154 plan:

- **Improve text contrast.** When enabled, adjust theme UI text tokens (`foreground`, `muted`,
  `faint`, perhaps `accent` on soft surfaces) in Oklab so body text meets WCAG AA (≥ 4.5:1) and
  secondary text ≥ 3:1 against its actual surface; keep ANSI/terminal colors untouched unless the
  separate force-palette option is on.
- **Force theme palette.** Ignore the OS light/dark appearance and keep the chosen theme's palette
  for chrome and panes (the existing `appearance_mode` still decides which slot is active; this
  option prevents an external appearance change from repainting a custom theme).

Design notes: implement as pure functions over `Theme`/`Palette` with a memoized result keyed by
(theme key, flags, mode); add unit tests that walk all 44 themes and assert the ratios; add two
toggles to Appearance and visual evidence in light/dark. Do not change the theme JSON schema.

## 5. 158-C — fullscreen harness mode

Add a launch mode that puts the window into macOS fullscreen before capture, so the traffic-light
inset and the tab-strip inset can be asserted. Extend `scripts/visual_test.py` with
`--fullscreen` (and a capture delay for the Space transition); reuse the 158-A window selector.
This closes the 151 report item that has been waiting for a harness mode.

## 6. Conditional work

- **A2/logical-line store:** only if 153/154 measurements regress. Trigger: scroll or resize p95
  above the recorded budgets, or a visible frame drop on a 200k-line session. If the trigger does
  not fire, close the item as “not needed” in the 158 report rather than implementing it.
- **Tab overflow:** only with a many-tab capture that shows clipping; prefer a min-width floor or a
  horizontal scroller, not a second tab model.
- **158-D drag/paging snapping:** decide after the Settings window. If added, snap on drag release
  and page boundaries only, never mid-drag.
- **256/P3:** not scheduled. Revisit only with a concrete fidelity request and a color-space plan;
  the current product intentionally ships sRGB + the xterm cube.

## 7. Non-goals

- No new theme format, no second theme registry, no P3/256 palette in this iteration.
- No new scroll model and no theme-data change (154 is the source of truth). 158-D would only add
  snapping at drag-release/page boundaries if it is selected.
- No sessions/daemon work (155–157, 156A–C); 156C owns the layout migration and must land first
  if its output is a prerequisite.
- No visual redesign of Settings beyond hosting it in a window; the 154 Rex layout is the design.

## 8. Gates and evidence

- Unit: config-store read/update/save/subscribe; contrast ratios over all themes; window lifecycle
  helpers where testable without a GUI.
- Visual: settings window alone, terminal + settings, theme switch in both windows, close/reopen,
  fullscreen traffic-light inset (158-C).
- Static: `iteration_158_contracts()` guarding the entry point, the absence of a Settings tab, the
  config-store seam and the harness selector.
- Reports: close 153/154 observations that land here; leave anything not done in the next report
  with the same explicit “deferred to N” format.

## 9. Implementation status (2026-12-12)

### 158-A — shipped

The Settings screen now opens as a real, non-modal macOS window while the terminal stays alive
behind it. The implementation deliberately avoids the ~4k-line extraction the 2026-12-08 plan
assumed: `SettingsWindowRoot` in `crates/nexus-ui/src/workspace.rs` is a tiny second host for the
same `WorkspaceView` entity. Its `Render` delegates to `WorkspaceView::render_settings_window`, so:

- both windows read one `AppConfig`, one settings-section/search state and one palette;
- a `cx.notify()` repaints the settings window and the terminal; theme, typography and pane config
  stay in step without a store or a second copy;
- the fallback `WorkspaceScreen::Settings` still works through `NEXUS_SETTINGS_WINDOW=0` (also
  `false`, `off`, `no`, `screen`) and stays the no-window path.

Lifecycle details:

- `Cmd+,` and the menu `Settings…` call the same `OpenSettings` action. `open_settings` focuses the
  existing window (one instance) or defers `open_window` so the workspace is not re-borrowed while
  it is still handling the action. `settings_window_opening` suppresses a double `Cmd+,` in the
  same effect cycle.
- `Done`, the back control, `Esc` and `Cmd+W` call `close_settings`; in the Settings window that
  removes only that window. `should_close_window` closes Settings with the main window. The red
  traffic light clears the handle in `on_window_should_close`.
- The Settings window title is `Settings`; that title is the stable discriminator for close,
  self-capture and `save_config`. Pane config is applied against the workspace window (found by
  title), because composer auto-grow and font fallback read that window's viewport.
- At startup or on save, UI font changes call `window.set_rem_size` on every open window.

### Entry points and small-window controls

- The main top bar has a **sliders** button (`sliders.svg`, id `open-settings`) next to the command
  palette; the previous gear glyph read as a sun and was rejected in review.
- The Settings titlebar keeps a day/night control at the top right. It always writes an explicit
  `Light`/`Dark` `AppearanceMode` (never `System`); `System` remains only as a card on the
  Appearance page. The icon is `☀` while dark and `☾` while light.
- Switches use the classic track/thumb geometry with a **seeded `with_spring`**: a newly mounted
  spring starts at its target, so opening the window never animates already-on rows, while a click
  retargets only the switch's small subtree. Config validation, disk write and pane re-apply are
  coalesced 220 ms after the last edit (`schedule_save_config`), so the save work does not compete
  with the first animation frames. A probe during development measured 12 frames / ~200 ms
  (≈60 fps) on the switch spring.

### Windows runtime check

The window was also built and driven on the Windows machine (`D:\Xeon\dev\terminal_warp2`,
`192.168.3.60`). Because an SSH login is in session 0, the harness itself was started in the
interactive console session with `PsExec -i 1`. The first run exposed two Windows-only defects,
both fixed here: `get_title` is macOS-only (so window identity moved to handle ids) and
`appears_transparent` hides the native caption on Windows (so the Settings titlebar now reuses
`windows_caption_buttons`). The final run wrote 29 `settings-*.png` frames, and a synthetic click on
`Done` logged `closed the Settings window` while the terminal window kept producing `app-*.png`
frames.

### Harness

- `scripts/visual_test.py` accepts `--window main|settings` and `--input-window main|settings`.
  Settings self-captures are written as `settings-NNNN.png`; the manifest carries both lists.
  The macOS window probe is best-effort for Settings (CGWindowName may be redacted); the
  self-captured frame is the hard evidence.
- `crates/nexus-app/src/main.rs` captures the Settings window in the same task as the main-window
  capture. Both the capture and the Settings-targeted input skip the main window by
  `AnyWindowHandle::window_id()`, because GPUI's `window_title()` is empty on Windows.
- Window identity in `workspace.rs` (`is_settings_window`, the main-window lookup in
  `save_config`) also uses the stored handle id rather than the title.
- On Windows, `render_settings_titlebar` appends `windows_caption_buttons(zoom)` and turns the
  flexible middle into a drag area, mirroring the main window; the native caption is hidden by
  `appears_transparent`, so otherwise the Settings window had no minimize/close controls.

### Not done in 158

- 158-B text-contrast/force-palette policy.
- 158-C fullscreen harness mode.
- Settings window frame/size persistence across launches (the window is centered at 980×720 with a
  760×520 minimum). This is the remaining acceptance item for 158-A; it needs a small window-state
  schema so it is not silently folded into `AppConfig`.
- `SettingsView` extraction and a shared `Entity<SettingsStore>` are not needed by the shipped
  design and remain a future refactor only if a second settings host appears.

## 10. References

- `docs/adr/0047-rex-line-scrolling-theme-data-and-settings.md`
- `docs/iteration_reports/nexus-terminal-iteration-154-report.md`
- `docs/working/nexus-terminal-iteration-154-working.md` §4 (settings decision and fallback gate),
  §5 (theme deferrals), §8 (decisions), §13.4–13.6 (what shipped and its evidence)
- `docs/working/nexus-terminal-roadmap-152-158.md` §3 (158)
- Reference: `tmp/rex_settings/3.png` (separate window), `tmp/rex_settings/4.png` (rails),
  `tmp/rex_settings/5.png` (typography)
