# Iteration 53 Direct Viewport Rows Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Eliminate cold-scroll preparation thrash and reduce per-frame layout work so a large transcript responds immediately on its first upward pass.

**Architecture:** Keep GPUI `ListState` as the sole viewport/height virtualization owner. Replace the second prepared-row cache with direct O(log blocks) model lookup backed by stable `Arc` line references and immutable terminal-width metadata. Render ordinary one-row ANSI output through a single GPUI canvas node and the window text system; build plain text and wrap ranges only on the feature-rich path.

**Tech Stack:** Rust 2024, GPUI 0.2.2, gpui-component 0.5.1, Unicode segmentation/width.

## Global Constraints

- Do not lower interactive scroll FPS.
- Do not copy AGPL Warp implementation code.
- Do not add dependencies.
- Preserve selection, search, syntax modes, semantic output, ANSI decorations and live-output merge semantics.
- Keep transcript memory bounded by the existing configured retention limits.

---

### Task 1: Prove and remove row-cache thrash

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Test: `crates/nexus-ui/src/pane.rs`

- [x] Add a failing dependency-free contract requiring a range-only viewport pipeline and no resident row cache.
- [x] Replace `HashMap<usize, Arc<TimelineVirtualItem>>`, resident windows and retain passes with direct model item lookup plus requested/materialized/visible range telemetry.
- [x] Add regression tests that walk the complete model twice without retaining rows or performing cache maintenance.
- [ ] Run `cargo test -p nexus-ui viewport_pipeline` on the target Rust toolchain.

### Task 2: Stable line references and one-time width metadata

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Test: `crates/nexus-ui/src/pane.rs`

- [x] Store terminal-column metadata beside shared/live output when lines enter the virtual model.
- [x] Keep metadata synchronized across rewrite, append, truncate and head-retention operations.
- [x] Return an `Arc`-backed line reference instead of cloning the full `StyledLine` in every list callback.
- [x] Add grapheme/tab/newline and stable-reference tests.
- [ ] Run live-output merge and Unicode tests on the target Rust toolchain.

### Task 3: Direct GPUI canvas paint for ordinary rows

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

- [x] Keep rich ANSI rows on the existing `StyledText` path.
- [x] Shape ordinary foreground/bold/faint runs with `WindowTextSystem::shape_line` during canvas prepaint.
- [x] Paint all runs through one canvas element, removing per-run flex layout nodes.
- [x] Preserve GPUI text-system caching and terminal font/style mapping.
- [ ] Verify baseline, emoji width and color fidelity on macOS.

### Task 4: Telemetry, compatibility and packaging

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Modify: `scripts/validate-iteration-49.py`
- Modify: `scripts/validate-iteration-50.py`
- Modify: `scripts/validate-iteration-51.py`
- Modify: `scripts/validate-iteration-52.py`
- Create: `scripts/validate-iteration-53.py`
- Create: `docs/ITERATION_53_DIRECT_VIEWPORT_ROWS_AND_CANVAS_PAINT_2026-08-05.md`
- Modify: `CHANGELOG.md`
- Modify: `BUILD_AND_VALIDATION_NOTE.md`

- [x] Replace cache hit/miss/eviction counters with direct-item-lookup telemetry.
- [x] Update historical contracts to accept the superseding cache-free architecture.
- [x] Add iteration documentation and target-Mac acceptance steps.
- [ ] Run full Rust quality gates on the target toolchain.
- [x] Package and verify the complete repository archive.
