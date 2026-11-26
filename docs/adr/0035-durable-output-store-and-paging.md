# ADR 0035 — Durable block output in SQLite, on-demand paging, and a fair grid budget

**Status:** Accepted for iteration 144
**Date:** 2026-11-26
**Supersedes:** the assumption from ADR 0034 that a completed block must keep its full
`Arc<Vec<StyledLine>>` in memory and in the topology archive

## Context

ADR 0034 bounded what the process can hold, but it also exposed what the bound costs. The
recommendation in `tmp/NEXUS_OUTPUT_DB_PAGING_RECOMMENDATION_2026-11-26_RU.md` measured a live
profile with 364 blocks, 122 of them already truncated to zero visible rows while
`output_total_lines` still reported content. `open-sessions.json` was 26 MB because every
completed block carried its whole styled output, and the same bytes were also cloned into the
projection, so restoring a workspace paid for the archive twice. The largest single block held
124 656 lines. Keeping that data is exactly what a terminal should do; keeping it *in the heap and
in JSON* is not.

Two smaller defects had the same root cause — resource accounting that only looks at the moment of
allocation:

1. The process-wide 4 000 000-cell grid budget from ADR 0034 was divided at surface creation and
   never revisited. Five panes opened in order left the first two with the whole budget and the
   rest with zero scrollback. Raising the ceiling alone would have moved the starvation, not
   removed it.
2. The memory-pressure probe matched only `Physical footprint:`. macOS 27 prints a single header
   line containing `Footprint:`, so the monitor silently read `None` and never reacted.

## Decisions

1. **Output gets its own database, not a table in `history.sqlite3`.** The new crate
   `nexus-output-store` owns `output.sqlite3` (WAL, `synchronous=NORMAL`, `busy_timeout=2000`,
   `foreign_keys=ON`). Command history has FTS triggers, short rows and a retention policy of its
   own; mixing megabyte chunks into it would couple two unrelated lifecycles. The schema is
   version 1 with `output_block` (metadata and counters) and `output_chunk` (payload), plus indexes
   by block/start line and creation time. `block_id` is the primary key, so the same block can be
   re-frozen without duplicating rows.
2. **One writer thread and one reader thread own the only SQLite connections.** The terminal model
   buffers captured rows and sends whole chunks; the GPUI thread never touches SQLite. Writer and
   reader queues are bounded (1024 and 512 messages). `append_rows` and `finish_block` use blocking
   `send`, so a fast producer is slowed down instead of losing rows; the reader is purely
   best-effort and a missing result is retried by a later request.
3. **Chunks are 256 logical lines encoded as `nexus-binary-deflate/1` with CRC32.** The codec writes
   a length-prefixed run record per styled run and compresses the body with deflate. It is
   deliberately not `postcard`/JSON: the format is small, versioned in `encoding`, and every read
   checks bounds, with a 64 MiB decompressed ceiling so a corrupt length prefix cannot allocate
   gigabytes. `payload_crc` turns silent corruption into a missing chunk, and a missing chunk
   renders as “history unavailable” rather than wrong text. JSON remains the source-compatible
   format for the topology metadata only.
4. **Live output is captured when it leaves the visible grid, not when the ring overflows.**
   `LiveOutputCapture` is attached to the running block. After each parser advance it records rows
   whose absolute grid id is at or after the capture cursor, skips the alternate screen, and
   catches scrolls that produced no line feed (`CSI S`, scroll regions) from the history tail.
   Rows are buffered up to 256 lines and handed to the writer in one message.
5. **The store's line space is the block's output sequence, not grid coordinates.** A resize or a
   trusted `OSC 133;C` boundary re-anchors the grid filter, but the logical counter
   (`next_logical`) keeps increasing. The writer also de-duplicates overlapping appends by
   `(start_line, line_count)`, so a redraw or a re-anchor can never renumber fresh rows into what
   the writer believes are already-stored rows.
6. **A durable block keeps a bounded preview, not its body.** `BlockRecord` gains
   `output_durable` and `output_preview_start`; `output_start_line` stays the first line the store
   can serve. Completion writes every remaining row, finalizes the block, and replaces `output`
   with the last 512 rows. That preview is an immediate first paint and a cheap copy/selection
   source; it is explicitly not a truncation, so `output_truncated_before` remains false unless the
   store really lost a prefix. `reflow_output_to_columns` refuses durable blocks: their rows were
   stored at their physical width, and re-wrapping only the preview would desynchronize it from the
   body.
7. **The UI pages through the existing virtual timeline.** `TimelineOutputStorage` becomes an enum
   of in-memory and paged sources. The paged source reports the full `total_lines − start_line`
   height, serves rows from the resident preview, and asks the store's page cache for everything
   else. The existing 24-line virtual items are unchanged. A row that is not cached renders a
   “Loading history…” placeholder and enqueues a background read; the workspace tick calls
   `OutputStore::take_updates()` and repaints exactly once per landed batch. No SQLite call runs on
   the GPUI thread and no timer polls every pane.
