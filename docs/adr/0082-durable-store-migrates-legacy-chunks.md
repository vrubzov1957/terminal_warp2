# ADR-0082 — The durable store migrates legacy chunks and the ghostty path streams into it

- Status: accepted
- Date: 2026-12-12
- Iteration: 168

## Context

The durable output store is what keeps a block's full body out of the process heap: a completed
block keeps a 512-row preview and pages the rest from SQLite. Two defects defeated it.

1. **A legacy archive disabled the store.** Iteration 156D changed the chunk colour encoding from
   `nexus-binary-deflate/1` to `/2`. `OutputStore::open` detected version-1 chunks and disabled the
   whole store, expecting the user to run `scripts/migrate-terminal-colors`. The fallback is
   fail-open to full in-memory output. A live app with seven panes and the default 128 MiB
   frozen-output budget per pane therefore retained ~1.6 GB while `output.sqlite3` was not even
   open; `heap` showed 16.2 M live small allocations. The daemon logs its warnings to stderr, which
   is not captured, so the fallback was silent.
2. **The ghostty path never fed the store while a block ran.** `capture_progress` returned `None`
   and completion could only freeze `max_live_lines` rows from the engine. A block longer than the
   scrollback ring lost its head while the timeline still claimed the full height, so the gap was
   painted as blank rows.

## Decision

1. `OutputStore::open` migrates version-1 chunks in place, in one `BEGIN IMMEDIATE` transaction,
   instead of disabling the store. Chunks the current decoder cannot read are dropped. The
   operation is idempotent, so the GUI and the daemon may race on startup.
2. `GhosttyLiveCapture` streams every history row of a running block into the store as it leaves
   the viewport, mirroring the alacritty `LiveOutputCapture`. Rows are buffered and flushed in
   256-line chunks; logical line numbering is independent of grid coordinates.
3. The capture is flushed before `capture_progress` reports, so the completion path's `Append`
   lands before `Finish` in the writer queue.
4. A resize flushes and stops the capture: reflow rebases every absolute row id. The completion
   path still freezes the carry-over and the screen tail.

## Consequences

- A pre-156D archive no longer degrades the runtime; the first start after the upgrade migrates it
  and logs the number of chunks.
- Completed blocks keep a bounded preview, so process memory follows the grid budget instead of
  the per-pane frozen-output budget.
- A block longer than the scrollback ring keeps its head and scrolls without blank rows.
- The per-pane terminal scene caches are capped at 8 + 6 MiB instead of 24 + 16 MiB. They are
  per-pane budgets, so seven panes could hold ~280 MiB of scene copies while the visible window is
  ~40 rows; 8 MiB still keeps ~35 chunks (~840 rows) of scroll-back shaping.
- Disk writes are already batched: one compressed 256-line chunk per insert, no chunk rewrite,
  WAL with `synchronous=NORMAL` (no fsync per commit) and a truncating checkpoint on shutdown.
  Reads are non-blocking: a paged row paints a placeholder and queues at most one chunk read, and
  pending reads are deduplicated by chunk.
- The unit tests `live_capture_archives_the_head_of_a_long_block` and
  `a_legacy_chunk_does_not_disable_the_store` pin both behaviours.
