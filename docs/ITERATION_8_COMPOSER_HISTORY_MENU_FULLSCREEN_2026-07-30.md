# Iteration 8 — composer event routing, inverted history and popup geometry

**Date:** 2026-07-30
**Input:** iteration 7 source candidate and `current-14.png`
**Target:** macOS / GPUI 0.2.2 / gpui-component 0.5.1

## Problem statement

The current runtime screenshot and manual test showed that the AutoGrow composer had three separate failure classes:

1. Plain Enter reached the multi-line input action and inserted a newline instead of submitting.
2. Input text, border, prompt marker, ghost suffix and footer did not share one deterministic height budget.
3. Up/Down was not reliably routed between editor movement, ordinary history and the Ctrl+R picker.

The same test also showed a transient Git-chip width change, missing visible ghost/syntax feedback, history ordered in the wrong visual direction, a block context menu positioned too far from the pointer and an inaccessible native fullscreen titlebar.

## Decisions

### Composer owns high-priority key routing

The pane captures plain Enter, Tab and unmodified Up/Down before `InputState` handles them.

- Enter submits the current draft.
- Shift+Enter is allowed to propagate to the input's secondary Enter action and inserts a newline.
- Tab accepts an open picker, then an active ghost, otherwise opens completion.
- Up/Down remains editor-owned inside a multi-line draft and becomes history/picker navigation only on the first/last logical line.

A `PressEnter` recovery path remains for IME/platform dispatches that bypass the capture phase. It removes only the newline immediately before the current cursor and then submits; it never searches backward and removes an older legitimate line break.

### One height calculation for the full composer

The composer now uses one `ComposerMetrics` result for:

- the outer composer height;
- the editor surface;
- the prompt marker;
- the native `Input` height;
- the Ctrl+R overlay bottom offset.

The single-line editor has a 36 px minimum and 16 px vertical text budget. Rows grow to six before the input's own scroll state takes over. Overflow is clipped by the same editor surface rather than by unrelated wrappers.

### Ctrl+R history grows upward from the composer

The picker still ranks the best/newest item at index zero, but history rows are rendered in reverse visual order. Therefore the newest selected row is directly above the composer and older rows stack upward. Arrow semantics are inverted only for history:

- Up selects an older ranked item.
- Down selects a newer ranked item.
- navigation remains cyclic;
- the visible materialized window continues to include the selected item.

The footer keeps rank semantics (`1 / total`) instead of reporting the reversed screen position.

### Ghost and minimal syntax feedback stay native

AutoGrow remains the editor mode because it preserves multiline/IME/caret ownership. The whole draft receives a conservative color derived from the first syntax span: command/alias, comment, parse error or normal text. This restores immediate command feedback without introducing a second text layer.

Ghost resolution now also checks the bounded in-memory Nexus history cache, in addition to current blocks and prefetched zsh/Bash history. No SQLite, shell process or filesystem read occurs during rendering. The ghost remains a native input suffix and Tab remains the authoritative accept path.

### Git refresh preserves the last stable chip

When a refresh begins, the existing branch and dirty summary remain visible. `detecting…` appears only before the first successful context. This prevents a focus-triggered width pulse from `main` to a longer temporary label and back.

### Context menu placement is two-axis and viewport-aware

Pointer coordinates are converted from window space to pane space. The menu independently chooses:

- right or left of the pointer;
- below or above the pointer.

Its height is estimated from the actual action count and capped by the available pane height. The final origin is clamped to the viewport. Existing dismissal rules remain: Escape, action selection and outside mouse-down.

### Fullscreen has an application-owned recovery path

AppKit remains the owner of traffic lights and the native titlebar. Nexus does not draw fake close/minimize/zoom buttons. In fullscreen the custom top bar shows a visible `Exit fullscreen` control, and Escape exits fullscreen from the native prompt when no overlay/menu is active. The standard macOS `Ctrl+Cmd+F` action remains available.

## Regression coverage added

Pure unit coverage was added for:

- Up/Down boundary routing between the editor and history;
- recovery from an inserted plain-Enter newline without deleting an existing multiline separator;
- existing composer row/height caps.

The picker crate already covers cyclic selection and selected-row visibility; the UI layer now maps those semantics to the inverted history presentation.

## Remaining native validation

The following must be confirmed on the target Mac:

1. Enter submits and Shift+Enter inserts exactly one newline under normal keyboard and IME input.
2. One-to-six-row composer geometry remains aligned during wrapping, paste and window resize.
3. Ghost suffix is visible and accepted by Tab; no literal tab is inserted.
4. Up/Down ordinary history and Ctrl+R navigation follow logical-line boundaries.
5. Newest Ctrl+R result is the bottom row and the selected row remains visible while cycling.
6. Context menu stays adjacent at all four window edges and with the SSH sidebar open.
7. Fullscreen exit control and `Ctrl+Cmd+F` work without stealing terminal Escape in TUI capture.
8. Git chips no longer change width during a refresh.

Cargo/rustfmt/Clippy/tests and GPUI/AppKit runtime validation were unavailable in the packaging environment and remain release gates.