8. **Selection and filtering are bounded to resident rows this iteration.** Filtering a million
   stored rows on the UI thread would reintroduce the stall the store exists to prevent. Filtered
   views therefore use the preview (`resident_arc`) and record the preview's start line; clearing
   the filter rebuilds the paged source. A range API that streams stored chunks through the filter
   is deferred, and the limitation is stated in the report rather than disguised.
9. **The topology archive keeps metadata only.** `persisted_snapshot` writes no `output` for a
   durable block and no plain cache. A one-time migration imports every pre-store block into
   SQLite, and it runs for dormant tabs at restore as well as for the activated tab; otherwise a
   restart would keep the 26 MB archive alive until every tab had been visited. A failed import
   leaves the block's in-memory output untouched, so an unavailable database loses nothing.
10. **Quota is a disk policy, and every failure is fail-open.** Defaults are 2 GiB and 10 000
    blocks; pruning drops the oldest blocks and their chunks, and `stored_from_line` plus
    `output_start_line` let the UI show an honest truncated prefix. A corrupt payload, an unknown
    encoding, a closed database or a full disk leaves `is_enabled()` false or the chunk missing;
    sessions then keep their previous in-memory behavior instead of failing the command.
11. **The global grid budget is fair and rebalanced by delta.** The ceiling rises to 12 000 000
    cells (≈288 MiB at the 24-byte `Cell`) and is divided by the number of live surfaces. Each
    surface computes its fair history from that share and the screen rows, then reserves or
    releases only the difference when another surface appears or disappears. Releasing the whole
    reservation first would let a concurrent pane take the cells and leave this one at zero — the
    original starvation bug. Shrinking is skipped while a block is running so visible output is
    never discarded mid-command; growth is always allowed.
12. **The footprint parser accepts both macOS shapes.** `parse_footprint_bytes` recognises
    `Physical footprint:` and the macOS 27 header `… Footprint: 276 MB (16384 bytes per page)`,
    still rejects the `(peak)` line, and reads only the alphabetic unit characters. This restores
    the pressure monitor that ADR 0034 added.

## Consequences

- Long output is no longer limited by the heap or by `blocks.max_total_output_bytes`. Completed
  output is read from disk in 256-line pages and the heap holds a 512-line preview plus the 32 MiB
  page cache.
- `open-sessions.json` no longer grows with output. On the measured profile the one-time migration
  imported 182 durable blocks and 737 650 lines into a 2.3 MB database (plus the WAL), and the JSON
  fell from 26 MB to 544 KB with zero output bytes. The database passed `PRAGMA integrity_check`.
- Restoring a workspace still touches the database for every dormant block that predates the
  store, so the first start after the upgrade does one import pass. Subsequent starts see
  `output_durable` and skip it.
- Scrolling a durable block is asynchronous: a cold chunk paints a placeholder for at most one
  reader round-trip. The preview makes the tail (the part a user usually looks at) immediate.
- A hard crash can lose at most the last <256-row capture buffer; a clean quit flushes it and the
  next start marks any block still `running` as `interrupted`. The rows already committed remain
  readable.
- The store is a new on-disk artifact with its own quota. Deleting `output.sqlite3` loses historical
  output but not the session topology, command history or live terminals; the blocks then show
  their resident preview.
- The terminal grid is still bounded, but the bound is now fair: five wide panes all get scrollback
  instead of the first two starving the rest. Raising the cell ceiling to 12 M is a transition
  measure while the live grid remains the only scrollback buffer; the durable store is the long-term
  owner of history.
- A durable block cannot be reflowed by `reflow_output_to_columns`; each chunk remembers the
  physical width it was captured at. This is a deliberate trade: correct rows at the cost of the
  eager reflow that legacy in-memory blocks still support.
- Selection/copy over a durable block only sees resident rows for now (decision 8). This is the
  main visible limitation of the iteration.

## Rejected alternatives

- **Keep full output in `BlockRecord` and page only from memory.** It would preserve today's
  behavior but not fix the 26 MB archive or the restore cost; ADR 0034 already showed the heap
  ceiling is the limit that matters.
- **Store output as JSON in SQLite.** It would have avoided a codec, but it re-states every style
  field per run and would triple the disk size for no benefit; the custom codec is small enough to
  audit and is covered by round-trip, CRC and corruption tests.
- **Read SQLite synchronously from the timeline.** It would make scrolling correct and block the
  frame; a cold 256-line chunk can take milliseconds, which is exactly the budget the virtual
  timeline protects.
- **Raise the global cell budget without a fair split.** The measured starvation came from the
  allocation order, not from the number four million; a bigger ceiling only moves the point at
  which the last pane gets zero.
- **Reuse `history.sqlite3`.** FTS triggers and a short-row retention policy would have to coexist
  with multi-megabyte blobs, and a history purge would silently take terminal output with it.
