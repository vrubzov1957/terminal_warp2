# Iteration 4 — native window, history navigation, Git context and block interaction

**Date:** 30 July 2026  
**Source baseline:** the persisted `nexus-terminal` current tree produced by iteration 3  
**Status:** source changes completed; Rust/macOS runtime validation pending

## Scope

This iteration addresses the defects visible in `current-9.png`: oversized and non-resizable window chrome, non-obvious Ctrl+R selection, missing zsh history, false `not repository`, misplaced block menus, command/status width allocation, absent prompt history navigation, weak ghost/completion feedback and unavailable mouse selection in completed blocks.

## Implemented changes

### Native macOS window behavior

The application again creates a normal GPUI window with a transparent native titlebar. macOS owns close, minimize and zoom, while the custom top bar reserves the native traffic-light region and marks the unused regions as draggable. The fake circles were removed. The window is centered at 1180×720, remains resizable and movable, and has a 760×480 minimum.

This is intentionally different from drawing custom traffic-light buttons. Custom drawing would require reproducing native semantics and would still not restore edge resize behavior.

### History and prompt navigation

Ctrl+R now maintains a selected row inside the visible result window. Up/Down navigation wraps between first and last results and the footer shows the selected position. Enter/Tab still insert without execution.

The system-history provider now:

- resolves `$HISTFILE`, `~`, relative history paths and `ZDOTDIR`;
- checks `.zsh_history`, `.zshhistory`, `.zhistory` and `.bash_history`;
- decodes unreadable bytes lossily instead of dropping the whole source;
- understands zsh extended-history prefixes and physical continuation lines;
- preserves intentional multiline commands rather than silently changing their semantics.

At the prompt, Up/Down navigates distinct commands from the current pane and restores the original draft when returning below the newest item. Ctrl+C/Ctrl+Z still clear the draft in prompt mode and only close an active picker in overlay mode.

### Git context correction

A local shell may emit an OSC 7 URI containing a hostname that differs from the GUI process environment. The old logic treated that mismatch as proof of a remote session, and the ergonomics layer then skipped local Git detection. Pane kind is now authoritative: only `PaneKind::Ssh` marks the CWD remote.

Git CLI discovery additionally prefers `NEXUS_GIT`, `/usr/bin/git`, Homebrew locations and finally `git` from PATH. The existing bounded timeout, sanitized environment and filesystem fallback remain unchanged.

### Block layout, menus and selection

Block header layout now gives the command region all remaining width and keeps the status marker and menu in a fixed right-side slot. The same menu opens on right-click anywhere on the block. Menus are anchored above the block header and the timeline reserves temporary bottom space so the composer cannot cover them.

The default styled block renderer remains optimized and color-preserving. A new **Select text** action switches one block to a selectable plain-text surface. Mouse drag and Cmd+C then operate on command/output text only, without selecting UI controls. This is an explicit compatibility mode rather than replacing the renderer for every block.

### Ghost, completion and command catalog

A current ghost suggestion is rendered as muted `Tab → …` content beside the editor. Tab accepts the current suggestion; when no valid ghost exists, the existing typed completion broker opens. Completion candidates continue to use replacement ranges and the native picker.

The PATH executable catalog is now constructed on a named background thread and stored in a shared cache. Startup and keystrokes do not scan PATH directories synchronously. No `man` invocation, shell evaluation or per-keystroke child process was added.

### Multiline command safety

The reported `zsh: permission denied: /` is consistent with an actual newline before `/`, not ordinary visual wrapping: zsh executed `/` as a second command. Nexus must not flatten an intentional multiline history event because that can change shell semantics. The composer now shows a visible `N lines` chip and states that Enter executes all lines. This makes the distinction between wrapping and embedded newlines explicit.

## Architecture decisions

1. Native window behavior remains OS-owned; custom chrome only supplies the integrated tab surface and drag regions.
2. Pane kind, not OSC 7 hostname comparison, determines local versus managed-SSH context.
3. System shell history is read-only and supplementary; Nexus SQLite remains the product history store.
4. Multiline history is preserved semantically and surfaced visibly rather than rewritten.
5. Text selection uses an opt-in plain-text projection; the styled terminal/block renderer stays the normal fast path.
6. Completion uses caches and bounded providers; `man` and active-shell completion are not placed in the input hot path.
7. `gpui-terminal`/`alacritty_terminal` remains the authoritative live terminal surface. `vte` remains a bounded semantic OSC/block parser.

## Manual verification on macOS

1. Run `just dev`; verify native close/minimize/zoom, edge/corner resizing and window dragging.
2. Verify initial size on a small monitor and minimum-size behavior.
3. In a local Git repository, verify branch and staged/modified/untracked counts; change CWD and verify refresh.
4. Press Ctrl+R; use Up/Down past both ends and verify wrapping and visible focus.
5. Confirm default `.zsh_history`, `.zhistory` and `.bash_history` entries carry source badges and line numbers.
6. Press Enter on a history result; verify insertion and restored editor focus without execution.
7. Use prompt Up/Down; verify the original draft returns when navigating forward past the newest command.
8. Open a block menu with both the dots and right-click; verify it appears above the composer.
9. Enable **Select text**, drag over output and copy with Cmd+C; verify UI labels are excluded.
10. Type an existing path and verify the diagnostic underline/chip. Type a known PATH command and verify cached completion.
11. Insert a two-line draft and verify the multiline chip and footer before execution.

## Known limitations

- Compilation, Clippy, tests and macOS runtime behavior were not executable in the packaging environment.
- Selectable block mode is plain text and does not preserve ANSI colors. Seamless selection in the custom styled renderer requires a dedicated row/cell selection model.
- Up/Down prompt history is current-pane history. Ctrl+R is the broader Nexus/system-history search.
- Ghost suggestions currently come from Nexus ergonomics providers, not directly from zsh ZLE or bash Readline.
- A custom `$HISTFILE` whose filename does not identify the shell may need an explicit profile/source setting in a later iteration.
- Full SSH Manager 1.0, transfer recovery/resume, forwarding UI and Enhanced Remote remain incomplete roadmap work.
