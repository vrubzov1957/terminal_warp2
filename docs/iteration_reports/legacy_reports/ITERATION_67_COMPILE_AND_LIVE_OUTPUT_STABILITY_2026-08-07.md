# Iteration 67: compile repair and live-output stability

**Date:** 2026-08-07  
**Source slice:** `nexus-terminal-iteration-66-result.zip` (exact shipped candidate)  
**Additional runtime evidence:** `upll.mov`  
**Status in packaging environment:** candidate; native Rust/macOS gates still required

## Scope

This iteration addresses two issues found during target-Mac acceptance of iteration 66:

1. `nexus-ui` fails to compile because a domain `ByteRange` is passed directly to `str::get`, which accepts standard Rust slice-index types rather than the project wrapper.
2. Animated terminal output produced by Python progress/live-render libraries visibly alternates between a full live region and a much shorter intermediate region, making the Warp-style bottom-anchored running block jump vertically.

The fix must preserve the iteration-59 performance architecture: one authoritative terminal core, incremental semantic snapshots, 24-line virtual output chunks, bounded viewport/source/paint caches and display-first direct rendering.

## Compiler failure

The reported error is:

```text
error[E0277]: the type `str` cannot be indexed by `ByteRange`
crates/nexus-ui/src/pane.rs:8057
```

`utf16_range_to_byte_range` returns the Nexus domain type `ByteRange { start, end }`. That type intentionally converts to `Range<usize>`, but it does not and should not implement Rust's sealed `SliceIndex<str>` trait. The composer-copy path now slices with the explicit standard range `range.start..range.end` after the existing UTF-16-to-byte conversion and empty-range guard.

No new trait implementation or unsafe indexing abstraction is introduced.

## Video analysis and root cause

The supplied `upll.mov` is a roughly ten-second capture of a running Python command with a multi-row animated progress surface. The static header and command remain stable while the live region repeatedly alternates between approximately the full task table and only the first one or two task rows. Because the running block is bottom-aligned in the Warp-style layout, each temporary reduction in virtual row count shifts the whole block downward; the following redraw expands it again.

This pattern does not look like the authoritative terminal emulator losing all scrollback or switching alternate-screen buffers. The project already feeds the same PTY byte stream to `alacritty_terminal`, while Nexus maintains a separate bounded semantic `TranscriptBuffer` only for block projection. Progress renderers such as Rich/tqdm commonly clear several live rows and redraw them. PTY read boundaries can split that erase/redraw sequence across two semantic publications.

Before this iteration, `merge_timeline_output` treated a lower `effective_output_total_lines()` in any running snapshot as final and truncated the already-materialized live deque immediately. That converts an intermediate erase into a structural `ListState::splice`, so item count and bottom-anchor geometry oscillate at animation cadence. The next snapshot then recreates the rows.

The important distinction is:

- the terminal grid is authoritative for current terminal cells;
- the block timeline is a semantic projection and may choose a presentation policy that avoids exposing transient chunk-boundary states;
- completion is a natural synchronization barrier at which the final retained transcript becomes authoritative for block geometry.

## Live-output stabilization

For a running block, the virtual timeline now keeps a monotonic materialized row high-water mark:

- incoming changed/blank lines are still merged in place;
- appends still extend the live deque;
- retention still bounds the deque by `max_live_lines`;
- an advertised total that temporarily falls below the already-materialized end no longer truncates the live deque;
- `output_total_lines` for a running virtual block is kept at least as large as the materialized end/high-water total;
- once the block is no longer running, the existing non-running path replaces the live deque with the exact `Arc<Vec<StyledLine>>` from the completed snapshot, allowing legitimate trailing compaction.

This prevents the list's structural row count from shrinking during a clear-then-redraw animation tick while preserving cell erases and final transcript correctness.

## Why this is not an ANSI-parser rewrite

No cursor/erase escape sequence is special-cased in the UI, and the authoritative terminal emulator is untouched. The semantic `TranscriptBuffer` remains rewrite-capable for `CR`, cursor movement, erase-line/display and styling. The change is specifically at the live projection presentation boundary where a transient semantic shrink had been treated as a structural deletion.

This avoids duplicating VT semantics in GPUI and keeps the architecture aligned with the roadmap's "one terminal truth, blocks as projection" invariant.

## Performance audit against iteration 59

The change does not materialize the full transcript and does not add per-frame scanning. The following critical constants and predicates remain unchanged:

- `TIMELINE_OUTPUT_CHUNK_LINES = 24`;
- `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`;
- direct rendering still requires `state.transcript.is_none()`;
- semantic rich output remains scoped by `rich_output_block`/interaction state;
- live output storage remains bounded and incremental;
- no new queue, cache or second scroll model is introduced.

Suppressing a transient truncate also avoids `ListState::splice` and cache invalidation for erase/redraw pairs, so the expected performance effect is lower layout churn rather than higher render work.

## Regression coverage

The existing live-output merge test now covers the full lifecycle:

1. append and rewrite rows;
2. blank an existing row;
3. receive a transient lower advertised total with no replacement rows and keep stable materialized geometry;
4. receive the next redraw and patch the same rows in place;
5. complete the block and compact to the exact final output.

A dependency-free iteration-67 validator also guards the reported `ByteRange` fix, live high-water behavior and the iteration-59 direct-render constants/predicate.

## Target-Mac acceptance

Run from repository root:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info cargo run -p nexus-app
```

Manual acceptance:

1. Verify the reported `E0277` no longer occurs and continue through any subsequent compiler/Clippy diagnostic rather than treating this one fix as proof of a clean build.
2. Re-run the exact Python animated-output workload from `upll.mov` for at least several update cycles. The live task table may rewrite rows, but the running block must not alternate between a tall and collapsed geometry on each tick.
3. Confirm completed output settles to the final real row count rather than permanently keeping blank high-water rows.
4. Scroll away from the tail while the animation continues. Incoming output must not pull the viewport back unless the existing follow-tail policy says it should.
5. Re-run the iteration-59 large-output fixture and compare direct-frame ratio/cache telemetry; no ordinary live update should materialize the whole transcript.
6. Recheck exact-bottom scrollbar, text selection, block selection/menu and filter behavior from iterations 64-66 because they share the same virtual list.
