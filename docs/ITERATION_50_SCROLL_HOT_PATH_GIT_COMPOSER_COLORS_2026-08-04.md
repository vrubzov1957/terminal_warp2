# Iteration 50 — scroll hot path, Git chrome and composer colors

Date: 2026-08-04

## Scope

This iteration starts from the complete iteration-49 repository and uses the supplied `report49log.md` trace plus the `current-49-1`, `current-49-2-path`, `warp-49-color` and `warp-git-demo-1` reference images. It continues the viewport-aware GPUI architecture without lowering frame rate, snapshot cadence or transcript retention. It also corrects Git status chrome, removes the path-result badge, aligns the Loguru ANSI palette with the supplied Warp comparison and makes the native Bash/Zsh composer theme explicit.

The implementation remains on GPUI `ListState` and uses Warp only as an architectural reference. No Warp source code was copied and no new third-party package was introduced; `serde_json` was already part of the workspace dependency graph and is only enabled for `nexus-app`.

## Diagnosis from the iteration-49 trace

The supplied performance trace contains 26 pane samples for a timeline with about 1,502 virtual items.

- During the five high-activity intervals, the pane produced an average of 56.4 render samples per second, ranging from 52.8 to 58.8.
- GPUI materialized only 20–30 items at a time, confirming that the iteration-49 viewport boundary was working.
- Those same five intervals accumulated 10,142 new viewport-cache misses, averaging 2,028 preparations per interval, even though `snapshot_updates=0` and `snapshot_repaints=0` throughout them.
- Low-activity intervals averaged about 2.9 render samples per second and did not accumulate new misses once the viewport stopped moving.
- The measured `PaneView::render` body averaged about 0.052 ms during active scrolling, so the remaining cost is primarily downstream item preparation, GPUI element construction, text shaping/layout and painting rather than PTY publication or model synchronization.

The root cause was the iteration-49 cache policy: it retained only a small window around the latest viewport. Back-and-forth scrolling repeatedly evicted and reconstructed rows that had just been visited. In addition, the fast ANSI path created one GPUI child element for every ANSI run, multiplying layout nodes for Loguru-style lines with many color segments.

## Bounded resident viewport cache

`TimelineViewportPipeline` now retains prepared virtual items in a bounded resident cache instead of pruning them to the latest viewport window.

- The resident limit is 4,096 prepared items, enough to keep the supplied 1,502-item stress transcript warm after its first traversal while remaining bounded for much larger histories.
- Below the resident limit, cache hits do not update an LRU queue. This keeps the common scrolling hot path to a hash lookup, an `Arc` clone and a hit counter.
- At the limit, per-frame recency stamps and a compacted queue provide bounded least-recently-used eviction.
- Model splices still invalidate from the first changed virtual index; typography changes and full structural changes still clear the cache.
- Cache activity telemetry now reports per-sample preparations and evictions in addition to cumulative hits, misses and retained item count.

This preserves GPUI viewport materialization: the list still constructs elements only for the requested visible/overdraw range. The larger resident cache stores lightweight prepared row data, not live element trees or shaped layouts for the complete transcript.

## Single-element fast ANSI rows

The ordinary one-row ANSI path now concatenates each `StyledLine` into one `SharedString` and supplies its style boundaries to one GPUI `StyledText` through `TextRun` values. It no longer creates a separate flex child for every ANSI run.

The renderer preserves:

- ANSI foreground colors;
- background colors and inverse video;
- bold and italic font traits;
- faint opacity;
- underline and strike-through.

Selection, search, semantic links/IPs, syntax presentation and wrapped rows continue through the existing rich renderer. The optimization is therefore limited to rows that already satisfied the fast-path capability checks.

## Performance telemetry

Pane samples retain the iteration-49 fields and add:

- `viewport_cache_preparations` — new prepared-item cache misses since the previous sample;
- `viewport_cache_evictions` — resident-cache evictions since the previous sample.

On the target Mac, a warmed 1,502-item back-and-forth scroll should show zero or near-zero preparations after the first complete traversal. A larger transcript may evict rows only after exceeding the 4,096-item resident budget. The CPU target must be measured on the target GPUI/macOS runtime; dependency-free validation cannot prove a specific Activity Monitor percentage.

