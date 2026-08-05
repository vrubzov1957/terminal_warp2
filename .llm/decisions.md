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

## Iteration 58 — universal terminal scene renderer

- `report57log.md` proves the ASCII-oriented source compiler, not GPUI list virtualization, kept the real workload on `DisplayFallback`; direct-path activation is now a release gate.
- Visual terminal properties are not semantic dependencies. Wrapping, tabs, printable Unicode, backgrounds, inverse and text decorations belong to the default terminal scene.
- Rich GPUI trees remain limited to explicit block interaction. Hyperlinks and semantic discovery do not own the normal scrolling frame.
- Direct output paints into the current scene; a separate `paint_layer` per chunk is prohibited.
- Dynamic glyph shaping is bounded by typography and grapheme identity, not transcript depth.
- Performance telemetry must distinguish source compilation, fallback/rich tree construction and direct scene paint. The old top-level render timer is not evidence about GPUI layout/prepaint/paint cost.
- Workspace topology persistence polling uses a 500 ms recovery cadence only after a change and a 2 s stable cadence; topology and mascot work publish independent cost counters for idle-CPU diagnosis.
- If target data shows >95% direct activation but CPU is still high, the next architectural step is one custom timeline `Element` and one viewport scene submission with cumulative-height seek. More cache tuning is explicitly rejected.

## Iteration 59 — compile repair and render-path audit

- Terminal palette resolution remains `Rgba`; conversion to `Hsla` occurs only at the GPUI paint-cache boundary. Opacity is always applied before that conversion.
- The timeline remains on GPUI `ListState`: its items have heterogeneous heights, so `uniform_list` is not semantically valid. A custom cumulative-height element is deferred until Instruments attributes material CPU to list layout/prepaint.
- List overdraw covers one complete 24-row output chunk on each side. This uses GPUI's documented premeasurement mechanism instead of synchronous first-entry preparation during fast scroll.
- Font variants are shaped lazily. Normal typography establishes cell geometry; bold/italic/bold-italic variants are prepared only when a visible chunk actually references them.
- Already-shaped glyphs continue through `canvas`/`Window::paint_glyph`; normal scrolling does not rebuild semantic text elements.
- Warp remains an architectural reference for visible-range seek, direct scene emission, glyph reuse and summarized heights. No Warp implementation code or AGPL source is copied.
- Increasing caches or replacing GPUI list virtualization without target profiling is rejected. The next structural step, if proven necessary, is one custom viewport element with summarized heights and a single scene submission.
