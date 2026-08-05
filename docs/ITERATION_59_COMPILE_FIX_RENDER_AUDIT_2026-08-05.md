# Iteration 59 — compile repair and render-path audit

## Input and scope

Primary source: iteration-58 full repository candidate. Compiler evidence: `report58comp.md`. Architecture references: GPUI 0.2.2 public documentation, Zed's published GPUI renderer notes, and the supplied full Warp source tree. Warp code is not copied.

## Compiler root cause

Both reported `E0308` errors came from one inconsistent type boundary:

- `Palette::terminal_foreground`, `Palette::background`, `domain_color`, and `rgba_opacity_local` use `gpui::Rgba`;
- `Window::paint_glyph` consumes `Hsla`;
- iteration 58 declared the shared resolver as returning `Hsla`, then passed that result back to an RGBA opacity helper.

Iteration 59 makes the ownership explicit: token resolution and opacity remain RGBA, while foreground/background paint tables convert once to HSLA. This is a source correction for the two reported diagnostics; only a native `cargo check` can reveal diagnostics that were previously hidden behind them.

## Stack audit

### GPUI list choice

The timeline contains headers, output chunks, footers, separators and special rows with different heights. GPUI documents `uniform_list` for uniform-height collections only. `ListState` is retained because it supports variable-height items and has a documented `overdraw` parameter that measures extra items outside the visible area.

Output is chunked by 24 terminal rows. The previous two-row overdraw let a fast trackpad gesture reach the next chunk before its source/glyph preparation started. Overdraw now covers one whole chunk on each side, clamped to 192–640 px. Canvas clipping still limits glyph paint to rows intersecting the content mask.

### Shaping and paint

GPUI's renderer is designed around cached shaping/rasterized glyph reuse. Nexus continues to shape stable font/glyph identities and paint cached glyph IDs directly through `canvas`/`Window::paint_glyph`.

Iteration 58 prepared all four font variants when the first chunk appeared. Iteration 59 shapes normal first to establish fixed-cell geometry, then shapes bold, italic or bold-italic only if the visible chunk references that variant. The typography-scoped caches remain shared across viewport chunks.

### Warp comparison

The supplied Warp source confirms these transferable principles:

- seek only visible content from summarized heights;
- clip grid rows to the viewport;
- emit cells/background runs directly into a scene;
- reuse glyph identities rather than rebuilding semantic elements;
- separate rich/interactive content from the normal terminal grid.

Nexus already applies direct scene painting, visible-row clipping, chunked output and typography-scoped glyph reuse. Warp's custom `BlockListElement` and summarized-height viewport are not copied or immediately reimplemented. The target log currently has roughly 132 virtual items for 1,749 output lines and sub-millisecond model synchronization; replacing GPUI `ListState` without an Instruments attribution would add a second height/index system without evidence that it is the dominant cost.

## Files and invariants audited

- `crates/nexus-ui/src/pane.rs`
  - RGBA token resolution and single HSLA paint conversion;
  - chunk-sized list overdraw;
  - viewport-only source/paint caches;
  - lazy font variants;
  - direct `canvas` paint with content-mask row clipping;
  - no per-chunk `paint_layer`;
  - semantic fallback limited to explicit interactions.
- `crates/nexus-ui/src/workspace.rs`
  - stable topology polling remains backed off;
  - topology and mascot wakeups remain separately measurable.
- `scripts/check.sh`
  - current source contracts precede native Rust gates.

## Reference material

- GPUI 0.2.2 `ListState`: `https://docs.rs/gpui/0.2.2/gpui/struct.ListState.html`
- GPUI 0.2.2 `uniform_list`: `https://docs.rs/gpui/0.2.2/gpui/fn.uniform_list.html`
- GPUI rendering architecture: `https://zed.dev/blog/videogame`
- GPUI/Metal frame delivery: `https://zed.dev/blog/120fps`
- Local Warp references:
  - `app/src/terminal/block_list_element.rs`
  - `app/src/terminal/grid_renderer.rs`
  - `app/src/terminal/blockgrid_renderer.rs`
  - `app/src/terminal/model/blocks.rs`
  - `crates/warpui_core/src/elements/gui/viewported_list.rs`

## Target-Mac acceptance

Run the full native gates, then profile first and warm full-history scrolls. Record:

- direct-frame ratio and typed source rejects;
- direct canvas paint average/max;
- fallback/rich tree build counts and duration;
- GPUI layout/prepaint/paint stacks in Instruments;
- Metal HUD frame pacing;
- CPU during idle and continuous fast scrolling.

Only if direct activation remains high, fallback is near zero, and list layout/prepaint is a dominant stack should the next iteration replace the GPUI list with one custom cumulative-height viewport element.
