# Iteration 143 report: a real memory budget for the terminal and an evictable block projection

**Project:** Nexus Terminal · **Date:** 2026-11-26 · **Working document:** `docs/working/nexus-terminal-iteration-143-working.md`

## Status

**PARTIAL**

The architectural retention that produced the 2.4 GiB footprint is fixed for the two dominant
owners: grid scrollback now has a capacity-aware per-pane budget plus a process-wide cell ceiling,
and completed blocks are actually evicted instead of flagged. The dense flat-scrollback format
(§10.7) and parts of the secondary-cache/worker-lifecycle clean-up remain, and are listed below.

## What was done

1. **Honest scrollback budget — done.** `TerminalConfig::effective_scrollback_lines` now takes the
   modelled row capacity and divides the MiB budget by `capacity × 24 B + row overhead` instead of
   a flat 256 B. Defaults are 10 000 lines / 64 MiB; `validated()` hard-caps lines at 10 000,
   MiB at 256 and `blocks.max_live_lines` at 100 000. Evidence: `crates/nexus-domain/src/config.rs`;
   tests `scrollback_budget_uses_real_cell_cost_not_a_flat_256_bytes`,
   `iteration_143_scrollback_and_block_limits_are_hard_capped`.
2. **No resize ratchet — done (report variant B).** `TerminalSurfaceHandle::resize` models the
   post-growth `Vec<Cell>` capacity, releases and re-claims the cell budget, and calls
   `Term::set_options` to cut history **before** `Term::resize`. A widening 200→268 drag is now
   bounded by the byte/global budget rather than doubling every retained row. Evidence:
   `crates/nexus-session/src/terminal_surface.rs` (`grown_row_capacity`, `budgeted_history`);
   tests `row_capacity_growth_models_vec_doubling`,
   `widening_resize_cuts_history_before_it_costs_more`.
3. **Global cell budget — done.** A process-wide atomic reservation of 4 000 000 cells (≈96 MiB)
   bounds all panes together; release is exact on resize and on state drop. Evidence:
   `GridBudget`, `reserved_cells`, `impl Drop for TerminalSurfaceState`.
4. **Real block eviction — done.** `ProjectionEngine` enforces `blocks.max_retained_blocks` (500)
   and `blocks.max_total_output_bytes` (128 MiB) by removing the oldest completed blocks;
   `remove_block` and clear-history drop the frozen `Arc` and the plain cache. Evidence:
   `enforce_retention`, `remove_block`; tests
   `completed_blocks_are_evicted_at_the_retention_count`,
   `completed_blocks_are_evicted_at_the_retention_byte_budget`,
   `remove_block_releases_frozen_output_instead_of_only_hiding_it`.
5. **No plain-text duplication — done.** `plain_output_cache` is `Option<Arc<str>>` and
   `#[serde(skip)]`; snapshot clones share the pointer; a restored block recomputes the text on
   demand. Evidence: `crates/nexus-domain/src/block.rs`; test
   `plain_output_cache_is_derived_and_never_serialized`.
6. **Streaming persistence — done.** The topology writer serializes into `BufWriter` through a
   `CountingWriter` that enforces the 128 MiB limit without a whole-file buffer; `persisted_snapshot`
   clones only the retained tail. Evidence: `crates/nexus-activity/src/lib.rs::save`,
   `crates/nexus-ui/src/pane.rs::persisted_snapshot`.
7. **Draft is not topology — done.** `topology_signature` no longer hashes the composer; a separate
   `draft_signature` saves draft-only changes on a 3 s debounce. Evidence: `workspace.rs`.
8. **Leaner restore — partial.** Persisted blocks per tab 500→100, restored blocks capped, width
   metadata and plain text are no longer archived. Dormant tabs still carry their full snapshot
   until first activation.
