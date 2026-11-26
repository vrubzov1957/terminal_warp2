# Iteration 144 report: durable block output in SQLite with on-demand paging

**Project:** Nexus Terminal · **Date:** 2026-11-26 · **Working document:** `docs/working/nexus-terminal-iteration-144-working.md`

## Status

**PARTIAL**

The two failures the recommendation is built on are fixed: completed output no longer lives in
the heap or in `open-sessions.json`, and the process-wide grid budget no longer starves the panes
that were opened last. Output is written to a separate SQLite database as it leaves the visible
grid and is paged back through the existing virtual timeline. The topology archive keeps metadata
only and the measured 26 MB profile became 544 KB.

What is not finished: the end-to-end acceptance run from §10 (five tabs × 200 columns × 1 million
lines, steady-state footprint ≤512 MiB, scroll-to-top <250 ms after warm-up) was not executed on a
live build, there is no explicit read-ahead for the next chunk, and selection/filter over a durable
block is still bounded to the resident preview. Those are listed under “Not done and limitations”.

## What was done

1. **A separate durable store — done.** New crate `nexus-output-store` opens `output.sqlite3`
   (WAL, `synchronous=NORMAL`, `busy_timeout=2000`, `foreign_keys=ON`, schema version 1). Two
   tables: `output_block` (command, cwd, status, timing, exit code, `total_lines`, `stored_lines`,
   `stored_from_line`, `truncated_before`) and `output_chunk` (`start_line`, `line_count`,
   `columns`, `encoding`, `payload`, `payload_crc`), with indexes by `(block_id, start_line)` and
   creation time. Evidence: `crates/nexus-output-store/src/lib.rs`; tests
   `completed_block_pages_every_line_after_the_writer_commits`,
   `a_reopened_store_serves_previously_written_rows`.
2. **A compact, validated chunk codec — done.** `nexus-binary-deflate/1` writes a length-prefixed
   record per styled run and deflates the body; the decoder has a 64 MiB decompressed ceiling and
   rejects unknown style flags, out-of-range lengths and invalid UTF-8. CRC32 is checked before
   decoding. A corrupt payload is reported as a missing chunk, never as wrong text. Evidence:
   `crates/nexus-output-store/src/codec.rs`; test
   `corrupt_payload_is_reported_missing_instead_of_panicking`.
3. **Background writer and reader — done.** The writer thread owns the only write connection and
   commits 256-line chunks; `append_rows`/`finish_block` use blocking `send` for backpressure while
   the writer de-duplicates overlapping appends. The reader owns the only read connection and runs
   behind a 512-message queue with a 32 MiB LRU page cache. `line()` is a cache hit or `None`; a
   miss is queued and `take_updates()` reports a landed batch. No SQLite call happens on the GPUI
   thread. Evidence: `OutputStore::{append_rows,finish_block,line,take_updates}`.
4. **Live capture at the moment a row leaves the grid — done.** `LiveOutputCapture` follows each
   parser advance, skips the alternate screen, only accepts rows at/after the block anchor and the
   capture cursor, and uses the post-scroll history tail to catch scrolls without a line feed
   (`CSI S`, scroll regions). Rows are buffered up to 256 lines. Evidence:
   `live_capture_writes_every_scrolled_row_before_the_ring_rotates`.
5. **Monotone logical numbering across re-anchor — done.** Resize and trusted `OSC 133;C` move the
   absolute filter window but keep `next_logical` increasing, because the store's line space is the
   block's output sequence, not grid coordinates. The first paging integration test caught the
   opposite behavior: after a re-anchor the writer treated fresh rows as already stored and the
   chunk never completed. Evidence: `LiveOutputCapture::reanchor`, `push_line`;
   `paged_storage_loads_non_preview_rows_from_the_installed_store`.
