# Iteration 53 — direct viewport rows and canvas paint

Date: 2026-08-05

## Scope and performance evidence

This iteration starts from the complete iteration-52 repository and uses `report52log.md` as the performance source. The supplied trace contains 25 pane samples over transcripts of 1,693–1,741 virtual items. During fast scroll intervals GPUI materializes only 21–29 rows, confirming that list virtualization itself is active. The expensive cold behavior is the additional Nexus preparation cache: representative five-second samples perform 1,172 preparations/1,173 evictions, 2,025/1,949, 2,355/2,356 and 2,692/2,755, with 13–30 whole-cache maintenance passes. When the same rows are revisited, preparations and evictions fall to zero and scrolling becomes smooth. This matches the reported first-pass viscosity exactly.

The pane's measured Rust render callback averages only about 0.04–0.06 ms in those intervals, so the remaining CPU is primarily after the callback: text shaping, element layout and paint at display cadence. Iteration 53 therefore removes both sources rather than reducing frame rate.

## Warp architecture reference and adaptation

Warp's open implementation centralizes scroll position and seeks directly into a cumulative block-height tree at the current scroll offset. Its viewport iterator stops at the viewport bottom plus an explicit overhang and caches only the current visible items. Terminal output is painted by a custom imperative element rather than represented as a persistent prepared-row cache or a large hierarchy of per-style layout children.

Nexus cannot copy that AGPL implementation and uses GPUI rather than WarpUI. The adapted design keeps GPUI `ListState` as the cumulative height/index and viewport owner, removes Nexus's redundant second row cache, and uses GPUI's documented `canvas`, `WindowTextSystem::shape_line` and `ShapedLine::paint` APIs for the ordinary terminal-row paint path.

References consulted:

- Warp `block_list_viewport.rs`: https://github.com/warpdotdev/warp/blob/master/app/src/terminal/block_list_viewport.rs
- Warp `block_list_element.rs`: https://github.com/warpdotdev/warp/blob/master/app/src/terminal/block_list_element.rs
- GPUI `canvas`: https://docs.rs/gpui/0.2.2/gpui/fn.canvas.html
- GPUI `ShapedLine`: https://docs.rs/gpui/0.2.2/gpui/struct.ShapedLine.html

## Range-only viewport pipeline

`TimelineViewportPipeline` now records only the range GPUI requested in the current frame, the last materialized/visible ranges and a direct lookup counter. Each list callback performs one block-index lookup in `TimelineVirtualModel` and returns immediately. There is no `HashMap`, resident window, guard-band recentering, retention scan, cache preparation or cache eviction.

This deliberately makes the first and later visits equivalent. GPUI remains responsible for deciding which variable-height rows exist; Nexus no longer attempts to cache GPUI's virtual items a second time.

## Stable line references and immutable metadata

The former cache miss cloned a complete `StyledLine`, concatenated every ANSI run into a new string, segmented it into graphemes and built all hard-wrap ranges before it knew whether the rich path was needed. Ordinary one-row log lines then discarded most of that work.

Shared and live output storage now keeps compact `TimelineLineMetadata` beside each line. The metadata records terminal columns once, directly from run text, with grapheme-aware emoji width and tab stops. Newline-bearing rows use `None` and remain on the rich wrapping path. Live merge operations update line and metadata deques together for rewrites, appends, truncation and head eviction.

A virtual output item owns only an `Arc`-backed `TimelineStyledLineRef`, line indices and the copyable metadata. It does not clone line contents and does not allocate plain text or wrap ranges. Plain text and wrap ranges are produced lazily only when selection, search, semantic output, syntax mode, wrapping or other rich behavior requires them. Mouse hit testing computes ranges only for the clicked row.

## Direct canvas paint

Ordinary rows containing only foreground, bold and faint ANSI attributes now contribute one GPUI canvas node. During prepaint, each existing ANSI run is shaped with the configured terminal font through the window text system. During paint, the resulting shaped runs are placed consecutively on the same baseline. This preserves GPUI's glyph/text caches while avoiding one flex/layout child per ANSI run.

Rows with backgrounds, inverse video, italic, underline or strikethrough retain the established `StyledText` renderer. Selection/search/semantic/syntax output also stays on the rich transcript renderer. The optimization therefore does not change functionality outside the common large-log path.

## Telemetry

The obsolete cache counters are removed. Pane samples now report:

- `virtual_items`;
- `materialized_items` and `visible_items`;
- `viewport_overdraw_px`;
- `viewport_direct_item_lookups`;
- render/model/snapshot timing and PTY geometry.

On a target run, `viewport_direct_item_lookups` should track GPUI materialization calls. There must be no preparation/eviction sawtooth and no warm-versus-cold scroll distinction.

## Tests and contracts

Rust tests cover terminal-column metadata across ANSI-run boundaries, tabs, ZWJ emoji and newlines; stable shared line references; direct complete-model lookup without row retention; range invalidation; and existing live merge behavior.

`scripts/validate-iteration-53.py` enforces the cache-free pipeline, stable references, lazy rich preparation, canvas paint path, new telemetry and documentation. Historical iteration 48–52 validators accept the new architecture as a stricter successor to their former render/cache requirements.

## Target macOS verification

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Manual acceptance:

1. Relaunch the same 1,700+ row session and immediately scroll from the bottom to the top. The first pass must not feel slower than a repeated pass.
2. Confirm pane logs no longer contain `viewport_cache_preparations`, `viewport_cache_evictions` or maintenance passes. `viewport_direct_item_lookups` should scale with materialized rows and frames.
3. Repeat fast trackpad scrolling and compare Activity Monitor/Instruments CPU against iteration 52 and Warp on the same display refresh rate and window geometry.
4. Run the quiet server workload for at least 60 seconds. Confirm no projection snapshots or pane repaints are emitted without PTY/lifecycle changes and record process CPU plus wakeups.
5. Verify selection, search, semantic links, syntax modes, ANSI backgrounds/inverse/underline, emoji and wrapped lines visually.

## Known limitations

The packaging environment does not contain Cargo, rustc, rustfmt or the macOS GPUI/AppKit/Metal runtime. Dependency-free contracts and archive integrity can be executed here; native compilation, Clippy, tests and measured CPU/input-latency changes remain mandatory release gates on the target Mac. The canvas path uses only documented GPUI 0.2.2 APIs, but baseline/font fidelity must still be checked in the real renderer.