9. **Dense scrollback — partial.** §10.7's `FlatStorage` needs an emulator that owns scrollback;
   `alacritty_terminal` exposes no hook. The bounded-tail variant was implemented (hard-bounded,
   capacity-aware grid history + frozen block output). See ADR 0034 decision 8.
10. **Smaller row memo — partial.** The memo dropped from 128k to 8k entries, is cleared when a
    block is frozen, and is rebuilt (not `clear()`-ed) on overflow. Each live frame still
    materializes one `Vec<StyledLine>` per wakeup.
11. **Compact widths — done.** All-one `cell_widths` vectors are dropped in memory and width vectors
    are no longer serialized. Evidence: `StyledRun::compact_cell_widths`; test
    `all_one_cell_widths_are_compacted_away`.
12. **Secondary caches — partial.** Git context 32 cwds, git review 16 repository×mode entries,
    finished SSH transfers 50, AI chat 400 messages, Git Review snapshot/render rows freed on close.
    Per-block sets, the pane task vector and SSH remote-edit conflicts were not touched.
13. **Worker lifecycle — partial.** Closing a session still sends `Shutdown` + best-effort kill, and
    now escalates to `SIGKILL` for the process group after a 5 s grace period. Worker
    `JoinHandle`s are still not joined.
14. **Diagnostics — done.** The snapshot reports `physical_footprint_bytes` (macOS `footprint`) in
    addition to RSS, plus per-pane grid rows/columns/history, row capacity, reserved cells,
    estimated grid bytes, block-output bytes, plain-cache bytes, restored-block count and memo
    entries. Evidence: `diagnostics.rs`, `pane.rs::diagnostics`; parser test.
15. **Pressure reaction — partial.** A 20 s background `footprint` probe publishes Normal/Warning/
    Critical; warning releases row memos and the last frame, critical trims hidden panes to 2 000
    rows and asks the allocator to return pages. A real `DISPATCH_SOURCE_TYPE_MEMORYPRESSURE` source
    was not used because the workspace forbids `unsafe`.
16. **Allocator relief — done.** `nexus-platform-memory` wraps `malloc_zone_pressure_relief` and is
    called after topology saves larger than 8 MiB and on critical pressure.
17. **Launch crash fix — done.** The restore cap added in item 8 used `Vec::clone_from_slice` with an
    empty destination and a non-empty archive. That panics with “destination and source slices have
    different lengths”, and because the call runs from the AppKit did-finish-launching callback the
    panic crosses an `extern "C"` boundary and aborts the process before the first window. Replaced
    by `replace_restored_blocks`, which clears and extends the target; evidence
    `crates/nexus-ui/src/pane.rs`; test `restored_blocks_are_capped_and_replace_any_target_length`.
