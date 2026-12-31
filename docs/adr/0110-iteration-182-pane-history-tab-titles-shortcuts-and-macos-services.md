# ADR-0110: Iteration 182 — pane-scoped history, additive tab titles, shortcut mapping, macOS Services

**Status:** accepted
**Date:** 2026-12-30
**Iteration:** 182
**Refines:** ADR-0107 (restored tab status and tab-scoped prompt history), ADR-0047 (Rex line scrolling)

## Context

Iteration 182 bundles several user-visible fixes that each change a persisted format, a keymap
contract or an OS boundary:

- Up/Down history in a split tab showed commands from sibling panes because iteration 180 scoped
  history to the tab lineage, which every pane of the tab shares.
- Renaming a tab must survive layout/archive round trips without breaking older readers.
- `Cmd+N` had to become "New Tab" (same as the `+` button) and the top-level session action had to
  move to `Cmd+Option+N`, while `Cmd+T` stays Quick Open and non-macOS keeps Ctrl chords.
- The macOS Finder Services action ("New Nexus Tab Here") needs native AppKit code that must not
  leak into other platforms or into the UI crate.
- Default terminal scrolling must be pixel-smooth; the Git badge must count lines of untracked
  files; the Git Review panel needs a vertical scrollbar and a sticky file pill; the tab status
  ring must be concentric.

## Decision

