# Iteration 55 Terminal Glyph Atlas Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remove scrollback-length-dependent text shaping and keep unrelated semantic services off the running-output snapshot path without reducing terminal update cadence.

**Architecture:** Replace viewport-scoped complete-row `ShapedLine` values with a typography-scoped four-variant printable-ASCII glyph atlas and bounded per-row paint plans. Paint eligible rows through one GPUI canvas layer and gate history/workspace/catalog/Git/clipboard work by explicit snapshot semantic transitions. Retain the rich renderer for contextual or decorated rows.

**Tech Stack:** Rust 2024 workspace, GPUI 0.2.2, gpui-component 0.5.1, Tokio/bounded channels, alacritty terminal projection, Python dependency-free validation.

## Global Constraints

- Keep one authoritative terminal projection; do not duplicate scrollback.
- Do not add dependencies or copy Warp AGPL application code.
- Preserve normal snapshot publication at 32 ms and medium publication at 64 ms.
- Keep viewport row caches bounded to 256 items.
- Preserve rich rendering for Unicode, wrap, selection, search, links and decorations.
- Do not update `/workspace/projects/nexus-terminal/current/` until native Rust gates pass.

---

### Task 1: Capture the failed iteration-54 hypothesis

**Files:**
- Create: `docs/superpowers/specs/2026-08-05-terminal-glyph-atlas-design.md`
- Create: `docs/ITERATION_55_TERMINAL_GLYPH_ATLAS_2026-08-05.md`

**Interfaces:**
- Consumes: `report54log.md` shape/cache counters and iteration-54 source.
- Produces: explicit root cause, architecture and target-Mac acceptance metrics.

- [x] Record the measured 299 shape misses, ~1.32 ms average and 204 evictions.
- [x] Explain why a 256-row complete-line cache cannot remove first traversal work.
- [x] Document Warp/GPUI architectural references and license boundary.
- [x] Define measurable first-scroll, CPU, latency and telemetry gates.

### Task 2: Add fixed-cell row extraction tests

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

**Interfaces:**
- Produces: `terminal_ascii_row_source(&StyledLine) -> Option<Arc<TerminalAsciiRow>>` and `terminal_ascii_repertoire()`.

- [x] Add a test proving ordinary ANSI runs preserve byte, column and style.
- [x] Add a test proving the repertoire contains `!` through `~` separated by spaces.
- [x] Add rejection tests for Unicode, hyperlinks, background, inverse, underline and strike.
- [x] Keep the prior rich path authoritative for rejected rows.

### Task 3: Replace complete-row shaping with a typography atlas

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

**Interfaces:**
- Produces: `TerminalGlyphAtlas::shape_variant`, `warm_variants`, `prepare_row`.
- Consumes: GPUI `FontId`, `GlyphId`, `ShapedLine` public run/glyph geometry and `WindowTextSystem::shape_line`.

- [x] Add a four-value `TerminalFontVariant` key.
- [x] Shape the complete printable repertoire once per variant and typography signature.
- [x] Extract glyph IDs/positions into immutable templates.
- [x] Keep atlas lifetime independent of resident viewport/model clearing.
- [x] Add tests that variant shaping is bounded and survives viewport eviction.

### Task 4: Paint eligible rows directly

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

**Interfaces:**
- Consumes: `Arc<TerminalAsciiPaintRow>` from the viewport pipeline.
- Produces: `render_timeline_virtual_fast_ascii_row` using GPUI `paint_layer`, `paint_glyph`, and `paint_emoji`.

- [x] Store only column/color/glyph-template in bounded row plans.
- [x] Paint all cells inside one GPUI layer per row.
- [x] Allocate text and compute grapheme wrapping only in the rich fallback.
- [x] Remove the iteration-54 full-line shaped cache and telemetry names.

### Task 5: Gate semantic services on snapshot transitions

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Modify: `crates/nexus-session/src/session.rs`

**Interfaces:**
- Produces: `snapshot_semantic_refreshes(...) -> SnapshotSemanticRefresh`.
- Preserves: 32 ms normal and 64 ms medium snapshot intervals.

- [x] Add a failing/pure logic test for output-only snapshots.
- [x] Gate clipboard/history/workspace/catalog/Git work by relevant metadata/lifecycle changes.
- [x] Keep every ordered output snapshot merged into the virtual model.
- [x] Restore the original interactive snapshot cadence rather than using a 20 Hz throttle.
- [x] Add semantic-refresh versus output-only telemetry.

### Task 6: Remove warning and add architecture validation

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Create: `scripts/validate-iteration-55.py`
- Modify: `CHANGELOG.md`
- Modify: `BUILD_AND_VALIDATION_NOTE.md`

**Interfaces:**
- Produces: dependency-free source contracts for the iteration.

- [x] Remove unused `terminal_text_fits_row`.
- [x] Validate atlas markers, absence of complete-line scroll shaping, fallback rules and telemetry.
- [x] Validate semantic gating and unchanged 32/64 ms publication cadence.
- [x] Add iteration documentation entries.

### Task 7: Native verification and target profiling

**Files:**
- Update after results: `.llm/reports/nexus-terminal-iteration-55-report.md`

**Interfaces:**
- Consumes: complete candidate repository on the target Mac.
- Produces: compile/test evidence and cold/warm CPU/latency measurements.

- [ ] Run `cargo fmt --all -- --check`.
- [ ] Run `cargo check --workspace --all-targets --all-features`.
- [ ] Run `cargo clippy --workspace --all-targets --all-features -- -D warnings`.
- [ ] Run `cargo test --workspace --all-features`.
- [ ] Profile the exact cold-scroll and running-program fixtures with Instruments.
- [ ] Confirm first-interval variant shapes are <=4 and later intervals are 0.
- [ ] Promote to `current/` only after all native gates and compatibility checks pass.