6. **Durable metadata and a bounded preview — done.** `BlockRecord` gains `output_durable` and
   `output_preview_start` (both `serde(default)`). `set_durable_output` keeps the last 512 rows,
   marks the body durable and leaves `output_truncated_before` false because the preview is not a
   truncation. `output_end_line` uses `output_total_lines` for durable blocks, and
   `reflow_output_to_columns` refuses them because chunks remember their physical width. Evidence:
   `crates/nexus-domain/src/block.rs`; tests
   `durable_record_keeps_preview_separate_from_the_stored_start`,
   `durable_record_can_start_at_a_later_line_after_quota_loss`.
7. **Completion goes through the store — done.** `Session::freeze_surface_output` flushes the
   remaining captured rows into the same block, writes the final metadata and calls
   `ProjectionEngine::freeze_durable_output`. The projection gains `block_record()` and a shared
   `freeze_with` helper; the old `freeze_completed_output` path remains for in-memory blocks when
   the store is unavailable. Evidence: `crates/nexus-session/src/session.rs`,
   `crates/nexus-terminal/src/projection.rs`.
8. **Paged timeline with placeholders — done.** `TimelineOutputStorage` is now
   `InMemory`/`Paged`. A paged source reports its full height, serves the resident preview and loads
   everything else through the page cache. The 24-line virtual item renders a “Loading history…”
   placeholder for an absent row and the workspace repaints when a batch lands. Filtering and
   selection use `resident_arc()` instead of materializing the block. Evidence:
   `crates/nexus-ui/src/pane.rs`; tests
   `paged_storage_exposes_the_full_height_and_serves_the_resident_preview`,
   `paged_storage_respects_a_durable_start_offset`,
   `paged_storage_loads_non_preview_rows_from_the_installed_store`.
9. **Archive without output, one-time import for every tab — done.** `persisted_snapshot` writes no
   `output` and no plain cache for durable blocks. At restore, `migrate_snapshot_output_to_store`
   runs for all persisted tabs, including dormant ones, and imports a block only if the database
   accepts it; a failed import leaves the in-memory output untouched. Evidence:
   `crates/nexus-ui/src/pane.rs::migrate_restored_output_to_store`,
   `crates/nexus-ui/src/workspace.rs`.
10. **Disk quota, retention and fail-open — done.** Defaults are 2 GiB / 10 000 blocks; pruning
    removes the oldest blocks and their chunks. `stored_from_line` plus `output_start_line` express
    a real lost prefix. A missing/corrupt database, an unknown encoding or an exhausted quota
    disables the store or hides one chunk; commands keep running with the old in-memory path.
    Evidence: `quota_pruning_drops_the_oldest_block`, `OutputStore::is_enabled`.
11. **Fair grid budget and rebalance — done.** The process ceiling rises to 12 000 000 cells and is
    divided by the number of live surfaces. Each surface computes its fair history from its share
    and screen rows and reserves/releases only the delta when the surface count changes; releasing
    the whole claim first let a concurrent pane take the cells and starve this one. Shrinking is
    deferred while a block runs. Evidence: `five_wide_panes_all_get_scrollback_instead_of_the_last_three_getting_zero`,
    `grid_stats_report_capacity_not_just_columns`.
12. **macOS 27 footprint parser — done.** Both `Physical footprint:` and the macOS 27
    `… Footprint: 276 MB (16384 bytes per page)` header are accepted; the `(peak)` line is still
    rejected and only the alphabetic unit is consumed. Evidence:
    `footprint_parser_reads_the_current_line_not_the_peak`.
13. **Diagnostics — done.** The snapshot gains an `output_store` section (installed, enabled, path,
    database bytes, stored blocks/lines, cache bytes/hits/misses, pending writes, last error) and
    per-pane `grid_history_limit` / `grid_budget_share_cells`. Evidence:
    `crates/nexus-ui/src/diagnostics.rs`.
