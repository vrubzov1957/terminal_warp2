# Iteration 54 — cold-scroll shaped-row cache

Date: 2026-08-05
Status: implemented; target-macOS compilation and profiling still required

## Why this iteration exists

The supplied `report53log.md` contains a 1,749-item timeline with only 23–31 materialized rows during active scrolling. Steady-state `PaneView::render` averages about 0.095–0.14 ms and model synchronization about 0.001–0.002 ms, yet the observed process CPU reaches 50–60% and the first upward traversal feels viscous. Repeating the traversal becomes smooth.

Those timers surround Rust model/tree construction, not GPUI layout, text shaping, glyph preparation, or paint. The cold/warm difference therefore points at downstream text work. In the iteration-53 source, ordinary ANSI output still expanded one terminal row into multiple nested GPUI text `Div`s, and each newly materialized item independently scanned grapheme widths twice: once to create hard-wrap ranges and again to decide whether the fast path was safe.

The runtime log contains a `viewport_direct_item_lookups` field that is not present in the supplied archive, while the archive contains the newer bounded-cache counters. The materials are close but not byte-identical runtime/source cuts. The diagnosis relies only on fields and behavior shared by both cuts: low top-level render/model timings, viewport-bounded materialization, high CPU, and a cold-only first traversal.

## Reference architecture studied

Only architectural patterns were adapted; no Warp application source was copied.

- Warp's repository describes a Rust terminal with a custom WarpUI layer and GPU scene rendering.
- WarpUI treats view descriptions as short-lived while recycling unchanged elements between frames, and custom elements paint imperatively into the scene.
- GPUI 0.2.2 explicitly exposes low-level `Element`/`canvas` APIs for efficient custom rendering and provides `WindowTextSystem::shape_line` plus `ShapedLine::paint`/`paint_background`.

References:

- <https://github.com/warpdotdev/Warp>
- <https://github.com/warpdotdev/Warp/blob/main/AGENTS.md>
- <https://github.com/warpdotdev/Warp/tree/main/crates/warp-ui>
- <https://docs.rs/gpui/0.2.2/gpui/fn.canvas.html>
- <https://docs.rs/gpui/0.2.2/gpui/struct.ShapedLine.html>

Warp's application repository is AGPL-3.0. This iteration uses independently implemented GPUI-native mechanisms and does not transplant Warp code.

## Implemented architecture

### One-pass terminal row geometry

`TerminalRowGeometry` now computes both:

- hard-wrap byte ranges;
- whether the text fits one terminal row.

The result is produced in one extended-grapheme traversal, preserving tab stops, explicit newlines, exact-width behavior, wide emoji, modifiers, ZWJ sequences, combining marks, and zero-width clusters. `TimelineVirtualModel::item` calls this combined helper once for a cold item instead of running two Unicode-width scans.

### Bounded shaped-row cache

`TimelineViewportPipeline` now owns a second cache:

```text
virtual item index -> Arc<gpui::ShapedLine>
```

It is used only for ordinary one-row block output for which transcript selection, search, semantic enrichment, syntax highlighting, and hover-sensitive targets are inactive. A miss:

1. aggregates the existing ANSI `StyledRun`s into one `SharedString` and one `Vec<TextRun>`;
2. shapes once through `WindowTextSystem::shape_line`;
3. stores the decorated `ShapedLine`;
4. records shaping duration.

The shaped cache is pruned together with the logical viewport cache on:

- resident-window recentering;
- transcript shrink;
- `invalidate_from` model updates;
- typography changes and structural resets.

The existing 256-item resident limit remains the hard upper bound. Reapplying the same resident window also prunes an over-limit cache, covering programmatic jump/outlier requests rather than assuming every GPUI request sequence is contiguous.

### Direct GPUI paint path

Eligible rows no longer create one nested text element per ANSI run. One fixed-height canvas paints the cached line background and glyph/decorations directly. Foreground/background, inverse, bold, faint, italic, underline, and strikethrough remain represented by GPUI `TextRun`s.

The existing rich renderer remains authoritative for:

- timeline selection and copy mapping;
- block search highlighting;
- output targets and hover interaction;
- syntax highlighting;
- wrapped/multiline rows;
- small blocks that receive semantic enrichment.

