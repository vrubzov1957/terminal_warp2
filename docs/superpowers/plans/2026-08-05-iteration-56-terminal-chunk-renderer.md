# Terminal Chunk Renderer Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Restore compilation and make terminal scroll cost depend on visible chunks rather than the number of first-visited output lines.

**Architecture:** Keep GPUI `list` for heterogeneous block headers/footers, but aggregate ordinary output into 24-line virtual items. Paint eligible chunks through one canvas/layer using the typography glyph atlas; retain the rich renderer for interactive or complex rows.

**Tech Stack:** Rust 1.97.1, GPUI 0.2.2, gpui-component 0.5.1, Tokio, alacritty_terminal.

## Global Constraints

- Do not copy Warp AGPL implementation code; use only architecture-level observations.
- Do not add dependencies.
- Keep one authoritative terminal state and existing block semantics.
- Preserve 32/64 ms snapshot publication budgets.
- Keep caches bounded independently of scrollback depth.

---

### Task 1: Typography field consistency

**Files:** `crates/nexus-ui/src/pane.rs`, `scripts/validate-iteration-56.py`

- [x] Add a validator that fails while model/render-state field names are inconsistent.
- [x] Rename the model field to `typography_signature` and render-state field to `glyph_typography_signature`.
- [x] Run the validator and inspect all symbol references.

### Task 2: Chunked virtual model

**Files:** `crates/nexus-ui/src/pane.rs`

- [x] Add tests for chunk count, line-range mapping, footer indices, and changed-line to chunk-item mapping.
- [x] Introduce `TIMELINE_OUTPUT_CHUNK_LINES = 24` and `BlockOutputChunk`.
- [x] Update item counts, model lookup, splice invalidation, navigation, and hit testing.

### Task 3: Batched chunk paint

**Files:** `crates/nexus-ui/src/pane.rs`

- [x] Add tests proving one fast chunk contains multiple rows and viewport eviction remains bounded.
- [x] Replace row paint cache with chunk paint cache.
- [x] Render eligible chunk rows in one canvas and one paint layer.
- [x] Preserve rich per-line fallback for complex rows.

### Task 4: Telemetry and documentation

**Files:** `crates/nexus-ui/src/pane.rs`, `docs/ITERATION_56_WARP_REFERENCED_CHUNK_RENDERER_2026-08-05.md`, `CHANGELOG.md`, `.llm/*`

- [x] Add `terminal_chunk_layers`, `terminal_chunk_rows`, and chunk-size telemetry.
- [x] Document exact Warp source paths studied, limitations of the source archive, and target-Mac validation steps.
- [x] Update project metadata and report.

### Task 5: Verification and packaging

**Files:** `scripts/validate-iteration-56.py`, `MANIFEST.sha256`

- [x] Run source validators and script syntax checks.
- [x] Attempt native Rust gates and record exact failures.
- [x] Rebuild manifest, create full ZIP without generated artifacts, extract cleanly, and repeat validators and manifest verification.