14. **Lifecycle — done.** `nexus-app` installs the global store before any window exists and calls
    `flush_global()` after the event loop returns, so the last <256-row capture buffer is not lost
    on quit. Evidence: `crates/nexus-app/src/main.rs`.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-output-store/` | new | SQLite schema, writer/reader threads, chunk cache, quota, global install, fail-open behavior |
| `crates/nexus-output-store/src/codec.rs` | new | `nexus-binary-deflate/1` run codec, deflate, CRC32, bounds checks |
| `crates/nexus-output-store/src/tests.rs` | new | paging, reopen, corruption, quota tests |
| `Cargo.toml`, `Cargo.lock` | modified | register the crate and its dependencies; root lock refreshed from the generated lock |
| `crates/nexus-domain/src/block.rs` | modified | durable/preview fields, `set_durable_output`, durable-aware tail/reflow/end-line |
| `crates/nexus-session/Cargo.toml` | modified | depend on the store |
| `crates/nexus-session/src/terminal_surface.rs` | modified | fair 12 M-cell budget + delta rebalance, `LiveOutputCapture`, capture-aware scroll measurement |
| `crates/nexus-session/src/session.rs` | modified | completion writes remaining rows, finalizes metadata, freezes a 512-line preview |
| `crates/nexus-terminal/src/projection.rs` | modified | `freeze_durable_output`, shared `freeze_with`, `block_record` |
| `crates/nexus-ui/Cargo.toml` | modified | depend on the store; `tempfile` dev-dependency |
| `crates/nexus-ui/src/pane.rs` | modified | paged `TimelineOutputStorage`, placeholders, filter/selection bounds, archive migration, durable-aware snapshot/diff |
| `crates/nexus-ui/src/workspace.rs` | modified | migrate every restored tab, repaint once per landed store batch |
| `crates/nexus-ui/src/diagnostics.rs` | modified | `output_store` section and grid budget fields |
| `crates/nexus-app/Cargo.toml`, `crates/nexus-app/src/main.rs` | modified | install the global store, flush on exit |
| `crates/nexus-platform-memory/src/lib.rs` | modified | macOS 27 `Footprint:` parser with test |
| `scripts/static-validate.py` | modified | terminal-core contract accepts the multi-line capture call |
| `docs/adr/0035-durable-output-store-and-paging.md` | new | decisions, consequences, rejected alternatives |
| `CHANGELOG.md` | modified | iteration 144 entry |

## Key decisions

- A separate `output.sqlite3` rather than a table in `history.sqlite3` — command history has FTS
  triggers and short rows; output has multi-megabyte chunks and a different retention policy. ADR
  0035 decision 1.
- A custom run codec + deflate + CRC32 rather than JSON or `postcard` — small, versioned and
  explicitly bounds-checked; no new dependency beyond `flate2`/`crc32fast`. ADR 0035 decision 3.
- 256-line chunks and the existing 24-line virtual items — the UI already pages by item, so the
  store's chunk size only has to amortize SQLite overhead. ADR 0035 decision 3/7.
- A 512-line preview rather than an empty body — the tail is what a user reads and copies; the
  preview makes the first paint immediate. ADR 0035 decision 6.
- Delta rebalance of a 12 M-cell budget rather than a bigger fixed per-pane limit — the starvation
  was caused by allocation order. ADR 0035 decision 11.
- No SQLite on the GPUI thread, including filter and selection — a cold chunk read is milliseconds,
  which is exactly the frame budget the virtual timeline protects. ADR 0035 decision 8.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `scripts/cargo-nexus.sh build --release -p nexus-app` | passed | final binary built on pinned 1.99.1 |
| `scripts/cargo-nexus.sh test --workspace` | passed | **749 passed, 0 failed**, 61 suites |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | passed | one `must_use` finding fixed in the store |
| `scripts/cargo-nexus.sh fmt --all --check` | passed | no formatting drift |
| `python3 scripts/static-validate.py` | passed | “126990 files; workspace manifest c383fdf51cf1” |
| isolated `HOME` run, `target/release/nexus-terminal`, 45 s | passed | app stayed alive, exited on SIGTERM, RSS ≈247 MB; no panic or store error |
| `sqlite3 output.sqlite3 'PRAGMA integrity_check; …'` | passed | `ok`; 182 blocks, 737 650 stored lines, 532 chunks / 1.56 MB payload |
| `jq` on the migrated archive | passed | 182 durable blocks, 0 serialized output rows, 544 KB |
| `python3 …/check_report.py docs/iteration_reports/nexus-terminal-iteration-144-report.md` | see below | report self-check |

**Pre-existing errors** (verified on the base commit): none observed in the exercised crates.

**Fixed errors and their regression tests:**
- Completed output lived in the heap and in JSON — durable store + preview (domain and store tests).
- Capture lost rows when a resize re-anchored a block — monotone `next_logical` and writer
  de-duplication; `paged_storage_loads_non_preview_rows_from_the_installed_store`.
- A pane opened third got zero scrollback — fair share + delta rebalance;
  `five_wide_panes_all_get_scrollback_instead_of_the_last_three_getting_zero`.
- macOS 27 disabled memory monitoring — dual-format parser;
  `footprint_parser_reads_the_current_line_not_the_peak`.
- `stored_lines` used `start_line + count` instead of the chunk's own line count, which overstated a
  block whose first chunk was pruned; it now sums real counts.
- The dormant-tab migration was missing, so the first run only freed the active tab (53 blocks / 2 158
  lines). Running it for every persisted tab imported the full archive (182 blocks / 737 650 lines).

## Commands

```bash
# build and tests (pinned toolchain)
export PATH="$(dirname "$(rustup which cargo)"):$PATH"
scripts/cargo-nexus.sh build --release -p nexus-app
scripts/cargo-nexus.sh test --workspace

