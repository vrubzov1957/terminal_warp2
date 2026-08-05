# Display-First Terminal Timeline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make ordinary terminal-history scrolling use a flat visual scene by default and materialize rich semantic output only for explicit interaction.

**Architecture:** Retain GPUI `ListState` for heterogeneous variable-height block virtualization, but move output chunks onto a three-mode display pipeline: direct cells, visual-only fallback, or interaction-scoped rich elements. Prepare chunk sources lazily for requested viewport items and keep source/paint caches in one bounded resident window.

**Tech Stack:** Rust, GPUI 0.2.2, gpui-component 0.5.1, `StyledLine` terminal projection, dependency-free Python contract validation.

## Global Constraints

- Do not copy Warp AGPL implementation code; use supplied source only as an architectural reference.
- Do not replace GPUI's existing variable-height list with a second height index.
- Do not reduce the 32/64 ms terminal publication cadence to hide CPU use.
- Preserve selection, search, syntax, target activation, Unicode/decorated output, passthrough and alternate-screen behavior.
- Keep source and paint caches bounded to 256 virtual items.
- Do not add dependencies.

---

### Task 1: Prove the iteration-56 path was dead

**Files:**
- Read: `report56log.md`
- Modify: `docs/ITERATION_57_DISPLAY_FIRST_TERMINAL_TIMELINE_2026-08-05.md`

**Interfaces:**
- Consumes: iteration-56 telemetry.
- Produces: root-cause statement and target log signature.

- [x] Record that preparations, rows, layers and paint-cache occupancy are all zero.
- [x] Record that fallback counts rise by hundreds while render/model timers stay sub-millisecond.
- [x] State the falsified hypothesis: chunking alone does not help while rich output owns the frame.

### Task 2: Make direct display the default dependency state

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Test: `scripts/validate-iteration-57.py`

**Interfaces:**
- Consumes: `TimelineVirtualBlock`, `TimelineVirtualRenderState`.
- Produces: `timeline_direct_output_chunk_allowed` and `PaneView::rich_output_block`.

- [x] Add a failing source contract requiring a direct default and explicit rich dependencies.
- [x] Remove semantic-enrichment and hyperlink metadata from direct eligibility.
- [x] Add one-block platform-modifier hover state.
- [x] Clear rich/target state when the modifier or timeline hover ends.
- [x] Preserve search, selection, syntax and explicit styled-output gates.

### Task 3: Remove eager whole-history chunk compilation

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Test: `scripts/validate-iteration-57.py`

**Interfaces:**
- Consumes: `TimelineOutputStorage`, `TimelineViewportPipeline::item`.
- Produces: `source_chunk_cache: HashMap<usize, Option<Arc<TerminalAsciiChunkSource>>>`.

- [x] Add a failing contract forbidding model-owned `ascii_chunks`.
- [x] Remove source building from block construction and model synchronization.
- [x] Build sources only from `terminal_output_chunk_presentation` after GPUI requests an item.
- [x] Prune/invalidate/clear source and paint caches together.
- [x] Extend cache-bound regression tests for source and paint caches.

### Task 4: Separate direct, display-only and rich presentation

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

**Interfaces:**
- Produces: `TimelineOutputChunkPresentation::{Direct, DisplayFallback, Rich}`.
- Consumes: direct eligibility and lazy source cache from Tasks 2–3.

- [x] Return `Rich` only for explicit interaction dependencies.
- [x] Return `Direct` for supported compact terminal cells.
- [x] Return `DisplayFallback` for unsupported direct content.
- [x] Add a visual-only styled renderer that omits target/IP/syntax/selection segmentation.
- [x] Keep the existing rich renderer unchanged for interaction correctness.

### Task 5: Remove residual per-frame direct-path allocation

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

**Interfaces:**
- Consumes: `TerminalAsciiChunkSource::colors`.
- Produces: `TerminalAsciiPaintChunk::colors: Arc<[Hsla]>`.

- [x] Resolve deduplicated color tokens during paint-chunk preparation.
- [x] Retain the resolved color array with the cached paint chunk.
- [x] Make canvas paint use direct color indexing without constructing a new vector per frame.

### Task 6: Add path-specific telemetry and warning cleanup

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Modify: `scripts/validate-iteration-57.py`

**Interfaces:**
- Produces: direct, interaction, source and visual-fallback counters.

- [x] Add `terminal_source_cache_items`.
- [x] Add `terminal_chunk_interaction_fallbacks`.
- [x] Add `terminal_chunk_source_fallbacks`.
- [x] Add `terminal_chunk_display_fallbacks`.
- [x] Add `terminal_chunk_direct_frames`.
- [x] Remove unused `TimelineOutputMerge::old_len/new_len` fields reported by iteration 56.

### Task 7: Validate and package

**Files:**
- Create: `docs/superpowers/specs/2026-08-05-display-first-terminal-timeline-design.md`
- Create: `docs/ITERATION_57_DISPLAY_FIRST_TERMINAL_TIMELINE_2026-08-05.md`
- Create: `.llm/reports/nexus-terminal-iteration-57-report.md`
- Modify: `CHANGELOG.md`
- Modify: `BUILD_AND_VALIDATION_NOTE.md`
- Modify: `.llm/project.json`
- Modify: `.llm/decisions.md`
- Modify: `MANIFEST.sha256`

**Interfaces:**
- Produces: iteration-57 full repository ZIP and report.

- [x] Run dependency-free source and architecture validators.
- [x] Run delimiter/TOML/plist/local-dependency/package sanity validation.
- [ ] Run Rust format/check/Clippy/tests on the target Mac.
- [ ] Capture Time Profiler and frame pacing on the target Mac.
- [ ] Promote to `current/` only after native and performance gates pass.
