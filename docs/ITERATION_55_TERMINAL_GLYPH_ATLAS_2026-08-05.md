# Iteration 55 — terminal glyph atlas and output-path semantic gating

Date: 2026-08-05
Status: candidate implemented; native Rust/macOS verification pending

## Why iteration 54 did not remove the viscosity

`report54log.md` gives direct evidence that the complete-row `ShapedLine` cache retained the wrong object lifetime. In a five-second scroll sample it records 299 shape misses at about 1.32 ms average and 204 evictions, while only 102 shaped rows remain resident. The first pass therefore still performs hundreds of synchronous full-row shape operations in the UI paint path; most results are discarded before they can produce a useful hit.

The same trace keeps top-level `render_average_ms` near 0.10 ms and `model_average_ms` near 0.001 ms. Those timers do not include downstream GPUI shaping/paint, which is why the application can report a cheap Rust render callback while visibly hitching.

The smooth second traversal is best explained by GPUI's lower-level glyph sprite atlas having encountered the font glyphs, not by Nexus retaining all rows: Nexus's prior cache was capped at 256 rows and could not hold the 1,749-row transcript.

## Architectural correction

### Scroll work is now bounded by typography, not transcript length

Iteration 55 removes full-row shaping from the eligible ASCII scroll callback. Nexus shapes the printable ASCII repertoire once for each of four font variants (normal, bold, italic and bold italic), extracts GPUI glyph identifiers/geometry and retains those templates until typography changes.

This changes the expensive work from:

```text
O(newly visited rows) complete line shapes
```

to:

```text
maximum four repertoire shapes per typography signature
```

A cold first traversal of 1,749 rows should therefore not increase `glyph_variant_shape_samples` after the initial visible row warmed the atlas.

### Row cache contains cheap paint plans only

The existing 256-index resident window now stores column/color/glyph-template references. Rebuilding an evicted row performs only ASCII/style mapping. It does not shape text and it does not depend on GPUI's row lifetime.

The typography atlas is deliberately not cleared when the timeline model is rebuilt or the resident window recenters. It is cleared only when the typography signature changes.

### Direct fixed-cell paint

Eligible rows use one GPUI canvas and one `paint_layer`. Cached glyph IDs are painted at fixed terminal columns with `paint_glyph`/`paint_emoji`. This mirrors the terminal's cell model and avoids constructing per-run text elements or a full `ShapedLine` per row.

The rich renderer remains authoritative for Unicode, emoji/combining context, wrap, selection, search, semantic output targets, hyperlinks, backgrounds, inverse, underline and strikethrough. A missing glyph template also falls back instead of producing incomplete output.

### Running-output snapshots no longer poll unrelated services

Source tracing found a separate reason for 12–15% CPU while a program is running: every output snapshot performed all of the following even when no semantic state changed:

- full-block history reconciliation;
- workspace-bootstrap reconciliation;
- shell-catalog refresh check;
- Git completion/CWD scan and possible refresh;
- clipboard-request handling.

Iteration 55 introduces explicit semantic refresh flags. Pure output bytes still merge into the lossless virtual timeline and repaint at the existing cadence, but the services above run only on block/session/mode/CWD/catalog/clipboard transitions that can change their state.

The 32 ms normal and 64 ms medium snapshot intervals are preserved. The earlier experimental 50/80 ms throttle is removed; performance is not obtained by lowering responsiveness.

## Warning correction

The unused `terminal_text_fits_row` helper reported by the target compiler is removed. The test-only `styled_line_fits_terminal_row` helper remains used by row-geometry regression tests.

## New performance fields

`pane performance sample` now reports:

- `glyph_cache_items`;
- `glyph_cache_hits` / `glyph_cache_misses` / `glyph_cache_evictions`;
- `glyph_variant_shape_samples`;
- `glyph_variant_shape_average_ms` / `glyph_variant_shape_max_ms`;
- `terminal_cell_rows` / `terminal_cell_glyphs`;
- `snapshot_semantic_refreshes`;
- `snapshot_output_only_updates`.

The old `shaped_cache_*` and per-row `shape_*` fields are removed because they represented the failed architecture.

## Expected log signature

For an unchanged font:

1. The first sample may show up to four `glyph_variant_shape_samples`.
2. Every later five-second sample should show `glyph_variant_shape_samples=0`, independent of scroll distance.
3. `glyph_cache_items` should stabilize near the printable repertoire across the four variants, not grow with the transcript.
4. `terminal_cell_rows` should grow when newly materialized rows use the fixed-cell path.
5. During sustained program output, `snapshot_output_only_updates` should dominate and `snapshot_semantic_refreshes` should rise only at command/prompt/CWD/catalog transitions.

If these conditions hold but CPU remains high, Instruments should next determine whether low-level glyph scene submission or GPUI list/layout is dominant. The correct next architecture would be a single custom terminal viewport element/batched surface, not a larger cache.

## Reference patterns

No Warp application source was copied. The independent implementation follows public patterns documented by Warp/WarpUI and GPUI:

- short-lived view descriptions with recyclable unchanged render data;
- imperative custom scene painting for hot surfaces;
- low-level fixed-cell glyph painting inside a bounded layer.

References:

- <https://github.com/warpdotdev/Warp>
- <https://github.com/warpdotdev/Warp/blob/main/WARP.md>
- <https://github.com/warpdotdev/Warp/tree/main/crates/warp-ui>
- <https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md>
- <https://docs.rs/gpui/0.2.2/src/gpui/window.rs.html>

## Target metrics

| Metric | Iteration-55 target |
|---|---:|
| First upward scroll | no progressive cold-scroll viscosity |
| Variant shape calls | <=4 once per typography; 0 afterward |
| UI stalls | none >50 ms |
| P95 input-to-paint | <=16.7 ms |
| P95 PTY-byte-to-frame | <=33 ms |
| Scroll CPU | <=35%, stretch <=30% on the same fixture |
| Running non-output-heavy program | <=8%, continue toward Warp-like 1–4% |
| Idle CPU | <=4%, continue toward roadmap <1% one-core gate |

## Native validation commands

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

## Manual performance procedure

1. Start a fresh release process; do not reuse a previously warmed app.
2. Use the same font, font size, window dimensions and approximately 153 × 37 PTY geometry as `report54log.md`.
3. Restore or generate at least 1,749 ordinary ANSI rows.
4. Record 30 seconds idle CPU.
5. Scroll from tail to the oldest row continuously on the first pass; capture CPU, visible hitching and all `pane performance sample` lines.
6. Repeat the traversal twice without restarting.
7. Run the exact same foreground program used in the Warp comparison and record 30 seconds.
8. Confirm the expected log signature above.
9. Record an Instruments Time Profiler trace for the first pass and inspect GPUI shaping, glyph raster/atlas, scene paint, list layout and Nexus callbacks.
10. Exercise selection, block search, links, wrapped Unicode output, `vim`, `less`, `htop`, inline passthrough and alternate screen.

Suggested launch:

```bash
xcrun xctrace record --template 'Time Profiler' --launch -- ./target/release/nexus-terminal
```

## Known limits

- The packaging environment has no Rust toolchain and is not macOS; compile, Clippy, tests, visual correctness and measured CPU improvement remain unverified.
- Low-level painting still submits one glyph operation per visible non-space cell. This removes shaping and text-element construction but is not yet a single batched terminal viewport.
- Fixed-cell printable ASCII intentionally does not apply contextual font ligatures. Contextual/non-ASCII rows retain rich shaping.
- The existing periodic workspace topology budget from iteration 54 remains; this iteration focuses on scroll shaping and per-snapshot semantic work.
