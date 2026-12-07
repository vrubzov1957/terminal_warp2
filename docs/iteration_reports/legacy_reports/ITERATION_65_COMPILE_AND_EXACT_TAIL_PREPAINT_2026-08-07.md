# Iteration 65 — compile repair and exact-tail prepaint interaction geometry

## Input from target macOS

Iteration 64 reached `nexus-ui` compilation but failed in the custom timeline scrollbar adapter because its implementation used an unparameterized `gpui::Point` and treated `Size<Pixels>` as if it had `x/y` fields. The target report also asks for the previous exact-bottom interaction work to be re-audited rather than merely made compilable.

## Compiler repair

`gpui_component::scroll::ScrollbarHandle` is implemented with the dependency's concrete geometry types:

- `offset` returns `Point<Pixels>`;
- `set_offset` accepts `Point<Pixels>`;
- scrollbar maxima come from `Size<Pixels>::width/height`.

The adapter remains a presentation-only view of the existing `ListState`; it owns no independent scroll offset.

## Corrected exact-tail architecture

Iteration 64 assumed GPUI's `logical_scroll_top.item_ix == item_count` value should be normalized away. Re-audit of GPUI 0.2.2 shows that value is the framework's native representation of a bottom-aligned list pinned to its tail. Rewriting it to the last real item during every render fights `ListState` and can break native tail-follow behavior.

Iteration 65 therefore supersedes that mechanism:

1. Nexus leaves GPUI's bottom sentinel intact when the list is already pinned to the newest output.
2. `pending_scroll_to_tail` calls `scroll_to_reveal_item` only for an explicit jump from older history, never simply because the native sentinel is present.
3. The scrollbar adapter clamps GPUI's reported pixel offset to `max_offset_for_scrollbar()` so the thumb remains inside its track at the sentinel.
4. Pointer interaction does not depend on `ListState::bounds_for_item` at the sentinel. Every materialized virtual item records its real bounds from a zero-paint `canvas` during GPUI prepaint. These bounds are cleared at the next frame boundary and are used only as an interaction fallback.

The prepaint geometry is deliberately frame-local. It is not a second scroll model, is not persisted, and cannot accumulate stale offscreen positions across scrolling, resize or transcript mutation.

This arrangement preserves the architectural invariant from the roadmap: one authoritative terminal/list state, with UI projections and interaction metadata derived from it.

## Previous iteration behavior retained

The iteration-64 UX contracts remain in force:

- text selection and whole-block selection are independent;
- plain click selects one block;
- Command toggles blocks;
- Shift selects a contiguous range;
- Command+Shift adds a range;
- right-click/three-dot on a selected block preserves multi-selection;
- block menu copy actions remain only `Copy` and `Copy commands`;
- block filters remain RAM-only, compact and indicated by the accent-filled funnel;
- the retained-line filter status sentence stays removed.

The active Private control still consumes `Palette::private_surface()`, so the previously reported private-surface dead code is not reintroduced.

## Validation expectations

On a target Mac run:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Then verify:

1. scroll a long timeline to the exact newest tail and confirm the scrollbar thumb remains visible;
2. without nudging upward, drag-select text in several old/new visible blocks;
3. at the same exact tail, open three-dot menus repeatedly and confirm they remain open;
4. verify plain/Command/Shift/Command+Shift block selection still behaves independently of text selection;
5. verify `Copy` and `Copy commands` retain iteration-64 semantics;
6. verify Private still has its active surface and private commands remain excluded from Nexus and shell history;
7. verify applied block filters keep the accent funnel and no retained-line status sentence returns.

The packaging host cannot execute the Rust/macOS gates, so target-machine output remains authoritative for promotion to `current`.
