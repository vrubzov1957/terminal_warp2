# Iteration 168 report: honest scroll geometry and a working durable archive

**Project:** Nexus Terminal · **Date:** 2026-12-12 · **Working document:**
`docs/working/nexus-terminal-iteration-168-working.md`

## Status

**SUCCESS**

The scrollbar no longer reports a phantom content height, a block longer than the scrollback ring
keeps its full body, and the durable output store works again on archives written before the 156D
colour encoding. The last item was the actual source of the ~1.6 GB footprint: with the store
disabled, every completed block kept its full output in memory (128 MiB budget per pane, seven
panes). The fixed build was measured at 169 MB during a 60 000-line `seq` with the real archive
seeded, against 1694 MB for the running release app.

## What was done

1. **The trim base no longer counts page evictions twice — done.** `write_tracked` computed the
   evicted rows as `history_before + tracked_delta - history_after`. The tracked bottom-row delta
   already is the eviction count, and the engine also evicts whole pages, so every page eviction
   was counted twice. A 60 000-line `seq` advanced `trimmed_total` to 79 120 and the completed
   block claimed 106 952 logical rows. The tracked delta is now the only trim authority, with the
   history delta used only when the tracked row itself was evicted. Evidence: the same command now
   reports 60 002 items (`tmp/visual-168-comp2`, `tmp/visual-168-legacy1`) and the unit test
   `trim_base_matches_evicted_rows_for_a_long_stream` asserts
   `trimmed_total + total_rows ≈ written + 1` for 60 000 rows.
2. **The scroll position no longer jumps at completion — done.** With exact absolute row ids the
   running→completed transition changes the item count by the real delta instead of ~45 000
   phantom rows, so the identity scroll remap has a small correct value. The item count at
   completion is stable: 60 002 before and after the block is frozen.
3. **A block longer than the ring keeps its head — done.** The ghostty path never fed the durable
   store while a command ran (`capture_progress` returned `None`), so completion could freeze only
   the engine tail and the timeline painted the gap as blank rows. `GhosttyLiveCapture` now
   streams every history row into the store as it scrolls off, in chunks that never exceed half
   the history ring, and flushes before the completion path queues its `Append`. Evidence: the
   unit test `live_capture_archives_the_head_of_a_long_block` (3 000 lines through a 200-row ring)
   and the real archive: block `seq 1 60000` stored 60 000/60 000 lines from line 0 with 235
   chunks, `truncated_before=0`.
4. **A pre-156D archive no longer disables the store — done.** The live GUI and the daemon had no
   `output.sqlite3` file descriptor: `OutputStore::open` found `nexus-binary-deflate/1` chunks and
   disabled the whole store, silently falling back to full in-memory output. `open` now migrates
   legacy chunks in place in one `BEGIN IMMEDIATE` transaction and logs how many it rewrote;
   chunks the current decoder cannot read are dropped. Evidence: the production archive copy went
   from 2 524 version-1 chunks to 2 524 version-2 chunks in 0.5 s, the real app run migrated the
   seeded archive, and `a_legacy_chunk_does_not_disable_the_store` pins the behaviour.
5. **The resident preview is bounded to what the UI materializes — done.** The durable preview was
   512 rows per block while the timeline materializes at most 192 lines of one block. It is now
   192 rows, so 500 retained blocks per pane cannot multiply into a large hidden copy.
6. **Per-pane scene caches were sized for one pane, not seven — done.** The terminal source and
   paint caches are per `TimelineViewportPipeline`, so 24 + 16 MiB per pane allowed ~280 MiB of
   scene copies across seven panes while the visible window is ~40 rows. They are now 8 + 6 MiB,
   which still keeps ~35 chunks (~840 rows) of scroll-back shaping; older rows page from the
   durable store. Evidence: the cache constants and the visible-window math in `pane.rs`.
