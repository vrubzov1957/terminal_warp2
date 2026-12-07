# Iteration 46 — block chrome alignment, sidebar overlay and compiler recovery

Date: 2026-08-04

## Scope

This iteration starts from the complete iteration-45 repository and addresses the target-macOS compiler report, one local dead-code warning, the first visual regressions exposed by the variable-height timeline, and the right-side panel geometry.

The iteration deliberately leaves the projection, incremental transcript and virtual-list ownership model unchanged because the supplied performance telemetry shows that the iteration-45 hot path is operating comfortably below the frame budget.

## Compiler and warning recovery

The virtual block header attached `on_click` to a plain GPUI `Div`. With the pinned GPUI 0.2.2 API, click handling is provided by `StatefulInteractiveElement`, so the focus surface must first receive a stable ID. The header now uses `virtual-block-focus-{block-id}` before registering its listener.

`ipv4_segments` is a test convenience wrapper; production code consumes `ipv4_ranges` directly. The wrapper is now compiled only for tests, removing the `dead_code` warning without suppressing warnings globally.

The separate Cargo future-incompatibility notice for transitive `block` and `proc-macro-error2` packages is not hidden or upgraded in this focused change. It needs a dependency/toolchain compatibility pass on the target macOS machine.

## Timeline block chrome

The virtualized command header, each output row and notice footer now use one horizontal geometry and one state-derived surface color. The command header no longer owns a narrower rounded border while output is rendered as an unrelated unframed region.

Normal blocks use a restrained borderless surface. Focus, range selection and failed exit states are represented by the existing tint palette rather than extra outlines. Empty footers are lightweight spacing only, so completed blocks no longer leave an outlined empty strip between output and the next command.

The inline collapse chevron was removed. Collapse/expand remains available from the block context menu, which prevents a control adjacent to the syntax selector from unexpectedly changing the virtual item order and scroll position.

## Optional syntax selector

A new `[blocks].show_syntax_selector` setting controls the per-block `text` / `bash` / `python` presentation button. It defaults to `false` and is exposed in Settings → Terminal.

When disabled, the virtual render state does not clone the syntax-mode map and no selector entity/listener is constructed for block headers. The legacy diagnostic timeline follows the same setting.

## Right-side panel and menu layering

The right panel is now an absolute child anchored to the terminal surface's top, right and bottom edges. Opening or closing it no longer participates in terminal flex sizing, so block width and PTY geometry remain stable. With no active session, the panel remains attached to the right edge instead of becoming the first left-aligned flex child.

Block context-menu dismissal and menu surfaces are deferred with explicit paint priorities. The panel remains above ordinary timeline content, while a block context menu is painted above the panel when their areas overlap.

## Performance review

The supplied log contains 3,381–3,421 virtual items. Most five-second samples report approximately 0.03–0.04 ms average pane render-tree construction and approximately 0.001 ms average virtual-model synchronization. The largest observed temporary sample remains below 1.9 ms, far below a 16.7 ms 60 Hz frame budget.

These measurements cover CPU-side pane render/model work, not compositor presentation or GPU frame time. No projection or timeline-retention algorithm was changed in this iteration; only the optional control path is made cheaper when disabled.

## Validation

Dependency-free validation:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-33.py
# …
python3 scripts/validate-iteration-46.py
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

1. Build on the pinned GPUI 0.2.2 dependency and confirm the virtual block focus surface compiles.
2. Run a command with long Loguru output. Confirm command metadata, command text and output share the same left/right geometry and no empty outlined footer remains.
3. Confirm the header exposes no collapse chevron. Use the context menu to collapse and expand output without an adjacent control moving the command relative to its output.
4. Confirm the syntax selector is absent by default. Enable it in Settings → Terminal, verify it appears, cycles presentation modes, and disappears again after disabling.
5. Open and close the right panel while watching a long line and PTY-reported width. The terminal must not reflow or resize.
6. Close the last session while leaving the right panel open. It must remain anchored to the right edge.
7. Open a block context menu near the right edge. The menu must paint over the side panel rather than underneath it.