1. **History identity for the primary Up/Down layer is the stable daemon `pane_key`, with global
   history as the next layer.** `nexus-history` adds a `pane_key` column (plus cache/query fields);
   local panes record history with their pane key, so the primary Up/Down layer contains only the
   pane's own commands (`pane_key` hot rows, the pane's blocks, persisted `pane_key` rows) and
   sibling split panes never appear there. After the pane's own prefix matches, Up/Down continues
   into global local history: `hot_candidates_global_local` (all local `Typed` entries across tabs,
   including legacy `pane_key = NULL` rows and other tabs' commands) and the prefetched global shell
   history files (`.zsh_history` / `.bash_history`), which are restored to `external_prompt_history`
   for local panes as before iteration 180. When a pane or tab has no history of its own — for
   example a freshly opened tab, or rows recorded before `pane_key` existed — Up immediately
   returns global matches, both for an empty draft and for a typed prefix. Remote/SSH history keeps
   its host/template scope. `Ctrl+R` remains the explicit global history search.
2. **Custom tab title is additive.** `custom_title: Option<String>` (serde default) is added to
   layout/archive pane state and to the layout diff/activity commands. Old files load without the
   field and old readers ignore it. When present, the tab strip shows the custom name regardless
   of the running program or cwd and keeps the faint cwd path on the right. Renaming is an
   inline `InputState` editor rendered in place of the title inside the tab itself (horizontal
   strip and vertical rail), never a modal or floating dialog. It is activated from the tab
   context menu item's `on_click` (mouse up), so the initiating gesture's release cannot land
   on another control and blur/close the field. The field starts with the saved custom name
   when one exists, otherwise empty with a blinking caret. Enter or a press outside the field
   commits, Escape cancels, and an empty commit clears `custom_title` back to the automatic
   folder/program name. The shared editing engine provides the caret, mouse selection and
   Cmd/Ctrl+A/C/V.
3. **Shortcut mapping is platform-aware.** `SHORTCUTS` binds `cmd-n`/`ctrl-n` to `NewTab` and
   `cmd-alt-n`/`ctrl-alt-n` to `NewSession`; `cmd-t`/`ctrl-t` remains Quick Open. Settings hints
   (`new_tab_shortcut_label`, `new_session_shortcut_label`) and the shortcut settings table use
   the same mapping. Dynamic rebinding goes through `KeyBinding::load` (ADR-0109).
4. **macOS Services is an audited native boundary in its own crate.** `crates/nexus-macos-services`
   depends on `objc2`/`objc2-app-kit`/`objc2-foundation` only on macOS and is empty elsewhere. It
   registers the service declared in `packaging/macos/Info.plist` (`NSServices` `openTab`,
   "New Nexus Tab Here", `NSRequiredContext NSTextContent FilePath`, `NSSendTypes` filenames/plain
   text) and forwards selected folder URLs through the existing
   `LaunchMessage::OpenDirectory` feed to the running workspace as a new local tab.
5. **Defaults and Git/Git Review behavior.** `TerminalConfig::default().scroll_mode` is
   `ScrollMode::Smooth`. Untracked files contribute their line count (from
   `git ls-files --others --exclude-standard -z`, skipping binaries and capping) to the Git badge
   additions. Git Review renders a vertical `Scrollbar` bound to `git_review_diff_scroll` and a
   centered floating file-name pill for the file owning the top visible diff row. The scrollbar
   is positioned with `.viewport_from_layout()` so the diff body's overlay bounds (not the
   horizontally scrolled list's wider handle bounds) define its viewport and the track stays on
   the visible right edge. The tab status
   ring and inner dot share one geometric center by explicit absolute offsets.
6. **Framework move follows ADR-0109.** Official GPUI 0.3.0, `gpui-base 1.2.0` semantic seam and
   Rust 1.100 are recorded in ADR-0109; this ADR only records the product/data decisions above.
7. **Sticky file pill activates like a file-header link, with a Zed project branch.**
   The pill uses the theme background/text (`Palette::background` / `Palette::foreground`) and
   border, and shows the relative path with the directory prefix in `Palette::muted()` and the
   file name in `Palette::foreground()` (`git_review_sticky_path_parts` splits the display path
   at the last separator; the prefix keeps its trailing separator and is empty at the repository
   root). A plain click opens the file: `open_local_target_in_zed_project(repository_root, file)`
   first when a Zed CLI is found by cheap file-existence probes (known paths and `PATH`, no
   subprocess probe), passing the repository root and the file so Zed resolves the outermost
   directory as the workspace root with the file active; otherwise the system default
   application. Alt/Option-click reveals the file in the system file manager
   (`reveal_local_target` on the file, extended to select the file in Finder/Explorer and open
   its folder with `xdg-open` on Linux). The same Zed-first open is used by the Git Review
   file-header links.
8. **SSH hosts default to Enhanced blocks (with Classic fallback); Classic SSH owns the
   keyboard.** `SshConfig::default_remote_mode` is `"enhanced"` and `SshHostDraft::default()` uses
   `RemoteMode::Enhanced` (so both manual Add Host and `ssh_config` imports preselect blocks where
   supported); the Add Host platform picker turns the toggle off for Windows and `save_ssh_host`
   refuses `RemoteMode::Enhanced` on `SshHostPlatform::Windows`. Saved hosts keep their stored
   `remote_mode`, and `terminal_spec_for` still falls back to Classic when the Bash probe fails.
   Classic SSH renders in `InteractionMode::ClassicTerminalFallback`, where it previously had
   **no working input surface**: `foreground_input_active_for` returned `false` via the
   `native_foreground_supported` gate (which only listed `LocalShell` and Enhanced SSH) before
   reaching the `ClassicTerminalFallback` early return, while `composer_draft_editable_for` also
   returned `false` outside `NativePrompt`. `foreground_input_active_for` now checks
   `inline_capture_expanded` first, then returns `true` for `ClassicTerminalFallback` for every
   pane kind and recognizes all `PaneKind::Ssh` variants in terminal-driven modes. Existing saved
   hosts with `remote_mode = "classic"` keep their setting and are now fully usable as raw terminals.

## Alternatives

- Scope history by a fresh per-PaneView `session_id`: rejected; it is not persisted across daemon
  restarts and would lose history on layout adoption.
- Store custom title by rewriting the primary title: rejected; the primary title is derived from
  running program/cwd and must remain live when no custom title exists.
- Put AppKit code in `nexus-ui` or `nexus-app` directly: rejected; `nexus-ui` forbids unsafe and
  the dependency must stay cfg-gated so Linux/Windows builds are unaffected.
- Count untracked files as `+0` in the badge: rejected; it produced `1 +0 -0` for a new file with
  many lines.

## Consequences

- History rows from old databases have `pane_key = NULL`: they stay out of the primary pane-scoped
  layer and are reachable in the global fallback layer (and via `Ctrl+R`) instead of being lost.
- Layout/archive files remain backward and forward compatible for the new optional field.
- Shortcut overrides recorded for `new-tab`/`new-session` keep working by action id; only the
  default chords and hints changed.
- Non-macOS builds compile without AppKit dependencies; the macOS service is available only in
  the packaged `.app` that ships the updated `Info.plist`.
