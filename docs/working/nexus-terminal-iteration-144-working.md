# Working document: iteration 144 — durable block output, on-demand paging, fair grid budget

> Document status: complete
> Started: 2026-11-26 · Last updated: 2026-11-26
> This is the iteration's memory. After context compaction, re-read it in full and compare it with `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

The user asked to implement every recommendation from `tmp/NEXUS_OUTPUT_DB_PAGING_RECOMMENDATION_2026-11-26_RU.md` so long command output is never lost, is not kept in RAM/swap, and remains easy to scroll like in Warp, without exceeding the memory budget.

| # | Task item (recommendation §) | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | §2.1/§6 Phase 0 — fair global grid budget, never silently zero | 5 panes × 200 cols × 10k lines each get > 0 history; no pane is starved by creation order | done | `five_wide_panes_all_get_scrollback_instead_of_the_last_three_getting_zero`; `12_000_000` fair share in `terminal_surface.rs` |
| 2 | §2.4/§6 Phase 0 — fix macOS 27 footprint probe | `physical_footprint_bytes` is not `null` on macOS 27 output `Footprint: 276 MB`; parser test | done | `footprint_parser_reads_the_current_line_not_the_peak` (both formats) |
| 3 | §4.3/§5 — new `nexus-output-store` SQLite store (WAL, schema, chunk codec, CRC) | round-trip tests, CRC and format-version tests pass | done | 8 tests in `crates/nexus-output-store/src/tests.rs` |
| 4 | §4.5/§6 Phase 1 — completed output written to DB, only a preview stays in memory | `BlockRecord.output` holds ≤ preview lines for durable blocks; JSON has no output | done | `freeze_durable_output` → 512-line preview; `persisted_snapshot` skips durable output; domain tests |
| 5 | §4.6/§6 Phase 2 — capture rows as they enter scrollback, before the ring rotates | 1M-line stream produces every line in the store; no duplicates/loss | partial | capture implemented and tested at 300 lines (`live_capture_writes_every_scrolled_row_before_the_ring_rotates`); a live 1M-line stream was not exercised |
| 6 | §4.7 — UI paging from the store with chunk cache, placeholder and prefetch | completed durable block renders all lines; missing chunk shows a loading row and appears without a UI block | partial | paging + placeholder + 32 MiB cache done and tested (`paged_storage_*`); explicit read-ahead of the next chunk is not implemented |
| 7 | §4.7/§5 — UI selection/filter must not materialize a 1M-line block | selection/filter stay bounded (preview/cached range) with an explicit indicator | partial (bounded, no extra indicator) | `resident_arc` + `filter_query` path in `pane.rs`; limitation in ADR 0035 decision 8 |
| 8 | §4.8/§5 — JSON topology without output and migration of old archives | old archive imported once into the store; later `open-sessions.json` is small | done | dormant-tab migration in `workspace.rs`; measured 26 MB → 544 KB, 0 output bytes |
| 9 | §4.9 — quota, retention, fail-open, privacy | quota prunes oldest chunks; corrupt/missing DB leaves the app working | done | `quota_pruning_drops_the_oldest_block`, `corrupt_payload_is_reported_missing_instead_of_panicking`, `is_enabled()` fail-open |
| 10 | §7/§10 — acceptance tests, diagnostics, docs | store counters in diagnostics; ADR + CHANGELOG + report | done | `output_store` diagnostics section; ADR 0035; CHANGELOG; iteration report |

## 2. Initial repository state

