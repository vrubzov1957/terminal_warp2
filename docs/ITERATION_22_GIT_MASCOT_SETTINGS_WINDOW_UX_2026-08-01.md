# Iteration 22 — Git entry point, mascot motion, settings and window UX

## Scope

This iteration closes the interaction and discoverability gaps found while running iteration 21. It does not expand AI autonomy or add Git mutation. The work is limited to the Git Review entry point, mascot presentation/assets, context colors, settings navigation, tab identity, macOS window lifecycle and native composer copy.

## Git Review entry point

The `+−` chip above the command editor is the canonical entry point for local changes. It is always a real hit target:

- in a detected local repository with Git Review enabled, it opens the full-pane read-only viewer;
- while disabled, on a remote pane or outside a repository, the click displays the exact reason instead of silently doing nothing;
- opening immediately exposes an `Opening Git Review…` status while the bounded worker request is in flight;
- staged, unstaged and all-local mode handling remains owned by `nexus-git-review` and uses system Git without shell interpolation.

## Mascot placement and animation assets

The mascot is placed in the global title/tab bar rather than in the command editor or terminal timeline. This keeps it visible as an application-level activity projection without consuming terminal rows, changing editor geometry or covering output. Clicking it opens the AI/activity panel.

Animation poses are stored in `assets/mascot/nexus-mascot.toml`. TOML is used for small, reviewable console-face frames and timing metadata; it is not used for business state. Runtime state remains a pure projection in `nexus-mascot` and the asset is embedded at build time. Invalid assets degrade to safe built-in static frames.

The asset defines:

- idle breathing;
- listening;
- thinking;
- working;
- awaiting approval;
- success;
- warning;
- error;
- offline.

One workspace-level bounded clock drives the visible mascot. Reduced Motion or disabled animation selects a static frame. No per-pane animation timers or animation engine are introduced.

## Context and terminal colors

The new `pastel_teal` theme token is shared by:

- the current-directory chip above the composer;
- standard ANSI blue and bright-blue terminal/transcript output.

This deliberately maps directory output from the normal `ls` color convention to the muted Nexus turquoise while leaving ordinary files on the default terminal foreground. The Git branch chip uses the existing success green only when a repository is detected; non-repository/loading/error labels remain muted.

## Settings

The Settings top-level tab now uses the same selected-tab visual grammar and close affordance as ordinary session tabs.

The settings sidebar is clickable and begins with a real `General` section. General includes persisted iOS-style controls for:

- mascot visibility;
- mascot animation;
- Reduced Motion;
- Git Diff Viewer.

Additional existing configuration sections are selectable through the same navigation. The window lifecycle is displayed as a fixed application behavior rather than a misleading toggle.

## Tab identity

Tab titles now reflect the active session:

- local idle session: current directory;
- SSH idle session: saved host label, falling back to the display address;
- running command: executable basename/first command token, except the outer `ssh` launcher, which retains the remote host identity.

The title is presentation-only and does not change process/session ownership.

## macOS close and reopen behavior

Nexus follows the normal document-style macOS application lifecycle selected for this product:

1. the red traffic-light button closes the window;
2. the application remains present in the Dock;
3. clicking the Dock icon when no windows remain creates and activates a fresh main window.

This is implemented at the GPUI application lifecycle boundary rather than by intercepting individual window-close events in `WorkspaceView`.

## Native composer copy

The empty editor placeholder is now `Run command.`. The application theme pins muted/placeholder text to neutral gray so the placeholder matches ghost/autocomplete and context metadata instead of inheriting the previous warm tint.

## Manual macOS verification checklist

1. Open a Git repository with local changes and click `+−`; confirm the viewer opens and mode/file controls work.
2. Disable Git Review in Settings → General, click `+−`, and confirm the explanatory status appears.
3. Confirm the mascot is visible in the title bar, breathes while idle, changes during a running command and becomes static with Reduced Motion.
4. Toggle mascot visibility and animation; restart Nexus and confirm persistence.
5. Run `ls` with standard color output; confirm ordinary files use the default foreground and directories use pastel teal in both live and completed output.
6. Confirm CWD is pastel teal and a detected Git branch is green.
7. Open Settings, switch every left navigation row, then close the Settings tab with its `×`.
8. Open an SSH host and confirm the tab shows its label/address; start a remote command and inspect the temporary command title.
9. Close the last window with the red traffic light, then click the Dock icon and confirm a new window opens and receives focus.
10. Confirm the empty composer reads `Run command.` in neutral gray.

## Deferred

- user-authored external mascot packs or hot reload;
- vector/illustrated mascot assets;
- Git staging, discard, commit or other mutation;
- command-aware shell parsing beyond the first presentation token;
- restoring the exact closed window/session graph on Dock reopen;
- dynamic switching between Dock and menu-bar-only application policies.

## External implementation references

- VS Code terminal appearance documentation uses the detected process name as the default terminal-tab title and separately exposes the current working directory and shell-command variables. Nexus adopts the same hierarchy at a smaller scope: running executable first, stable local CWD or SSH identity while idle. https://code.visualstudio.com/docs/terminal/appearance
- GPUI 0.2.2 exposes `Application::on_reopen`, `App::windows` and `App::activate`; the Dock-reopen behavior is therefore implemented at the application lifecycle boundary instead of synthesizing a click or forcing process exit. https://docs.rs/gpui/0.2.2/gpui/struct.Application.html