18. **Hygiene — partial.** Config clamps and regression tests were added; the nightly soak CI job
    was not added.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-domain/src/config.rs` | modified | capacity-aware scrollback formula, 10k/64 MiB defaults, block retention knobs, hard clamps |
| `crates/nexus-domain/src/block.rs` | modified | `plain_output_cache: Option<Arc<str>>`, serde skip |
| `crates/nexus-domain/src/style.rs` | modified | width compaction, widths no longer serialized |
| `crates/nexus-session/src/terminal_surface.rs` | modified | row-capacity model, global cell budget, pre-resize history cut, smaller memo, grid stats, history trim |
| `crates/nexus-session/src/session.rs` | modified | budgeted surface construction, retention plumbing, SIGKILL escalation |
| `crates/nexus-session/src/lib.rs` | modified | export `GridBudget`, `TerminalGridStats` |
| `crates/nexus-terminal/src/projection.rs` | modified | `BlockRetention`, eviction, real removal, diagnostics byte count |
| `crates/nexus-terminal/src/lib.rs` | modified | export `BlockRetention` |
| `crates/nexus-terminal/src/transcript.rs` | modified | width compaction on materialization |
| `crates/nexus-activity/src/lib.rs` | modified | streaming JSON writer + counting limit, allocator relief after large saves |
| `crates/nexus-intelligence/src/git.rs` | modified | bounded git-context cache |
| `crates/nexus-git-review/src/lib.rs` | modified | bounded review cache |
| `crates/nexus-ui/src/pane.rs` | modified | trim-before-clone persistence, restore cap via `replace_restored_blocks` (fixes the launch abort), pressure handler, richer diagnostics, Git Review release |
| `crates/nexus-ui/src/workspace.rs` | modified | draft debounce, pressure reaction, transfer/AI bounds |
| `crates/nexus-ui/src/diagnostics.rs` | modified | footprint and grid/block fields |
| `crates/nexus-app/src/main.rs` | modified | start the pressure monitor |
| `crates/nexus-platform-memory/` | new | footprint probe, pressure monitor, `malloc_zone_pressure_relief` |
| `Cargo.toml`, `Cargo.lock`, crate manifests | modified | register the new crate and the two dependencies |
| `docs/adr/0034-memory-budget-and-grid-retention.md` | new | decisions and rejected alternatives |
| `scripts/static-validate.py` | modified | the terminal-core contract accepts the budgeted surface constructor |
| `CHANGELOG.md` | modified | iteration 143 entry |

## Key decisions

- Variant B for §10.1.1 (model the doubling, shrink history before the resize) instead of vendoring
  46 MiB of `alacritty_terminal` to change one `reserve` call — ADR 0034 decision 2.
- A process-wide cell budget rather than only per-pane MiB — ADR 0034 decision 3.
- Dense flat scrollback deferred because the emulator owns the scrollback ring — ADR 0034 decision 8.
- Memory pressure via a `footprint` probe thread instead of a dispatch source, because the workspace
  lints forbid `unsafe` outside the new platform crate — ADR 0034 decision 7.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `scripts/cargo-nexus.sh check -p nexus-domain -p nexus-terminal -p nexus-session -p nexus-activity -p nexus-intelligence -p nexus-git-review -p nexus-platform-memory` | passed | pinned 1.99.1; first full compile after the edits |
| `scripts/cargo-nexus.sh check -p nexus-ui` | passed | 2m47s; GPUI + UI |
| `scripts/cargo-nexus.sh clippy … --all-targets -- -D warnings` | passed | pinned 1.99.1 `clippy-driver`; affected crates incl. `nexus-ui` and `nexus-app`; re-run after the launch-crash fix |
| `scripts/cargo-nexus.sh test -p nexus-domain -p nexus-platform-memory -p nexus-terminal -p nexus-activity -p nexus-intelligence -p nexus-git-review -p nexus-session -p nexus-ui` | passed | 469 tests: domain 59, platform-memory 2, terminal 58, activity 10, intelligence 42, git-review 7, session 68, UI 223; exit 0 |
| `scripts/cargo-nexus.sh test -p nexus-ui` | passed | re-run after the launch-crash fix: 224 passed (the previous 223 plus the restore-cap regression test) |
| `rustup run 1.99.1 cargo fmt --all -- --check` | passed | no formatting drift |
| `python3 scripts/static-validate.py` | passed | workspace manifest `63ef24f3f7f5` (the terminal-core contract accepts the budgeted constructor) |
| `target/release/nexus-terminal`, 20 s | passed | restore of the real archive completed; no panic; the app exited on SIGTERM |
| `/Applications/Nexus Terminal.app` via LaunchServices, 15 s | passed | installed bundle stayed alive, exited cleanly on SIGTERM, no new `.ips` crash report |
| `python3 …/check_report.py docs/iteration_reports/nexus-terminal-iteration-143-report.md` | passed | “report is complete, no contradictions found” (re-run after the hotfix notes) |
| `cargo test --workspace` | not run | the full suite rebuilds every test target; the changed crates and their dependents were tested explicitly |

**Pre-existing errors** (verified on the base commit): none observed in the exercised crates.

**Fixed errors and their regression tests:**
- Unbounded grid growth — `scrollback_budget_uses_real_cell_cost_not_a_flat_256_bytes`,
  `widening_resize_cuts_history_before_it_costs_more`, `row_capacity_growth_models_vec_doubling`.
- Block output never freed — `completed_blocks_are_evicted_at_the_retention_count`,
  `completed_blocks_are_evicted_at_the_retention_byte_budget`,
  `remove_block_releases_frozen_output_instead_of_only_hiding_it`.
- Plain cache duplicated in the archive — `plain_output_cache_is_derived_and_never_serialized`.
- Width vector duplicated in memory/archive — `all_one_cell_widths_are_compacted_away`.
- Startup abort while restoring a non-empty archive (length-mismatch `clone_from_slice`) —
  `restored_blocks_are_capped_and_replace_any_target_length`.

## Commands

```bash
# build
export PATH="$(dirname "$(rustup which cargo)"):$PATH"
scripts/cargo-nexus.sh check -p nexus-ui -p nexus-app

