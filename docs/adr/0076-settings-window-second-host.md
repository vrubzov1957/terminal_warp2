# ADR-0076: Host Settings as a second window over the same workspace view

**Status:** accepted
**Date:** 2026-12-12
**Iteration:** 158

## Context

Iteration 154 shipped Settings as `WorkspaceScreen::Settings` inside the terminal window, because
extracting the ~17k-line render tree into a second entity was over that iteration's budget. The
154 report recorded the real second window as the one deliberate feature carried by 158. By 160 the
Settings surface had grown further (Keyboard shortcuts, themes, typography, diagnostics) and the
render tree still lives on `WorkspaceView` with `cx.listener(Self::…)` callbacks and UI-local state.

A conventional extraction would move thousands of lines into `SettingsView` and invent a config
store. That is a large, risky move for a one- or two-person team, and it creates a second place
where config can live. The requirement is narrower: a real OS window with its own titlebar and
traffic lights, opened by `Cmd+,`, the app menu and a main-window control, while the terminal
stays alive behind it and theme/typography changes stay in step.

## Decision

1. **One entity, two hosts.** `SettingsWindowRoot` is a tiny `Render` wrapper holding
   `Entity<WorkspaceView>`. Its `render` calls `WorkspaceView::render_settings_window`, which reuses
   `render_settings` and `render_settings_titlebar`. The fallback `WorkspaceScreen::Settings`
   renders the same tree. There is no second settings UI and no duplicated config.
2. **A deferred open.** `open_settings` raises the existing window or schedules `open_window` with
   `cx.defer`. Opening draws the first frame synchronously; that frame re-borrows the workspace,
   so it cannot run inside the action handler that is still updating it.
3. **The window title is the identity.** The Settings window is titled `Settings`. Close handling,
   self-capture, save-against-the-main-window and the harness all use that title (or the stored
   handle) instead of a second boolean on every render path. The main window keeps the terminal.
4. **Explicit day/night, System stays a card.** The Settings titlebar toggle writes `Light` or
   `Dark`; it never writes `System`. `System` remains selectable only on the Appearance page.
5. **Saves trail the motion.** A click flips config immediately so the row paints its target, but
   validation, disk write and pane re-apply are coalesced into one `schedule_save_config` run after
   ~220 ms. Dropping the previous task cancels its timer. This keeps save work out of the frames
   where a switch spring is moving.
6. **Switches are element-local springs.** `toggle_switch` uses `AnimationExt::with_spring` with a
   stable element id. A newly mounted spring starts at its target, which prevents the old
   open-time defect where already-on rows animated from off; a click retargets the same spring and
   re-renders only the small switch subtree.
7. **The fallback remains.** `NEXUS_SETTINGS_WINDOW=0|false|off|no|screen` selects the in-window
   screen, for headless tests and platforms that refuse a second window.
8. **The harness grows with the feature.** `visual_test.py` has `--window` and `--input-window`;
   the app writes `settings-NNNN.png` self-captures and the manifest lists both windows. The
   macOS window probe stays best-effort for Settings; the app render is the source of truth.

## Alternatives

- **Extract `SettingsView` and a config store first.** Rejected for this iteration: it is the bulk
  of the work and creates a second config path before anything asks for it. The wrapper keeps the
  option open if a third host ever appears.
- **Render the same `WorkspaceView` directly as the Settings root.** Rejected: the entity has a
  `screen` and a terminal state; a second window would have to share `screen` or fake a per-window
  mode. The wrapper delegates only the settings subtree.
- **Make the window modal.** Rejected: Rex keeps the terminal usable behind Settings and the
  acceptance criteria require live terminal output. Non-modal is the documented behaviour.
- **Persist the frame in `AppConfig` now.** Rejected for this iteration: window geometry is a
  platform concern, and a separate small state file avoids a config migration. This remains the
  only open 158-A acceptance item.
- **Keep the hand-drawn static switch.** Rejected: the row would jump. The element-local spring is
  small, has no app-state bookkeeping and measured ~60 fps in a debug build.

## Consequences

- Easier: theme, mode, typography and diagnostics have exactly one owner; both windows repaint
  from the same `AppConfig` and `Palette`. `Cmd+,` is one action, not two code paths.
- Easier: a new settings section needs no window-specific code; it renders in both hosts.
- Harder: the wrapper re-enters `WorkspaceView::update` during the Settings window's render. This is
  safe because it is a different entity from the one being rendered, but it is the invariant a
  future refactor must preserve.
- Harder: `is_settings_window` depends on the window title. Changing the title is a behavioural
  change, not just a cosmetic one; the static contract guards it.
- Deferred: 158-B contrast/palette policy, 158-C fullscreen harness, frame persistence, and the
  optional `SettingsView` extraction.
