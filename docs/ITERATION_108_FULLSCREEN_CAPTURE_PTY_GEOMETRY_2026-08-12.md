# Iteration 108 — fullscreen capture PTY geometry handoff

Date: 2026-08-12

## Scope

This iteration starts from the explicitly supplied `archive_v107.zip` and addresses one terminal-core compatibility defect: alternate-screen/fullscreen applications such as Vim can inherit a PTY winsize that does not match the capture surface. The supplied `current-107.png` shows a fullscreen TUI constrained to a smaller terminal grid, while `ghosttty-107.png` is the visual reference for the same kind of fullscreen workload.

The change is intentionally narrow. Native/block timeline geometry, shell/composer behavior, terminal byte mirroring, SSH and all higher-level features remain on their existing paths. The normal side-panel overlay contract is preserved, but true alternate-screen capture temporarily suppresses the panel so a fullscreen TUI is not visually occluded; its open/closed state is retained and the panel returns after the TUI exits.

## Root cause

Nexus has two legitimate geometry owners, selected by interaction mode:

- native/block mode derives PTY rows/columns from the measured `ListState` viewport;
- classic/alternate-screen capture lets `gpui-terminal::TerminalView` measure its real canvas and resize the PTY through its callback.

That ownership split is correct, but the two owners did not share their latest winsize state.

Two handoff failures followed:

1. While `TerminalView` is hidden in block mode, Nexus resized the real PTY but did not resize the hidden `TerminalView` grid. `gpui-terminal 0.1.0` only invokes its resize callback from canvas paint when the newly measured rows/columns differ from its own internal terminal grid. A stale hidden grid can therefore happen to equal the later capture size and suppress the callback even though the real PTY is still at a different block-mode size.
2. The reverse handoff had the same missing state: a capture callback could resize the PTY, but `PaneView::last_pty_dimensions` was not updated. Returning to block mode could therefore compare against the pre-capture block size and incorrectly skip the resize back to measured timeline geometry.

This is a geometry-state synchronization bug, not a shell/Vim-specific workaround.

## Correction

`PaneView` now owns a small shared PTY-dimension tracker used by both geometry paths.

### Block/native mode

The measured timeline viewport remains authoritative. When its rows/columns change, Nexus:

1. sends the resize through the existing `ResizeHandle`;
2. records the issued winsize in the shared tracker;
3. synchronizes the hidden `TerminalView` grid to the same rows/columns with `TerminalView::resize()`.

The public `TerminalView::resize()` path updates the mirror grid without invoking Nexus's PTY resize callback, so this does not introduce a second PTY geometry writer in block mode.

### Capture/alternate-screen mode

`sync_pty_dimensions` imports the latest callback-issued winsize into pane state and then returns before any block-mode measurement. `TerminalView` remains the sole visible-capture geometry owner. Its existing canvas callback resizes the PTY and now also records the issued winsize in the shared tracker.

Because the hidden mirror was first aligned to block-mode geometry, entering a differently sized capture necessarily presents a real internal-grid change to `gpui-terminal`, so the canvas resize callback cannot be skipped solely because of stale mirror state.

When the fullscreen application exits, the callback-issued capture size is known to `PaneView`; the next block-mode render therefore resizes back even when the measured block size equals the size used before entering capture.

## Layout/chrome hardening

The capture flex item now also has zero minimum width. This keeps the terminal surface shrink/grow-safe inside the existing full-width pane.

The supplied current screenshot also has the persistent right-side product panel open. That panel intentionally overlays normal block content so opening it does not perturb block PTY columns, but overlaying it on a true alternate-screen app hides part of the fullscreen surface. Workspace rendering now suppresses that panel only while the active pane is in `AlternateScreenCapture`. The boolean panel state is not changed, so the panel reappears exactly as it was when Vim/Helix/tmux returns to the normal screen. Classic terminal fallback and non-fullscreen block/inline modes keep the prior panel behavior.

## Preserved invariants

- `TerminalView` is still the only PTY geometry owner while classic/alternate-screen capture is visible.
- The native/block view still uses the measured timeline viewport, the shaped monospace cell width and the existing 40 px content inset.
- No window-size estimate from application chrome is reintroduced.
- PTY bytes are not duplicated or dropped; the activity-gated terminal mirror remains unchanged.
- No Vim/tmux process detection, environment-variable workaround or new dependency is added.
- Non-fullscreen native/block behavior retains its existing geometry path and side-panel behavior.
- True alternate-screen capture gets the unobstructed pane surface without mutating the user's side-panel preference.

## Validation contract

Dependency-free validation checks the ownership ordering, shared winsize state, hidden mirror synchronization, capture callback routing, preserved measured block geometry and regression test presence:

```bash
python3 scripts/validate-iteration-108.py
```

The mandatory native gates remain:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
```

## Target-macOS manual acceptance

1. Start Nexus in native/block mode and record `stty size`.
2. Enter Vim/Helix/tmux/less or another alternate-screen TUI. Its right/bottom edges must use the whole actual terminal capture surface rather than the previous block/native winsize.
3. While the TUI is active, resize the window and enter/exit macOS fullscreen. `:set columns? lines?` (Vim), `stty size` in a tmux pane, or an equivalent probe must follow the visible capture surface without oscillation.
4. Exit the TUI. Run `stty size` again and confirm the shell returns to the measured native/block geometry rather than retaining the fullscreen capture size.
5. Repeat with the side panel open before entering the TUI. It must disappear only for the true alternate-screen capture, leaving the fullscreen terminal surface unobstructed, and reappear with the same section/state immediately after the TUI exits.
6. Run ordinary non-fullscreen commands before and after the TUI and confirm block wrapping, composer width and output virtualization are unchanged.
