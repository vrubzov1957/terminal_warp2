# ADR 0033 — Move the UI to the `gpui-pre` 0.3.9 line and put the semantic seam under the components

**Status:** Superseded by ADR-0109 (official GPUI 0.3.0 migration)
**Date:** 2026-11-12
**Supersedes:** the `gpui 0.2.2` / `gpui-component 0.5.1` pins and the patch layout they implied

## Context

Nexus was pinned to `gpui 0.2.2` and `gpui-component 0.5.1`. Both are on a line upstream no longer
maintains, and `gpui-component 0.5.1` is built against that exact `gpui`, so its `InputState` implements
`Render` for the 0.2.2 crate instance and cannot be used from a newer framework. A move therefore has
to take the framework, the component layer and anything compiled against the framework in one step.

Three facts bounded the choice, all measured rather than assumed:

- On crates.io the new line is published as **`gpui-pre`** (0.3.0 … 0.3.12), not as `gpui`. The crate
  *name* changes, the `use gpui::…` paths inside it do not.
- `gpui-component 0.7.3` pins `gpui-pre =0.3.9` **exactly**, which is also the version the sibling
  project `the sibling reference project` migrated to (its iteration 111 has a written record of
  the eleven API changes that port required). `gpui-component 0.9.1` / `gpui-pre 0.3.12` is a second,
  undocumented delta.
- Nexus' only use of `gpui-terminal 0.1.0` is `keystroke_to_bytes` and five `mouse::*` encoders — pure
  functions. The crate itself is 0.2.2-only, so keeping it would have linked a **second** copy of the
  framework into the binary.

The one thing that could not simply be dropped is the semantic-input patch. Nexus paints its own
byte-range decorations (command/subcommand/path semantics) by extending the widget-layer input engine;
`gpui-component 0.7.3` no longer contains that engine, it depends on `gpui-base 0.7.3`, which does.

## Decisions

1. **`gpui = { package = "gpui-pre", version = "=0.3.9" }`.** The rename key keeps every existing
   `use gpui::…` valid, so the framework move costs no import churn, and the exact pin means the graph
   can never carry two `gpui-pre` versions. `gpui-pre-platform =0.3.9` is added for the platform
   entry point and owns the `font-kit`/`x11`/`wayland` features that used to sit on `gpui` itself;
   `nexus-app` now starts through `gpui_platform::application()`.
2. **`gpui-component = "=0.7.3"` with `default-features = false`, plus `gpui-base = "=0.7.3"`.** The
   pair is exact on both sides, so the component layer and the engine it is compiled against cannot
   drift. 0.9.1 was not taken because it would add an unknown delta on top of an already large
   migration, and because nothing in the reference project exercises it.
3. **`gpui-terminal` is deleted, not pinned.** Its two framework-free modules are vendored into
   `nexus-ui` as `terminal_keys` and `terminal_mouse`, with the upstream MIT/Apache-2.0 attribution in
   the file headers and their tests. They encode PTY input and SGR 1006 reports, so a copy is cheaper
   than a crate that drags in a second framework instance.
4. **The semantic seam moves from `gpui-component 0.5.1` to `gpui-base 0.7.3`.** The contract is the
   same (`custom_highlights`, `set_custom_highlights`, `nexus_*`, `nexus_semantic_styles` with full
   coverage and a `debug_assert_eq!` over the painted ranges); only the anchors change, from
   `src/input/{state,element}.rs` to `src/input/base/{state,element}.rs`. Patching the engine means one
   patched crate at the layer that actually paints, instead of patching the widget layer that re-exports
   it. All eleven `nexus_*` call sites in `pane.rs` keep their shape: the facts 0.5.1 exposed as
   `InputMode::AutoGrow{…}` + `TextWrapper` exist in 0.7.3 as `LayoutMode::AutoGrow{…}` +
   `DisplayMap::wrap_row_count()` / `offset_to_wrap_display_point()`, and `selected_range()` is public.
5. **The composer is a `TextareaState`, not an `InputState`.** 0.7.3 has one generic
   `InputBaseState<M>` with `InputState`/`TextareaState` aliases; `auto_grow` and `multi_line` only
   exist on the multi-line mode. The terminal composer, the AI prompt and the AI subject field are
   multi-line UI, so they use `TextareaState` with the `Textarea` element (`form_textarea` for the
   fields). The generic helpers stay generic over `InputModeKind`, so the single-line forms did not have
   to change.
6. **The per-frame semantic paint TRACE is removed.** `gpui-base` has no `tracing` dependency, and the
   patch is a presentation seam, not a logging one. Semantic evidence stays change-driven DEBUG on
   `nexus::composer_semantics` and now carries `renderer = "gpui-custom-byte-ranges"`. The
   `NEXUS_SEMANTIC_PAINT_TRACE` variable, the `just run-semantic-paint-trace` recipe and the README
   instructions are gone; per-paint latency questions are answered with Instruments, which is what that
   mode was already documented as *not* being good for.
7. **Behaviour is preserved, including the keys.** Shift-Enter is the sharp case: 0.2.2's `Enter`
   action carried no fields, 0.3.9's carries `{ secondary, shift }`, so the handler matches
   `PressEnter { secondary: false, shift: false }` for submit and any other shape for newline.
   `PixelsExt` (deleted in 0.7.3) becomes `f32::from(..)`/`.into()`, `Timer::after(..)` becomes
   `cx.background_executor().timer(..)`, and `window.focus(cx)` is now infallible.

## Consequences

- The whole build depends on one exact framework version. A future bump is a coordinated move of
  `gpui-pre`, `gpui-base` and `gpui-component` together, and the manifest pins are what make that
  unavoidable rather than accidental.
- `gpui-pre` is a pre-release line; its API can move between patch versions, which is precisely why the
  versions are `=` pins and why `scripts/verify-gpui-base-resolution.sh` fails the build before
  compilation if the patched `gpui-base` is not the source Cargo selected.
- The semantic seam is now invisible to the component layer: any widget from `gpui-component 0.7.3`
  gets the patched engine for free, and future input widgets do not need a separate patch.
- Per-frame paint logging is no longer available. What is lost is a diagnostic (a TRACE that was
  explicitly documented as unusable for latency measurement); what is kept is the change-driven log plus
  unit tests over the range computation.
- **The composer edits an unpadded surface.** `gpui-component 0.7.3` republishes
  `Size::input_px()`/`input_py()` as `editor_paddings` on every frame, and those insets apply to the
  edited text only. The Nexus composer paints its prompt column, placeholder and completion ghost from
  one row box, so the insets moved the draft and its caret (+10 px horizontal, +8 px vertical with the
  default `Size::Medium`) away from every sibling — the defect the first live run reported. The
  `gpui-base` seam therefore exposes `nexus_use_unpadded_surface`, after which the republished padding
  is a no-op for that state; the element's content box becomes the row box, so paint, caret,
  hit-testing and host-painted siblings share one origin with no compensating offsets in `pane.rs`.
  The cost is one more `nexus_*` seam to keep in sync with the patch, guarded by validator 96.
- The move was verified by compilation, Clippy, 719 tests, the dependency-graph guard and the
  framework-free encoder tests. The first live run on the target Mac then found the composer
  alignment defect above; after the fix the alignment was measured from a screenshot and re-confirmed
  in the running app. Multi-row auto-grow, font shaping, semantic colours on a live IME session and
  the alternate-screen capture are still not exercised, and this session cannot capture the screen
  itself (no screen-recording permission), so visual evidence stays manual.
