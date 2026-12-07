# Iteration 56 — Warp-referenced chunk terminal renderer

## Inputs and role

- `nexus-terminal-iteration-55-result.zip`: primary Nexus repository state.
- `report55err.md`: target-Mac compiler diagnostics; authoritative for the six iteration-55 build failures.
- `warp_v1_big.zip`: architecture reference only. It is not merged into Nexus and no Warp code is redistributed.

## Confirmed compiler root cause

Iteration 55 partially renamed two typography fields in opposite directions. The model synchronization path expected `TimelineVirtualModel::typography_signature`; the struct still declared `glyph_typography_signature`. The glyph atlas expected `TimelineVirtualRenderState::glyph_typography_signature`; the render-state struct still declared `typography_signature`. The six diagnostics are all consequences of that single inconsistent ownership change.

Iteration 56 establishes the following invariant:

- `TimelineVirtualModel::typography_signature` covers layout-affecting font family, font size, line height and wrap columns.
- `TimelineVirtualRenderState::glyph_typography_signature` covers glyph-atlas identity: font family and font size.

The validator searches both struct bodies and all construction/use sites, so another split rename fails dependency-free validation.

## Warp architecture audit

The supplied full source was inspected, especially:

- `app/src/terminal/block_list_element.rs`;
- `app/src/terminal/block_list_viewport.rs`;
- `app/src/terminal/model/blocks.rs`;
- `app/src/terminal/blockgrid_renderer.rs`;
- `app/src/terminal/grid_renderer.rs`;
- `app/src/terminal/grid_renderer/cell_glyph_cache.rs`.

Warp's performance does not come from a larger row cache. Its terminal list is a custom viewport element backed by cumulative-height data. It seeks directly to the first visible block, clips each block grid to visible rows, and writes cells into a scene with glyph/background batching. Glyph identity is cached independently from viewport rows. These are architecture patterns, not copied implementation.

GPUI already owns the equivalent variable-height list index in Nexus. Iteration 56 therefore changes the missing level: one logical output row is no longer one GPUI item/layer.

## Implementation

### 24-line virtual chunks

`TimelineVirtualBlock` exposes chunk count/ranges. `TimelineVirtualItem::BlockOutputChunk` maps a fixed range without cloning text. Header/footer navigation and splice invalidation are chunk-aware. For a 1,749-line block, output items drop from 1,749 to about 73.

### Flat paint batch

Ordinary printable-ASCII rows in a chunk are scanned once into one contiguous paint buffer and rendered by one canvas/layer. The hot path no longer allocates a `Div`, listener set, canvas and layer for every line.

### Direct glyph tables

The atlas has exactly four font variants and each variant has a fixed 128-entry glyph array. Cell paint uses integer indexing instead of a hash lookup. Expensive shaping remains bounded to at most four calls per font family/size.

### Compact cells and color table

A cell record is constrained by test to at most eight bytes. It stores only direct indices. Foreground/faint tokens are deduplicated per chunk and resolved to current theme colors when the element is rendered. This reduces retained memory/cache bandwidth and fixes the stale-theme risk of caching resolved `Hsla` per cell.

### Correctness-first fallback

Fast eligibility is evaluated before consulting the chunk cache. Selection, search, syntax mode, output-target hover or other semantic state therefore cannot accidentally reuse an old plain chunk. Unsupported content remains on the existing rich renderer.

### Telemetry

Performance samples now include:

- `terminal_chunk_cache_items`;
- `terminal_chunk_cache_hits`;
- `terminal_chunk_cache_misses`;
- `terminal_chunk_fallbacks`;
- `terminal_chunk_layers`;
- `terminal_chunk_preparations`;
- `terminal_chunk_rows`;
- existing glyph shape/cache and output-only snapshot counters.

## Target-Mac verification

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

Use a fresh process and the same font/window/approximately 153x37 geometry. Create at least 1,749 ordinary ANSI lines, record idle for 30 seconds, perform the first full upward traversal and two warm traversals, then run the same foreground program used for Warp comparison.

Expected log signature:

- `virtual_items` approximately chunked rather than line-count-sized;
- first unchanged typography: `glyph_variant_shape_samples <= 4`;
- later intervals: `glyph_variant_shape_samples=0`;
- warm traversal: high chunk-cache hit ratio;
- `terminal_chunk_layers` close to materialized/visible chunk count, not line count;
- fallback counter low for the plain fixture;
- output-only snapshots dominate semantic refreshes during sustained output.

Capture cold traversal with:

```bash
xcrun xctrace record --template 'Time Profiler' --launch -- ./target/release/nexus-terminal
```

The candidate must not be promoted solely because it compiles. Compare cold/warm scroll CPU, frame hitches, idle CPU, running-program CPU and compatibility for selection/search/links/Unicode/wrapping, `vim`, `less`, `htop`, inline passthrough and alternate screen.
