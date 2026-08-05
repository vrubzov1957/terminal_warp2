# Nexus Terminal decisions

## Iteration 55 — 2026-08-05

- The iteration-54 viewport-scoped complete-row `ShapedLine` cache is superseded. `report54log.md` showed hundreds of synchronous misses and same-interval evictions, so it did not remove cold work.
- Ordinary printable-ASCII terminal rows use a fixed-cell renderer backed by a typography-scoped four-variant glyph atlas. Expensive shaping is bounded by font family/size rather than transcript depth.
- Viewport storage remains bounded and contains only cheap row paint plans. Glyph identities survive viewport/model eviction and reset only when glyph typography changes.
- Unicode, wrapping, selection, search, hyperlinks, background/inverse/underline/strike and other contextual rows remain on the rich GPUI renderer.
- Pure output snapshots must not rescan history or poll workspace/catalog/Git/clipboard services. Those services are gated by explicit lifecycle/metadata transitions.
- Normal/medium snapshot cadence remains 32/64 ms; CPU savings must not be obtained by reducing responsiveness.
- If target profiling still shows paint as dominant after shaping is bounded, the next architectural candidate is a single custom/batched terminal viewport element, not a larger row cache.
- No Warp application code is copied; only public architecture patterns are independently adapted because the main Warp repository is AGPL-3.0.

## Iteration 56 — 2026-08-05

- The full supplied Warp source confirms that terminal history is not represented as one UI subtree per row. Warp seeks summarized block heights, clips to visible grid rows and emits cell primitives into a scene. Nexus independently adopts the same granularity principle without copying code.
- `TimelineVirtualModel::typography_signature` and `TimelineVirtualRenderState::glyph_typography_signature` are intentionally distinct. A dependency-free validator checks the struct bodies and every critical use/construction site.
- Ordinary output is virtualized in fixed 24-line chunks. GPUI retains heterogeneous headers/footers and its variable-height list index; Nexus does not introduce a duplicate sum-tree.
- Fast paint plans are flat contiguous buffers. Glyph variants and printable-ASCII glyphs use fixed arrays; per-cell hash lookup is prohibited in the hot path.
- Paint cells store compact color tokens and resolve theme colors at render time. Cached plans therefore remain valid across theme changes and consume substantially less memory than storing `Hsla` per cell.
- A rich-rendering dependency gate is evaluated before any chunk-cache hit. Selection, search, syntax or output-target state can never be hidden by stale fast-path data.
- Item and chunk caches remain capped at 256 virtual items. Increasing cache size is not an accepted response to cold-scroll latency.
- If target profiling remains paint-bound after this batch change, the next step is a single custom GPUI timeline element/scene submission with explicit viewport-height summaries, not another row cache.

## Iteration 57 — display-first terminal timeline

- The iteration-56 target trace is authoritative: zero direct chunk preparations/rows/layers/cache items means the optimization did not participate in the tested frame. Future performance work must prove path activation in telemetry before claiming benefit.
- Rich semantic output is no longer the default display representation. Normal scrolling uses a visual terminal surface; semantic trees are scoped to selection, search, syntax/styled mode or Command-hover over one block.
- Unsupported direct cells use a visual-only fallback, not automatic semantic fallback. URL/path/IP discovery and listeners are interaction dependencies.
- Chunk source preparation is viewport-lazy. Model synchronization must not precompile retained history.
- Source and paint caches share the 256-item resident window. Increasing this bound is not an accepted remedy for cold scrolling.
- Direct paint colors are resolved once per prepared paint chunk because the current palette is static. A future runtime-variable theme must add an explicit paint-style signature and invalidation.
- The supplied Warp source remains architecture reference only. No AGPL source is copied into Nexus.
