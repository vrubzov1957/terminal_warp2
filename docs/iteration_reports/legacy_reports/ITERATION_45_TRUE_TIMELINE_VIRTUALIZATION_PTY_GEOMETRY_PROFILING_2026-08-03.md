# Iteration 45 — true timeline virtualization, measured PTY geometry and render telemetry

Date: 2026-08-03

## Scope

This iteration starts from the complete iteration-44 repository and addresses the remaining architectural regressions visible with the supplied Loguru/TUI workload:

- application-wide input and scrolling latency after only a few hundred output rows;
- loss of visual history caused by the temporary 64–256-row live materialization caps;
- unstable terminal width because the block view estimated PTY geometry from window chrome rather than the measured content viewport;
- ANSI base colors that did not match the palette used by the authoritative terminal grid;
- insufficient diagnostics for separating projection/model work from actual GPUI/GPU presentation cost.

The implementation keeps one authoritative PTY byte stream and one bounded semantic transcript. It does not add a second terminal emulator, a new syntax dependency or an unbounded retained-output policy.

## Root cause and architecture correction

Iteration 44 removed repeated full-history styling from the projection path, but its UI path still built ordinary GPUI children for every materialized row. The adaptive cap hid most rows rather than virtualizing them, and a few hundred rich row elements were still enough to make unrelated UI interaction expensive.

The normal timeline is now a GPUI variable-height `list` backed by `ListState` and a compact index model:

```text
PTY bytes
→ bounded TranscriptBuffer
→ ordered incremental styled slices while a command is running
→ immutable Arc-backed full retained output when the command completes
→ TimelineVirtualModel (logical item index only)
→ GPUI list materializes viewport rows plus bounded overdraw
```

Each command contributes a header, zero or more logical output-line items and an optional footer. Hard terminal wrapping is performed only for a row that GPUI asks to materialize. Scrolled-off rows remain in the bounded data model and do not remain in the GPUI element tree.

The former bounded renderer is retained only as an explicit diagnostic fallback through `NEXUS_LEGACY_TIMELINE`. It is not used by the normal path.

## Lossless live output publication

A live snapshot no longer republishes a fixed newest-256-line tail and no longer silently drops older visual rows. `TranscriptBuffer` records the absolute dirty row range, while `ProjectionEngine` keeps an absolute publication cursor. New rows and arbitrary cursor-up/carriage-return rewrites are therefore emitted as the smallest contiguous styled slice needed for that update. Screen erases also publish the reduced total-row count so the UI can truncate stale rows.

The session snapshot channel is ordered rather than latest-wins. This is required because running snapshots carry deltas: discarding an intermediate publication would create a permanent gap. Every received delta is merged into the persistent virtual model before GPUI can coalesce paint notifications. Publication frequency remains coalesced from 16 ms to 250 ms according to the current live command size; completed historical blocks no longer force later short commands onto the slowest cadence.

When a command completes, its bounded retained transcript is materialized once and stored as `Arc<Vec<StyledLine>>`. Later snapshots clone the Arc and metadata rather than every line. The UI changes from its live deque to that shared immutable output without duplicating the transcript.

Transcript retention remains governed by `max_live_lines` and the existing estimated memory budgets. A real retention eviction is represented by absolute line metadata and a gap marker; publication deltas themselves are not reported as truncation.

## PTY dimensions

Native/block mode now derives rows, columns and pixel dimensions from `ListState::viewport_bounds()` after GPUI has measured the actual timeline viewport. Column calculation uses the shaped advance of the configured monospace font instead of a fixed font-size ratio, excludes the fixed block-content insets and sends a resize only when dimensions change. A retained `observe_window_bounds` subscription schedules the measurement after a complete layout frame, so an idle pane is resized just as reliably as a pane receiving continuous output.

The first unmeasured frame deliberately keeps the session startup dimensions. It no longer guesses from the full window, which included title bar, composer and side-panel chrome and produced width oscillation.

Classic terminal capture and alternate-screen applications remain owned by `TerminalView` and its resize callback. The block view does not send a competing estimate for those surfaces.

## ANSI palette

The semantic transcript's 16 ANSI base colors now use the same normal and bright palette as the authoritative terminal view. Program-owned SGR foreground/background, bold, faint and inverse attributes remain authoritative. Nexus does not infer or recolor Loguru levels from their text.

## Performance telemetry

The projection worker and every pane aggregate lightweight measurements approximately every five seconds. `projection performance sample` reports PTY chunk/byte counts, average and maximum parser/projection time, average and maximum snapshot materialization time, and live/retained logical rows. `pane performance sample` reports:

- average and maximum GPUI render-tree assembly time;
- average and maximum virtual-model synchronization time;
- sample count;
- logical virtual item count;
- current PTY rows and columns.

These figures identify CPU-side projection/model/render construction regressions. They are not presented as GPU frame time or proof of 60 FPS; target-macOS Instruments/GPUI profiling remains required for presentation and compositor timing.

## Compatibility and preserved behavior

The iteration keeps the iteration-41 through iteration-44 behavior for tab management, Enhanced SSH, remote history/completion, notifications, empty Enter, typography controls, hard terminal wrapping and Search Review geometry. Existing persisted snapshots deserialize because the new absolute output metadata has serde defaults.

## Validation

Dependency-free validation:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-33.py
# …
python3 scripts/validate-iteration-45.py
```

Target macOS validation:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

## Manual acceptance

1. Run a workload that emits 1,000, 10,000 and 100,000 lines. Confirm the composer, title bar and side panel remain interactive while output continues.
2. Scroll from the tail into old output during and after the command. Confirm rows are retained up to the configured transcript limit rather than disappearing at a 64/192/256-row UI cap.
3. Run carriage-return and cursor-up multi-line progress displays and confirm changed rows are rewritten rather than duplicated.
4. Resize native/block mode continuously. Confirm the child TUI receives stable real-time columns and rows and does not oscillate between whole-window and content widths.
5. Run the same ANSI/Loguru sample in Nexus and the authoritative terminal capture and compare normal/bright colors, bold, faint, inverse and background attributes.
6. Enable `RUST_LOG=nexus_ui=debug,nexus_session=debug` or the workspace logging equivalent and inspect both `pane performance sample` and `projection performance sample` records every five seconds.
7. Set `NEXUS_LEGACY_TIMELINE=1` only for A/B diagnosis; confirm the default path returns to virtualization after removing the variable.