# tests
scripts/cargo-nexus.sh test -p nexus-domain -p nexus-platform-memory -p nexus-terminal \
  -p nexus-activity -p nexus-intelligence -p nexus-git-review -p nexus-session -p nexus-ui

# clippy
scripts/cargo-nexus.sh clippy -p nexus-domain -p nexus-platform-memory -p nexus-terminal \
  -p nexus-activity -p nexus-intelligence -p nexus-git-review -p nexus-session -p nexus-ui \
  -p nexus-app --all-targets -- -D warnings
```

**Manual verification:**
1. Start the app with the debug diagnostics enabled and run a long-output command in six panes.
2. Open `Settings → Debug → Save diagnostics snapshot`; check that `process.physical_footprint_bytes`
   is present and that each tab reports `grid_reserved_cells` / `grid_estimated_bytes`.
3. Resize the window from ~200 to ~270 columns while a 10k-line transcript exists; the process
   footprint should step by the budget, not by ~500 MiB.
4. Run enough commands to exceed 500 completed blocks or 128 MiB of frozen output; old blocks
   should disappear from the timeline while the newest remain.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Dense flat scrollback (§10.7) | `alacritty_terminal` owns the scrollback ring and exposes no hook to store rows elsewhere; replacing it is a different emulator architecture | ADR 0034 decision 8; `alacritty_terminal/src/grid/mod.rs` |
| Per-wakeup frame `Vec<StyledLine>` materialization (§10.8) | The frame type and every renderer consume `Arc<Vec<StyledLine>>`; an incremental splice needs a renderer-facing API change | `terminal_surface.rs::snapshot_rows_incremental` |
| Lazy loading for dormant tabs (§10.6) | Would need a per-tab on-disk output store; the archive cap and restored cap reduce the impact but do not remove the in-memory snapshot | `workspace.rs` `Tab.dormant` |
| `DISPATCH_SOURCE_TYPE_MEMORYPRESSURE` (§10.13) | The workspace forbids `unsafe`; a 20 s probe is the safe approximation | `nexus-platform-memory` |
| Join/cancel of session worker threads (§10.11) | Worker `JoinHandle`s are not retained; the SIGKILL escalation is the safety net | `SessionControl::drop` |
| Nightly soak CI job (§P3) | Not added in this iteration | — |

## Notes for the next iteration

- The remaining large win is §10.7: the grid still stores 24 bytes per cell for history. A dense
  representation is the only way to keep more than ~15k lines total at 268 columns inside 512 MiB.
- The global cell budget is a hard ceiling but not an LRU: a newly opened wide pane gets the
  remaining budget, not the oldest pane's. An eviction policy across panes would allocate capacity
  more fairly.
- Run the soak protocol from report §11 on a live build before claiming the 512 MiB target. The
  unit tests prove the budget arithmetic, not the end-to-end footprint.
