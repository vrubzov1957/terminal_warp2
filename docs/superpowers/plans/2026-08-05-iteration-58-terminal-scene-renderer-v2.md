# Terminal Scene Renderer V2 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the direct terminal scene the default representation for retained output and add telemetry that measures actual source preparation, fallback construction, and canvas paint work.

**Architecture:** Build visual rows and compact scene primitives directly from `StyledLine`; resolve ASCII and Unicode glyph templates once per typography; merge backgrounds/decorations into spans; keep semantic trees interaction-scoped. Shared atomic telemetry is drained into the existing five-second performance sample.

**Tech Stack:** Rust, GPUI 0.2.2, unicode-segmentation, unicode-width, existing Nexus timeline model.

## Global Constraints

- Do not copy Warp AGPL implementation code.
- Do not add dependencies.
- Keep caches bounded.
- Preserve selection/search/syntax/hover semantics.
- Do not reduce input or snapshot cadence to obtain lower CPU.

---

### Task 1: Regression contracts and unit tests

**Files:**
- Create: `scripts/validate-iteration-58.py`
- Modify: `crates/nexus-ui/src/pane.rs`

- [x] Add failing source contracts for universal terminal scene structs, explicit reject telemetry, and paint-phase telemetry.
- [x] Add Rust tests for wrapped rows, ANSI backgrounds/inverse/decorations, Unicode grapheme width, and merged spans.
- [x] Run `python3 scripts/validate-iteration-58.py` and confirm failure before production changes.

### Task 2: Universal scene source

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

- [x] Replace ASCII-only cell source with glyph-table cells and visual-row spans.
- [x] Hard-wrap by terminal columns and preserve tabs, spaces, backgrounds, inverse, underline, and strikethrough.
- [x] Return typed reject reasons and record source-build timing.

### Task 3: Typography-scoped glyph resolution and scene batching

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

- [x] Retain fixed ASCII atlas.
- [x] Add bounded dynamic grapheme cache reset by typography signature.
- [x] Resolve chunk glyph table once, merge backgrounds/decorations, and paint only visible rows.

### Task 4: Real phase telemetry

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

- [x] Add shared atomic counters for source build, fallback build, direct paint, rows, glyphs, and spans.
- [x] Drain counters into `PanePerformanceMetrics` and log averages/maxima plus direct-path ratio.
- [x] Ensure telemetry performs one atomic aggregation per chunk phase, not per glyph.

### Task 5: Idle background work

**Files:**
- Modify: `crates/nexus-ui/src/workspace.rs`

- [x] Back unchanged topology polling off from 500 ms to 2 s while retaining the fast post-change cadence.
- [x] Log topology and mascot poll count, notification count, and average/max execution cost every ten seconds.
- [x] Extend the existing periodic-work regression test.

### Task 6: Validation and iteration artifacts

**Files:**
- Create: `docs/ITERATION_58_TERMINAL_SCENE_RENDERER_V2_2026-08-05.md`
- Modify: `.llm/project.json`, `.llm/decisions.md`, `CHANGELOG.md`, `BUILD_AND_VALIDATION_NOTE.md`, `MANIFEST.sha256`

- [x] Run iteration/static validators and script syntax checks.
- [x] Attempt native Rust commands and record exact blockers.
- [x] Package the full repository, clean-extract it, rerun validators, and verify every manifest hash.
