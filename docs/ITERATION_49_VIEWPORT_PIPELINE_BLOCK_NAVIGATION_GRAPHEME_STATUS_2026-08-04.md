# Iteration 49 — viewport-aware timeline pipeline, block navigation, one-shot tab results and grapheme cells

Date: 2026-08-04

## Scope

This iteration starts from the complete iteration-48 repository and uses the supplied `render48log.md` trace plus `current-48-1.png`. It targets the remaining CPU cost of long virtual timelines without lowering the snapshot cadence, reducing retained output or hiding rows. It also adds block-local bottom navigation, changes the tab result marker into a one-shot background-completion report and makes transcript geometry grapheme-aware.

The implementation remains on GPUI `ListState`; it does not copy Warp source code and does not add a new third-party dependency. `unicode-segmentation` was already present in the workspace dependency set and is now enabled for the two affected crates.

## Runtime diagnosis

The supplied trace separates model/snapshot work from downstream list work:

- long timelines repeatedly report about 297–301 pane render samples per five seconds even when `snapshot_updates=0` and `snapshot_repaints=0`;
- `PaneView::render` itself is usually about 0.03–0.04 ms in those intervals;
- model synchronization is usually around 0.001 ms;
- the timeline contains roughly 1,300–1,500 logical virtual items in the recorded sessions.

The persistent idle cost therefore does not originate in PTY publication or virtual-model merging. It is correlated with GPUI repeatedly requesting, laying out and painting a larger materialized window for a long list. Iteration 48 still used 480 px of overdraw above and below the viewport and rebuilt plain text, wrap ranges and row-fit decisions whenever a requested output item was reconstructed.

## Viewport-aware pipeline

`TimelineViewportPipeline` now sits between GPUI's item request closure and `TimelineVirtualModel`.

It provides:

- a bounded cache of prepared virtual items keyed by stable virtual index;
- explicit tracking of the range GPUI requested during the current frame;
- a materialized range captured from the previous completed request pass;
- a measured visible range derived from `ListState::viewport_bounds` and `bounds_for_item`;
- invalidation beginning at the first changed virtual index after model splice;
- full invalidation when typography or the complete model changes;
- bounded pruning around the latest materialized range.

Output items cache their plain text, grapheme-safe terminal wrap ranges and one-row eligibility. Repeated 60 Hz scroll/paint passes therefore reuse preparation work instead of recomputing it for each visible row.

The fixed 480 px overdraw was replaced with a typography-derived budget of about four terminal rows, clamped to 48–96 px. This preserves a small measurement cushion while materially reducing off-screen item construction.

## Diagnostic telemetry

The existing five-second pane performance sample now also reports:

- `materialized_items` — the most recently requested GPUI item range;
- `visible_items` — the subset intersecting the viewport;
- `viewport_cache_items` — prepared items retained by the pane-local cache;
- `viewport_overdraw_px` — the typography-derived GPUI overdraw budget in pixels;
- `viewport_cache_hits` and `viewport_cache_misses` — cumulative preparation reuse counters.

Together with `virtual_items`, `render_samples`, `snapshot_updates` and `snapshot_repaints`, these fields distinguish retained model size from actual per-frame materialization.

## Block-local scroll-to-bottom action

The virtual timeline resolves the block under the pointer from rendered item bounds. When the pointer is over a block and that block's footer is below the viewport, a compact down-arrow control appears in the lower-right overlay of the timeline, directly above the composer region.

The control calls `ListState::scroll_to_reveal_item` for the hovered block footer. For a footer below the viewport this moves the minimum required distance, placing the block bottom at the viewport bottom. It disables global tail-follow for the action, so scrolling a historical block does not unexpectedly jump to the newest session output. Hover state is cleared when the pointer leaves the timeline.

## One-shot background completion marker

The tab result dot now follows a pane-local state machine:

- `Idle`;
- `Running(block_id)`;
- `Unread { block_id, failed }`;
- `Acknowledged(block_id)`.

A terminal block result becomes unread only when it completes while the tab is inactive. Opening or focusing the tab acknowledges that exact result. Subsequent tab switches do not recreate the marker from the unchanged completed snapshot. A later command can enter `Running` with a new block ID and produce a new unread result.

The tab strip no longer derives a permanent red/green dot from the last exit code. It renders a 6 px success/failure dot only for unread background completion and only while no foreground command or connection spinner is active.

## Grapheme-correct terminal geometry

`TranscriptBuffer` now models a rendered grapheme with one leading cell and explicit continuation cells for the remaining terminal columns. Incoming Unicode scalars are joined to the previous grapheme when Unicode segmentation says the combined sequence remains one extended grapheme cluster.

This covers:

- ordinary wide emoji;
- emoji plus skin-tone modifiers;
- ZWJ family sequences;
- regional-indicator flags;
- combining marks and variation sequences.

Overwrite, backspace, cursor positioning and line erasure normalize against grapheme boundaries. Materialization emits the grapheme text once and skips continuation cells, so the displayed string no longer contains artificial padding while its terminal-column geometry remains correct.

Timeline wrapping, one-row eligibility and pointer column-to-byte conversion now iterate extended grapheme clusters and use `UnicodeWidthStr`. A pointer can no longer resolve to a byte inside a multi-scalar emoji.

## Tests

New unit contracts cover:

- two-column emoji without padding text;
- ZWJ emoji overwrite;
- backspace over a modified wide emoji;
- combining mark and flag column width;
- grapheme-safe hard wrapping;
- grapheme-safe terminal hit testing;
- one-shot background result acknowledgement;
- a later background command replacing an acknowledged result;
- viewport request-range tracking.

`scripts/validate-iteration-49.py` provides a dependency-free structural contract for environments without the pinned Rust toolchain.

## Validation

Dependency-free validation:

```bash
python3 scripts/static-validate.py
for n in $(seq 33 49); do
  python3 "scripts/validate-iteration-$n.py"
done
```

Target macOS validation:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

## Manual acceptance

1. Open the same long block used for `render48log.md`, stop all output and leave the pointer idle. Confirm `materialized_items` stays close to the visible range rather than the total `virtual_items`, and verify lower idle CPU in Activity Monitor.
2. Scroll the long block intensively. Confirm `viewport_cache_hits` grows much faster than misses after the first frame and no output row disappears.
3. Compare a short and a long block at rest. Confirm retained `virtual_items` may differ greatly while `materialized_items` remains viewport-bounded.
4. Hover a block whose footer is below the screen. Confirm the down-arrow appears at the lower right; click it and confirm that block's footer aligns with the bottom of the timeline rather than jumping to the latest unrelated block.
5. Move the pointer outside the timeline or hover a fully visible block. Confirm the down-arrow is hidden.
6. Start a command, switch to another tab, and let the first command complete. Confirm one green/red dot appears on the background tab. Open that tab and confirm the dot disappears permanently for that result, including after switching away again.
7. Start another command in that tab, leave it in the background and let it complete. Confirm a new result dot may appear.
8. Print `💩`, `👍🏽`, `👨‍👩‍👧‍👦`, `🇷🇺` and `é` next to aligned columns, overwrite them with carriage-return output and select across them. Confirm wrapping, layout, overwrite and selection remain column-correct.
9. Repeat selection, search, links/IP enrichment, per-block syntax mode, SSH and alternate-screen smoke tests to confirm the rich render path and terminal fallback remain intact.
