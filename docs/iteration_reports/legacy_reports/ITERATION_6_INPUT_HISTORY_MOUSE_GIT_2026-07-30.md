# Iteration 6 — command input, picker escape, pointer menus and Git launch context

**Date:** 2026-07-30
**Target:** macOS first
**Source:** `nexus-terminal-iteration-5-result.zip`

## Scope

This iteration addresses the concrete Stage 1/Stage 2 regressions visible in `current-10` and `current-11`. It does not claim completion of the remaining SSH Manager 1.0 scope. The native command editor remains the sole owner of the draft, background history/completion/Git providers remain bounded, and running terminal/TUI input continues to use the PTY path.

## 1. Compact, bounded multiline composer

- The composer starts at one visual row instead of reserving two rows at rest.
- Explicit newlines and approximate soft wrapping grow the editor through six rows.
- Beyond the cap, the `gpui-component` multiline input keeps a fixed viewport and scrolls internally.
- Composer height and overlay bottom offsets use one shared metrics function so Ctrl+R/completion sheets do not overlap the input.
- The footer was shortened and the outer horizontal/padding budget reduced.
- A specific `Shift+Enter` binding dispatches the secondary `Enter` action required by `gpui-component` 0.5.1; the emitted secondary-enter event inserts a newline but is not submitted by `PaneView`.

## 2. Ctrl+R visibility and Escape

- History uses four fixed-height two-line rows; completion/files use five compact rows.
- `PickerState::visible_window` remains the source of the materialized range and always includes the selected item, including the final item after cyclic navigation.
- Rows cannot shrink or wrap beyond the bounded viewport.
- Escape is bound in both `NexusOverlay` and `NexusOverlay && Input` contexts.
- The overlay query no longer clears itself on Escape before the pane can restore the original draft.

## 3. Prompt history navigation

- Up/Down remains active only in the single-line composer context, preserving native cursor movement inside multiline drafts.
- The current pane’s commands are used first.
- The bounded in-memory history hot cache extends navigation to commands from earlier sessions without SQLite I/O or shell process execution on a key event.
- Duplicate and multiline records are excluded from the arrow-navigation sequence; multiline history remains available through Ctrl+R.
- Moving forward past the newest record restores the draft captured before navigation.
- Ctrl+C/Ctrl+Z clear the draft and reset the navigation cursor when no overlay is open.

## 4. Completion and ghost acceptance

- The active suggestion is rendered as muted inline text for a bounded single-line draft rather than only as footer prose.
- Tab accepts the current suggestion and otherwise opens the typed completion picker.
- Right accepts the full suggestion only when the real cursor is at the end; otherwise it dispatches the ordinary input `MoveRight` action.
- Alt+Right accepts one suggestion word and otherwise dispatches `MoveToNextWord`.
- Suggestion acceptance does not execute the command.

The inline positioning is deliberately limited to a short single-line draft. Exact glyph/caret attachment for complex Unicode, ligatures and horizontally scrolled text should move to the input component’s completion projection after a validated dependency upgrade.

## 5. Mouse selection and block context menus

- Right mouse down is intercepted in capture phase before the selectable `TextView` can begin or extend a selection.
- Left-button text dragging remains owned by the native selectable text surface.
- Right click focuses/highlights the target block and opens the same action model used by the three-dot button.
- Context-origin menus are anchored eight pixels from the pointer; button-origin menus retain their stable pane-edge anchor.
- Opening either menu does not alter block padding or timeline geometry.

A live macOS check is still required for menu clipping at the right/bottom window edges and for selection behavior across wrapped terminal lines.

## 6. Git context under `just dev`

- `scripts/dev-macos.sh` exports `NEXUS_INITIAL_CWD` as the repository root before either Linux fallback or macOS bundle launch.
- `ShellProfile::resolve` uses configured `initial_cwd`, then `NEXUS_INITIAL_CWD`, then the process working directory.
- This prevents Finder/`.app` launch context from silently moving the shell outside the repository and causing a false `no .git` chip.
- The environment override remains explicit and can be replaced by the caller.

A source ZIP does not contain `.git`. Branch and dirty counters must therefore be verified from a real Git clone or by launching a shell in another directory containing valid Git metadata.

## 7. Regression coverage

Added source tests cover:

- the picker window containing the last selected row under the four-row history limit;
- composer height growth and six-row capping.

The existing tests continue to cover cyclic selection, immediate picker acceptance, UTF-8 path ranges, Git summary formatting and multiline row estimation.

## Validation boundary

Dependency-free static validation, TOML/XML parsing, Bash syntax, Python byte-compilation, Rust lexical scanning, patch whitespace checks and archive integrity are executed in the packaging environment. Cargo/rustfmt/Clippy/tests and live GPUI/macOS behavior remain release gates because the environment has no Rust toolchain and no macOS runtime. An attempted Rust toolchain bootstrap also failed because the container could not resolve `sh.rustup.rs`.
