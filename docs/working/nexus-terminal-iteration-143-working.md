# Working document: iteration 143 — memory budget: honest scrollback, block eviction, streaming persistence

> Document status: done (iteration report: `docs/iteration_reports/nexus-terminal-iteration-143-report.md`)
> Started: 2026-11-26 · Last updated: 2026-11-26
> This is the iteration's memory. After context compaction, re-read it in full and compare it with `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

The user asked to implement every recommended fix from `tmp/NEXUS_MEMORY_INVESTIGATION_2026-11-25_RU.md` so the process stays within a 512 MiB physical footprint (peak ≤1000 MiB), taking architectural ideas from `/Users/user/Dev/warp` where useful.

| # | Task item (report §) | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | §10.0/§10.1 honest, column-aware scrollback budget; lower defaults; global cell budget | `effective_scrollback_lines(row_capacity)` uses real cell cost; defaults 10k lines / 64 MiB; global 4M-cell budget | done | `config.rs`, `terminal_surface.rs` (`budgeted_history`, `GridBudget`); tests |
| 2 | §10.1.1 no resize capacity ratchet | History is reduced *before* a widening resize using the modelled row capacity | done (variant B) | `resize` calls `set_options` before `Term::resize`; `row_capacity_growth_models_vec_doubling` |
| 3 | §10.2 real block eviction | Oldest completed blocks removed at `max_retained_blocks` / `max_total_output_bytes`; removal frees output | done | `ProjectionEngine::enforce_retention`, `remove_block`; three tests |
| 4 | §10.3 no plain-text duplication | `plain_output_cache: Option<Arc<str>>`, `#[serde(skip)]`, shared by snapshots | done | `block.rs`; `plain_output_cache_is_derived_and_never_serialized` |
| 5 | §10.4 no whole-file JSON buffer / clone-before-trim | `save` streams through `BufWriter` + `CountingWriter`; persistence builds only the retained tail | done | `nexus-activity/src/lib.rs::save`; `persisted_snapshot` |
| 6 | §10.5 no topology save per keystroke | Draft text leaves `topology_signature`; draft-only changes save on 3 s debounce | done | `workspace.rs` `draft_signature`, `WORKSPACE_DRAFT_SAVE_DEBOUNCE` |
| 7 | §10.6 leaner restore | Persisted blocks per tab 500→100; restored set capped; plain cache not archived | partial (dormant tabs still keep their snapshot until activation) | `MAX_PERSISTED_BLOCKS_PER_TAB`, `MAX_RESTORED_BLOCKS_PER_PANE` |
| 8 | §10.7 compact scrollback / split screen-vs-history | Grid history hard-bounded and capacity-aware; dense `FlatStorage` not implemented | partial (bounded tail only) | ADR 0034 decision 8; `alacritty_terminal` exposes no scrollback hook |
| 9 | §10.8 no full frame clone / smaller memo | Memo cap 128k→8k, cleared on block freeze, rebuilt on overflow | partial (each live frame still materializes one `Vec<StyledLine>`) | `TERMINAL_ROW_MEMO_ENTRY_LIMIT`, `finish_block` |
| 10 | §10.9 compact `cell_widths` | All-one vectors dropped in memory; widths never serialized | done | `StyledRun::compact_cell_widths`, `#[serde(skip_serializing)]`; tests |
| 11 | §10.10 limits for secondary caches | Git context 32 cwds, git review 16, transfers 50, AI 400; git-review snapshot freed on close | partial (per-block sets, tasks vector, SSH remote-edit conflicts untouched) | `git.rs`, `git-review/lib.rs`, `workspace.rs`, `pane.rs::close_git_review` |
| 12 | §10.11 worker lifecycle protection | Closed session escalates to SIGKILL after 5 s | partial (no `JoinHandle` join/cancel) | `SessionControl::drop` |
| 13 | §10.12 diagnostics measure footprint | Snapshot reports `physical_footprint_bytes` and per-pane grid/block/memo bytes | done | `diagnostics.rs`, `pane.rs::diagnostics`; footprint parser test |
| 14 | §10.13 memory-pressure reaction | Warning frees memos/frame, critical trims history and relieves allocator | partial (20 s polling instead of `DISPATCH_SOURCE_TYPE_MEMORYPRESSURE`) | `nexus-platform-memory`, `WorkspaceView` tick, `PaneView::handle_memory_pressure` |
| 15 | §10.14 allocator returns memory | `malloc_zone_pressure_relief` after large saves / critical pressure | done | `nexus-platform-memory::relieve_allocator_pressure` |
| 16 | §P3 hygiene and CI | Clamps + unit tests for formula, capacity, eviction, config | partial (no nightly soak CI job) | config/terminal/projection tests |

