# Nexus Terminal — iteration 97: composer AutoGrow, input latency and UTF-8 integrity

**Date:** 2026-08-11  
**Status:** candidate / target-Mac acceptance required

## Scope

Iteration 97 follows the semantic-highlighting stabilization from iteration 96. The requested work is deliberately split into three independent concerns:

1. remove clear input-hot-path inefficiencies visible in `it96run.md` without changing the now-correct semantic colour model;
2. replace the fixed-height composer with a native multiline AutoGrow editor that grows with soft-wrap/hard-line content, caps at half the window, and then scrolls internally;
3. audit and regression-test UTF-8 preservation from the native editor through PTY submission and Nexus history persistence.

The Warp research already established a core invariant that remains unchanged: one native `InputState` owns draft, cursor, selection, IME, undo/redo, multiline and wrapping. No mirrored editor or second text layer is introduced.

## Runtime evidence from it96run.md

The supplied trace shows that semantic classification itself is no longer the source of the old random colour changes, but it exposes two avoidable costs:

- 11 editor snapshots produced 22 semantic range publications while the same already-existing path was revalidated 11 times as later arguments changed;
- the patched `gpui-component` still emitted 68 `semantic paint pass` and 203 `semantic paint range` records at DEBUG cadence, including repeated frames where text/ranges were unchanged.

The pane/timeline renderer metrics are comparatively small in the same trace: render average is about 0.142 ms, render maximum about 0.244 ms, and terminal direct-paint average about 0.120 ms. Therefore this iteration does not rewrite the terminal renderer. It removes the high-confidence semantic/input-path overhead instead.

The trace also contains the expected Cyrillic path fragment `Документы` 99 times and contains no `Ѓ�алом` or replacement-character form. Current evidence therefore does not reproduce the historical corruption.

## Semantic hot-path changes

### Short exact path-result reuse

Path validation now keeps a short-lived cache keyed by the exact semantic `PathToken` set. Equality includes ranges/text/path context, so a result is not reused after the token itself moves or changes. Deterministic recent results are reused when the user simply continues typing later arguments.

This preserves the product behaviour:

- a changed/new path is still validated asynchronously;
- positive existing-path truth can still arrive after synchronous command semantics;
- stale generations remain rejected;
- an unchanged already-validated path does not force another filesystem round-trip and second presentation wave on every unrelated keypress.

Timed-out/unknown results are not treated as durable positive truth.

### Renderer tracing is isolated from semantic DEBUG

Per-frame paint diagnostics now use the dedicated target `nexus::composer_semantic_paint` at TRACE. Change-driven semantic classification/publication remains under `nexus::composer_semantics` DEBUG.

`NEXUS_SEMANTIC_TRACE=1` therefore remains suitable for behavioural/latency investigation. `NEXUS_SEMANTIC_PAINT_TRACE=1` is explicit deep renderer instrumentation and should not be used to judge input responsiveness.

The local patched-dependency stamp now includes both the upstream `gpui-component` fingerprint and the Nexus patch implementation fingerprint. This fixes the iteration-96 target symptom where an already-prepared patched copy could survive a patcher change and continue emitting the old DEBUG paint messages.

## Multiline composer architecture

### Native AutoGrow is authoritative

The composer keeps the same `gpui_component::input::InputState` for the pane lifetime and uses native AutoGrow + soft wrapping. The fixed three-row `CodeEditor` configuration is removed from the production composer.

The host patch exposes only narrow presentation/layout seams:

- current visible AutoGrow rows;
- total wrapped visual rows before the AutoGrow cap;
- update of AutoGrow `max_rows` without replacing editor state.

The host does not implement its own text wrapping, cursor model or scroll offset.

### Half-window cap belongs inside AutoGrow

The complete composer is capped at 50% of the current viewport. The allowed native `max_rows` is derived from:

- viewport height;
- composer chrome height;
- editor vertical padding;
- terminal font size and line height.

It is calculated at pane creation, on window resize, and when configuration changes alter font size/line height.

