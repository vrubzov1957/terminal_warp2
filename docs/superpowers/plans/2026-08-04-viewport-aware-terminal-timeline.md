# Viewport-aware Terminal Timeline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a bounded viewport-aware GPUI timeline pipeline, block-local bottom navigation, one-shot background completion state, and grapheme-correct terminal width handling.

**Architecture:** Retain GPUI `ListState`, but reduce typography-derived overdraw and add a pane-local cache keyed by virtual item index. Prepared output rows are invalidated from the first changed index. Pane state owns hover/footer geometry and background-completion acknowledgement.

**Tech Stack:** Rust 2024, GPUI 0.2.2, unicode-segmentation 1.12, unicode-width 0.2.

## Global Constraints

- Do not reduce the configured retained-output budget or visible snapshot cadence as a workaround.
- Do not copy Warp AGPL implementation code.
- Do not add dependencies.
- Preserve selection, search, ANSI styling, syntax presentation, SSH, and legacy-timeline fallback behavior.

---

### Task 1: Regression contract

**Files:**
- Create: `scripts/validate-iteration-49.py`
- Modify: `crates/nexus-ui/src/pane.rs`
- Modify: `crates/nexus-terminal/src/transcript.rs`

**Interfaces:**
- Produces test expectations for `TimelineViewportPipeline`, `BackgroundCompletionAttention`, grapheme wrapping, and wide-cell transcript behavior.

- [ ] Add static assertions and Rust unit tests before production changes.
- [ ] Run `python3 scripts/validate-iteration-49.py` and confirm it fails because the new production symbols are absent.

### Task 2: Grapheme-correct transcript cells

**Files:**
- Modify: `crates/nexus-terminal/src/transcript.rs`

**Interfaces:**
- Produces `Cell::Grapheme` and `Cell::Continuation` storage and grapheme-safe overwrite/backspace/erase behavior.

- [ ] Replace char-per-vector-slot storage with terminal-column cells.
- [ ] Merge incoming characters into the previous extended grapheme cluster when segmentation permits.
- [ ] Skip continuation cells while materializing `StyledRun` values.
- [ ] Verify static validation and transcript source tests are structurally present.

### Task 3: Viewport-aware prepared item cache

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

**Interfaces:**
- Produces `TimelineViewportPipeline::begin_frame`, `item`, `invalidate_from`, `clear`, and telemetry snapshot methods.
- Consumes `TimelineVirtualModel::item` and `ListState` item bounds.

- [ ] Add requested-range and bounded-cache tests.
- [ ] Introduce typography-derived overdraw (48–96 px, approximately four rows).
- [ ] Cache `Arc<TimelineVirtualItem>` only for GPUI-requested indices.
- [ ] Store prepared plain text, grapheme wrap ranges, and fit decision in output items.
- [ ] Invalidate cache from snapshot splice boundaries and on full resets.
- [ ] Add visible/materialized/cache telemetry fields.

### Task 4: Block-local scroll-to-bottom overlay

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

**Interfaces:**
- Produces `hovered_timeline_block`, `timeline_block_needs_scroll_to_bottom`, and `scroll_to_timeline_block_bottom`.

- [ ] Resolve hovered block from the active materialized range and item bounds.
- [ ] Render a bottom-right arrow control only while the hovered block footer is below the viewport.
- [ ] Reveal the footer without enabling global tail following.

### Task 5: One-shot background completion indicator

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Modify: `crates/nexus-ui/src/workspace.rs`

**Interfaces:**
- Produces `PaneView::background_completion_failed() -> Option<bool>`.

- [ ] Add state-machine tests for background run, completion, acknowledgement, and no reappearance.
- [ ] Observe lifecycle snapshots in `PaneView` and acknowledge on activation.
- [ ] Replace persistent tab lifecycle result dot with the unread background completion dot.

### Task 6: Validation and packaging

**Files:**
- Create: `docs/ITERATION_49_VIEWPORT_PIPELINE_BLOCK_NAVIGATION_GRAPHEME_STATUS_2026-08-04.md`
- Update: `MANIFEST.sha256`

- [ ] Run `python3 scripts/static-validate.py` and validators 33–49.
- [ ] Attempt native Rust fmt/check/clippy/test commands and record exact environment failures.
- [ ] Build the complete repository ZIP excluding build/cache artifacts.
- [ ] Write the iteration report and update persistent `.llm/project.json` and decisions.
