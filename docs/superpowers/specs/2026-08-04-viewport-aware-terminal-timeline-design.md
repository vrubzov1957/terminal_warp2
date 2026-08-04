# Viewport-aware terminal timeline design

Date: 2026-08-04
Iteration: 49

## Goal

Reduce idle and scrolling CPU for long terminal blocks without lowering the visible update cadence or dropping retained output, while adding block-local scroll-to-bottom, one-shot background completion status, and grapheme-correct emoji layout.

## Architecture

The existing GPUI variable-height `ListState` remains the authoritative scroll/layout primitive. A new pane-local viewport pipeline records the exact item indices requested by GPUI, caches only those prepared virtual items, derives the actually visible subset from painted bounds, and prunes cache entries outside the recent materialized window. List overdraw is expressed as a small typography-derived row budget instead of a fixed 480 px band.

Each cached output item owns its plain text, terminal-column wrap ranges, and single-row fit decision. Those values are prepared once per visible materialization and invalidated from the first changed virtual index when snapshot deltas, block structure, or typography change. Existing rich rendering remains authoritative for selection, search, semantic targets, and syntax modes.

## Block-local scroll control

The pane tracks the block under the pointer using the currently materialized item range and GPUI item bounds. When that block's footer is below the viewport, a compact down-arrow control is painted over the bottom-right of the timeline. Activating it calls `ListState::scroll_to_reveal_item` for that block footer, which aligns the footer with the viewport bottom when it was below view without enabling global tail-following.

## Background completion attention

`PaneView` owns a small state machine: idle, running, unread completed result, and acknowledged result. A command that finishes while the tab is inactive creates an unread result; the normal path is `Running → Unread`, while a newly observed completed block is also accepted when snapshot coalescing hides the intermediate running state. Activating the tab acknowledges that block permanently, so leaving the tab again cannot recreate the old indicator. The workspace tab strip renders the left result dot only for this unread state.

## Unicode model

`TranscriptBuffer` stores a leading grapheme cell plus explicit continuation cells for additional terminal columns. Combining marks, variation selectors, emoji modifiers, regional-indicator pairs, and ZWJ components are appended to the preceding grapheme whenever Unicode segmentation keeps them in one extended grapheme cluster. Rendering skips continuation cells. Wrapping and hit-testing iterate extended grapheme clusters and use `UnicodeWidthStr` so byte offsets never split an emoji cluster.

## Diagnostics and verification

Pane telemetry reports requested/materialized items, visible items, viewport cache size, cache hits/misses, and configured overdraw in addition to existing render/snapshot metrics. Unit tests cover viewport request range behavior, background completion acknowledgement, grapheme-width wrapping/hit-testing, and transcript overwrite/erase behavior for wide emoji.
