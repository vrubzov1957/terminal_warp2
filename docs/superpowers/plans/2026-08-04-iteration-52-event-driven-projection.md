# Iteration 52 Event-Driven Projection Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remove idle projection polling and iteration-50/51 scroll regressions while restoring Bash syntax plus exact existing-path coloring and fixing reported Rust diagnostics.

**Architecture:** Replace the per-session 8 ms cadence thread with selector deadlines derived only from integration, submit-confirmation and dirty-snapshot deadlines. Replace the transcript-sized resident row cache with a bounded viewport window with guard-band hysteresis. Keep one native `InputState`, derive a Bash highlighter only when validated paths exist, and target concrete Bash leaf nodes rather than wildcard syntax nodes.

**Tech Stack:** Rust 2024, GPUI 0.2.2, gpui-component 0.5.1, flume 0.11.1, Tree-sitter Bash.

## Global Constraints

- Do not reduce interactive scroll frame rate.
- Do not copy AGPL Warp source.
- Do not add dependencies.
- Preserve PTY byte ordering, immediate critical lifecycle snapshots and alternate-screen takeover.
- Preserve native InputState ownership of text, cursor, selection and IME.

---

### Task 1: Event-driven projection worker

**Files:**
- Modify: `crates/nexus-session/src/session.rs`
- Test: `crates/nexus-session/src/session.rs`

- [x] Add failing tests for indefinite blocking with no deadlines, earliest-deadline selection and adaptive publication intervals.
- [x] Remove `SNAPSHOT_INTERVAL`, `spawn_snapshot_tick` and `WorkerMessage::SnapshotTick`.
- [x] Use `flume::Selector::wait_timeout` only when a real deadline exists; otherwise use blocking `wait`.
- [ ] Run `cargo test -p nexus-session` on the target toolchain.

### Task 2: Bounded viewport preparation window

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Test: `crates/nexus-ui/src/pane.rs`

- [x] Replace full-transcript resident recency storage with a 256-item viewport window.
- [x] Add 64-item margin and 24-item guard-band hysteresis.
- [x] Add tests for whole-transcript scrolling, stable-window maintenance, guard crossing and shrink.
- [x] Reduce GPUI overdraw from four rows to two rows.
- [ ] Run `cargo test -p nexus-ui viewport_pipeline` on the target toolchain.

### Task 3: Native Bash highlighting with exact path captures

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Test: `crates/nexus-ui/src/pane.rs`

- [x] Fall back to built-in `bash` when there are no validated paths.
- [x] Append exact captures only for `word`, `raw_string` and `string` nodes.
- [x] Remove wildcard `_` captures that override the complete syntax tree.
- [x] Keep diagnostics empty so no wavy underline is rendered.
- [ ] Verify visual colors on macOS with the supplied command.

### Task 4: Compile diagnostics and packaging

**Files:**
- Modify: `crates/nexus-ui/src/pane.rs`
- Create: `scripts/validate-iteration-52.py`
- Create: `docs/ITERATION_52_EVENT_DRIVEN_PROJECTION_BOUNDED_VIEWPORT_INPUT_COLORS_2026-08-04.md`
- Modify: `CHANGELOG.md`
- Modify: `BUILD_AND_VALIDATION_NOTE.md`

- [x] Fix moved `window` by scoped mutable reborrow.
- [x] Make running-placeholder branches one borrowed-string type.
- [x] Gate test-only helpers with `#[cfg(test)]`.
- [x] Add dependency-free contracts.
- [ ] Run full Rust quality gates on target macOS.
- [x] Package and verify the complete repository archive.
