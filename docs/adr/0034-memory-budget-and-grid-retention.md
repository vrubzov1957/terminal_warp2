# ADR 0034 — A real memory budget: capacity-aware scrollback, evictable blocks, streaming persistence

**Status:** Accepted for iteration 143
**Date:** 2026-11-26
**Supersedes:** the flat 256-byte-per-line scrollback estimate and the flag-only block removal

## Context

A live process reached 2.4 GiB physical footprint (peak 3.1 GiB) while its RSS stayed at 40–90 MiB.
`leaks` reported 2.4 MiB of unreachable objects, so this was not a classic leak: it was reachable
data that no user-facing path needed. The investigation in
`tmp/NEXUS_MEMORY_INVESTIGATION_2026-11-25_RU.md` attributed 84% of live heap to the alacritty
grid, and found five independent multipliers:

1. `scrollback_max_estimated_mib` was divided by a flat 256 bytes per *line*, while a grid row costs
   `columns × size_of::<Cell>()` (24 bytes per cell). The "96 MiB" ceiling admitted 0.5–1.1 GiB.
2. `Row::grow` ends in `Vec::resize_with`, so widening a pane by one column doubles every retained
   row's capacity. 101 539 rows at 200 columns grew from 487 MiB to ~970 MiB in one resize.
3. `ProjectionSnapshot.blocks` only ever pushed. "Remove block" and clear-history wrote a
   `removed_from_timeline` flag, so frozen output stayed reachable forever.
4. Every block had a plain-text copy next to its styled runs, that copy was serialized into the
   archive, and snapshot cloning duplicated it again.
5. Topology persistence built the whole archive in one `Vec<u8>` (58 MiB measured) and ran on every
   keystroke because the draft text was part of the topology signature.

## Decisions

1. **The budget is computed from real cell cost, at the surface that knows the geometry.**
   `TerminalConfig` exposes the byte budget; `nexus-session` models the per-row `Vec<Cell>`
   capacity (`grown_row_capacity`) and passes `capacity × 24 + row overhead` into the retained-row
   count. Defaults drop to 10 000 lines / 64 MiB, and validation clamps the public range to
   1 000–10 000 lines (8–256 MiB) and 100 000 lines per block. The old formula was wrong by 20–40×.
2. **History is cut before a widening resize, using the doubling model.** §10.1.1's "variant B":
   `resize` computes the post-growth capacity, releases the old cell claim, computes a new history
   against the byte and global budgets, and calls `Term::set_options` *before* `Term::resize`.
   Editing `alacritty_terminal` (variant A) was rejected: vendoring 46 MiB of third-party source to
   change one `reserve` call is a larger maintenance surface than accounting for it correctly.
   The byte budget therefore behaves as a hard ceiling across a drag instead of a line after it.
3. **A process-wide cell budget (4 000 000 cells ≈ 96 MiB) backs the per-pane byte budget.** Six
   legal panes at 10 000 lines are still more than 512 MiB of cells. Every surface reserves
   `(history + screen) × row_capacity` from a global atomic counter and gets a shorter history when
   the claim does not fit; release is exact, including on drop.
4. **Blocks are evicted, not flagged.** `ProjectionEngine` owns `blocks.max_retained_blocks` (500)
   and `blocks.max_total_output_bytes` (128 MiB), removes the oldest completed block when either is
   exceeded, and `remove_block` / `clear_visual_history` drop the frozen `Arc` immediately. The UI
   already rebuilds its timeline from the visible snapshot, so eviction is a normal generation bump.
5. **Derived text is shared and never archived.** `plain_output_cache` is `Option<Arc<str>>` with
   `#[serde(skip)]`; snapshots clone the pointer, and a restore recomputes the text on demand.
   All-one `cell_widths` vectors are dropped in memory and no width vector is serialized.
6. **Persistence streams.** The topology writer serializes through `BufWriter` with a counting
   adapter that enforces the same 128 MiB safety limit without a whole-file buffer. Draft text left
   `topology_signature`; draft-only changes save on a three-second debounce instead of rebuilding
   the archive at the 500 ms topology cadence.
7. **Memory pressure is observed, not assumed.** A process-wide background probe reads macOS
   `Physical footprint` (the number Activity Monitor shows) every 20 s. Warning releases row memos
   and the last terminal frame; critical also trims hidden panes to 2 000 history rows and asks the
   allocator to return free pages. Diagnostics now report the footprint and per-pane grid accounting
   (`row_capacity`, reserved cells, estimated bytes) instead of only RSS.
8. **A dense flat scrollback is explicitly deferred.** §10.7's `FlatStorage` requires an emulator
   that owns scrollback. `alacritty_terminal` does not expose a scrollback hook, so the honest
   bounded-tail variant was taken: the grid keeps a hard-bounded history and completed blocks own
   their frozen output. A future iteration that replaces the grid storage can keep this budget API
   unchanged.

## Consequences

- A pane can no longer grow without bound from output or from a resize; the per-pane and global
  ceilings are both enforced before the allocation happens.
- Commands whose output exceeds the frozen budget are truncated with the existing
  `output_truncated_before` flag. The default `max_live_lines` drops from 100 000 to 5 000, which is
  the documented trade-off until a dense storage format exists.
- Old archives stay readable: `plain_output_cache` and `cell_widths` deserialize as absent/default,
  and the schema version is unchanged.
- The pressure probe spawns `footprint(1)` once per 20 s on a background thread. It is started from
  `nexus-app`, so tests and library users never pay for it.
- The workspace gains one small crate, `nexus-platform-memory`, which is intentionally outside the
  workspace `forbid(unsafe_code)` lint because the macOS allocator relief API has no safe wrapper.