## 2. Initial repository state

- Branch and commit at start: `main` @ `4ddf22d` (iteration 142).
- Uncommitted changes at start: `?? .intent-data/sources/` (untracked user data; not touched).
- Work done by a previous contributor: memory investigation only, no code changes (`git log` confirms `4ddf22d` is the last commit).
- `repo_recon.py`: Rust workspace, 28 crates; `target/` absent at start, so the first verification builds from scratch.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-domain/src/config.rs` | defaults, clamps, scrollback formula | capacity-aware budget, 10k/64 MiB defaults, block budgets | unit tests |
| `crates/nexus-session/src/terminal_surface.rs` | alacritty `Term` owner | modelled row capacity, global cell budget, pre-resize history reduction, smaller memo | session/surface tests + new unit test |
| `crates/nexus-terminal/src/projection.rs` | `ProjectionSnapshot.blocks` | retention enforcement, real removal | projection tests |
| `crates/nexus-domain/src/block.rs` | `BlockRecord` | `Arc<str>` plain cache, serde skip, compact widths | block tests |
| `crates/nexus-domain/src/style.rs` | `StyledRun` | width compaction helper | style tests |
| `crates/nexus-domain/src/session.rs` | `bounded_clone` | budgets honored / cheap clones | tests |
| `crates/nexus-ui/src/pane.rs` | restore, persisted snapshot, per-block sets | trim before clone, restore caps, cache cleanup | UI tests |
| `crates/nexus-ui/src/workspace.rs` | topology clock | draft debounce, memory pressure hook | build + manual |
| `crates/nexus-activity/src/lib.rs` | topology writer | streaming JSON + pressure relief | unit test |
| `crates/nexus-ui/src/diagnostics.rs` | diagnostics | footprint + grid/block detail | unit test |
| `crates/nexus-platform-memory` (new) | allocator/pressure FFI | safe wrapper with no workspace `forbid(unsafe_code)` | build |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | Grid memory is `history × capacity × 24 B`, not `history × 256 B` | Read `config.rs` formula and `alacritty` `Row::grow` | confirmed by report + source | fix formula with modelled capacity |
| H2 | Resize grows each row's `Vec` capacity by doubling | `alacritty_terminal/src/grid/row.rs::grow` uses `resize_with` | confirmed | pre-resize history reduction (Variant B) |
| H3 | Blocks are never removed | `projection.rs` only pushes; removal sets a flag | confirmed | real eviction |
| H4 | Plain cache duplicates every block text | `block.rs` stores `Option<String>` and serializes it | confirmed | `Arc<str>` + `#[serde(skip)]` |
| H5 | Topology saves on every keystroke | `topology_signature` hashes `draft_text` | confirmed | remove draft from signature + debounce |

## 5. Work plan

- [x] Step 1 — config budgets and clamps + tests
- [x] Step 2 — surface capacity model, global cell budget, pre-resize reduction
- [x] Step 3 — block retention/eviction + real removal
- [x] Step 4 — plain-cache `Arc<str>` and width compaction
- [x] Step 5 — streaming topology write and draft debounce
- [x] Step 6 — restore/persist trimming and UI cache cleanup
- [x] Step 7 — diagnostics footprint and per-pane detail
- [x] Step 8 — allocator pressure relief + memory-pressure monitor
- [x] Step 9 — build, clippy, tests, ADR, CHANGELOG, report

## 6. Decisions, risks, must-not-break

