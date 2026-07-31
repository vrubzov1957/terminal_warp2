# Iteration 14 — continuous transcript selection, stable local bootstrap and compact tabs

**Date:** 2026-07-31  
**Baseline:** `archive_v13.zip`  
**Scope:** GPUI presentation and pane/workspace state only. This iteration does not claim completion of later Infrastructure-as-Files or Project Workspace roadmap stages.

## Inputs reviewed

- `TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md` for the one-authoritative-terminal, semantic-block, native-input and graceful-fallback contracts.
- `Nexus_Terminal_Product_Roadmap_5_TZ_Implementation_Guide_v1.md` for stage boundaries and release gates.
- `current-20(1).png` for the transient empty local-session state.
- `current-21(1).png` for tab density, title alignment and control-collision defects.

## Implemented

### Continuous terminal transcript selection

The former block-ID selection has been replaced with a logical transcript selection expressed as UTF-8 byte offsets. The transcript is built from command and output text in timeline order, with explicit separators between blocks. Mouse drag now preserves a single anchor/focus range while crossing block boundaries. Ordinary completed blocks render the selected span at line granularity instead of only tinting whole cards.

`Ctrl+A` and `Cmd+A` select the complete visible terminal transcript, including materialized and virtualized blocks. `Ctrl+C`, `Cmd+C` and the block context-menu action copy the exact selected command/output range. Copy remains pane-owned even when a nested input descendant has focus, while draft copy is left untouched when no terminal selection exists.

Selection offsets are clamped to UTF-8 boundaries. Pointer hit mapping accounts for tabs and wide Unicode characters. Collapsed blocks remain part of select-all/copy and can be crossed while an existing drag continues.

### Stable local-session bootstrap

A local pane now keeps the lightweight native composer visible while the PTY attaches and the shell-integration prompt classification is pending. Transient `ClassicTerminalFallback` or `InlinePassthrough` snapshots are not allowed to replace the composer during a bounded six-second bootstrap window. Confirmed alternate-screen capture remains authoritative.

Startup terminal lines are deferred until the pane reaches a stable ready state, removing the short-lived startup card/terminal flash. A generation-safe timer requests a fresh snapshot at the end of the grace window so a shell without integration can still settle into the real classic-terminal fallback. Submitting during the pending phase preserves the draft rather than sending input before the shell prompt is ready.

### Compact, scalable tabs

Tabs now use only the current directory name; Git branch text has been removed from the tab title. Width is distributed equally across the available strip and shrinks to a bounded minimum. When the minimum aggregate width exceeds the strip, the strip becomes horizontally scrollable by trackpad or mouse wheel. Programmatic tab activation also scrolls the active item into view.

Short titles are centered. Long names retain the rightmost directory tail, have a 32-character safety cap, align to the right and fade under left/right overlays. Status, remote, draft, running, unread and close controls remain overlaid rather than consuming title layout width.

Secondary-click opens a pointer-anchored context menu with `Close` and a hover-opened `Color` submenu. The submenu provides `Standard`, `Ocean`, `Teal`, `Violet`, `Rose`, `Amber` and `Moss` swatches. Applying a color closes the menu immediately. Color metadata is preserved for duplicate and recently reopened tabs during the current application process.

## Architectural decisions

1. Terminal selection is modeled against a logical transcript, not independent child text widgets. This gives one copy contract across blocks and keeps virtualized blocks addressable.
2. The authoritative terminal core is unchanged. The transcript is a presentation projection of existing `BlockRecord` command/output data.
3. The initial local composer is provisional but input submission is blocked until bootstrap is stable. This avoids both a blank pane and unsafe pre-prompt command injection.
4. Tab color is runtime presentation metadata on `Tab`; no configuration schema or persistence migration was introduced in this UI-focused iteration.
5. No dependency family was upgraded. `unicode-width`, already pinned in the workspace, is reused for pointer-to-text mapping.

## Native manual acceptance matrix

1. Open at least eight local tabs in a narrow window. Confirm equal shrink, minimum-width overflow, wheel/trackpad horizontal scrolling and automatic reveal of keyboard-selected tabs.
2. Verify each tab shows only the directory name, remains vertically centered, keeps the right tail of long names and does not push status/close controls.
3. Secondary-click a tab, exercise `Close`, every color swatch and `Standard`, and verify the menu closes after selection.
4. Open local tabs repeatedly. Confirm the composer remains visible through startup, no empty pane replaces it, and startup text does not flash before the stable state.
5. Type during startup and press Enter. Confirm the draft remains and is not sent until a stable prompt/fallback exists.
6. Produce several completed blocks. Drag from the middle of command/output text in one block into another without releasing the mouse. Confirm exact text highlighting and clipboard content.
7. Run `Cmd+A`/`Cmd+C` and `Ctrl+A`/`Ctrl+C`; verify command and output text from all blocks is copied in timeline order.
8. Repeat selection with virtualized, collapsed and Unicode-containing blocks.
9. Re-run the base compatibility smoke matrix: `vim`, `nvim`, `less`, `htop`/`btop`, `sudo`, Python/Node REPL, `ssh`, `tmux`, resize and `Ctrl+C`.

## Validation boundary

Static repository validation, Python bytecode compilation, Bash syntax checks and diff whitespace checks pass in the assembly environment. Rust formatting, compilation, Clippy, workspace tests and live macOS GPUI/PTY behavior remain mandatory release gates because the environment has no Rust toolchain or macOS window server.

## Known limitations

- Exact highlighted spans are used for ordinary completed transcript blocks. Running/styled terminal surfaces and alternate-screen programs retain terminal-core selection semantics.
- Pointer hit testing uses bounded terminal-cell metrics; live macOS validation must confirm alignment for every configured font/line-height combination.
- Tab colors are not persisted across application restart.
- Drag selection does not yet auto-scroll the timeline at viewport edges.
