# Working document: iteration 168 — honest scroll geometry and bounded memory

> Document status: closed
> Started: 2026-12-12 · Last updated: 2026-12-12
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | The timeline scrollbar must stop shrinking while the terminal is idle | After a command finishes, the item count and the thumb stay fixed for at least 30 s of idle time; a 60 000-line `seq` reports 60 002 items, not ~107 000 | done | `tmp/visual-168-comp2` (item_count 60 002 at completion, stable), unit test `trim_base_matches_evicted_rows_for_a_long_stream` |
| 2 | Scrolling a long log must not teleport | The item count at completion equals the real line count; the scroll anchor survives the running→completed transition with an identity remap; no blank rows appear between real rows | done | `tmp/visual-168-comp2`; `live_capture_archives_the_head_of_a_long_block` |
| 3 | A block longer than the engine ring must keep its full body | Every logical row of a 3 000-line block is served by the durable store after the ring kept only 200 rows | done | `live_capture_archives_the_head_of_a_long_block` |
| 4 | Memory must not grow to ~1.5 GB on a normal session | The durable output store is enabled again on an archive written before the 156D colour encoding, so completed blocks keep a bounded preview instead of full output; `footprint` stays in the low hundreds of MB | done | `footprint` 1694 MB → bounded run; `legacy_migration` test; `heap` attribution |
| 5 | The disk store must not wear the disk or add scroll latency | One compressed insert per 256-line chunk, no chunk rewrite; WAL + `synchronous=NORMAL`; non-blocking reads deduplicated per chunk; per-pane scene caches 8 + 6 MiB | done | source audit of `writer_loop`/`write_chunk`/`line`; cache constants |
| 6 | Documentation and verification | Working document, CHANGELOG, ADR, report passing `check_report.py`, local gate | in progress | — |

## 2. Initial repository state

- Branch and commit at start: `main` at `6f6767a` (iteration 167).
- Uncommitted changes at start: none.
- Live application under analysis: `/Applications/Nexus Terminal.app` PID 45415, launched 04:55,
  `phys_footprint` 1694 MB after ~1 h 42 m; `heap` shows 16 259 827 live malloc nodes
  (1.63 GB) with an average size of 102 B. `leaks` finds only 327 leaks / 12.7 KB, so the memory
  is retained by live structures, not lost pointers.
