# ADR-0109: Move to official GPUI 0.3.0 with gpui-base 1.2.0

**Status:** accepted
**Date:** 2026-12-30
**Iteration:** 182
**Supersedes:** ADR-0033 (the `gpui-pre 0.3.9` / `gpui-base 0.7.3` / `gpui-component 0.7.3` pins)

## Context

ADR-0033 moved the UI to the `gpui-pre 0.3.9` snapshot line because that was the only line
`gpui-component 0.7.3` was built against. Upstream now publishes the same framework line on
crates.io as **`gpui` 0.3.0** (no `-pre` rename) together with `gpui_platform` 0.3.0 and the
`gpui-component` / `gpui-base` 1.2.0 pair. Keeping the pre-release pins would leave the project on
an unpublished-rename snapshot that no longer receives fixes, while the semantic composer seam
(`gpui-base`) has to move to 1.2.0 regardless.

The 0.3.0 API also changed in several places that touch Nexus directly: key bindings and
keystrokes distinguish static literals from dynamically resolved chords, `open_window` is
asynchronous, `Modifiers::secondary` needs the app, and the scroll event/API were renamed.

## Decision

1. **Pin official GPUI 0.3.0 exactly.**
   - `gpui = "=0.3.0"`
   - `gpui-platform = { package = "gpui_platform", version = "=0.3.0", features = ["font-kit", "x11", "wayland"] }`
   - `gpui-component = { version = "=1.2.0", default-features = false, features = ["gpui-pre"] }`
   - `gpui-base = "=1.2.0"`
   The `gpui-pre` feature name is kept by `gpui-component 1.2.0` to mean its `dep:gpui` wiring;
   it does not pull a `gpui-pre` package. `Cargo.lock` no longer contains any `gpui-pre*` package
   except `gpui-pre-macros 0.3.16`, which `gpui-component 1.2.0` still depends on.
2. **The semantic composer seam stays in `gpui-base`, now 1.2.0.** `scripts/patch-gpui-base-semantic-input.py`
   targets `gpui-base 1.2.0` (`src/input/base/{state,element}.rs`) and keeps the Nexus contract:
   `NexusCaretShape` (`Beam`, `Block`, `Underline`), `nexus_visual_rows`,
   `nexus_wrapped_visual_rows`, `nexus_has_selection`, `nexus_cursor_visual_row`,
   `nexus_reconcile_auto_grow_rows`, `nexus_set_auto_grow_max_rows`,
   `nexus_use_unpadded_surface`, `nexus_editor_paddings`, `set_nexus_caret_shape`, and
   `set_custom_highlights` (an alias over upstream `set_decorations` mapping
   `(Range<usize>, gpui::HighlightStyle)` to `TextDecoration::new`). The patcher is idempotent via
   `NEXUS_SEMANTIC_INPUT_RANGE_PATCH_V1`. `scripts/prepare-gpui-base-semantic-patch.sh`,
   `scripts/cargo-nexus.sh`, `.cargo/config.toml` and `scripts/verify-gpui-base-resolution.{sh,py}`
   stage and verify `target/nexus-third-party/gpui-base-1.2.0`.
3. **Port the 0.3.0 API deltas.**
   - `KeyBinding::new` accepts only `&'static str`; rebindable shortcuts are built with
     `KeyBinding::load(chord, action, predicate, false, None, cx)` and
     `KeyBindingContextPredicate::parse`. `ShortcutSpec::binding_in_context` now takes `&App`.
   - `Keystroke::parse` is static-only; dynamic chords use
     `Keystroke::parse_with_os(chord, host_os())`, and formatting uses
     `Keystroke::display(host_os())` / `Keystroke::unparse(host_os())` because `Keystroke` no
     longer implements `Display`. `nexus_ui::host_os()` maps the compile target to
     `gpui::OperatingSystem`.
   - `Modifiers::secondary(cx)` receives the app (`&App`) at its two call sites in `pane.rs`.
   - `WindowBounds::centered` takes `Option<DisplayId>` first (`None` = current display).
   - `App::open_window` returns `Task<anyhow::Result<WindowHandle<V>>>`. The main window
     (`crates/nexus-app/src/main.rs`) and the Settings window (`workspace.rs`) apply their
     post-open state in a foreground task; `on_reopen` uses `TaskExt::detach_and_log_err`.
   - `ScrollWheelEvent` → `ScrollEvent`, `on_scroll_wheel` → `on_scroll`, and visual-test input
     dispatches `PlatformInput::Scroll(ScrollEvent { source: ScrollSource::Pointer, .. })`.
4. **Toolchain to Rust 1.100.** `rust-toolchain.toml` pins `1.100.0` with `rustfmt`/`clippy`,
   the workspace sets `rust-version = "1.100"`, and `scripts/bootstrap-macos.sh`, the CI/release
   workflows and the README badge follow the same version. Cargo remains pinned through the
   exact dependency versions and the existing `scripts/cargo-nexus.sh` wrapper.

## Alternatives

- Stay on `gpui-pre 0.3.9`: rejected; it is the same code under a discontinued crate rename, and
  `gpui-component 1.2.0` requires official `gpui 0.3.0` exactly.
- Patch `gpui-component` instead of `gpui-base`: rejected; the editing engine lives in
  `gpui-base`, so one patched crate at the paint layer keeps the seam smaller.
- Keep `open_window` synchronous with a blocking helper: rejected; GPUI 0.3 deliberately made
  window creation asynchronous and the foreground task is the supported completion path.

## Consequences

- The dependency graph carries a single official `gpui 0.3.0` family and a single patched
  `gpui-base 1.2.0`; `verify-gpui-base-resolution.sh` proves Cargo selected the prepared copy.
- Dynamic shortcut rebinding (Settings overrides and `init.lua`) still works, now through
  `KeyBinding::load`; shortcut labels and validation resolve platform spellings through
  `host_os()`.
- Window opening failures (main window or Settings window) are logged on the foreground task
  instead of failing synchronously; the Settings window falls back to the in-window screen when
  the platform refuses a second window.
- The toolchain floor is Rust 1.100, so CI runners, the release workflow and contributor
  bootstrap all install `1.100.0`.