PTY processing, terminal snapshots, shell integration, alternate-screen capture, input ownership, and block persistence are unchanged.

## Periodic workspace budget

The quiet samples also show approximately one top-level render per second while `snapshot_updates=0`. Source tracing identified two independent periodic loops outside the terminal model: the mascot sampled state at up to 8 Hz, and the workspace recomputed a full tab/pane topology signature every 200 ms. Iteration 54 now:

- caps the effective ASCII mascot refresh at 2 FPS even when an older config requests 8–10 FPS;
- evaluates the full topology/persistence signature every 500 ms instead of every 200 ms.

This removes 60–75% of those timer wakeups without changing PTY publication or scroll cadence. Workspace chrome and persisted topology can update up to 500 ms after a semantic pane change; replacing this remaining timer with pane-level semantic revision events is the next architectural step if target profiling still shows material idle cost.

## New performance telemetry

Each `pane performance sample` now includes:

- `shaped_cache_items`;
- `shaped_cache_hits`;
- `shaped_cache_misses`;
- `shaped_cache_evictions`;
- `shape_samples`;
- `shape_average_ms`;
- `shape_max_ms`.

These fields measure the stage that the prior `render_average_ms` timer could not see.

## Acceptance targets for the reference Mac

These are targets, not results from the packaging environment:

| Metric | Iteration-54 acceptance target |
|---|---:|
| First upward traversal | no visible viscous pause or progressive slowdown |
| Repeated traversal shape-cache hit ratio | at least 90% inside the resident window |
| `shaped_cache_items` | never above 256 |
| Typical `shape_average_ms` | below 0.20 ms per cold row |
| Typical `shape_max_ms` | below 2 ms; investigate any sample above 8 ms |
| Scroll CPU | below 35% process CPU on the same fixture; stretch target 30% or lower |
| Idle CPU | below 2% short-term; roadmap gate remains below 1% of one core |
| Running non-output-heavy program | below 8% short-term; continue toward 1–4% parity |
| P95 input-to-paint | at most 16.7 ms |
| P95 PTY-byte-to-frame | at most 33 ms under normal load |

CPU percentages must be compared on the same machine, build profile, window size, font, scroll fixture, and sampling tool. A release build and Instruments Time Profiler are required before attributing a change to one subsystem.

## Target-macOS validation

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=nexus=info cargo run -p nexus-app
```

Manual fixture:

1. Start from a fresh app process and restore or generate at least 1,700 ANSI output rows.
2. Keep terminal dimensions near 153 × 37 and use the same font/size as the report.
3. Record idle CPU for 30 seconds.
4. Scroll from the tail to the oldest row once without pausing; record CPU, frame hitches, and pane samples.
5. Scroll back and repeat twice.
6. Run the same foreground program used for the Warp comparison and record a 30-second sample.
7. In Instruments Time Profiler, compare stacks under GPUI text shaping, layout, glyph atlas preparation, paint, and Nexus timeline callbacks.
8. Confirm `shaped_cache_items <= 256`, cold misses rise only for newly visited rows, and repeated in-window movement is dominated by hits.
9. Open block search, make a text selection, hover/click an output target, and resize narrow enough to wrap; verify the rich path remains correct.
10. Exercise `vim`, `less`, `htop`/equivalent, inline passthrough, and alternate screen to confirm no compatibility regression.

## Known limits and next decision point

- No Rust toolchain or macOS GPUI runtime is available in the packaging environment, so compilation, Clippy, tests, visual verification, and CPU measurements are pending.
- Shaping still occurs synchronously on the UI thread for a first-seen eligible row. The bounded cache removes repeated work and reduces element count, but target profiling must decide whether directional pre-shaping is needed.
- Do not add speculative background prefetch until telemetry proves cold `shape_max_ms` remains material; unbounded or cancellation-free prefetch would trade scroll latency for idle/running CPU and memory pressure.
- If shaping is already cheap but scroll CPU remains high, the next investigation should instrument GPUI layout/paint and glyph-atlas upload separately rather than enlarging caches.
- If idle CPU remains above target, replace the remaining 500 ms topology scan with an event-driven semantic revision/debounced persistence channel; do not shorten the timer again.