- The same app's pane samples never exceed `virtual_items=13 785`, so the 1.6 GB is not the
  timeline item list alone.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-session/src/ghostty_surface.rs` | Ghostty VT surface, block anchors, scrollback trim accounting, durable capture | Fix the trim-base double count; stream history rows into the output store while a block runs; make the write chunk fit the history ring | unit tests, harness item count |
| `crates/nexus-ui/src/pane.rs` | Timeline virtual model, scrollbar geometry, paged output storage | Keep the virtual item count equal to the real logical lines; consume the durable prefix | harness item count, visual scroll |
| `crates/nexus-output-store/src/lib.rs` | Durable output store (SQLite, chunked) | Read-only unless the capture needs a different append contract | store tests |
| `crates/nexus-session/src/session.rs` | Completion freeze: append the tail, finish the block, freeze the preview | `append_from = max(frame_start, captured)` now skips the live-captured prefix | session tests |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | The scrollbar shrinks because the timeline item count keeps growing while idle | Log the model composition (`item_count`, per-block `output.len()`) after a command | rejected (growth is at completion, not while idle) | The item count jumped from 72 690 to 105 641 exactly when the block completed |
| H2 | The inflated item count comes from a duplicate block or a second copy of the output | Per-block composition log with one `seq 1 60000` command | rejected | One block, `output.len() = 106 952` for 60 000 lines — the block itself is inflated |
| H3 | The ghostty trim base double-counts page evictions, so absolute row ids and `output_total_lines` inflate | Unit test writing 60 000 rows in 5 000-line batches; print `trimmed_total` per chunk | confirmed | At the ring cap one chunk evicted 592 rows while history shrank by 336; `history_before + appended - history_after` counted 928. `trimmed_total` reached 79 120 for 60 001 rows |
| H4 | A block longer than the ring loses its head because the ghostty path never feeds the durable store | Unit test with a 200-row ring and a 3 000-line block; ask the store for line 0 | confirmed | `capture_progress` returned `None`; only the completion tail was archived, so the timeline painted the gap as blank rows |
| H5 | A write chunk larger than the ring evicts rows it just wrote before the capture can read them | Adaptive chunk = min(256, ring/2) with a small-ring test | confirmed | With a 200-row ring a 256-line chunk lost the first rows; the adaptive chunk keeps them |
| H6 | The 1.6 GB is retained block output because the durable store is disabled | `lsof` on the live GUI/daemon for `output.sqlite3`; open a copy of the production DB through `OutputStore::open` and print `status()` | confirmed | Neither process has the DB open; the store disables itself with "uses the old color encoding (nexus-binary-deflate/1)". With 7 panes × a 128 MiB frozen-output budget, full outputs are retained in memory |
| H7 | The store stopped working when the client/server split made the daemon the writer | Compare the fresh-HOME release run (store opens, WAL written) with the real archive (no DB fd in either process) | confirmed | The code path works; the archive written before 156D makes `legacy_encoding_hint` disable the store in both processes, and the daemon's stderr is not in any log, so the fallback was silent |

### Reference implementations

- Warp keeps one bounded `GridStorage` per block and truncates finished rows with an explicit
  marker (`crates/warp_terminal/src/model/blockgrid.rs`); there is no second text copy.
- Rex renders straight from the `libghostty` grid and has no per-line copy outside the engine.

Nexus now matches the shape: live grid, durable cold copy, 192-row preview, bounded scene caches.

## 5. Work plan

- [x] Step 1 — Reproduce the inflated item count in the visual harness and identify the single block that owns it.
- [x] Step 2 — Fix the trim accounting in `write_tracked`; add a unit test that writes 60 000 rows.
- [x] Step 3 — Add a ghostty live capture that streams history rows into the durable store; test a block larger than the ring.
- [x] Step 4 — Verify the harness reports the real line count and a stable item count at completion.
- [x] Step 5 — Attribute the 1.6 GB footprint and bound the dominant allocation site (legacy store migration + 192-row preview + per-pane cache budgets).
- [x] Step 6 — Harness check with the real legacy archive: 60 002 items, 60 000/60 000 stored rows, 169 MB footprint.
- [x] Step 7 — Documentation (working doc, CHANGELOG, ADRs), report, gate and both packages.

## 6. Verification log

| Date | Check | Result | Notes |
|---|---|---|---|
| 2026-12-12 | `cargo test -p nexus-session --lib --features vt-ghostty ghostty_surface::tests` | passed (19) | includes the two new tests |
| 2026-12-12 | Harness `seq 1 60000` (`tmp/visual-168-comp2`) | passed | item count 60 002 at completion (was 106 954) |
| 2026-12-12 | `footprint` on the live 1.7 GB app | recorded | 1627 MB in Malloc Small, 16.2 M nodes; node count stable over 60 s, so the memory is retained, not actively leaking |
| 2026-12-12 | macOS package `./scripts/package-macos.sh` | passed | `PKG=0`, 19 checks |
| 2026-12-12 | Windows package via SSH on `fc49a16` | passed | `WINPKG=0`, 16 checks |
| 2026-12-12 | `footprint` on Rex (Swift, libghostty) PID 5749 | recorded | 145 MB, 492 k nodes — reference for the target footprint |
| 2026-12-12 | Harness `seq 1 60000` with the legacy archive seeded (`tmp/visual-168-legacy1`, `tmp/visual-168-legacy2`, `tmp/visual-168-legacy3`) | passed | store migrated to `nexus-binary-deflate/2`, block completed with 60 000/60 000 stored lines, footprint 169 MB during the run |

## 7. Step log

- 2026-12-12 — Reproduced the completion jump in `tmp/visual-168-comp1`: one block claimed
  106 952 rows for a 60 000-line `seq`. Root cause: `write_tracked` added the history delta on
  top of the tracked-row delta, double-counting page evictions and inflating `trimmed_total`.
- 2026-12-12 — Fixed the trim accounting and made the write chunk fit the history ring. A
  60 000-line block now reports 60 000 logical rows and the harness model ends at 60 002 items.
- 2026-12-12 — Added `GhosttyLiveCapture`: history rows are streamed to the durable store as
  they scroll off, so a block longer than the ring keeps its head. The completion path appends
  only the screen tail and freezes the durable preview.
- 2026-12-12 — Found the 1.6 GB: the durable store was disabled on the live archive because it
  still held `nexus-binary-deflate/1` chunks from before iteration 156D. Every completed block
  therefore kept its full output (128 MiB per pane, seven panes). The store now migrates legacy
  chunks in place instead of disabling itself.
