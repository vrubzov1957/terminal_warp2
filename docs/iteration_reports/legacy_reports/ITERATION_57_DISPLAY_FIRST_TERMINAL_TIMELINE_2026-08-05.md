# Iteration 57 — Display-first terminal timeline

## Inputs and roles

- Iteration 56 candidate: primary Nexus repository state.
- `report56log.md`: authoritative target-Mac runtime/build evidence.
- Supplied full Warp source: architecture reference only; it is not merged or redistributed.
- GPUI source/documentation: framework contract for custom elements, canvas painting, clipping and paint layers.

## Confirmed root cause

Iteration 56's intended direct renderer was not merely inefficient; it was not selected. Every sampled interval reports zero prepared terminal chunks, zero direct rows, zero direct layers and zero paint-cache occupancy, while fallback counters increase by hundreds. At the same time, Nexus reports only about 0.1 ms in `PaneView::render` and about 0.002 ms in model synchronization.

This proves the visible CPU cost occurs after the measured model/view methods, in the high-level element/layout/text/paint work caused by rich fallback. Grouping 24 lines into one list item reduced list-index overhead but made each rich fallback subtree larger.

The previous work failed because it optimized caches and shaping while leaving semantic output as the owner of ordinary display frames.

## Architectural step

Iteration 57 separates display from semantics:

```text
normal scroll
  → Direct terminal-cell scene
  → Visual-only styled fallback for unsupported cells

explicit interaction with one block
  → Rich semantic output tree
```

Search, selection, syntax mode and explicit styled-output mode still request rich output. Holding Command while hovering temporarily requests rich output for only the hovered block so URLs/paths can be identified and activated.

## Changes

### Display-first dependency gate

Plain output is no longer rejected because a block is small enough for semantic enrichment or because a run carries hyperlink metadata. Those are interaction concerns, not visual complexity.

### Viewport-lazy source preparation

ASCII paint sources are no longer compiled while synchronizing all retained blocks. They are constructed only after GPUI asks for a visible/materialized output chunk. The source and paint caches share the existing bounded 256-item resident window.

### Three presentation modes

- `Direct`: compact cells, fixed glyph arrays and one clipped canvas/layer.
- `DisplayFallback`: ANSI visual elements without URL/path/IP/syntax/selection segmentation.
- `Rich`: the existing semantic renderer, activated only by explicit dependencies.

### Cached paint colors

The direct painter no longer allocates and resolves a color vector every frame. Resolved colors are retained in `TerminalAsciiPaintChunk` and accessed by compact index.

### Warning cleanup

The unused `TimelineOutputMerge::old_len` and `new_len` fields reported in iteration 56 are removed. Local variables required by merge calculations remain.

## Warp comparison

Warp's terminal path uses a custom list element, cumulative block heights, viewport-only block iteration, per-block visible-row clipping, direct scene cell rendering, merged background runs and glyph caching independent of row lifetime.

Nexus does not copy Warp code or duplicate GPUI's variable-height list index. It adopts the same separation of concerns:

- GPUI list owns heterogeneous block/chunk height virtualization;
- the normal output surface owns visual cell painting;
- semantic interaction is an opt-in dependency;
- source/paint data is prepared only for the viewport;
- glyph identity survives viewport eviction.

## Target-Mac verification

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

Use a fresh process and the same approximately 1,749-line, 153x37 fixture. Record 30 seconds idle, the first full upward traversal, two warm traversals and the same foreground-program scenario used against Warp.

Expected normal-scroll telemetry:

- `terminal_chunk_preparations > 0` on first exposure;
- `terminal_chunk_direct_frames > 0`;
- `terminal_chunk_layers > 0`;
- `terminal_chunk_interaction_fallbacks = 0` without selection/search/Command hover;
- `terminal_chunk_cache_hits` dominate after the first exposure;
- source/display fallbacks identify only unsupported Unicode/decorated chunks;
- source and paint cache occupancy never exceeds 256 items.

Use Instruments:

```bash
xcrun xctrace record --template 'Time Profiler' --launch -- ./target/release/nexus-terminal
```

Inspect GPUI layout, text shaping, element construction, canvas paint and Metal submission. A release candidate is accepted only if cold scrolling is close to warm scrolling, frame pacing has no recurring >33 ms stalls, CPU drops materially from the iteration-56 80% plateau and selection/search/targets/Unicode/TUI compatibility remain correct.
