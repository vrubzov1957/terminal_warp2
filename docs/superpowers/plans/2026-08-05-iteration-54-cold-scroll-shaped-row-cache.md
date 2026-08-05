# Iteration 54 Cold Scroll Shaped-Row Cache Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Eliminate avoidable cold text-layout work in the virtual terminal timeline and expose the remaining shaping cost in performance telemetry.

**Architecture:** Keep GPUI variable-height list virtualization and the existing 256-item logical viewport cache. Add a co-invalidated bounded `ShapedLine` cache for ordinary single-row ANSI output, paint cached rows with a GPUI canvas, and consolidate terminal wrapping plus row-fit calculation into one grapheme pass.

**Tech Stack:** Rust 2024, GPUI 0.2.2, gpui-component 0.5.1, Unicode Segmentation, Unicode Width.

## Global Constraints

- Do not reduce interactive scroll frame rate.
- Do not copy AGPL Warp source.
- Do not add dependencies.
- Preserve one authoritative terminal state and PTY byte ordering.
- Preserve the rich rendering path for selection, search, semantic targets, syntax highlighting, wrapping, and hover interaction.
- Bound all new caches to the existing 256-item viewport resident window.

---

### Task 1: Single-pass terminal row geometry

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Test: `crates/nexus-ui/src/pane.rs`

- [x] Add tests covering exact-width, overflow, tabs, newlines, empty rows, and emoji clusters through one geometry API.
- [x] Introduce `TerminalRowGeometry` and calculate wrap ranges plus `fits_terminal_row` in one grapheme traversal.
- [x] Make viewport item preparation call the combined helper once.
- [ ] Run `cargo test -p nexus-ui terminal_row_geometry` on the target toolchain.

### Task 2: Bounded shaped-line viewport cache

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Test: `crates/nexus-ui/src/pane.rs`

- [x] Add shaped-row storage and interval activity counters to `TimelineViewportPipeline`.
- [x] Shape eligible rows once with aggregate `TextRun` data.
- [x] Prune shaped rows on recenter, shrink, invalidate-from, and clear.
- [x] Add tests proving shaped entries follow logical cache invalidation and remain bounded.
- [ ] Run `cargo test -p nexus-ui viewport_shaped` on the target toolchain.

### Task 3: Direct paint fast path and diagnostics

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Test: `crates/nexus-ui/src/pane.rs`

- [x] Replace nested fast-row text `Div` trees with one cached `ShapedLine` painted by GPUI canvas.
- [x] Retain the existing rich transcript path for interactive/enriched rows.
- [x] Add shape cache and timing fields to pane performance samples.
- [x] Remove obsolete segmented/styled fast-path branching.
- [ ] Verify cold upward scroll and CPU on the reference macOS build.

### Task 4: Bound periodic workspace work

**Files:**
- Modify: `crates/nexus-ui/src/workspace.rs`
- Test: `crates/nexus-ui/src/workspace.rs`

- [x] Add a regression test for the effective mascot and topology refresh budgets.
- [x] Cap decorative mascot refresh at 2 FPS.
- [x] Reduce the full topology signature/persistence scan from 200 ms to 500 ms.
- [ ] Confirm idle and foreground-command CPU on the reference macOS build.

### Task 5: Validation, documentation, and packaging

**Files:**
- Create: `scripts/validate-iteration-54.py`
- Create: `docs/ITERATION_54_COLD_SCROLL_SHAPED_ROW_CACHE_2026-08-05.md`
- Modify: `CHANGELOG.md`
- Modify: `BUILD_AND_VALIDATION_NOTE.md`

- [x] Add dependency-free architecture contracts.
- [x] Document root cause, measurable acceptance targets, and manual profiling steps.
- [ ] Run Rust format/check/clippy/test gates on a machine with Rust 1.97.1 and macOS GPUI dependencies.
- [x] Package and verify a complete repository archive without build artifacts or secrets.
