# Iteration 51 Render Idle and Semantic Paths Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Remove the iteration-50 rendering regression and render validated shell paths with semantic foreground color rather than diagnostic underlines.

**Architecture:** Keep GPUI `ListState` virtualization, but move resident-cache maintenance off the frame hot path and remove continuous animation/timers from the long-lived running-command surface. Extend the existing per-pane Bash Tree-sitter configuration with exact validated-path captures, so `InputState` remains the sole editor and semantic paths are colored without an overlay or forked editor.

**Tech Stack:** Rust 2024, GPUI 0.2.2, gpui-component 0.5.1, Tree-sitter Bash, Python dependency-free validation.

## Global Constraints

- Preserve the full transcript and high-frame-rate interaction; do not solve CPU use by throttling scrolling FPS.
- Do not copy Warp AGPL code; use the supplied Warp image and public architecture only as behavioral references.
- Do not add a new third-party dependency.
- Keep GPUI `InputState` as the authoritative editor for cursor, selection, IME, wrapping, and execution.
- Update `/workspace/projects/nexus-terminal/current` only after all available validation succeeds.

---

### Task 1: Reproduce iteration-50 hot-path regressions with structural tests

**Files:**
- Create: `scripts/validate-iteration-51.py`
- Modify: `crates/nexus-ui/src/pane.rs`

**Interfaces:**
- Consumes: `TimelineViewportPipeline`, `prepare_running_command_surface`, `render_composer`.
- Produces: regression contracts proving frame-start is O(1) for stable item counts and the long-lived running surface has no animation or periodic timer.

- [x] Write dependency-free checks that fail while `begin_frame` calls `retain_valid_items`/eviction unconditionally, while running UI uses `Spinner`, or while a one-second running-status task exists.
- [x] Run `python3 scripts/validate-iteration-51.py` and confirm failure for the intended iteration-50 patterns.
- [x] Add Rust unit tests for stable-count cache maintenance and shrink-only pruning.

### Task 2: Make viewport cache maintenance event-driven

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

**Interfaces:**
- Produces: `known_item_count`, `cache_maintenance_passes`, and shrink/invalidation-only pruning behavior.

- [x] Replace unconditional per-frame full-cache retention with a stable-count O(1) frame start.
- [x] Run dependency-free validation and confirm the cache contract passes.
- [x] Add maintenance-pass telemetry to the five-second pane sample.

### Task 3: Remove aggregate shaping from ordinary ANSI rows

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Modify: `scripts/validate-iteration-51.py`

**Interfaces:**
- Produces: an adaptive fast-row renderer that keeps ordinary foreground/bold/faint logs segmented and reserves `StyledText` for decorations that require it.

- [x] Add failing structural and Rust regression tests for ordinary versus decorated ANSI rows.
- [x] Preserve the rich `TextRun` fallback for background, inverse, italic, underline and strike-through.
- [x] Route ordinary Loguru-style rows through segmented children without aggregate string/run reconstruction.
- [x] Run structural validation.

### Task 4: Remove perpetual running-command animation

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`

**Interfaces:**
- Produces: static running indicator and focus handoff with no timer-driven repaint.

- [x] Replace the persistent running `Spinner` with a static status dot.
- [x] Remove elapsed-time task/state that wakes the pane once per second.
- [x] Keep startup and finite overlay spinners unchanged.
- [x] Run structural validation.

### Task 5: Render validated paths through Tree-sitter foreground styles

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Modify: `crates/nexus-app/src/main.rs`

**Interfaces:**
- Produces: one unique `nexus-shell-<session>` language per pane, exact valid-path query generation, and `string.special` foreground styling.

- [x] Add tests for query literal escaping, exact valid-path selection, and rejection of not-found paths.
- [x] Register a cloned Bash `LanguageConfig` per pane and append exact `#eq?` captures for validated path token text.
- [x] Reset the editor highlighter only when the validated-path set changes.
- [x] Remove path diagnostics so no wavy underline remains.
- [x] Change the `string.special` theme color to muted green matching the supplied Warp reference.
- [x] Run structural validation.

### Task 6: Documentation, complete verification, and packaging

**Files:**
- Create: `docs/ITERATION_51_EVENT_DRIVEN_RENDER_SEMANTIC_PATHS_2026-08-04.md`
- Modify: `CHANGELOG.md`
- Modify: `BUILD_AND_VALIDATION_NOTE.md`
- Modify: `MANIFEST.sha256`

**Interfaces:**
- Produces: full repository archive and iteration report.

- [x] Run `python3 scripts/static-validate.py`, iteration validators 43–51, and `python3 -m py_compile scripts/*.py`.
- [x] Attempt `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --all-features`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, and `cargo test --workspace --all-features`; record exact unavailable/failure output.
- [x] Update manifest and verify every packaged file by SHA-256.
- [x] Promote the candidate to `current` only after available checks pass, preserving iteration 50 under `previous`.
- [x] Create `nexus-terminal-iteration-51-result.zip` and `nexus-terminal-iteration-51-report.md`.
