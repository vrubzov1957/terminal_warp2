# Iteration 5 — fullscreen, picker visibility, composer growth and block selection

**Date:** 2026-07-30  
**Target:** macOS first  
**Source:** persistent `nexus-terminal/current` after iteration 4

## Scope

This pass corrects regressions and incomplete ergonomics reported during live macOS testing. It keeps the existing architectural boundaries: the GPUI native editor owns the command draft, the PTY/terminal core owns running interactive programs, and background providers remain bounded and fail-open.

## 1. Native fullscreen lifecycle

- The application uses the native transparent titlebar and AppKit-owned traffic lights instead of manually positioning decorative controls.
- A workspace-level `ToggleFullScreen` action calls the GPUI window fullscreen API.
- macOS binds `Ctrl+Cmd+F` as an explicit exit path when the operating-system titlebar reveal gesture is unavailable or delayed.
- Resize/minimize/zoom remain native window responsibilities.

Manual acceptance on macOS must cover entering fullscreen, moving the pointer to the top screen edge, exiting with the green control, and exiting with `Ctrl+Cmd+F`.

## 2. Ctrl+R visible selection window

- `PickerState::visible_window` computes a bounded materialized slice that always contains the selected result.
- Selection remains cyclic: Up from the first item selects the last; Down from the last selects the first.
- The history overlay no longer nests an independent vertical scroller around a separately moving selection model.
- History materialization is clamped to five two-line rows inside the fixed picker viewport.

This keeps keyboard focus and visual focus synchronized without changing terminal geometry.

## 3. Git context retries and repository identity

- Git context is refreshed in a bounded background service, not per keystroke.
- Successful context has a short cache window; transient failures are retried on later snapshots/focus instead of permanently pinning `not repository`.
- The UI distinguishes `detecting…`, an actual branch, `git unavailable`, and `no .git`.
- The filesystem fallback can resolve normal repositories and worktrees when Git CLI execution is unavailable.

A source ZIP does not contain `.git` metadata by design. When Nexus is launched from an extracted archive, no branch or dirty counters can be reconstructed honestly. The Git chips must be verified from a real clone or from a project directory that contains a valid `.git` directory/file.

## 4. Independent block context menu

- Opening a block menu no longer adds padding or changes the block/timeline layout.
- The menu is rendered once at pane level above the composer and block borders.
- The three-dot button and right-click use separate origins; right-click no longer simulates a click on the three-dot button.
- Button-origin and context-origin menus use independent horizontal anchors.

Exact pointer-coordinate anchoring is deliberately deferred until the GPUI coordinate-to-pane transform is covered by runtime tests. The current implementation satisfies independence and prevents layout shift without introducing unverified coordinate plumbing.

## 5. Selectable completed block text

- Completed blocks use a native selectable `TextView` projection by default.
- Mouse drag selects only command/output text, not the surrounding block controls.
- `Cmd+C` uses the native text selection path.
- The block menu can switch a completed block back to the richer styled renderer when ANSI/IP colors are more important than selection.
- Running blocks stay on the styled terminal renderer.

The selectable projection intentionally does not claim terminal-cell-perfect selection or exact ANSI styling. A future styled selection model should operate over terminal rows/cells rather than over GPUI chrome.

## 6. Multiline composer sizing

- The native composer estimates explicit and wrapped visual rows.
- It grows from one through six rows and then keeps a bounded height so the editor can scroll internally.
- Overlay and block-menu bottom offsets use the same dynamic composer-height calculation.
- `ComposerSingleLine` and `ComposerMultiLine` key contexts prevent shell-history navigation from stealing Up/Down cursor movement inside multiline drafts.

## 7. Prompt history and completion routing

- Up/Down navigates current-pane command history only in a single-line composer.
- The original draft is restored when navigating forward past the newest history entry.
- `Ctrl+C` and `Ctrl+Z` close an open picker first; otherwise they clear the native draft.
- Tab accepts a current ghost suggestion. If no suggestion is valid, it opens the typed completion picker.
- Completion selection remains native and never executes the candidate automatically.

## 8. Ghost suggestion visibility

- The controller-provided suggestion remains authoritative when current-generation data exists.
- A local fallback scans recent commands in the current pane for a strict prefix match.
- The suffix is rendered as muted footer text with explicit `Tab` and `Alt+Right` acceptance hints.
- Esc suppresses the suggestion only for the current editor generation.
- Suggestion is disabled for stale generations, selections, IME, paste, password-like input and remote contexts.

## 9. Command dictionary

The existing completion broker keeps an asynchronous, cached catalog of executable names found in `PATH`. It does not invoke `man`, evaluate shell code or spawn a process on every keypress. Shell aliases/functions/builtins continue to arrive from the versioned shell-integration catalog at prompt boundaries.

## Validation boundary

Dependency-free static validation, source/TOML/shell checks and package integrity can be run in the packaging environment. Rust formatting, compilation, Clippy, unit/integration tests and macOS fullscreen/selection behavior remain target-environment gates because this environment does not contain Cargo or a macOS GUI runtime.