- Decision: implement §10.1.1 as Variant B (account for the doubling and shrink history *before* resize) instead of vendoring `alacritty_terminal`. Vendoring 46 MiB of third-party source to change one `reserve` call is a larger maintenance surface than the bounded-budget variant the report itself offers.
- Decision: §10.7 is implemented as the report's Option B in the bounded-tail sense (screen + hard-bounded history); a dense `FlatStorage` needs an emulator that owns scrollback, which `alacritty_terminal` does not expose.
- Risk: lowering `max_live_lines` default truncates the frozen tail of very long commands (already flagged by `output_truncated_before`).
- Must not break: running-block rendering, resize reflow/carry-over, alternate-screen handling, restore of old archives, Windows build.
- Must not break: existing `open-sessions.json` files (schema stays readable; `plain_output_cache` becomes write-skip and read-default).

## 7. Open questions

- None blocking. Cautious option taken for §10.13: a process-local pressure monitor with a UI-thread reaction instead of a `DISPATCH_SOURCE_TYPE_MEMORYPRESSURE` source, because the workspace forbids `unsafe` and GPUI offers no portable pressure callback.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-11-26 | `scripts/cargo-nexus.sh check -p nexus-domain` | passed | baseline from an empty `target/` |
| 2026-11-26 | `scripts/cargo-nexus.sh check -p nexus-domain -p nexus-terminal -p nexus-session -p nexus-activity -p nexus-intelligence -p nexus-git-review -p nexus-platform-memory` | passed | first compile after the P0 edits |
| 2026-11-26 | `scripts/cargo-nexus.sh check -p nexus-ui` | passed | 2m47s, GPUI built |
| 2026-11-26 | `scripts/cargo-nexus.sh test -p nexus-terminal -p nexus-domain -p nexus-platform-memory` | passed | 58 terminal, 59 domain, 2 platform tests |
| 2026-11-26 | `scripts/cargo-nexus.sh test -p nexus-session -p nexus-ui` | passed | 68 session, 223 UI tests |
| 2026-11-26 | `scripts/cargo-nexus.sh test -p nexus-activity -p nexus-intelligence -p nexus-git-review` | not run separately | activity (10) passed in the combined run; intelligence/git-review counts were cut off by `tail` |
| 2026-11-26 | first clippy invocation | failed | it resolved Homebrew `clippy-driver` 1.100 despite the 1.99.1 cargo; fixed by putting the pinned toolchain bin first on `PATH` |
| 2026-11-26 | clippy on the pinned 1.99.1 toolchain | failed (first two runs) | real lints: `map_unwrap_or` in `nexus-history`/`nexus-intelligence`, `must_use_candidate`, an inverted doc comment and `must_use` on a unit fn; all fixed |
| 2026-11-26 | `scripts/cargo-nexus.sh clippy -p nexus-domain -p nexus-platform-memory -p nexus-terminal -p nexus-activity -p nexus-intelligence -p nexus-git-review -p nexus-session -p nexus-ui -p nexus-app --all-targets -- -D warnings` | passed | pinned 1.99.1 `clippy-driver`, `Finished dev profile` |
| 2026-11-26 | `scripts/cargo-nexus.sh test -p nexus-domain -p nexus-platform-memory -p nexus-terminal -p nexus-activity -p nexus-intelligence -p nexus-git-review -p nexus-session -p nexus-ui` | passed | 469 tests (59 + 2 + 58 + 10 + 42 + 7 + 68 + 223), exit 0 |
| 2026-11-26 | `rustup run 1.99.1 cargo fmt --all -- --check` | passed | no drift |
| 2026-11-26 | `python3 scripts/static-validate.py` | passed | contract check for the terminal surface accepted the budgeted constructor |
| 2026-11-26 | `check_report.py` on the iteration report | passed | complete, no contradictions |
| 2026-11-26 | release binary launched from `target/release` | failed (found) | SIGABRT at `pane.rs:6624`: “destination and source slices have different lengths” inside the AppKit did-finish-launching callback |
| 2026-11-26 | `scripts/cargo-nexus.sh test -p nexus-ui` after the fix | passed | 224 tests (223 + one regression) |
| 2026-11-26 | `scripts/cargo-nexus.sh clippy -p nexus-ui -p nexus-app --all-targets -- -D warnings` | passed | re-run after the fix |
| 2026-11-26 | `target/release/nexus-terminal`, 20 s | passed | restored the real archive, no panic, SIGTERM exits cleanly |
| 2026-11-26 | `/Applications/Nexus Terminal.app`, 15 s | passed | packaged bundle replaced from `dist/`; LaunchServices launch stayed alive and exited cleanly on SIGTERM; no new crash report |

