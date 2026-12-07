# Iteration 114 — compiler correction and research-plan hardening

**Date:** 2026-08-13  
**Base:** iteration 113  
**Purpose:** repair the target-macOS compile/Clippy failures reported for iteration 113 and re-audit every boundary from `nexus-terminal-next-iteration-research-architecture.md` against the resulting implementation and the supplied Warp source reference.

## Scope

Iteration 114 is deliberately corrective. It does not introduce a second implementation of search, terminal geometry, font discovery, prediction, selection, zoom, or updating. Instead it fixes the reported native-build blockers and closes places where iteration 113 still had a weaker secondary path than the intended architecture.

### Compiler and Clippy corrections

- The terminal-font picker no longer receives an out-of-scope `Window`; its render function only accepts the context it actually uses.
- `PixelsExt` is explicitly imported at the GPUI component boundary used by font-width probing.
- Updater SHA-256 streaming uses a heap-backed 64 KiB buffer instead of a Clippy-rejected large stack array.
- History documentation and transition-writer control flow satisfy the workspace `-D warnings` policy.
- The public shell-history byte parser is explicitly `#[must_use]`.

### Search consistency

The path provider already used contiguous leaf-name matching in iteration 113. Iteration 114 also makes the row-highlight layer contiguous, so presentation cannot visually imply the old scattered-letter fuzzy semantics. Parent directories remain display-only context.

### Next Command isolation

Persistent and hot transition candidates now both fail closed to the same SSH session-template identity for remote requests. This preserves the product rule that statistical command transitions from one saved SSH host cannot increase confidence on another host merely because command text/CWD happen to match.

### Terminal cell geometry

Iteration 113 moved terminal occupancy into `StyledRun::cell_widths`. Iteration 114 carries that authority through the remaining presentation helpers:

- wrap-range calculation prefers model-provided per-grapheme widths;
- hit testing prefers the same widths;
- styled slices preserve width metadata instead of dropping it;
- dynamic glyph cache identity includes the terminal cell width.

Fallback Unicode width calculation remains only for synthetic/non-terminal styled lines that do not carry terminal metadata. Font shaping still determines glyph appearance, not terminal column occupancy.

### Synchronized output

The DEC private mode 2026 implementation remains unchanged in principle: PTY/model ingestion continues, routine presentation publication is suppressed while synchronized output is active, close publishes coherently, and the 100 ms watchdog prevents a broken producer from freezing the view.

### Running-block selection

The completed-block predicate now also governs keyboard block navigation and context-selection preparation. A running block remains available for terminal/text interaction but cannot become a whole-block selection through an alternate route.

### Font catalog and fallback

System font enumeration is lazy from the Settings font picker and is cached for the workspace lifetime. Small batches probe fixed advance through the same GPUI shaper used by the application. Unavailable persisted font settings are not rewritten merely because a runtime fallback is needed.

The four bundled Hack files remain intentionally empty replacement slots. They are never registered with GPUI while empty. A real installed/bundled Hack is preferred when the user has not chosen another family; otherwise the runtime selects an available fallback without persisting that fallback as a manual choice.

### Typography and zoom

Line height keeps its independent terminal-geometry setting and live propagation. Window zoom is a separate persisted presentation scale. `Cmd+=`/`Cmd+-` use 5% steps so common acceptance points such as 80%, 100%, 125% and 150% are exactly reachable; the same scale drives terminal/UI typography and main tab/chrome/icon geometry.

### Updater foundation

The updater remains a typed/manual foundation with no production endpoint or silent auto-apply. Iteration 114 adds byte-size validation before hash/signature/stage, strengthening the integrity boundary and avoiding unnecessary hashing/staging of an obviously incomplete asset.

## Warp-reference conclusions rechecked

The reference continues to support the architectural choices used here:

- Next Command is event/history-derived rather than a per-keystroke model;
- terminal wide-character occupancy belongs to terminal state, not shaped bitmap width;
- DEC 2026 is a presentation synchronization boundary, not a row animation;
- active block interaction and whole-block selection are distinct;
- font Settings operate over discovered system families rather than a short fixed list;
- line height and application zoom are independent concepts;
- updater state/source/install boundaries are separate from UI state.

No Warp source code is copied into Nexus.

## Target-macOS acceptance

Run the native gates first:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
cargo build --workspace --all-features
python3 scripts/static-validate.py
python3 scripts/validate-iteration-114.py
```

Then manually verify:

1. `Cmd+Shift+F`: `drea` cannot be assembled from separated filename letters and no scattered highlight remains.
2. Multi-match rows show `TAB`, cycle already materialized variants, and do not route Tab into shell completion.
3. Repeat an `A → B` sequence twice, test Next Command, restart, and repeat for local plus two distinct SSH hosts.
4. Replay the reported Python Rich workload, including the exact two-emoji line, and collect `NEXUS_TERMINAL_GLYPH_TRACE=1` only if visual fallback still differs.
5. Exercise a Rich/DEC-2026 fast redraw and compare snapshot/repaint metrics against iteration 112/113.
6. Confirm running blocks cannot be whole-selected by click, modifiers, keyboard navigation, or context-menu preparation while text selection still works.
7. Open the font picker and confirm installed Courier New/PT Mono/Andale Mono where those fonts exist on that Mac; replace Hack placeholders before embedded-font distribution.
8. Test line-height changes and 80/100/125/150% zoom, including titlebar, tabs, icons, hit targets and PTY resize behavior.
9. Confirm updater UI remains manual/check-only while no signed release endpoint/installer is configured.

## Release gate

This iteration remains unpromoted until native Rust fmt/check/Clippy/test/build and target-macOS runtime acceptance pass. Dependency-free validators are supporting evidence, not a substitute for those gates.