# gates
scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
scripts/cargo-nexus.sh fmt --all --check
python3 scripts/static-validate.py
```

**Manual verification (final binary):**
1. Copy the real data directory into an isolated `HOME` and start `target/release/nexus-terminal`.
2. Confirm `output.sqlite3` appears, `PRAGMA integrity_check` is `ok`, and `open-sessions.json`
   drops from 26 MB to ~544 KB with zero `output` arrays.
3. Re-run a long-output command; the block shows its tail immediately and older rows paint after a
   short “Loading history…” placeholder while scrolling up.
4. Resize a pane during a running command; the capture must continue (no lost tail, no duplicate
   rows after re-anchor).
5. Open five wide panes and run output in each; every pane keeps scrollback instead of the first
   two taking the budget.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Live 1M-line × 5 tabs acceptance and ≤512 MiB footprint soak | The store path is tested with 300–2 000 lines; a million-line live run needs a long dedicated soak | recommendation §10; report verification above |
| Explicit read-ahead of the next chunk | Only visible rows are requested; scrolling to a cold region shows the placeholder until the reader lands | `TimelineOutputStorage::get`, `render_timeline_virtual_loading_line` |
| Streaming selection/filter over stored chunks | Filtering a million rows on the UI thread would reintroduce the stall; now bounded to the preview with no extra indicator | `resident_arc` path in `pane.rs`; ADR 0035 decision 8 |
| Eager reflow of durable output | Chunks store rows at their captured physical width; reflowing only the preview would desynchronize it | `BlockRecord::reflow_output_to_columns` |
| Hard-crash loss of the last capture batch | The capture buffer holds up to 256 rows in memory; a clean quit flushes it (`flush_global`), a crash can lose one batch. The next open marks `running` blocks `interrupted` | `writer_loop` startup `UPDATE`, `flush_global` |
| Search over stored output (the recommendation's phase 3) | Deliberately out of this iteration | recommendation §8 (`FTS5/plain-text по чанкам`) |

## Notes for the next iteration

- Run the §10 soak on a live build. The remaining footprint is dominated by the alacritty grid,
  not by block output; the 12 M-cell ceiling is the number to verify against the 512 MiB target.
- Add read-ahead (`ensure_chunk(n+1)`) when a chunk is served, and an explicit “history is being
  loaded” affordance in the block footer if the placeholder alone is not enough.
- A range API for selection/search is the next natural step: stream chunks through the filter on
  the background reader and return matched line indexes, instead of materializing rows on the UI
  thread.
- The startup migration blocks the first window while it imports a pre-store archive. On the measured
  profile it is a one-time pass; if the archive grows, move it behind a progress task.
- `block_id` is the stable key across restarts, so the store can later be joined with command
  history for cross-session output search without re-keying.
