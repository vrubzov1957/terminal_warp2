# ADR-0081 — The tracked-row delta is the only scrollback trim authority

- Status: accepted
- Date: 2026-12-12
- Iteration: 168

## Context

`GhosttySurfaceState::write_tracked` feeds PTY bytes into `libghostty-vt` in bounded chunks and
maintains `trimmed_total`, the absolute line id of the oldest row the engine still retains. The
timeline derives `output_start_line`, `output_total_lines` and every scroll anchor from that base.

The old accounting computed the number of evicted rows as

```
trimmed = history_before + appended - history_after
```

where `appended` is the delta of a tracked grid point placed on the bottom viewport row. That
delta is already the number of rows evicted from the front. The engine also evicts whole pages,
so `history_after` can be smaller than `history_before` by the same eviction. The formula therefore
counted every page eviction twice.

Measured on a 60 000-line `seq`: `trimmed_total` reached 79 120 and the completed block claimed
106 952 logical rows. The timeline painted ~1.8× the real line count, the scrollbar thumb shrank
and the position jumped when the running block became completed. A GPUI list also keeps a
SumTree entry per virtual item, so the inflated count multiplied the list's own memory.

## Decision

1. The tracked bottom-row delta is the trim count whenever the tracked point survives the write.
   Below the ring cap the delta is zero and history grows, so the trim count is zero.
2. Only when the tracked row itself is evicted does the history delta become the signal.
3. `scrolled_rows` keeps its old meaning (`history delta + tracked delta`), because it answers a
   different question: how many rows the viewport scrolled, which is used by the block extent.
4. A write chunk never exceeds half of the applied history ring, so a chunk cannot evict rows it
   just wrote before the durable capture can read them.

## Consequences

- Absolute row ids are monotonic and equal to the rows actually written.
- `output_total_lines` equals the real block height; the timeline item count is exact.
- The scrollbar no longer changes size at block completion, and the anchor identity remap has a
  small, correct delta to apply.
- The unit test `trim_base_matches_evicted_rows_for_a_long_stream` pins the invariant
  `trimmed_total + total_rows ≈ written + 1` for a 60 000-row stream.
