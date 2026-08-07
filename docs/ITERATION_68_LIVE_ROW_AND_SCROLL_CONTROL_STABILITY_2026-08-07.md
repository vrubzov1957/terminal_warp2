# Iteration 68: live-row and scroll-control stability

**Date:** 2026-08-07  
**Source slice:** `nexus-terminal-iteration-67-result.zip` (exact shipped candidate)  
**Status in packaging environment:** candidate; native Rust/macOS gates still required

## Scope

Target-Mac acceptance of iteration 67 confirmed that the animated Python/Rich-style running block no longer changes height, but exposed two narrower issues:

1. one row in the live region still flashes between widths on update ticks;
2. the per-block floating “scroll to bottom” button flickers/disappears when hovered and sometimes does not actually reveal the end of a long block.

The changes remain inside the existing block-projection and GPUI `ListState` boundaries. No ANSI parser, second scroll model, whole-transcript renderer or new dependency is introduced.

## Live row-width flicker

Iteration 67 stopped structural row deletion while a command is running, so an erase/redraw pair can no longer collapse the whole block. The remaining width flash has the same transport-boundary shape at a smaller scope: a live renderer may publish a shorter/blank rewrite of an existing absolute row in one semantic snapshot, then publish the redraw of that same row in the following snapshot.

Publishing the intermediate shorter row does not change item count anymore, but it still invalidates the affected 24-line direct-render chunk. The visible row therefore briefly paints at the erased/shorter width before the next snapshot restores the redraw.

Iteration 68 adds a bounded presentation coalescer to `TimelineOutputStorage::Live`:

- only shrink-only rewrites of an already-materialized row are quarantined;
- lifecycle-only snapshots do not age that quarantine;
- another different rewrite that is still shorter replaces the quarantined intermediate instead of being painted, covering erase → partial redraw → full redraw sequences split across several PTY publications;
- a non-shrinking rewrite ends quarantine immediately, while an identical repeated shorter row is treated as stable and published;
- if a later output-bearing snapshot does not touch that row, the pending shorter rewrite is published, so a genuinely shorter line still converges instead of being hidden indefinitely;
- block completion clears all pending rewrites and remains the authoritative exact synchronization point;
- retention pruning removes pending rows that fall outside the bounded live deque.

This deliberately belongs to the semantic presentation cache, not the authoritative terminal grid. `alacritty_terminal` still receives and interprets every PTY byte normally.

## Floating scroll-to-bottom control

Two independent causes were present.

### Visibility ownership

The button was derived from `hovered_timeline_block`, while the absolute/occluding button itself changed the pointer surface. Moving onto the button could therefore remove or replace the hover state that caused the button to exist. In addition, the visibility predicate used the materialized/requested range as a fallback. That range includes overdraw, so a footer merely prefetched below the viewport could be mistaken for a visible footer.

Iteration 68 changes this behavior as follows:

- the button owns a dedicated `hovered_scroll_to_bottom_block` lock while the pointer is over the control;
- parent timeline `on_hover(false)` no longer destroys that child-owned lock;
- the control consumes mouse-move and mouse-down events so it cannot feed its own pointer motion back into block hover/selection;
- stale button locks are removed when the target is actually fully visible;
- when exact footer bounds are unavailable, the visibility decision uses the previous measured **visible** range, not the overdraw/materialized range, with GPUI's logical bottom sentinel as conservative fallback.

### Variable-height reveal

`ListState::scroll_to_reveal_item` can only position a distant variable-height footer accurately after the relevant final chunk has been measured. Calling it directly on a footer outside the materialized window can therefore be ineffective.

The button now uses a bounded staged reveal:

1. jump by `ListOffset` to the final output chunk only;
2. allow one GPUI layout/prepaint pass to measure that chunk;
3. call `scroll_to_reveal_item` for the footer;
4. permit at most one additional reveal pass for an unusually tall final 24-row chunk.

The implementation never calls `ListState::measure_all`, so long-history virtualization is preserved.

## Click-through protection

The floating control explicitly clears any deferred block-click/pointer-origin state on mouse-down and click, and stops propagation. This is in addition to its existing occlusion. The global mouse-up path can therefore restore prompt focus without interpreting the control click as whole-block selection of the item underneath it.

## Performance invariants

The iteration-59 renderer architecture remains unchanged:

- `TIMELINE_OUTPUT_CHUNK_LINES = 24`;
- `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`;
- normal output stays on the display-first direct-render path;
- the live rewrite coalescer stores only a bounded set of pending rows associated with the already-bounded live deque;
- no full history scan/materialization is added;
- distant block reveal measures only the final chunk through normal virtualization, never the complete list.

## Regression coverage

The live-output merge test now covers:

1. normal incremental rewrite/append;
2. a shorter/blank intermediate rewrite being quarantined rather than painted;
3. lifecycle-only publication preserving the pending row;
4. a following redraw publishing directly without the intermediate width flash;
5. a genuinely shorter row becoming visible after one repeated output-bearing snapshot;
6. completion clearing presentation state and replacing it with exact final output.

`validate-iteration-68.py` additionally guards control hover ownership, click-through cancellation, visible-range semantics, staged footer reveal and the iteration-59 performance constants.

## Target-Mac acceptance

Run from repository root:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info cargo run -p nexus-app
```

Manual acceptance:

1. Repeat the exact Python/Rich-style workload used for iteration 67 for several update cycles. The block height and individual live-row widths should no longer flash through erase transport frames. Real changing content must still advance.
2. Scroll a long block so its footer is below the viewport. Hover the floating down button continuously and stop moving the mouse over it. The button must remain stable instead of blinking or disappearing.
3. Click the down button when the target footer is well outside the materialized viewport. It must reveal the block footer after the bounded staged layout, without measuring or rendering the full transcript.
4. Confirm clicking the button does not select/toggle the block underneath it.
5. Re-run fast wheel/trackpad scrolling and the iteration-59 large-output fixture; cache/direct-frame telemetry should remain in the same architecture and no whole-transcript fallback should appear merely because of the new control/rewrite logic.
