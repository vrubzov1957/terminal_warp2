# Iteration 61 — compile repair and modal wheel isolation

## Trigger

Target-macOS compilation of the iteration-60 candidate exposed `E0599` for `UniformListScrollHandle::offset` and `set_offset`. The methods are supplied by `gpui_component::scroll::ScrollbarHandle`, but the trait was not imported in `pane.rs`. The same test pass also reconfirmed a UX defect: wheel gestures over picker/mini-app popup surfaces could continue bubbling into the terminal block timeline, moving both layers at once.

## Decisions

- Keep iteration 60's `UniformListScrollHandle` implementation. The compiler diagnostic identifies a missing trait import, not an API mismatch or a reason to replace the scroll model.
- Import `ScrollbarHandle` from `gpui_component::scroll`, matching the implementation reported by `gpui-component 0.5.1`.
- Popup wheel input is modal. A gesture handled over a picker, mini-app panel, block context menu, search review, or Git review must terminate inside that surface and must not continue into the terminal timeline.
- Native picker overlays do not own an independent pixel scroll model. Wheel gestures move the existing selected row, and `visible_window` follows that selection. This preserves one authoritative picker state and avoids a second scroll offset.
- History is painted newest-at-bottom, so wheel direction is mapped through that visual inversion. Wheel navigation is clamped at the first/last result instead of wrapping, which avoids edge jumps on trackpads. Keyboard navigation keeps its existing wrap behavior.
- Scrollable mini-app children continue to own their normal GPUI scrolling. The panel-level handler only stops the bubbled event after the child has had a chance to consume it.

## Target-Mac acceptance

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Manual interaction matrix:

1. Open Ctrl+R history with a long result set and wheel over the picker. Only picker selection/window may move; terminal blocks must remain fixed.
2. Repeat with Ctrl+T, Cmd+Shift+F and `/skill`/Skills picker.
3. Open a mini-app with enough paths/output to scroll. Inner panel content must scroll while the block timeline remains fixed.
4. Open the block context menu on a long menu and wheel over it. Background blocks must not move.
5. Open Search Review and Git Review and verify their own file/diff panes retain scrolling with no event leakage.
6. In Git Review split layout verify vertical diff scrolling and horizontal trackpad scrolling still work after the `ScrollbarHandle` import.