7. **Stored block metadata is correct for blocks that start at line 0 — done.** `stored_from_line`
   used `stored_from_line = 0` as the "first chunk" test, which treated a real 0 start as unset and
   recorded 256. The test is now `stored_lines = 0`, so both a 0-start block and a 55 000-start
   block keep their true start.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-session/src/ghostty_surface.rs` | modified | Trim accounting fixed; `GhosttyLiveCapture`; adaptive write chunk; capture hooks in begin/reanchor/resize/finish; two unit tests |
| `crates/nexus-session/src/session.rs` | modified | Completion passes a store-complete truncation flag; durable preview lowered to 192 rows |
| `crates/nexus-output-store/src/lib.rs` | modified | In-place legacy chunk migration on open; `stored_from_line` first-chunk fix |
| `crates/nexus-output-store/tests/legacy_migration.rs` | new | Regression test: a legacy chunk must not disable the store |
| `crates/nexus-ui/src/pane.rs` | modified | Temporary model-composition log removed; per-pane scene cache budgets lowered to 8 + 6 MiB |
| `docs/adr/0081-tracked-row-delta-is-the-trim-authority.md` | new | Trim accounting decision |
| `docs/adr/0082-durable-store-migrates-legacy-chunks.md` | new | Store migration and ghostty live capture decision |
| `scripts/static-validate.py` | modified | Iteration-168 markers |
| `CHANGELOG.md` | modified | Iteration-168 entry |
| `docs/working/nexus-terminal-iteration-168-working.md` | new | Iteration memory |
| `docs/iteration_reports/nexus-terminal-iteration-168-report.md` | new | This report |

## Key decisions

- The tracked bottom-row delta is the only scrollback trim authority; the history delta is used
  only when the tracked row was itself evicted — ADR-0081:
  `docs/adr/0081-tracked-row-delta-is-the-trim-authority.md`
- The durable store migrates legacy chunks in place instead of disabling itself, and the ghostty
  path streams rows into it while a block runs — ADR-0082:
  `docs/adr/0082-durable-store-migrates-legacy-chunks.md`

### Reference implementations

- **Warp** (`/Users/user/Dev/warp`, `crates/warp_terminal/src/model/blockgrid.rs`,
  `grid/grid_storage.rs`): a block owns one bounded `GridStorage` (`max_scroll_limit`) and a
  summary; finished blocks truncate unused rows and report `num_lines_truncated` with an explicit
  `...(truncated)...` marker instead of keeping a second text copy.
- **Rex** (Swift, `libghostty`): one terminal per pane, rendering straight from the engine grid;
  no per-line or per-cell copy outside the engine, and a 145 MB footprint after days of use.
- Nexus now follows the same shape: the ghostty grid is the live copy, the durable store is the
  cold copy, and the UI keeps a 192-row preview plus 8 + 6 MiB of scene chunks per pane.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo test -p nexus-session --lib --features vt-ghostty` | passed | 101 tests; includes both new ghostty tests |
| `cargo test -p nexus-output-store` | passed | 11 tests; includes the legacy migration test |
| `cargo test -p nexus-ui --lib --features lua-config` | passed | 310 tests |
| Disk-store audit (source review) | passed | 256-line compressed chunks inserted once, no rewrite; WAL + `synchronous=NORMAL`; non-blocking reads deduplicated per chunk; `flush_global` on quit |
| `cargo clippy -p nexus-session -p nexus-ui --lib --features "nexus-session/vt-ghostty,nexus-ui/lua-config" -- -D warnings` | passed | tests included |
| `./scripts/check.sh` | passed | `tmp/check-168b.log` |
| `python3 scripts/static-validate.py` | passed | 159840 files, workspace manifest `c1878e754050` |
| `python3 scripts/visual_test.py … --command 'seq 1 60000'` | passed | `tmp/visual-168-comp2`: 60 002 items, stable at completion |
| `python3 scripts/visual_test.py … --seed-file …output.sqlite3…` | passed | `tmp/visual-168-legacy1`, `tmp/visual-168-legacy2`: store migrated, 60 000/60 000 rows, `footprint` 169 MB during the run |
| `footprint 45415` (live release app, pre-fix) | recorded | 1694 MB, 16.2 M malloc nodes, stable over 60 s |
| `footprint 5749` (Rex reference) | recorded | 145 MB, 492 k nodes |
| `./scripts/package-macos.sh` | passed | `PKG=0`, `verify-package` 19 checks, `dist/Nexus-Terminal-macos-unsigned.zip` |
| Windows `./scripts/package-windows.sh` (via SSH, `main` @ `fc49a16`) | passed | `WINPKG=0`, `verify-package` 16 checks, `dist/Nexus-Terminal-windows-portable.zip` |

