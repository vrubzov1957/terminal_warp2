# Terminal Glyph Atlas and Semantic Snapshot Gating Design

Date: 2026-08-05
Status: implemented candidate; native Rust and target-macOS verification pending

## Problem statement

Iteration 54 cached complete GPUI `ShapedLine` values in the same 256-item resident window as the virtual timeline. The target-Mac trace proves that this did not address the cold-scroll symptom:

- 299 full-row shape misses in one five-second scroll interval;
- average shape duration approximately 1.32 ms;
- 204 shaped rows evicted in the same interval;
- top-level Rust render/model timings remained approximately 0.10 ms and 0.001 ms.

The cache therefore retained the wrong unit for the wrong lifetime. A row was shaped synchronously when first materialized, then usually discarded before it could provide a useful hit. The fact that a complete first traversal made later traversal smooth is consistent with GPUI's lower-level glyph sprite atlas warming up, not with the bounded Nexus row cache.

A separate source trace found that every running-output snapshot also invoked shell-history reconciliation, workspace-startup reconciliation, shell-catalog refresh and Git refresh, even when only output bytes changed. `reconcile_history` scans every block, making a pure output update progressively more expensive as the session grows.

## Goals

1. Make the amount of text shaping independent of scrollback length for ordinary terminal rows.
2. Preserve the existing 32 ms normal snapshot publication budget; CPU reduction must not come from lowering terminal update cadence.
3. Keep rich Unicode, selection, search, hyperlink, decoration and wrapped-row behavior on the proven renderer.
4. Keep caches bounded and invalidate them by their real dependency: typography for glyph identities, transcript structure for row paint plans.
5. Add telemetry that distinguishes one-time glyph preparation from per-row materialization and pure-output snapshots from semantic transitions.

## Non-goals

- Replacing `alacritty_terminal` or the authoritative projection model.
- Copying Warp application code. Warp's repository is AGPL-3.0; this design independently applies public architectural patterns.
- Adding unbounded background prefetch or another scrollback-sized cache.
- Reducing publication FPS to hide UI work.
- Moving contextual Unicode shaping to an incorrect one-byte renderer.

## Reference architecture

Warp documents a custom WarpUI scene renderer in which view descriptions are ephemeral, unchanged elements can be recycled and custom elements paint imperatively into a hardware-accelerated scene. GPUI likewise documents low-level elements/canvas as the efficient path for large custom surfaces. GPUI 0.2.2 exposes `FontId`, `GlyphId`, `Window::paint_layer`, `Window::paint_glyph` and `Window::paint_emoji`; `paint_layer` batches non-overlapping geometry with a common draw order.

References:

- <https://github.com/warpdotdev/Warp>
- <https://github.com/warpdotdev/Warp/blob/main/WARP.md>
- <https://github.com/warpdotdev/Warp/tree/main/crates/warp-ui>
- <https://docs.rs/gpui/0.2.2/gpui/struct.FontId.html>
- <https://docs.rs/gpui/0.2.2/gpui/struct.GlyphId.html>
- <https://docs.rs/gpui/0.2.2/src/gpui/window.rs.html>
- <https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md>

## Design

### Typography-scoped fixed-cell glyph atlas

Ordinary terminal output is a fixed-cell surface. For printable ASCII rows without contextual decorations, Nexus shapes a separator-delimited repertoire (`!` through `~`) once for each supported font variant:

1. normal;
2. bold;
3. italic;
4. bold italic.

From those four shaped lines Nexus extracts GPUI `FontId`, `GlyphId`, glyph-relative positions and metrics for every printable byte. The atlas key is the existing typography signature, not a timeline index. It survives viewport recentering and transcript/model rebuilds and is reset only when font family, font size or other typography inputs change.

This bounds whole-line shaping to at most four calls per typography signature. A 1,749-line or 100,000-line transcript has the same preparation budget.

### Cheap row paint plans

A materialized eligible row is converted to a bounded paint plan:

```text
terminal column + color + Arc<glyph template>
```

The row plan remains inside the existing 256-index resident window. Evicting it is cheap because rebuilding it performs byte/style mapping only; it does not invoke the text shaper. The typography atlas remains warm.

The canvas paints the row in one GPUI paint layer. Every non-space cell resolves to the cached glyph identity and is positioned at `column * cell_width`. This intentionally follows terminal fixed-cell semantics rather than contextual proportional shaping.

### Eligibility and correctness fallback

The glyph path accepts only rows that are:

- not soft-wrapped;
- printable ASCII (`0x20..0x7e`);
- free of hyperlinks;
- free of background/inverse/underline/strikethrough styling;
- otherwise eligible for the existing plain-row fast path (no selection, search, syntax enrichment or hovered target).

Unicode, emoji, combining sequences, ligature-sensitive contextual text, decorated rows, search, selection, output targets and wrapped content continue through the existing rich GPUI renderer. Rich fallback computes text allocation and grapheme wrapping lazily; ordinary ASCII materialization does not allocate a `String` or perform Unicode-width traversal.

### Semantic snapshot gating

Every ordered snapshot still merges into the lossless virtual model. Only unrelated semantic services are gated.

A pure output snapshot does not invoke:

- OSC 52 handling unless the clipboard request ID changed;
- history reconciliation unless block structure or final block lifecycle changed;
- workspace bootstrap reconciliation unless session/block/mode/bootstrap lifecycle changed;
- shell catalog rebuild unless catalog generation changed;
- Git refresh unless lifecycle or CWD/remote state changed.

The normal publication cadence remains 32 ms and the medium cadence remains 64 ms. This preserves the existing PTY-to-frame latency budget while removing O(number of blocks) and service-request work from the running-output hot path.

### Telemetry

`pane performance sample` exposes:

- glyph atlas item/hit/miss/eviction counters;
- glyph variant shape sample/average/max time;
- terminal cell rows and glyphs prepared;
- snapshot semantic refreshes;
- snapshot output-only updates.

Expected behavior after the first visible eligible row:

- first interval: `glyph_variant_shape_samples <= 4`;
- later intervals at unchanged typography: `glyph_variant_shape_samples == 0`;
- scroll distance does not increase variant shape samples;
- running output primarily increments `snapshot_output_only_updates`, not `snapshot_semantic_refreshes`.

## Error handling

- If a font variant or byte cannot be resolved, the row returns `None` and uses the rich renderer.
- Atlas variant count is hard-bounded at four; unexpected variants are rejected and logged.
- Glyph paint errors are debug-logged per GPUI result without crashing the pane.
- Typography changes atomically clear all variant templates before rebuilding.
- No PTY bytes or snapshots are dropped by semantic gating.

## Test strategy

Source/unit contracts cover:

- printable ANSI extraction and fixed terminal columns;
- separator-delimited repertoire contents;
- rejection of Unicode/contextual decorations;
- at most four variant shapes per typography;
- glyph atlas survival across viewport eviction/model clear;
- resident row cache hard bounds;
- pure-output snapshots producing no semantic refresh flags;
- lifecycle/CWD/catalog/clipboard transitions selecting only relevant services;
- 32 ms/64 ms snapshot publication constants;
- removal of the unused `terminal_text_fits_row` helper.

Target-macOS verification must run Rust gates, compatibility tests and Instruments profiling. Static validation cannot establish actual frame latency or CPU reduction.

## Acceptance metrics

Using the same Mac, release profile, 153 × 37 terminal dimensions, font, 1,749-row fixture and sampling tool as `report54log.md`:

| Metric | Acceptance target |
|---|---:|
| First upward traversal | no progressive cold-scroll viscosity |
| `glyph_variant_shape_samples` | <= 4 after initial typography warm-up; 0 in later intervals |
| Full-row shape calls while scrolling | 0 on eligible ASCII rows |
| UI stall | no stall > 50 ms |
| P95 input-to-paint | <= 16.7 ms |
| P95 PTY-byte-to-frame | <= 33 ms |
| Scroll CPU | <= 35% initial gate; stretch <= 30% |
| Running non-output-heavy program | <= 8% initial gate; continue toward 1–4% |
| Idle CPU | <= 4% initial gate; continue toward <1% one core roadmap target |

## Risks and mitigations

- **Font behavior:** contextual ligatures are intentionally not used on the fixed-cell ASCII path. Rich text remains available for non-eligible rows.
- **GPUI API compatibility:** the candidate uses public GPUI 0.2.2 identifiers and paint APIs, but native compilation is still mandatory.
- **Per-glyph paint overhead:** the design removes shaping and element-tree construction but still emits one low-level glyph paint operation per visible glyph. If Time Profiler shows scene submission as the remaining dominant cost, the next step is a custom viewport element/batched terminal surface, not a larger row cache.
- **Fast-path coverage:** logs must confirm `terminal_cell_rows` grows on the user's fixture. If most rows fall back because of backgrounds/decorations, eligibility should be refined only with correctness tests.
