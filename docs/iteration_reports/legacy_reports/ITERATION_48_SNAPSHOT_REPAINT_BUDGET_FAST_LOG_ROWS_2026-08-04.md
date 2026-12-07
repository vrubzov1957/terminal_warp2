# Iteration 48 — snapshot/repaint budget, fast log rows and active-tab status truth

Date: 2026-08-04

## Scope

This iteration starts from the complete iteration-47 repository and uses the target-Mac `render-47.md` trace plus the supplied Nexus/Warp screenshots. It addresses the remaining CPU gap during continuously animated output and fast timeline scrolling, removes the stale production warning, corrects the left tab status dot while a command is running, and aligns Loguru ANSI blue/cyan output with the Warp reference.

The 100,000-line retention budget, ordered running-output deltas and viewport virtualization are unchanged. No output is dropped and no line cap is introduced as a performance workaround.

## Runtime diagnosis

The trace shows two materially different states:

- idle panes render only about 5–9 times per five seconds;
- while the Python progress UI is active, the pane repeatedly reaches 298–301 renders per five seconds, effectively 60 Hz;
- the median pane repaint rate across the recorded samples is about 57 Hz and the observed maximum is about 60 Hz;
- `PaneView::render` itself remains very small, usually roughly 0.03–0.10 ms, so the unmeasured cost is downstream GPUI list materialization, text shaping, layout and paint;
- the virtual model synchronization cost is typically around 0.001–0.003 ms and is not the primary bottleneck.

Iteration 47 removed the duplicate per-PTY-chunk wakeups from the hidden `TerminalView`, but the semantic projection still published small live outputs on a 16 ms budget. A continuously rewritten progress row therefore legitimately woke the visible block tree at display cadence.

## Frame-budgeted semantic snapshots

Ordinary live semantic output now publishes on a 32 ms budget instead of 16 ms. Medium output uses 64 ms instead of 50 ms; large and huge budgets remain 125/250 ms.

This targets roughly 30 updates per second for small animated output while preserving smooth progress animation. Prompt authorization, command lifecycle transitions, mode changes, interrupt state and other critical projection changes still bypass the cadence and publish immediately.

The PTY reader, transcript parser and retained history continue to consume the complete byte stream at full speed. Only visible snapshot publication is frame-budgeted.

## Occluded-tail repaint suppression

Incoming ordered deltas are still merged immediately into the persistent virtual model. When the user has scrolled above the live tail, however, a pure update to the occluded active block no longer calls `cx.notify()`.

A repaint is still forced for:

- session or block lifecycle changes;
- active-block, block-count, mode or foreground-input ownership changes;
- bootstrap transitions;
- active selection or block search;
- any update while the viewport is at/near the tail.

Scrolling itself renders the latest already-merged model, so suppressing a redundant notification cannot lose output. This specifically avoids combining 60 Hz inertial list painting with an additional stream of bottom-row progress repaints while the bottom is off-screen.

Pane telemetry now reports both `snapshot_updates` and `snapshot_repaints`, allowing the next target run to verify how many ordered updates were merged without waking an occluded viewport.

## Fast path for large ordinary log rows

The variable-height list previously rebuilt the rich transcript presentation for every visible output line on every scroll frame. Even when selection, search, syntax highlighting, links/IP enrichment and hover state were all inactive, it still:

- allocated a plain-text copy;
- generated terminal hard-wrap ranges;
- sliced styled runs;
- rebuilt selection/target/syntax breakpoints;
- rescanned ANSI style runs for each segment.

Large ordinary lines that already fit one terminal row now bypass that machinery. Their existing ANSI `StyledRun` values are rendered directly, preserving foreground/background, inverse, bold and faint attributes. The rich path remains authoritative whenever wrapping or an interactive feature is required.

This optimization is keyed to capabilities, not line count reduction: the list still exposes every retained row allowed by the transcript budget.

## Tab state

The left lifecycle dot is hidden while a real foreground command is active. It no longer displays the previous command's red/green result during the current process. Connection spinners remain available during SSH/session establishment, and the result dot returns after the command reaches a terminal state.

The obsolete non-test `block_status_needs_attention` helper was removed; its small test-only predicate is local to the test helper, eliminating the target build dead-code warning without a warning suppression.

## Warp-aligned Loguru colors

Pixel inspection of the supplied screenshots identifies the dominant Warp Loguru color as `#17e1dc`, while the Nexus screenshot was dominated by the old muted `#7bad9b`. Loguru uses normal ANSI cyan for module/function fields and normal blue plus bold for DEBUG-level content.

Normal ANSI blue and cyan now both map to `#17e1dc` in the terminal-grid and semantic-transcript palettes. Normal green remains `#7bad9b` for timestamps and other intentionally subdued green fields. Program-owned ANSI attributes remain authoritative; Nexus does not infer log levels from text.

## Validation

Dependency-free validation:

```bash
python3 scripts/static-validate.py
for n in $(seq 33 48); do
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

1. Run the supplied Python summarizer at the live tail. Confirm `render_samples` settles near 150–170 per five seconds rather than 300, while the progress animation remains visually smooth.
2. Scroll rapidly upward while the summarizer continues. Confirm `snapshot_updates` continues increasing but `snapshot_repaints` falls while the live tail is outside the viewport.
3. Scroll through a completed block containing thousands of ANSI Loguru rows and compare Activity Monitor with iteration 47; the direct styled-row path should reduce list layout/paint CPU without reducing retained rows.
4. Return to the tail and confirm the newest progress state appears immediately and continues updating.
5. Start a command after a failed command. Confirm the previous red left status dot disappears for the duration of the running process and returns with the new final result.
6. Compare the same Loguru output in Nexus and Warp. Module/function and DEBUG-colored text should use bright turquoise `#17e1dc`; timestamps should retain subdued green.
7. Run `cargo clippy ... -D warnings` and confirm the stale `block_status_needs_attention` warning is absent.
8. Enter an alternate-screen program after prolonged block output and confirm the lossless terminal mirror still takes over correctly.