**Pre-existing errors** (existed before the iteration, verified on the base commit):

- The running release app already held 1694 MB with no `output.sqlite3` descriptor; the cause was
  the version-1 chunk guard, not this iteration.

**Fixed errors and their regression tests** (test failed before the fix):

- Inflated trim base and timeline item count — test `trim_base_matches_evicted_rows_for_a_long_stream`:
  `crates/nexus-session/src/ghostty_surface.rs`
- A block longer than the ring lost its head — test `live_capture_archives_the_head_of_a_long_block`:
  `crates/nexus-session/src/ghostty_surface.rs`
- A legacy chunk disabled the durable store — test `a_legacy_chunk_does_not_disable_the_store`:
  `crates/nexus-output-store/tests/legacy_migration.rs`

## Commands

```bash
# build the debug harness binary
NEXUS_LIBGHOSTTY_VT=1 ./scripts/cargo-nexus.sh build -p nexus-app \
  --features "visual-test-capture,vt-ghostty,lua-config"

# tests
cargo test -p nexus-output-store
NEXUS_LIBGHOSTTY_VT=1 ./scripts/cargo-nexus.sh test -p nexus-session --lib --features vt-ghostty
cargo test -p nexus-ui --lib --features lua-config

# gate and static validation
./scripts/check.sh
python3 scripts/static-validate.py

# visual and memory check with the real pre-156D archive
python3 scripts/visual_test.py --binary target/debug/nexus-terminal \
  --out tmp/visual-168-legacy2 \
  --seed-file "$HOME/Library/Application Support/dev.nexus.NexusTerminal/output.sqlite3=Library/Application Support/dev.nexus.NexusTerminal/output.sqlite3" \
  --command 'seq 1 60000' --command-startup-ms 7000 --wait 30 --quit-after-ms 100000 --keep-home
```

**Manual verification:**
1. Install the new package and start Nexus Terminal on a machine whose `output.sqlite3` predates
   156D.
2. Run `seq 1 60000`, wait for the prompt, then leave the window idle for 30 s.
3. The scrollbar thumb must not shrink after the command finishes, scrolling to the top must show
   `1` (not blank rows), and `footprint <pid>` must stay in the low hundreds of megabytes.

## Not done and limitations

none

## Notes for the next iteration

- The legacy migration runs synchronously inside `OutputStore::open`. The production archive
  (10.5 MB, 2 524 chunks) took 0.5 s; if an archive grows past a few hundred megabytes, move the
  migration to the writer thread and open the store in a "migrating" state so the first window is
  not blocked.
- `open-sessions.json` written before 156D still needs `scripts/migrate-terminal-colors` for the
  restored block colours. The app restored the session set in every run, so this was not observed
  to break restoration.
- The daemon writes warnings to stderr, which no log captures. A fail-open fallback as consequential
  as disabling the archive should be surfaced in the GUI (for example a diagnostics entry).
- The live 1.7 GB release app was measured for attribution and was not restarted with the fixed
  build; the fixed build is what the packages contain.
- Rex stays at 145 MB with 492 k nodes on the same `libghostty`; the remaining Nexus gap is the
  per-pane grid plus GPUI caches, not block output. A future measurement should compare the grid
  budget with Rex after a multi-pane session.
