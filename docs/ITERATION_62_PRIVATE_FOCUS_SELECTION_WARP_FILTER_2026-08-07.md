# Iteration 62 — private history, focus, tail selection, Warp transition and block filters

## Trigger

Target-macOS testing of iteration 61 confirmed that the compiler repair works, then exposed five behavior gaps in the main terminal surface: Private mode still leaked commands into application history, ordinary block clicks could take keyboard focus away from the native composer, transcript selection failed specifically at the exact virtual-list tail, the Warp-style composer-to-running-block transition moved the submitted command vertically and horizontally, and blocks lacked Warp's line-filter interaction.

The same run reported `Palette::PRIVATE_SURFACE_HEX` and `Palette::private_surface` as dead code.

## Decisions

### Private mode is a submission-time policy

- `BlockFlags::private_submission` records whether a command was private when it was submitted. The decision is not inferred later from the current state of the Private toggle.
- Private blocks stay visible in the live tab transcript, but `PaneView::reconcile_history` never records or completes them in `HistoryService`.
- Session-local Up/Down and fallback ghost-history scans explicitly exclude private blocks.
- The PTY transport receives one leading space for a private submission without modifying the semantic command stored in the block. Bundled Zsh enables `HIST_IGNORE_SPACE`; bundled/local Bash and enhanced remote Bash ensure `HISTCONTROL` contains `ignorespace`.
- Workspace bootstrap remains non-private even if the UI toggle is on because it is product-managed startup rather than a user-entered private command.
- The active Private control uses the existing dedicated private surface color, removing the dead-code warning and making the state visually explicit.

### Native composer owns keyboard focus by default

- Terminal text selection does not require permanently transferring keyboard focus away from the composer.
- On left-button release after ordinary timeline interaction, focus is returned to the native composer when the pane is in `NativePrompt` and no other text-owning surface is open.
- Focus is not reclaimed from picker overlays, block-filter input, mini-app UI, foreground processes, or other explicit text owners.
- Programmatic composer focus restoration must not clear an existing transcript selection. Explicit interaction with the composer itself may still clear it.

### Exact-tail selection uses layout-proven bounds

GPUI's logical scroll position may use `item_count` as an exact-tail sentinel. In that state an event frame can fail to return live bounds for an item that was visibly laid out, which made `timeline_text_offset_at_position` return `None` for every visible block until the user scrolled slightly upward.

The viewport pipeline now keeps the bounds of items proven visible during layout. Pointer hit-testing first uses current requested/materialized bounds, then a bounded logical-tail range, and only then the last layout-proven visible bounds. Cache invalidation trims these bounds together with virtual items, so this is a narrow tail fallback rather than a second unbounded layout cache.

### Composer-to-running transition shares one visual baseline

The supplied `current-61-1.png` and `current-61-2.png` show the typed command starting farther right and the submitted command landing lower after the composer disappears. The iteration narrows the composer prompt column and removes extra inner editor padding so the draft text aligns with `$ command` in the running block. The virtual running block reserves the missing legacy card margin in its footer so the bottom-anchored command does not jump downward when the composer is replaced by the active block.

### Block search becomes a real line filter

- The existing per-block search state is reused instead of introducing a parallel filter subsystem.
- A funnel control is rendered in both the virtualized and legacy block headers.
- The popup is absolutely overlaid, so opening it does not change block height or list geometry.
- A non-empty query rebuilds only that block's displayed retained output with matching lines. Matching is case-insensitive by default and has an `Aa` case-sensitive toggle.
- Selection, copy, virtualization and rich rendering operate on the filtered visible output because filtering is applied at the virtual block output model boundary.
- The popup consumes wheel events so iteration 61's modal scroll isolation remains intact.
- Clearing the query restores the original retained output model.

## Target-Mac acceptance

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Manual matrix:

1. Enable Private, run a unique command, disable Private. The command must stay visible in the current block transcript but must not appear through Up/Down or Ctrl+R. Restarting the shell/session must not expose it through shell history.
2. Repeat Private submission in local Zsh, local Bash if configured, and Enhanced Remote Bash. Verify the semantic block text has no artificial leading space.
3. With NativePrompt ready, click headers/output/empty block areas and drag-select text. After release, ordinary typing must continue in the composer without another click. The selected terminal text must remain highlighted and copyable.
4. Scroll the block timeline exactly to the bottom and select text in several visible blocks, including the last one. Repeat after moving upward by a few pixels and verify identical selection behavior.
5. Compare one-line draft and immediate running state. The command baseline and left inset should remain visually stable when Enter is pressed.
6. Run a command with many output lines, click the funnel, enter a substring and verify only matching output lines remain visible. Toggle `Aa`, clear the filter, select/copy filtered text and test the same flow while the block is still producing output.
7. Wheel over the filter popup. The terminal block timeline must not move.

## Packaging limitation

The packaging host is Linux and has no Cargo, rustc, rustfmt, zsh, AppKit or Metal. Dependency-free validation can confirm source contracts and repository integrity only. Native Rust gates and live GPUI/PTY/SSH behavior remain mandatory before promotion to `current`.
