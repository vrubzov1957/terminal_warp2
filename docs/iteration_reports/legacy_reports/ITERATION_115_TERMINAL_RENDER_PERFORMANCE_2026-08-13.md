# Iteration 115 — terminal geometry and render-performance hardening

**Date:** 2026-08-13  
**Scope:** implement `nexus-terminal-iteration-115-render-performance-research-architecture.md` over iteration 114, using the supplied Warp source only as a behavioral/architectural reference.

## Goals

Iteration 115 addresses two coupled runtime issues reported on macOS: Zsh/Rich emoji occupying more terminal columns than Warp, and materially higher CPU during Rich live redraw and cold scrollback traversal. The implementation keeps the existing architectural invariants: one authoritative projection/terminal model, GPUI-owned application UI, bounded queues/caches, no hard FPS cap, and no second terminal grid.

## 1. Shell-aware terminal width is model authority

`nexus-terminal` now exposes `TerminalWidthPolicy` with two explicit modes:

- `StandardEmojiPresentation` — normal Unicode/VS16 terminal presentation, used before a shell type is proven and for Bash/Enhanced Bash;
- `ZshCompatible` — a VS16/combining presentation selector does not widen an already occupied one-cell base solely because of the selector. Intrinsically wide emoji remain two cells.

The policy is switched only from a trusted Nexus shell-integration OSC marker whose session id has already been validated. A late marker changes only subsequent input; retained scrollback is not retrospectively reflowed. `StyledRun::cell_widths` remains the UI-facing authoritative occupancy metadata.

For fallback/emoji shaping, glyph selection still uses the renderer, but the shaped cluster is normalized so its first glyph starts at the first terminal cell origin. Relative offsets inside a multi-glyph cluster are retained; shaping advance never changes terminal occupancy.

Opt-in diagnostics:

- `NEXUS_TERMINAL_WIDTH_TRACE=1`
- `NEXUS_TERMINAL_GLYPH_TRACE=1`

They are disabled by default and are not performance measurement modes.

## 2. DEC 2026 framing moves before projection work

A bounded `SynchronizedOutputFramer` now sits before `ProjectionEngine::advance` for PTY data. It recognizes DEC synchronized-output markers across arbitrary PTY-read boundaries and holds payload while the frame is active.

Policy:

- timeout: 150 ms;
- maximum retained synchronized payload: 2 MiB;
- repeated `CSI ? 2026 h`: refresh deadline, do not create nested model frames;
- normal close: replay one coherent synchronized frame into the single projection engine;
- timeout/capacity/shutdown: bounded forced flush with a synthetic reset so terminal mode cannot remain stuck;
- bytes outside a synchronized frame remain immediate;
- terminal query/reply ordering is preserved because replies are still produced by the one authoritative projection pass.

This changes DEC 2026 from presentation-only snapshot suppression to parser/model-work coalescing. It does not add a second parser or terminal state.

Projection performance telemetry now distinguishes PTY reads from actual model work, including `pty_read_chunks`, `projection_advance_calls`, `projection_advance_bytes`, synchronized-frame counts/bytes/flush reasons and snapshot publications.

## 3. UI wakeups are frame-coalesced and unrelated animation is change-driven

A pane accepts at most one pending terminal snapshot wakeup before its next GPUI render. Additional terminal notifications are counted as coalesced rather than producing repeated `cx.notify()` calls. There is no fixed 30 FPS limiter or output debounce.

The mascot timer no longer repaints a static terminal merely because the idle mascot clock ticks. Static states do not own a periodic animation task. Animated states run only while visible and relevant, and stop for inactive windows, reduced motion, disabled animation, or a transition back to a static state.

Existing workspace/pane performance telemetry is retained and augmented with terminal frame-request/coalescing counters. This does not pretend to attribute GPUI-internal cursor/input invalidations that are outside the pane’s ownership.

## 4. One direct terminal viewport scene per pane frame

The previous direct path used one GPUI paint canvas per visible 24-row terminal chunk. Iteration 115 keeps chunk-addressable cached data for virtualization but turns direct chunk elements into layout placeholders. After visible item bounds have been recorded, a single pane-level terminal viewport canvas paints all prepared direct chunks that intersect the content mask.

