# Scroll Hot Path, Git Chrome and Composer Colors Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Reduce repeated timeline preparation and GPUI element construction during scrolling, correct Git chrome and ANSI colors, remove the path summary badge, and make Bash/Zsh composer syntax colors observable.

**Architecture:** Keep GPUI `ListState` and the iteration-49 viewport model, but replace viewport-window cache pruning with a bounded recency cache and collapse each ANSI row into one `StyledText` element with text runs. Extend Git context with stable changed-file and line-delta statistics, render segmented Git badges only when a branch exists, and configure the editor highlight palette explicitly.

**Tech Stack:** Rust 2024, GPUI 0.2.2, gpui-component 0.5.1, existing workspace crates only.

## Global Constraints

- Do not lower frame rate, retained transcript limits, or snapshot cadence as a performance workaround.
- Do not copy Warp source code; use it only as an architectural reference.
- Do not add dependencies.
- Preserve selection, search, ANSI inverse/background styling, syntax presentation, SSH, and legacy fallback behavior.

---

### Task 1: Iteration 50 regression contract

**Files:**
- Create: `scripts/validate-iteration-50.py`
- Modify: `crates/nexus-ui/src/pane.rs`
- Modify: `crates/nexus-intelligence/src/git.rs`
- Modify: `crates/nexus-terminal/src/transcript.rs`
- Modify: `crates/nexus-app/src/main.rs`

- [x] Add structural assertions and Rust tests for recency cache retention, Git statistics/display state, ANSI palette, path-chip removal, and shell highlight palette.
- [x] Run the iteration-50 validator and confirm it fails before production symbols are introduced.

### Task 2: Scroll-hot-path cache and text-run renderer

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

- [x] Replace viewport-only pruning with bounded recency tracking so revisited rows do not get re-prepared during back-and-forth scrolling.
- [x] Add cache eviction telemetry and per-sample preparation deltas.
- [x] Render each fast ANSI row as one `StyledText` with `TextRun` values instead of one GPUI child node per ANSI run.
- [x] Preserve foreground, inverse, background, bold, faint, underline, and strike-through behavior.

### Task 3: Git line statistics and segmented badge

**Files:**
- Modify: `crates/nexus-intelligence/src/git.rs`
- Modify: `crates/nexus-ui/src/pane.rs`

- [x] Count changed files from porcelain-v2 records without double-counting staged/worktree changes on the same path.
- [x] Parse `git diff --numstat HEAD --` additions and deletions, treating binary markers as zero.
- [x] Render no Git chrome when no actual branch is available, including detached HEAD.
- [x] Render clean state as faint `±0`; render dirty state as faint changed-file count, bullet, green additions, and red deletions.

### Task 4: Composer and terminal color correction

**Files:**
- Modify: `crates/nexus-terminal/src/transcript.rs`
- Modify: `crates/nexus-ui/src/theme.rs`
- Modify: `crates/nexus-app/src/main.rs`
- Modify: `crates/nexus-ui/src/pane.rs`

- [x] Map standard ANSI green to the brighter terminal green and standard ANSI cyan to the muted green used by the Warp reference screenshot.
- [x] Configure explicit Bash/Zsh highlight colors in the global `HighlightTheme` instead of relying on the generic dark defaults.
- [x] Remove the path-summary badge from composer chrome while preserving path diagnostics and validation state.

### Task 5: Documentation, validation and packaging

**Files:**
- Create: `docs/ITERATION_50_SCROLL_HOT_PATH_GIT_COMPOSER_COLORS_2026-08-04.md`
- Update: `CHANGELOG.md`
- Update: `MANIFEST.sha256`

- [x] Run dependency-free validators 33–50 and `scripts/static-validate.py`.
- [x] Attempt `cargo fmt`, `cargo check`, `cargo clippy`, and `cargo test`; record exact failures when the pinned toolchain is unavailable.
- [x] Update persistent project metadata only after the candidate passes all available checks.
- [x] Build the complete repository ZIP excluding caches, build output, secrets, and agent logs.
