# Iteration 58 — Universal terminal scene renderer and phase telemetry

## Runtime evidence

`report57log.md` is the authoritative input. During ordinary scrolling, `terminal_chunk_source_fallbacks` and `terminal_chunk_display_fallbacks` matched almost every chunk request. The direct renderer appeared only briefly (10 prepared chunks) and then disappeared again. `PaneView::render` remained near 0.1 ms because that timer ended before GPUI layout, prepaint and paint.

## Root cause

Iteration 57 changed the intended display ownership but retained an ASCII-oriented source compiler. Wrapping, printable Unicode, cell backgrounds, inverse video and decorations still selected a GPUI tree made from one row and multiple run `Div`s. This fallback dominated the real transcript, so the optimized painter was usually absent.

## Architecture

- `TerminalSceneSource` compiles only requested viewport chunks.
- Hard wrapping, tabs, printable Unicode graphemes, backgrounds, inverse, underline and strikethrough are represented as compact cells and merged spans.
- Four fixed ASCII font variants remain pre-shaped. Printable non-ASCII graphemes use a bounded typography-scoped cache.
- Direct chunks paint visible rows straight into the current GPUI scene. No per-chunk `paint_layer` is created.
- Rich semantic output remains explicit and block-scoped for selection, search, syntax/styled mode and Command-hover.
- Unchanged workspace topology polling backs off from 500 ms to 2 s; topology and mascot wake cost is logged every ten seconds.
- Typed reject counters identify missing lines, controls, capacity and missing glyphs.

## New measurements

The pane performance sample now reports source-build, dynamic-shape, display-fallback build, rich-build and direct-paint samples with average/max durations and work counts. It also reports direct-frame ratio and typed source reject counts. These metrics separate Nexus source preparation from GPUI element construction and scene paint.

## Acceptance on target Mac

1. Ordinary history traversal must show a direct-frame ratio above 95%.
2. Source/display fallback counters must be zero or explainable by typed controls/missing glyphs.
3. Direct paint max should remain below the frame budget.
4. Compare cold and warm full-history traversals using Instruments Time Profiler and Core Animation FPS.
5. If direct activation is above 95% but CPU remains materially above Warp, the next change is a single custom timeline `Element` with one viewport scene submission and cumulative-height indexing; no additional row/chunk cache tuning.
