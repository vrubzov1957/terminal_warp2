# Terminal Chunk Renderer Design

## Problem

Iteration 55 did not compile because typography ownership was renamed inconsistently: `TimelineVirtualModel` actually stored `glyph_typography_signature`, while its synchronization code addressed `typography_signature`; `TimelineVirtualRenderState` had the inverse mismatch. The supplied compiler trace reports six `E0609`/`E0560` failures from that split rename.

Even after repairing the names, the iteration-55 architecture still exposed one GPUI variable-height list item, one canvas and one paint layer for every output row. The glyph atlas bounded shaping, but a cold traversal still paid item lookup, element construction, listener setup, layer setup, row-plan allocation and paint dispatch per first-visited row. Large histories therefore remained much more granular than the terminal renderer they emulate.

## Warp source findings

`warp_v1_big.zip` is a complete architectural reference containing the desktop `app/` source. The following files were studied directly:

- `app/src/terminal/block_list_element.rs`: one custom `BlockListElement` owns viewport layout and paint, records only visible items and starts one clipped scene layer for the list.
- `app/src/terminal/block_list_viewport.rs`: `ViewportState` seeks cumulative block heights with a sum-tree cursor and iterates only until the viewport bottom.
- `app/src/terminal/model/blocks.rs`: block heights are maintained as summarized tree data rather than rediscovered by walking all rows.
- `app/src/terminal/blockgrid_renderer.rs`: each visible block computes `start_row`/`end_row`, clipping hidden terminal rows before cell rendering.
- `app/src/terminal/grid_renderer.rs`: visible cells are written directly to the scene; adjacent backgrounds are merged and glyph/decorative work is deferred and grouped.
- `app/src/terminal/grid_renderer/cell_glyph_cache.rs`: glyph identity is cached independently of block/row lifetime.

No Warp implementation code is copied. Warp is used only as an architecture reference; Nexus remains GPUI-based and retains its own domain model and licensing boundary.

## Root-cause model

The transferable principles are:

1. Scroll cost must be proportional to visible cell batches, not logical history rows.
2. Height lookup and viewport slicing must avoid whole-history work.
3. Glyph identity must outlive viewport-item eviction.
4. Terminal paint data should be compact, contiguous and direct-indexed.
5. Rich semantic rendering must be activated by explicit dependencies, not paid on ordinary rows.
6. Invalidation must begin at the first structurally changed batch.

GPUI's `ListState` already provides variable-height viewport indexing, so Nexus does not duplicate Warp's sum-tree. The missing layer is batch granularity inside that list.

## Design

1. Keep restored cards, startup rows, block headers and block footers as independent heterogeneous list items.
2. Group block output into fixed chunks of 24 logical lines. A 1,749-line single block exposes approximately 73 output items instead of 1,749.
3. A `BlockOutputChunk` stores the block handle plus `line_offset`/`line_count`; it does not clone line text.
4. Eligible chunks are converted into one flat `TerminalAsciiPaintChunk` and painted through one canvas and one GPUI layer.
5. The typography atlas contains four direct-indexed font variants and a fixed 128-slot printable-ASCII glyph table. No hash lookup occurs per painted cell.
6. Paint cells are compact direct-index records (`row`, `column`, `byte`, `variant`, `color_index`) with a separate deduplicated color-token table. Default/theme colors are resolved at render time, so cached plans cannot become stale after a theme change.
7. Chunk plans remain bounded by the existing 256-item resident viewport window. Typography-scoped glyph templates survive transcript/model eviction and reset only when font family or size changes.
8. A newly active selection, search, hover target or syntax mode is checked before a cache hit can be returned. Cached fast data can never bypass the rich correctness gate.
9. Mixed, Unicode, wrapped, linked, background/inverse, underline or strikethrough chunks fall back to the existing rich row renderer.
10. Pure PTY-output snapshots keep the existing 32/64 ms publication cadence while unrelated history/workspace/catalog/Git/clipboard work remains lifecycle-gated.

## Correctness invariants

- Output ordering, absolute line numbers, truncation notices, footer indices and block semantics remain unchanged.
- Unicode, grapheme wrapping, hyperlinks, search, selection, syntax enrichment and semantic targets retain the rich path.
- Updating a line invalidates its containing chunk and all structurally shifted items after it.
- Shrink, splice and programmatic-jump handling keep both item and chunk caches hard-bounded.
- Theme changes do not require rebuilding cell plans because plans retain domain color tokens, not resolved `Hsla` values.
- No cache scales unboundedly with scrollback depth.

## Acceptance signals

On the target Mac with the same fixture as iteration 54/55:

- compilation has none of the six typography-field errors;
- `virtual_items` drops by roughly the chunk factor for large plain-output blocks;
- `glyph_variant_shape_samples <= 4` for the first unchanged typography and `0` afterward;
- `terminal_chunk_layers` follows visible chunks rather than visible rows;
- `terminal_chunk_cache_hits` dominates after the first pass;
- `terminal_chunk_fallbacks` explains rich-path coverage;
- first upward traversal has no progressive row-by-row shaping hitch;
- no UI stall exceeds 50 ms;
- scroll CPU moves toward <=35%, stretch <=30%;
- idle remains <=4%, with the roadmap target below 1% of one core;
- running-program CPU moves toward <=8% as the next gate, then 1-4%.