- Branch and commit at start: `main` @ `9d7764e` (iteration 143).
- Uncommitted changes at start (`git status`): `?? .intent-data/sources/` (untracked user data; not touched).
- The recommendation document exists at `tmp/NEXUS_OUTPUT_DB_PAGING_RECOMMENDATION_2026-11-26_RU.md` (gitignored).
- `repo_recon.py`: Rust workspace, 28 crates, `target/` present from iteration 143.
- Pinned toolchain 1.99.1; `scripts/cargo-nexus.sh` must be used with the pinned toolchain bin first on `PATH`.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-output-store` (new) | durable styled-row storage | schema, codec, writer/reader threads, cache, quota | unit + integration tests |
| `crates/nexus-session/src/terminal_surface.rs` | authoritative grid | fair budget rebalance, live capture at scrollback | session tests + capture test |
| `crates/nexus-session/src/session.rs` | lifecycle worker | flush capture, write completed output to store, preview | session tests |
| `crates/nexus-terminal/src/projection.rs` | block snapshot | durable-output metadata and preview; retention by preview | projection tests |
| `crates/nexus-domain/src/block.rs` | `BlockRecord` | durable flags, preview offset, serde compatibility | block tests |
| `crates/nexus-ui/src/pane.rs` | timeline render | paged storage, chunk placeholders, filter/selection bounds | UI tests |
| `crates/nexus-ui/src/workspace.rs` | topology + tick | JSON without output, migration on restore, store update polling | UI tests |
| `crates/nexus-app/src/main.rs` | process lifecycle | install global store, flush on exit | build + manual |
| `crates/nexus-platform-memory/src/lib.rs` | footprint probe | macOS 27 parser | unit test |
| `crates/nexus-ui/src/diagnostics.rs` | snapshot | store stats | unit/manual |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | The 4M-cell global budget starves panes created later and is never rebalanced | Probe from iteration 143: 5 panes → 2 with history, 3 zero | confirmed | fair per-surface share + delta rebalance on surface count change |
| H2 | `footprint` output on macOS 27 has `Footprint:` not `Physical footprint:` | Run `footprint -p` and compare parser | confirmed | parse both formats |
| H3 | Completed output is kept as a full `Arc<Vec<StyledLine>>` and JSON copy | `ProjectionEngine::freeze_completed_output`, `persisted_snapshot` | confirmed | durable flag + preview + DB source |
| H4 | alacritty pushes a row to history only for scrolls starting at line 0 | `Grid::scroll_up` source | confirmed | capture every scroll position after each feed; skip alt |
| H5 | UI already virtualizes output in 24-line items | `TimelineVirtualModel` | confirmed | paging fits the existing chunk model |
| H6 | Changing the logical capture counter on resize makes the writer deduplicate new rows | First paging test: `state=Some(Loading)` forever after re-anchor | confirmed | `next_logical` is monotone across re-anchor; regression test passes |

## 5. Work plan

- [x] Step 1 — create `nexus-output-store` (codec, schema, writer/reader, cache, quota) + tests
- [x] Step 2 — durable metadata on `BlockRecord` and projection freeze API
- [x] Step 3 — session integration: write completed output, preview tail, fail-open
- [x] Step 4 — live scrollback capture in `terminal_surface`
- [x] Step 5 — fair grid budget rebalance and footprint probe fix
- [x] Step 6 — UI paged storage, placeholders, prefetch, bounded selection/filter
- [x] Step 7 — JSON without output, old-archive import, diagnostics
- [x] Step 8 — build, clippy, fmt, tests, static validation
- [x] Step 9 — ADR, CHANGELOG, iteration report

Markers: `[ ]` not started · `[~]` partial (state what remains) · `[x]` done

## 6. Decisions, risks, must-not-break

- Decision: add a separate `output.sqlite3` instead of extending `history.sqlite3`. Command history has FTS triggers and short rows; mixing megabyte chunks into it would couple unrelated retention. ADR: `docs/adr/0035-durable-output-store-and-paging.md`.
- Decision: chunk format is a small custom binary encoder + deflate + CRC32, not `postcard`/JSON. It keeps the dependency surface at `flate2`/`crc32fast` (already in the lock file) and lets the decoder validate bounds explicitly.
- Decision: keep a bounded preview (last 512 lines) in memory for instant first paint, while older rows are loaded from SQLite on demand.
- Decision: paging is driven by the existing 24-line virtual items; a missing chunk renders a placeholder row and enqueues a background read. No SQLite call on the GPUI thread.
- Decision: the global grid budget becomes 12 000 000 cells divided fairly per live surface, rebalanced by delta on create/destroy. Shrink is skipped while a block runs.
- Risk: a misaligned or missing chunk after quota pruning shows a placeholder instead of wrong lines; `output_start_line`/`stored_from_line` make the truncation honest.
- Risk: scroll-region redraws that do not push to history can be captured twice; only rows at/after the capture cursor are stored, alt-screen rows are skipped, and the writer dedups overlaps.
- Must not break: live running-block rendering, resize/reflow carry-over, alt-screen behavior, restore of older archives, Windows build, existing UI tests.
- Must not break: `open-sessions.json` remains readable; output absence deserializes as empty output and the durable flags are optional.

## 7. Open questions

- Question: should `open-sessions.json` also move into SQLite in this iteration? → cautious option: keep topology JSON, remove only `output`, as recommended for Phase 1. Implemented.
- Question: should selection of a huge block stream all chunks? → cautious option: selection is bounded to resident preview/loaded chunks this iteration; a range API is listed for the next iteration. Implemented and documented.
- Question: default disk quota? → cautious option: 2 GiB and 10 000 blocks, configurable later. Implemented as constants in `nexus-output-store`.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-11-26 | `git status --short` | passed | clean except untracked `.intent-data/sources/` |
| 2026-11-26 | `repo_recon.py` | passed | base `9d7764e`, 28 crates |
| 2026-11-26 | `scripts/cargo-nexus.sh test -p nexus-session -p nexus-ui -p nexus-output-store` | passed | 8 store, 70 session, 227 UI tests |
| 2026-11-26 | `scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | passed | one `must_use` finding fixed in the store |
| 2026-11-26 | `scripts/cargo-nexus.sh fmt --all --check` | passed | no drift |
| 2026-11-26 | `python3 scripts/static-validate.py` | passed | 126 990 files; terminal-core contract now accepts the multi-line capture call |
| 2026-11-26 | isolated `HOME` run of `target/release/nexus-terminal`, 45 s | passed | final binary: 182 durable blocks, 737 650 stored lines, JSON 544 KB, 0 output bytes, `PRAGMA integrity_check` ok, RSS ≈247 MB, no panic |
| 2026-11-26 | `scripts/cargo-nexus.sh test --workspace` | passed | 749 passed, 0 failed, 61 suites |

## 9. Step log

- 2026-11-26 — Reconnaissance and plan. Next: create the output store crate.
- 2026-11-26 — Store, schema, codec, writer/reader, cache and quota implemented; 8 tests pass.
- 2026-11-26 — Durable `BlockRecord` fields and `freeze_durable_output` added; domain tests pass.
- 2026-11-26 — Live capture and completion freeze wired into the session; capture counter made monotone across re-anchor.
- 2026-11-26 — Fair grid budget (12M cells, delta rebalance) and macOS 27 footprint parser fixed.
- 2026-11-26 — UI paging, placeholders and store-update repaint added; paging tests pass.
- 2026-11-26 — Topology drops durable output; all tabs, including dormant, are migrated on restore.
- 2026-11-26 — Root `Cargo.lock` refreshed from the generated lock (only `nexus-output-store` was new).
- 2026-11-26 — Clippy, fmt, targeted tests and static validation pass; ADR/CHANGELOG/report written.