This detail is important: merely clipping a very tall AutoGrow editor in a parent would leave the input widget believing it has a much larger layout, which can undermine its own internal cursor/scroll calculations. Capping AutoGrow itself makes `gpui-component`'s native `scroll_size`/cursor scrolling authoritative after overflow.

### Grow, push timeline, then internal scroll

Behaviour is now:

1. one visual row → compact composer;
2. soft wrap or explicit newline adds native visual rows → composer grows and the timeline loses the corresponding height, so blocks are pushed upward;
3. when the complete composer reaches 50% of the viewport → visible row count stops growing;
4. additional wrapped/hard lines remain in the same native editor and are reached through native wheel/cursor scrolling.

The previous composer wheel suppression layer is removed.

### History arrows do not steal multiline navigation

`Up`/`Down` history interception used to reason mostly about hard `\n` lines. A single long soft-wrapped command could therefore visually span several rows while still looking "single-line" to the history router.

History interception now occurs only while the full wrapped buffer occupies one visual row. As soon as soft wrapping or hard lines create multiple visual rows, vertical actions remain owned by `InputState`; this lets native cursor movement also maintain the internal scroll position after the height cap.

## UTF-8 integrity audit

The current production path was audited end-to-end:

```text
InputState value (Rust String)
  -> PreparedCommand
  -> semantic BlockRecord command String
  -> command.as_bytes()
  -> PTY writer.write_all(...)
  -> shell/zsh

BlockRecord command String
  -> HistoryRecordDraft
  -> rusqlite text parameter
  -> SQLite history
```

No lossy conversion is present on command text in this chain. Existing `to_string_lossy()` calls in history-related code apply to OS path metadata, not the command payload.

New Rust regressions cover a command containing Cyrillic (`Документы`) plus emoji at four boundaries:

- `PreparedCommand` preserves text and bytes;
- PTY submission transport preserves exact UTF-8 bytes, including the bracketed-paste path;
- terminal semantic block projection preserves the exact command String;
- SQLite insert/read round-trip returns the exact same String and bytes.

The supplied trace itself also sees `Документы` correctly throughout the composer/path classifier. Consequently the historical `Ѓ�алом` incident is not attributed to a guessed cause; the evidence only supports that the current iteration-96 runtime path is healthy and iteration 97 adds regression coverage against recurrence.

## Target-Mac acceptance

Run native gates first:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
```

Then use normal run/semantic DEBUG, not paint TRACE:

```bash
just run
# or, for change-driven semantic diagnostics:
just run-semantic-trace
```

Manual multiline matrix:

1. Type a long command with no hard newline until it soft-wraps to 2, 3, 4+ rows. Composer must grow smoothly and push block content upward.
2. Insert explicit Shift+Enter newlines. Hard lines and soft-wrap lines must both participate in native AutoGrow height.
3. Continue until the complete composer reaches half the application window. It must not grow beyond 50%.
4. Continue typing beyond the cap. Mouse wheel inside the editor must scroll its text; moving the cursor with arrows must automatically reveal the cursor.
5. With a soft-wrapped command, Up/Down must move the editor cursor, not suddenly replace the draft with history.
6. Shrink and enlarge the window; the cap must follow the new height without destroying the draft/selection/IME state.
7. Change terminal font size/line-height without resizing the window; the number of visible rows must be recalculated.
8. Paste/enter a long Cyrillic command containing `Документы`, emoji, quotes and paths; submit it and compare Nexus history plus `~/.zsh_history` byte-for-byte/visually with what was entered.
9. Repeat ordinary semantic example with an existing path and continue typing many arguments after it; DEBUG should show `path-cache` reuse rather than a filesystem `path-result` for every unrelated character.
10. Judge responsiveness without `NEXUS_SEMANTIC_PAINT_TRACE=1`. Enable paint TRACE only when diagnosing renderer range application.

## Non-goals

- no GPUI upgrade;
- no second editor/mirrored text layer;
- no custom text wrapping or custom cursor-scroll algorithm;
- no new dependency;
- no change to semantic colour rules proven correct in iteration 96;
- no speculative encoding repair or normalization of user command text.
