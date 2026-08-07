# Iteration 66: block interaction, copy priority, SSH bulk-close and render-path audit

**Date:** 2026-08-07  
**Source slice:** `nexus-terminal-iteration-65-result.zip`  
**Status in packaging environment:** candidate, native macOS/Rust gates still required

## Scope

This pass follows target-Mac acceptance of iteration 65 and addresses five interaction regressions without replacing the iteration-59 virtual timeline architecture:

- a whole block must be selectable from its metadata header, command text, output or footer, not only from empty/output areas;
- the floating scroll-to-block-bottom control must own its pointer events and never select the block underneath it;
- keyboard copy must have one explicit priority order across composer text, transcript text and whole-block selection, including PC `Ctrl+C` semantics while a foreground command is running;
- `Close other tabs` / `Close tabs to right` must include SSH session tabs;
- ordinary block clicks must not opt the transcript into the expensive rich rendering path or change semantic highlighting/chrome geometry.

## Root cause of the click/visual regression

Iteration 59 intentionally made normal output rendering display-first. Output is split into 24-line chunks, a bounded 256-item viewport cache is maintained, and the direct scene renderer is used whenever interaction features do not require rich GPUI elements. Semantic URL/path/IP interaction is scoped to the hovered block while the platform modifier is held.

The later whole-block selection work accidentally created a `TimelineSelection` immediately on every plain mouse-down. `render_timeline` treats the presence of a transcript text selection as a reason to materialize the full timeline transcript. Therefore a simple press, before the pointer had actually dragged text, temporarily switched the timeline from the display/direct path to rich transcript rendering. That explains both observations from target testing:

- semantic IP decoration appeared only while the mouse button was held;
- spacing/chrome could change until mouse-up.

It also introduced an avoidable O(total retained transcript) interaction cost, which is unacceptable for the iteration-59 large-output target.

## Interaction model after this iteration

### Plain pointer interaction

Mouse-down stores only a pending block id and pointer origin. It does not build the transcript and does not create `TimelineSelection`.

If the pointer is released without a real drag, the pending interaction becomes a single whole-block selection. This applies to metadata, command text, output and footer.

If the pointer moves at least 3 physical pixels while the left button remains down, text-selection mode is activated. Only at that point are transcript offsets resolved and rich selection rendering allowed. The threshold prevents tiny high-DPI pointer jitter from changing modes.

`Cmd`, `Shift` and `Cmd+Shift` keep the separate whole-block multi-selection behavior introduced previously.

### Block chrome

Filter, syntax and three-dot controls stop their own left-button mouse-down before it reaches the block header. The floating scroll-to-block-bottom button is additionally occluding and stops both mouse-down and click propagation. These controls therefore cannot accidentally create/replace a block selection.

## Clipboard state machine

Keyboard copy uses one helper and one ordering:

1. non-empty selected text in the Native Input composer;
2. explicit transcript text selection;
3. selected whole blocks in timeline order.

Whole-block `Copy` includes command plus output. `Copy commands` includes commands only. Existing block action formatting remains the single implementation used by keyboard and menu paths.

On macOS, `Cmd+C` remains application copy and does not interrupt a foreground process.

On PC keyboards, foreground `Ctrl+C` first copies any explicit Nexus selection according to the same priority, then still sends the normal terminal interrupt. With no explicit selection it behaves as a normal interrupt. At an idle native prompt, the existing clear-draft action now copies first when an explicit selection exists and clears only when there is nothing to copy.

## SSH bulk tab close

Connected SSH panes require confirmation when closed individually. That guard previously caused bulk `Close other tabs` and `Close tabs to right` to silently skip every connected SSH tab.

An explicit bulk-close menu action now terminates SSH session tabs through the existing `close_tab_at` / pane session lifecycle. The safety skip is retained for local tabs with running/unsaved interactive work. SSH transfers and forwards are not pane-owned and remain under the connection broker lifecycle, so closing a session tab does not create a parallel transport cleanup path.

## Render-path and performance audit against iteration 59

The following iteration-59 invariants were compared directly with the current source and intentionally retained:

- `TIMELINE_OUTPUT_CHUNK_LINES = 24`;
- `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`;
- `timeline_direct_output_chunk_allowed` has the same display-first predicate as iteration 59;
- whole-block selection and a pending click are not inputs to that predicate;
- the full `timeline_transcript()` is still constructed only when transcript text selection requires it;
- ordinary pointer hover stays display-first;
- semantic rich output remains scoped to platform-modifier hover of one block;
- virtual `ListState`, source/paint chunk caches and the custom direct paint path were not replaced or expanded.

Iteration 66 specifically removes the post-59 regression where mouse-down itself enabled transcript selection. Whole-block selection is lightweight state and does not invalidate direct output chunks.

Structured `INFO` logs were added only on actual semantic/rich-mode transitions, not on every mouse move. They report previous mode/block, next mode/block and the reason. This makes future target logs capable of explaining why presentation changed without turning pointer motion into a logging hot path.

## Validation in the packaging environment

Dependency-free contracts cover:

- deferred text-selection activation;
- header/command block click ownership;
- scroll button event occlusion;
- clipboard priority and PC foreground `Ctrl+C` behavior;
- SSH bulk close;
- unchanged iteration-59 direct-render predicate/cache constants;
- transition logging remaining platform-modifier scoped;
- all iteration 58-65 validators remaining wired.

The packaging host is Linux and does not provide Cargo, rustc, rustfmt, Clippy, zsh or a macOS GPUI/Metal runtime. Source validation is therefore not a substitute for the native gates below.

## Target-Mac acceptance

Run exactly:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info cargo run -p nexus-app
```

Manual acceptance:

1. Click block CWD/duration/status, command text, output and footer. Each plain click selects that block.
2. Click filter, syntax, three-dot and scroll-to-bottom controls. None selects the block underneath as a side effect.
3. Select multiple blocks using `Cmd`, `Shift` and `Cmd+Shift`; press `Cmd+C`. Clipboard must contain commands and outputs in timeline order.
4. Select composer text and press copy while blocks are selected. Composer selection wins.
5. Select transcript text while blocks are selected. Transcript selection wins when the composer has no text selection.
6. On a PC keyboard mapping, select transcript text while a foreground command is running and press `Ctrl+C`. Clipboard receives the selection and the command is interrupted.
7. Open several local and SSH tabs and invoke `Close other tabs` / `Close tabs to right`. SSH session tabs in scope close; local unsafe running tabs retain the existing confirmation safety.
8. Hold/release the mouse over ordinary output without dragging. IP/path semantic decoration and block chrome must not switch merely because the mouse button is held.
9. Hold `Cmd` over semantic output. Only the hovered block may enter semantic enrichment. Check `timeline semantic enrichment changed` logs for the reported reason.
10. Re-run the large-output fixture used for iteration 59. Normal scrolling must remain on the 24-line, bounded-cache direct path and must not build the full transcript on ordinary block clicks.