This preserves typed block headers/footers, rich interaction fallbacks, search/selection behavior and GPUI scroll ownership while reducing direct terminal scene submission from multiple chunk canvases to one viewport scene boundary.

The implementation deliberately does **not** introduce a custom Metal renderer. The pinned project interface already exposes a suitable GPUI imperative paint boundary; deeper backend batching remains a later profiler-driven optimization.

Horizontal terminal-scene inset is derived from application zoom rather than hard-coded 100% geometry, so the viewport overlay stays aligned at non-default `Cmd +/-` zoom levels.

## 5. Long-history cache ownership is content-addressed

The redundant virtual-index `item_cache` and 256-item resident-window eviction policy are removed from the terminal viewport pipeline. Lightweight virtual items are materialized directly; expensive terminal source/paint data is cached by stable content identity including block id, output identity/generation, source range, wrap columns and typography.

Caches now use bounded lazy stamped LRU queues plus estimated-byte budgets instead of recentering around the current virtual index. Normal hit/insert/eviction paths are amortized O(1): touches append `(key, stamp)` records and eviction pops stale stamps from the queue; a linear minimum-stamp scan remains only as a defensive fallback for legacy/test state with no touch records. Live output carries an explicit `output_generation`, preventing stale reuse even when `Arc::make_mut` preserves allocation identity.

Normal overdraw is reduced from a full 24-row chunk on both sides to a smaller predictable margin. Painting is still clipped to the content mask.

The research plan made replacement of GPUI `ListState` with a custom cumulative-height/SumTree/Fenwick owner conditional on target Instruments proving list layout/prepaint to be a remaining dominant CPU stack. That proof is unavailable on the packaging host, so iteration 115 intentionally does **not** introduce a second scroll owner or blindly replace the current list. The boundary is now cleaner for such a migration if target profiling justifies it.

## 6. Reproducible performance fixtures

Added:

- `tests/fixtures/rich-render-performance.py` — deterministic ANSI/Rich-like redraw workload with paired emoji and optional DEC 2026 wrapping;
- `tests/fixtures/long-history-100k.py` — deterministic 100k-line scrollback workload;
- `scripts/perf-iteration-115.sh` — target-Mac measurement protocol.

Performance comparisons must use release/profile builds, identical terminal geometry/font/line-height/display refresh for Nexus and Warp, and **must not** use semantic-paint tracing. Activity Monitor percentages are coarse evidence; Instruments Time Profiler plus Core Animation/Metal frame pacing is the primary acceptance source.

## Acceptance gates

Correctness:

- Zsh one-cell base + VS16 does not widen solely because of VS16;
- Bash/unknown use standard presentation;
- inherently wide emoji, ZWJ, combining sequences, right-edge wrap, copy/selection/hit-testing remain coherent;
- DEC 2026 split/repeated/open-close/timeout/capacity/shutdown cases stay bounded;
- active TUI/alternate-screen behavior does not regress.

Rendering/performance on target Mac:

- same reported Rich workload no longer wraps earlier than Warp because of the Zsh VS16 policy;
- synchronized Rich frames produce model-advance counts near completed-frame counts rather than PTY-read counts;
- direct terminal viewport reports one layer/scene boundary per pane frame;
- static mascot causes zero periodic terminal repaint;
- 100k-line cold and warm scroll does not show the old 256-index cache recenter cliff;
- sustained CPU target is approximately no worse than 1.3× Warp under matched fixtures while preserving frame rate and input latency;
- no artificial 30 FPS cap is introduced.

Native release gates remain mandatory:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
cargo build --workspace --all-features
```

## Explicit non-goals

- no “all emoji are width 1” rule;
- no UI-owned Zsh width exception;
- no duplicate terminal grid/parser;
- no 30 FPS cap or coarse output sleep/debounce;
- no unbounded synchronized-output buffer;
- no per-cell GPUI `Text`/`Div` tree;
- no custom Metal renderer without a separate measured justification;
- no custom cumulative-height scroll owner without target-profiler evidence that the remaining `ListState` work warrants it.