## Git chrome

Git context now carries three display statistics:

- changed file count from porcelain-v2 status records, counted once per path record;
- added line count from `git diff --numstat HEAD --`;
- deleted line count from the same numstat result.

Binary numstat markers are treated as zero line additions/deletions. Untracked files contribute to the changed-file count but not to line totals because they are not part of `git diff HEAD` until added to the index.

Composer Git chrome is shown only when an actual branch name is available. A repository with no resolved branch, including detached HEAD, does not show either Git badge.

- Clean state renders a faint gray `±0`.
- Dirty state renders a faint changed-file count, a faint bullet, green `+N` and red `-N`.
- The Git review action remains enabled only when a branch exists, the repository is known and Git review is enabled.

## Terminal and composer colors

The normal ANSI palette now maps:

- standard green to `#5ee561`, making Loguru timestamps visibly brighter;
- standard cyan to muted green `#7bad9b`, matching the supplied source/path reference more closely;
- bright cyan remains the existing vivid turquoise used by message text.

The semantic transcript palette and terminal-grid palette use the same values so native capture and block output do not diverge.

The enhanced composer continues to use gpui-component's Bash Tree-sitter editor. Instead of tinting the whole input according to command/path validity, it now uses neutral terminal foreground as the base and installs an explicit global `HighlightTheme` named `Nexus Shell`. Commands/functions, strings, variables, operators, comments and special variables receive distinct terminal-compatible colors. Command/path validation remains available through diagnostics and does not alter execution semantics.

## Path badge removal

The path-decoration summary chip has been removed from composer chrome. Path scanning, completion, diagnostics, underlines and validation state remain active; only the persistent `N path • N denied • N broken` badge is gone.

## Tests and structural contracts

New or updated Rust tests cover:

- repeated cache hits not growing the recency queue below the resident limit;
- a complete forward/reverse traversal of the supplied 1,502-row scale without new misses on revisit;
- changed-file and numstat parsing, including binary entries;
- suppression of Git badges without a branch, including detached HEAD;
- clean and dirty Git badge models;
- shell highlight colors differing from the neutral editor foreground.

`scripts/validate-iteration-50.py` provides a dependency-free contract for cache structure, one-element ANSI rows, telemetry, Git statistics and gating, palette changes, path-chip removal and composer theme setup.

## Validation commands

Dependency-free validation:

```bash
python3 scripts/static-validate.py
for n in $(seq 43 50); do
  python3 "scripts/validate-iteration-$n.py"
done
python3 -m py_compile scripts/*.py
```

Target Rust/macOS validation:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

## Manual acceptance

1. Open the same roughly 1,500-item transcript used for `report49log.md`, traverse it once, then scroll repeatedly in both directions. Confirm `viewport_cache_preparations` falls to zero after warm-up while `viewport_cache_hits` continues rising.
2. Confirm `materialized_items` remains close to the visible/overdraw range rather than the resident cache size or `virtual_items`.
3. Compare Activity Monitor CPU with iteration 49 using the same window size and scroll gesture. Record idle and intensive-scroll ranges together with the new preparation/eviction fields.
4. Scroll a transcript larger than 4,096 items and confirm cache size remains bounded and evictions increase without missing, reordered or stale rows.
5. Run the supplied Loguru program and compare with `warp-49-color`: timestamps should be brighter green, source/path segments muted green and message text vivid turquoise.
6. Open a non-Git directory and a detached-HEAD repository. Confirm no branch or changes badges appear.
7. In a clean branch, confirm the changes badge is faint `±0`. Modify one file with one added and one removed line and confirm the segmented display follows `1 • +1 -1` with gray/green/red segments.
8. Type representative Bash/Zsh input such as `FOO=bar printf '%s\n' "$FOO" && git status # note`. Confirm Tree-sitter token colors are visibly distinct while the text remains editable and execution is unchanged.
9. Trigger path completion and invalid-path diagnostics. Confirm validation still works but the path summary badge does not return.
10. Repeat selection, search, ANSI inverse/background, SSH and alternate-screen smoke tests to verify the rich path and fallback behavior remain intact.
