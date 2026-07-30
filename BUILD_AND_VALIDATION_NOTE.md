# Build and validation note

This project tree was reconstructed from the supplied `tw2_a3.txt` code snapshot and then the complete Stage 3 unified diff was applied.

Applied scope:

- block timeline and bottom native composer corrections;
- command/block lifecycle fixes and session-local shell integration;
- explicit tab close controls and block actions;
- SSH domain/configuration, system OpenSSH connection broker and native askpass routing;
- SFTP directory operations, bounded transfer service and forwarding models;
- GPUI SSH manager/sidebar/dialog integration;
- ADR and source specification documents.

The textual source snapshot represented binary icon files as placeholders. They were deterministically regenerated with `scripts/generate-icons.py`.

The environment used to produce this archive does not contain Rust/Cargo, so `Cargo.lock` could not be regenerated and Rust compilation, tests, Clippy and rustfmt were not executed. Before building, run:

```bash
cargo generate-lockfile
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

On macOS, then run the manual SSH/PTY compatibility checks documented in `docs/PATCH_STAGE3_APPLIED.md`.


## Corrective pass from `archive_v1.zip`

The 2026-07-29 corrective pass additionally applied the UI, submit-pipeline, worker-isolation and SSH reliability changes documented in `docs/IMPLEMENTATION_AUDIT_2026-07-29.md`. Dependency-free static validation passed after the changes. The environment still does not provide Rust/Cargo or a macOS runtime, so the build/runtime statements above remain release gates rather than completed claims.


## current-3/current-4 correction

The follow-up pass is documented in `docs/FIX_CURRENT_3_4_2026-07-29.md`. Static source/TOML/shell/archive checks were executed in the packaging environment. Rust compilation and macOS GPUI/OpenSSH execution still require the release-gate commands above because the packaging environment has no Rust toolchain or macOS runtime.

## Iteration 1 UI/SSH hardening

The 2026-07-29 iteration adds the full-height bottom-composer layout, global monospace theme propagation for native inputs, bottom-anchored native picker UX, immediate Classic SSH capture readiness and deterministic askpass worker/socket teardown. Details are in `docs/ITERATION_1_UI_SSH_HARDENING_2026-07-29.md`.

## Iteration 2 UI/intelligence hardening

The 2026-07-29 follow-up adds bottom-aligned short timelines, a nested browser-style SFTP panel, generation-safe Git refresh, exact-range existing-path diagnostics and corrected tab hover targets. It also records that the authoritative terminal surface already uses `gpui-terminal`/`alacritty_terminal`; the `vte` dependency is a semantic projection parser only. Details are in `docs/ITERATION_2_TIMELINE_SFTP_GIT_TABS_2026-07-29.md`. Rust/macOS release gates remain required in the target environment.

## Iteration 4 window/input/history hardening

The 2026-07-30 pass restores the native transparent macOS titlebar and OS-owned window controls, reduces the default window size, makes Ctrl+R selection cyclic and visible, improves zsh history parsing, fixes the local OSC 7/Git-context classification, adds shell-style prompt history navigation, right-click block actions and an explicit selectable block surface. The PATH command catalog now refreshes asynchronously and no per-keystroke `man` or shell process is introduced.

Dependency-free validation was executed in the packaging environment. Rust compilation, rustfmt, Clippy, tests and live macOS window/PTY verification remain mandatory on the target Mac because this environment has neither a Rust toolchain nor a macOS GUI runtime. See `docs/ITERATION_4_WINDOW_HISTORY_GIT_SELECTION_2026-07-30.md`.

## Iteration 5 fullscreen/picker/composer hardening

The 2026-07-30 pass removes manual macOS traffic-light positioning, adds an explicit native fullscreen action, keeps Ctrl+R selection inside its visible materialized window, makes block menus layout-independent, enables native selection for completed command/output text, and grows the command composer through six visual rows before internal scrolling. It also tightens single-line prompt history routing, adds a local fallback ghost suggestion and confirms that the executable completion catalog remains asynchronous and cache-based.

A source ZIP does not include `.git`; branch and dirty counters therefore require a real clone or another directory with valid Git metadata. Details and manual acceptance steps are in `docs/ITERATION_5_FULLSCREEN_PICKER_COMPOSER_SELECTION_2026-07-30.md`.

Rust compilation, rustfmt, Clippy, tests and live macOS fullscreen/selection verification remain mandatory release gates because the packaging environment has no Rust toolchain or macOS GUI runtime.

## Iteration 6 input/history/mouse/Git hardening

The 2026-07-30 pass compacts and bounds the multiline composer, explicitly routes Shift+Enter, restores Escape from the focused Ctrl+R query, fixes fixed-row picker visibility, extends Up/Down through the in-memory history cache, adds bounded inline ghost acceptance, prevents right-click selection and anchors the block menu beside the pointer. `just dev` now supplies the repository root as the initial local-shell CWD so Git detection is independent of `.app` launch context. Details are in `docs/ITERATION_6_INPUT_HISTORY_MOUSE_GIT_2026-07-30.md`.

Dependency-free validation is performed in the packaging environment. The Rust toolchain is still unavailable; a bootstrap attempt failed on DNS resolution for `sh.rustup.rs`. Cargo compilation, rustfmt, Clippy, tests and live macOS GPUI behavior remain mandatory release gates.


## Iteration 7 prompt/window/zsh hardening

The 2026-07-30 pass reduces the default small-screen window, adds a visible fullscreen escape action without replacing native AppKit traffic lights, consolidates the composer into a bounded AutoGrow input, and formalizes Enter/Shift+Enter/Tab/Right/Up/Down routing. Ctrl+R now uses the main composer and restores its original draft on cancellation; ordinary history navigation includes prefetched zsh/Bash history without keypress-time I/O. Block menus are pointer-anchored and viewport-clamped, and Git uses the session launch CWD before OSC 7.

The pass also fixes a zsh bootstrap defect in which the temporary bootstrap `ZDOTDIR` could remain authoritative and prevent the user's `.zprofile`/`.zshrc`, plugins and history configuration from loading. Details are in `docs/ITERATION_7_WINDOW_COMPOSER_HISTORY_MENU_GIT_2026-07-30.md`.

Dependency-free validation is performed in the packaging environment. Cargo/rustfmt/Clippy/tests and live macOS GPUI/AppKit behavior remain mandatory release gates because the environment has no Rust toolchain, zsh or macOS GUI runtime.

## Iteration 8 composer/history/menu hardening

The 2026-07-30 pass is based on the `current-14.png` runtime review. It captures Enter/Tab/vertical arrows before AutoGrow's generic editor actions, makes composer and overlay geometry use one bounded height model, renders Ctrl+R history newest-at-bottom, restores conservative command color and memory-backed ghost fallback, preserves stable Git chips during refresh, and places block menus on the nearest usable side of the pointer. A visible fullscreen recovery action remains in the application top bar while native traffic lights stay AppKit-owned.

Details and target-Mac acceptance steps are in `docs/ITERATION_8_COMPOSER_HISTORY_MENU_FULLSCREEN_2026-07-30.md`. Dependency-free checks are performed in the packaging environment. Cargo/rustfmt/Clippy/tests, zsh and live GPUI/AppKit behavior remain mandatory native release gates.

## Iteration 10 ghost/history/timeline hardening

The 2026-07-30 pass is based on the `current-16.png` runtime review. It moves autosuggestion rendering out of the input accessory layout and into a clipped single-line ghost layer, validates that accepted suggestions are exact one-line continuations, accepts them with Tab or Right Arrow at the draft end, and routes prompt/overlay arrows ahead of generic input movement. The block timeline now uses a tracked GPUI `ScrollHandle` so submit and live tail growth remain attached to the newest block without forcing users back down after deliberate upward scrolling. A pane-owned semantic selection model extends a mouse drag across block boundaries and provides select-all/copy/context-menu behavior for the selected transcript.

Dependency-free validation is performed in the packaging environment. Cargo/rustfmt/Clippy/tests and live macOS GPUI behavior remain mandatory release gates because the environment has no Rust toolchain or AppKit runtime. See `docs/ITERATION_10_GHOST_HISTORY_TAIL_SELECTION_2026-07-30.md`.
