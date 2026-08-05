# Display-First Terminal Timeline Design

## Context

Iteration 56 compiled and reduced 1,749 output lines to 132 virtual items, but the target trace still reached about 80% CPU and showed uneven fast scrolling. The new telemetry proves that the intended terminal-cell renderer did not participate in any sampled frame:

- `terminal_chunk_preparations=0`;
- `terminal_chunk_rows=0`;
- `terminal_chunk_layers=0`;
- `terminal_chunk_cache_items=0`;
- hundreds of `terminal_chunk_fallbacks` and cache misses in every interval.

The top-level `PaneView::render` and model synchronization timers remained around 0.1 ms and 0.002 ms. The missing time is therefore downstream GPUI element layout/text processing/paint, not terminal model synchronization.

## Why iterations 54–56 did not solve the problem

1. Iteration 54 cached complete shaped rows inside a short viewport window. Cold scrolling still shaped every newly exposed row synchronously and immediately evicted much of that work.
2. Iteration 55 bounded ASCII shaping with a typography-scoped glyph atlas, but kept the semantic row renderer as the normal representation.
3. Iteration 56 grouped rows into 24-line chunks, but direct eligibility still rejected the actual transcript because semantic enrichment and hyperlink metadata were treated as visual complexity.
4. The 24-line grouping therefore enlarged each fallback subtree while the intended canvas path stayed unused. It reduced list-item count but not semantic element work.
5. The avoided architectural decision was to stop treating rich semantic output as the authoritative display representation during ordinary scrolling.

## Reference architecture findings

The supplied Warp source was inspected as an architectural reference only. No source code is copied.

Relevant paths:

- `app/src/terminal/block_list_element.rs` owns viewport layout and paint in one custom element.
- `app/src/terminal/block_list_viewport.rs` seeks cumulative block heights and iterates only viewport items.
- `app/src/terminal/blockgrid_renderer.rs` computes hidden rows above and below each visible block.
- `app/src/terminal/grid_renderer.rs` emits visible cells directly to a scene and batches adjacent backgrounds.
- `app/src/terminal/grid_renderer/cell_glyph_cache.rs` keeps glyph identity independent from row/block lifetime.

The transferable invariant is that the normal frame is a visual terminal-cell scene. Semantic interaction is a dependent overlay, not a prerequisite for every row.

GPUI's variable-height list already supplies the cumulative-height viewport index required by Nexus. The remaining GPUI-native step is to keep high-level element trees out of the normal output paint path and use custom canvas/layer painting for the visible terminal surface.

## Design

### 1. Three explicit rendering modes

Every materialized output chunk chooses exactly one mode before rendering:

- `Direct`: compact printable-ASCII terminal cells painted through one canvas/layer.
- `DisplayFallback`: visual-only ANSI elements for Unicode, wrapping, backgrounds, inverse video or decorations that the direct painter does not yet support.
- `Rich`: semantic segmentation for selection, search, syntax mode, explicit styled-output mode or platform-modifier hover over one block.

Normal scrolling never enters `Rich` merely because a line contains URL/path hyperlink metadata.

### 2. Interaction-scoped rich output

`PaneView::rich_output_block` identifies at most one block. Holding the platform modifier while hovering opts that block into semantic target extraction. Search, selection, syntax mode and explicit styled-output mode remain correctness dependencies and also request `Rich`.

Leaving the timeline or releasing the modifier removes the rich block and returns the frame to the flat display path.

### 3. Viewport-lazy source preparation

`TimelineVirtualBlock` retains output storage but no longer owns precompiled ASCII chunk sources. `TimelineViewportPipeline` prepares a source only when GPUI requests that chunk. Source and paint caches share the same 256-item resident window and are pruned, invalidated and cleared together.

Model synchronization therefore remains proportional to changed block metadata/output splices rather than total retained history.

### 4. Stable direct paint data

The glyph atlas is typography-scoped and has four font variants with fixed 128-entry direct glyph tables. A direct chunk contains compact cell records, row spans, a deduplicated color-token table, pre-resolved paint colors and references to the four glyph variants.

Resolved colors are built once when the paint chunk is prepared, not allocated on every frame. The current palette is static; a future dynamic-theme implementation must add an explicit paint-style signature before making palette values runtime-variable.

### 5. Visual-only fallback

Unsupported direct content must not automatically pay semantic costs. The visual fallback preserves foreground/background, inverse, bold and faint styling and hard wrapping, but omits URL/path/IP discovery, syntax segmentation, target listeners and selection segmentation. Those are added only in `Rich` mode.

This keeps unusual Unicode/decorated output correct enough for normal display without turning the entire chunk into an interaction tree.

## Invalidation and correctness

- Cache lookup occurs only after rendering-mode selection, so cached direct data cannot bypass a newly active interaction.
- Output append/splice invalidates from the first affected virtual chunk.
- Typography changes clear source/paint viewport caches and reset the list geometry; glyph variants reset when font family/size changes.
- Hyperlink metadata is ignored only by the visual direct-source compiler. It remains available in the source `StyledLine` and is rediscovered when the block enters rich mode.
- Selection and target activation continue to use authoritative transcript/block data rather than paint-buffer offsets.
- Source and paint caches remain hard-bounded to 256 virtual items.

## Telemetry

Performance samples distinguish the paths:

- `terminal_chunk_direct_frames` and `terminal_chunk_layers` prove direct paint participation.
- `terminal_chunk_interaction_fallbacks` counts explicit rich mode.
- `terminal_chunk_source_fallbacks` counts content unsupported by the direct painter.
- `terminal_chunk_display_fallbacks` proves unsupported content used visual-only fallback instead of semantic rendering.
- `terminal_source_cache_items` and `terminal_chunk_cache_items` expose bounded occupancy.

For the plain 1,749-line fixture, the first active scroll interval must show non-zero preparations/direct frames/layers, zero interaction fallbacks, and later intervals must primarily hit the paint cache.

## Acceptance targets on the reference Mac

Using the same window, font, approximately 153x37 terminal geometry and fresh-process fixture:

- cold and warm fast-scroll frame-time P95 no greater than 16.7 ms;
- frame-time P99 no greater than 25 ms and no repeated stalls over 33 ms;
- cold first traversal within 10% of warm traversal duration;
- ordinary scrolling uses `Direct` for the plain fixture;
- median scroll CPU near Warp and no sustained 80% plateau;
- idle CPU returns to the 1–4% reference band;
- running-program idle-output CPU is measured separately from sustained-output CPU;
- selection, search, Cmd-click targets, Unicode/decorated ANSI, wrapping, alternate screen and passthrough remain correct.

Compilation is necessary but is not evidence that these performance gates pass.