## 9. Step log

- 2026-11-26 — Reconnaissance finished: report read in full, code map confirmed against source. Next: config budgets.
- 2026-11-26 — Step 1: `config.rs` gained `TERMINAL_CELL_BYTES`/row overhead, `scrollback_budget_bytes`, a capacity-aware `effective_scrollback_lines`, 10k/64 MiB defaults and hard clamps; tests added. Follow-up: the byte-derived line cap must not be pushed back up to the 1 000-line minimum, otherwise a wide pane can still exceed the MiB budget.
- 2026-11-26 — Step 2: `terminal_surface.rs` now models `Vec<Cell>` doubling (`grown_row_capacity`), keeps a process-wide `GridBudget` (4 M cells), trims history with `set_options` **before** `Term::resize`, shrinks the row memo to 8k, and exposes `grid_stats`/`trim_history`.
- 2026-11-26 — Step 3: `ProjectionEngine::enforce_retention` removes the oldest completed blocks at 500 blocks / 128 MiB; `remove_block` and clear-history now drop the frozen `Arc` and the plain cache; three regression tests.
- 2026-11-26 — Step 4: `plain_output_cache` is `Option<Arc<str>>` + `#[serde(skip)]`; `cell_widths` no longer serialize and all-one vectors are dropped (`StyledRun::compact_cell_widths`).
- 2026-11-26 — Step 5: `nexus-activity::save` streams through `BufWriter`/`CountingWriter` (128 MiB limit, no whole-file buffer) and calls allocator relief after >8 MiB writes; draft text left `topology_signature`, draft-only saves are debounced 3 s.
- 2026-11-26 — Step 6: `persisted_snapshot` builds only the retained tail; restored blocks capped; Git Review frees its snapshot/render rows on close; git context (32), git review (16), transfers (50) and AI messages (400) bounded.
- 2026-11-26 — Step 7: diagnostics report `physical_footprint_bytes` plus per-pane grid/block/memo fields; bounded restore caps.
- 2026-11-26 — Step 8: new `nexus-platform-memory` crate (no workspace `forbid(unsafe_code)`) provides the `footprint` probe, a 20 s pressure monitor and `malloc_zone_pressure_relief`; `WorkspaceView` reacts to Normal/Warning/Critical, `PaneView::handle_memory_pressure` releases memos and trims hidden history.
- 2026-11-26 — Step 9: ADR 0034, CHANGELOG entry, this document and the iteration report written; pinned 1.99.1 build, clippy, fmt, tests and static validation pass. Status PARTIAL because dense scrollback (§10.7), per-wakeup frame materialization (§10.8), dormant-tab lazy loading (§10.6), worker joins (§10.11) and the nightly soak job (§P3) remain. `static-validate.py` was updated to accept the budgeted surface constructor (the contract is unchanged: one authoritative surface).
- 2026-11-26 — Hotfix after the packaged build crashed at launch. `seed_restored_snapshot` used `Vec::clone_from_slice` for the new 100-block restore cap; the destination (`restored_blocks`, and an empty `snapshot.blocks`) usually has a different length than the source, so it aborted with “destination and source slices have different lengths”. The panic crossed the AppKit launch callback and became `EXC_CRASH/SIGABRT` before the first frame. Replaced both calls with `replace_restored_blocks` (clear + extend) and added `restored_blocks_are_capped_and_replace_any_target_length`, which seeds an empty target with 125 blocks — the exact crash shape — and checks the newest 100 survive. `nexus-ui` 224 tests and clippy pass.

## 10. Do-not-break checks

- Running-block rendering and resize reflow/carry-over: `nexus-session` tests unchanged and pass.
- Alternate-screen handling: `set_options` before resize also touches the inactive grid (see `resize` comment); all session tests pass.
- Old archives: `plain_output_cache` and `cell_widths` are read-defaulted via `#[serde(skip)]`; domain tests pass.
- Windows build: the new crate is macOS-only behind `cfg(target_os = "macos")` with a no-op fallback; only `cargo check` on macOS was run, so a Windows build is not verified here.
