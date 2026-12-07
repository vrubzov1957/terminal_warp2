# Iteration 44 — bounded live rendering, typography controls and Search Review geometry

Date: 2026-08-03

## Scope

This iteration starts from the iteration-43 repository and addresses the target-macOS compiler/test report plus three user-visible regressions: application-wide input/scroll latency during large command output, oversized typography, and collapsed Search Review source rows.

It does not introduce a second terminal state, persist duplicate full output in the UI layer, or add a new syntax/runtime dependency.

## Compiler and test corrections

The target build identified missing imports/initialization and two stale test expectations. The candidate:

- imports `CommandSource` for empty prompt blocks;
- initializes `block_syntax_modes` in every `PaneView` constructor;
- makes `TerminalDimensions` `Copy + Eq + PartialEq`;
- uses the notification feed after copying a notification detail;
- treats third-party OSC 133 as detected but untrusted;
- exposes `Waiting for prompt` as a distinct bootstrap label;
- updates the large-output projection test so it flushes a snapshot before inspecting retained output.

Unused helpers left behind by the compact SSH sidebar were removed or limited to tests instead of being hidden with broad warning suppressions.

## Large-output hot path

The important change is at the projection boundary.

Previously every live `ProjectionEngine::snapshot()` called `TranscriptBuffer::styled_lines()`. That rebuilt styled runs for every retained line before the snapshot was truncated to a small tail. With a growing command this made each subsequent snapshot progressively more expensive even though the UI rendered only recent rows.

The new flow is:

```text
bounded TranscriptBuffer retains logical history
→ live snapshot materializes only the newest 256 styled lines
→ snapshot-wide tail cap
→ UI adaptively materializes 64–192 rows
```

Completed command materialization remains separate from the live snapshot path. The terminal grid and transcript keep their existing ownership; the GPUI tree does not receive the entire retained history on every frame.

Snapshot publication is coalesced more aggressively as retained output grows. Prompt/command lifecycle changes still publish immediately.

The terminal-only IPv4 color adapter now reuses one 32 KiB read buffer rather than allocating a new buffer for each refill.

## Terminal wrapping

Block output no longer relies on flexbox word wrapping. Rows are split at deterministic terminal display columns using Unicode character widths and tab stops. Whitespace is preserved; wrapping does not search for word boundaries.

ANSI runs, selection ranges, links, IP ranges and optional block syntax ranges are sliced onto those rows without changing the underlying text.

Search Review uses the same hard-wrap primitive. Hunk and source-row containers explicitly reserve full width and a zero minimum width, preventing the preview from collapsing beside the fixed line-number column.

## Typography

Defaults are now:

```toml
[terminal]
font_family = "Menlo"
font_size = 10.0

[appearance]
ui_font_family = ".SystemUIFont"
ui_font_size = 10.5
```

An old untouched 12 px terminal default migrates to 10 px. Once the user changes a typography control, the chosen value is preserved.

Settings provide:

- monospace font family selection;
- terminal font size `− / +`;
- proportional interface font family selection;
- interface font size `− / +`.

Changes are persisted and applied to every open pane immediately. `Ctrl+=`, `Ctrl+-`, `Ctrl+0` adjust/reset both text classes; macOS also accepts the corresponding Command shortcuts.

## Notifications

The title bar uses a GPUI-drawn bell shape instead of an emoji glyph. Unread notifications use a small accent dot rather than a red badge.

## Validation

Dependency-free validation:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-33.py
# …
python3 scripts/validate-iteration-44.py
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

1. Run a command that emits 1,000, 10,000 and 100,000 lines. While it runs, type and edit in the composer and scroll other UI surfaces. Input must remain responsive and the title bar/sidebar must not stall.
2. Resize the pane while a long unbroken line is visible. Confirm output wraps at terminal columns without word-based rearrangement or clipped characters.
3. Open Settings → Terminal/Appearance, change both font families and sizes, and confirm all open terminal panes update without restart.
4. Test Ctrl/Cmd `+`, `-` and `0` while the composer is focused.
5. Open Workspace Search, select a result with long lines and multiple matches, and confirm every preview row uses the full content width rather than collapsing vertically.
6. Generate an unread notification and confirm the title bar shows a native bell plus a small accent dot.
