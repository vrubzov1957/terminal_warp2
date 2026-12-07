# Iteration 47 — terminal-mirror render budget, exact geometry and visual density

Date: 2026-08-04

## Scope

This iteration starts from the complete iteration-46 repository. It addresses the target runtime evidence that the interface is responsive but still consumes approximately one CPU core while a Python TUI animates, plus the remaining block-spacing, PTY-width, palette, settings-row and tab-indicator regressions.

No transcript line limit is reduced. The semantic projection, retained 100,000-line budget and viewport virtualization remain intact.

## Performance diagnosis

The supplied `render-46.md` separates three rates:

- the projection publishes roughly 13–49 snapshots per five seconds for the animated process;
- the visible pane is nevertheless rebuilt roughly 245–300 times per five seconds, close to continuous 50–60 Hz work;
- the measured `PaneView::render` body is usually below 0.12 ms, so that number does not include all downstream GPUI entity notification, list layout and paint work.

Each PTY chunk was sent to two consumers:

```text
PTY reader
├─ semantic ProjectionEngine → virtual block timeline
└─ TerminalView + IPv4 adapter → terminal grid
```

During native block presentation, the second consumer is not visible but still parses every chunk and notifies its GPUI entity. Progress animations emit many small carriage-return updates, so the hidden terminal mirror can keep the window repainting near display cadence even though projection publication is already coalesced.

## Activity-gated terminal mirror

`SessionIo` now carries a shared atomic visibility flag. `PaneView` marks the terminal renderer active only while the current, active tab actually displays classic capture, alternate-screen capture or explicitly expanded inline capture.

`ChannelReader` preserves the complete ordered PTY byte stream in both modes:

- active capture: the first chunk is delivered immediately;
- hidden block mode: arriving chunks are collected for at most 250 ms or 2 MiB and then delivered as one bounded batch. A 16 ms activity poll makes a newly visible capture surface wake promptly instead of waiting for the passive window.

This is notification coalescing, not output dropping. Projection receives the original chunks independently and keeps the same publication cadence. The hidden terminal grid continues to follow terminal state so switching into an alternate-screen program remains lossless; its GPUI wake-up rate is simply bounded while it is not painted.

Background tabs explicitly set the mirror inactive. Returning to a capture surface restores immediate delivery.

## PTY width and terminal wrapping

The virtual header and output have 20 px of horizontal inset per side (`px_2 + px_3`). PTY measurement now subtracts the matching 40 px total instead of a larger unrelated estimate.

Block hard wrapping now uses the exact PTY column count. The previous additional `saturating_sub(4)` made a line already formatted by `top`, Rich or another TUI wrap again four columns early. This caused single terminal rows to become two visual rows and distorted box/report layouts. An exact-width regression test covers the boundary.

## Block geometry

Normal block surfaces use the same background as the session. Focus, selection and failed status retain their explicit tints.

The inter-block top and bottom margins are removed. Header, output and footer are therefore adjacent pieces of one continuous surface. Internal top padding stays in the header and an empty footer supplies 10 px of bottom breathing room, so the last output row is no longer flush against the next command.

For completed, non-truncated output, an advertised total exactly one line beyond the materialized shared extent is treated as the known final cursor-row race. It no longer produces `1 newer lines are outside the retained transcript` or displaces the real final row. Larger gaps and explicit `output_truncated_after` remain visible as genuine diagnostics.

## Palette and low-emphasis chrome

The terminal grid and semantic transcript now share a Warp-reference base mapping derived from the supplied screenshots:

- default background `#2a3b4d`;
- subdued normal green/blue/cyan `#7bad9b`;
- normal foreground `#9fa3a7`;
- bright green `#5ee561`;
- bright cyan `#17e1dc`;
- restrained yellow, magenta and red companions.

Program-owned ANSI attributes remain authoritative; Nexus does not infer Loguru levels from text.

CWD, branch, change and related composer chips retain their meaning but use 18–24% border opacity and subdued text/background alpha, closer to Warp's low-contrast badges.

## Settings and tabs

All common settings rows now use a full-width, zero-minimum-width flex contract. Descriptions own the shrinking/wrapping column, while toggles, steppers and value controls are non-shrinking. A long description can no longer push a switch outside the settings viewport.

The tab unread-output state and its accent dot are removed. The separate running `◌` marker is also removed. The left lifecycle/status dot remains the single compact state indicator.

## Validation

Dependency-free validation:

```bash
python3 scripts/static-validate.py
for n in $(seq 33 47); do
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

1. Run the supplied animated Python summarizer and compare Activity Monitor before and after. In block mode, pane render samples should no longer stay near 300 per five seconds solely because hidden `TerminalView` receives PTY chunks.
2. Open `top -c`, resize the window and confirm one PTY row remains one visual row when it fits.
3. Run the framed summary report and compare it with Warp: borders and progress columns must stay aligned through resize.
4. Confirm ordinary blocks use the session background, touch vertically, and retain balanced internal top/bottom padding.
5. Confirm no yellow `newer lines are outside the retained transcript` message appears after a normal completed command and that the last output row remains visible.
6. Compare Loguru output with Warp for subdued default text, muted teal normal colors and bright cyan/green accents.
7. Confirm CWD/Git badges have faint borders and less saturated text.
8. Narrow Settings and verify the long Block syntax selector description wraps while the switch remains visible.
9. Run a long process in an inactive and active tab. No unread or running circle should appear at the tab's right edge; the left status dot remains.
10. Enter an alternate-screen program such as Vim after long block output and confirm capture appears promptly with intact terminal state.
