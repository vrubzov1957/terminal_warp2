# Iteration 64 — exact-tail selection and block actions

> **Iteration 65 correction:** the render-time normalization described below was disproven by a dependency-level re-audit. GPUI's item-count value is the native bottom-pinned sentinel for `ListAlignment::Bottom`; iteration 65 preserves it and records actual per-item prepaint bounds for interaction instead. The user-visible iteration-64 selection/copy/filter contracts remain valid. See `ITERATION_65_COMPILE_AND_EXACT_TAIL_PREPAINT_2026-08-07.md`.

## Input from target macOS

Iteration 63 compiles and the block filter works, but target testing exposed one common exact-tail failure: when the virtual timeline reaches the item-count sentinel at the newest block, the position scrollbar thumb disappears and pointer hit-testing stops resolving every block. The same state makes three-dot menu activation unstable. The pass also aligns block selection/copy behavior with Warp and tightens filter chrome.

## Exact-tail invariant

GPUI 0.2.2 can represent the exact end of a variable-height `ListState` with `logical_scroll_top.item_ix == item_count`. In that sentinel state `bounds_for_item` can transiently return no bounds for the visible rows. Nexus now treats that as a framework transition rather than a valid interaction state.

The timeline normalizes an item-count sentinel back to the final real list item with `scroll_to_reveal_item(item_count - 1)`. The viewport pipeline no longer erases its last layout-proven visible bounds during the transition, so selection, hover and block-menu hit testing keep a bounded, geometry-backed fallback for the affected frame.

The scrollbar remains backed by the same `ListState`. A small `ScrollbarHandle` adapter only clamps the reported pixel offset into GPUI's measured maximum range, preventing an out-of-range exact-tail offset from placing the always-visible thumb outside its track. It does not introduce a second scroll model.

## Text selection versus block selection

Transcript text selection and block selection are separate interaction modes.

- Dragging over terminal text selects only text; it does not tint the entire block.
- A plain click selects one block and applies the block highlight.
- Command-click toggles individual blocks.
- Shift-click selects a contiguous block range from the current block-selection anchor.
- Command+Shift-click adds that range to the current block selection.
- Right-click or three-dot on an already selected block keeps the existing multi-selection; invoking it on an unselected block makes that block the context selection.

This state is pane-local and transient. Clearing visual history or removing a block also retires corresponding selection state.

## Simplified copy contract

The block context menu exposes only two copy commands:

- `Copy`: copies an existing transcript text selection when present; otherwise copies command and output for the context block or current selected blocks in timeline order.
- `Copy commands`: copies only the commands for the context block or current selected blocks.

The older overlapping copy variants are removed from the block menu.

## Filter polish

The block-filter popover is reduced again to fit the compact terminal chrome: 296 px width, 18 px control height and 9 px input text. A valid non-empty filter continues to own the accent-filled funnel regardless of whether the popover is open. The retained-line filter footer/status sentence is removed entirely; filtering is represented by the output itself, its match counter and funnel state.

## Target-Mac acceptance

1. Build and run the app, then create enough blocks to scroll to the exact newest-list tail.
2. At exact bottom verify the position thumb remains visible and text can be selected in old and new blocks without nudging upward first.
3. At exact bottom open several block menus with both three-dot and right-click and verify they remain open.
4. Plain-click a block and verify only the block highlight appears. Drag-select text and verify only the selected characters are highlighted.
5. Command-click several blocks, then right-click one selected block and verify the multi-selection remains. Repeat with Shift and Command+Shift range selection.
6. Verify `Copy` copies selected text when text is selected; without a text selection it copies command+output of selected block(s). Verify `Copy commands` excludes outputs.
7. Open the filter on a block and verify the smaller popover is not clipped at the bottom.
8. Apply a non-empty valid filter, dismiss the popup and verify the funnel stays turquoise. Reopen and verify the old query remains.
9. Verify no yellow retained-filter footer/status sentence appears for zero-match or partial-match filters.
