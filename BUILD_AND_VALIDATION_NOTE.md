# Build and validation note

## Iteration 59 compile repair and render-path audit

`report58comp.md` reports two `E0308` failures in `terminal_fast_color`/`terminal_fast_foreground`. GPUI palette helpers and the local opacity helper use `Rgba`, while cached glyph paint colors use `Hsla`. Iteration 59 keeps color resolution and alpha multiplication in `Rgba`, converting once when the direct-paint color tables are built.

The performance audit keeps the normal output path on `canvas`/already-shaped glyph paint, retains GPUI `ListState` because timeline items have heterogeneous heights, raises overdraw to one complete 24-row chunk, and shapes non-normal font variants only when a visible chunk uses them. The supplied Warp source is used only to validate visible-range, direct-scene and glyph-reuse principles.

Dependency-free validation:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-58.py
python3 scripts/validate-iteration-59.py
```

Mandatory target-Mac gates:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

The first `cargo check` after this candidate must be treated as a continuation of compiler discovery: the reported two errors are removed, but later diagnostics could have been hidden behind them. On the target Mac, profile scrolling with Instruments and Metal HUD before replacing GPUI list virtualization.

## Iteration 58 universal terminal scene renderer

`report57log.md` shows that iteration 57 remained on `DisplayFallback` for almost every chunk; the direct painter was active only for a short ten-chunk window. The old `render_average_ms` measured only `PaneView::render` and excluded GPUI layout/prepaint/paint. Iteration 58 expands the direct scene to wrapped and decorated Unicode output, removes per-chunk paint layers, adds phase-specific telemetry, and backs unchanged workspace topology polling off from 500 ms to 2 s with dedicated background-work measurements.

Dependency-free validation:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-58.py
```

Mandatory target-Mac gates:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

The target trace must show `terminal_direct_frame_ratio_pct > 95`, typed reject counters near zero, and non-zero `direct_paint_samples`. If CPU remains high with those conditions, profile GPUI list layout and move to one custom viewport element instead of adding another cache.

## Iteration 57 display-first terminal timeline

`report56log.md` proves iteration 56 never selected its direct chunk renderer: every sample has zero chunk preparations, rows, layers and cache occupancy while fallback counters grow by hundreds. The top-level render/model timers remain sub-millisecond, so the dominant work is downstream rich GPUI element layout/text/paint. Iteration 57 changes ownership of the normal frame rather than adding another cache: ordinary output uses direct terminal cells, unsupported visual content uses a semantic-free styled fallback, and rich output is limited to selection, search, syntax/styled mode or Command-hover over one block.

Dependency-free validation:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-57.py
```

The packaging host has no Rust toolchain and is not macOS. Mandatory target-Mac gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

Profile the first and warm full-history traversals with Instruments. The candidate must show non-zero direct chunk preparations/frames/layers and zero interaction fallback during ordinary scrolling before it can be promoted.

## Iteration 56 Warp-referenced chunk renderer

The primary source is the iteration-55 Nexus candidate. `report55err.md` identifies six compiler failures caused by an inconsistent split rename between `TimelineVirtualModel::typography_signature` and `TimelineVirtualRenderState::glyph_typography_signature`; all declarations, reads and construction sites are aligned in iteration 56. The supplied full `warp_v1_big.zip` was used only as an architectural reference. Its custom block-list viewport, cumulative-height seek, visible-row clipping, direct scene cell renderer and glyph cache informed a GPUI-native 24-line chunk renderer; no Warp code is included.

Dependency-free validation:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-56.py
```

The packaging host has no Rust toolchain and is not macOS. The following remain mandatory on the target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

Details and expected telemetry are documented in `docs/ITERATION_56_WARP_REFERENCED_CHUNK_RENDERER_2026-08-05.md`.

## Iteration 55 terminal glyph atlas and semantic output-path note

The 2026-08-05 corrective pass is based on `report54log.md` and the iteration-54 candidate. The target log proves the previous complete-row cache was ineffective: one five-second interval records 299 synchronous shape misses at about 1.32 ms average and 204 evictions. Iteration 55 therefore removes full-row shaping from ordinary printable-ASCII scroll materialization. A typography-scoped atlas shapes at most four font variants, while the bounded viewport stores only cheap column/color/glyph paint plans and paints them through one GPUI layer. Rich Unicode/decorated/interactive rows remain unchanged.

Source tracing also found every running-output snapshot scanning history and polling workspace/catalog/Git/clipboard services. Those services are now gated by explicit semantic transitions; every ordered output snapshot still reaches the virtual model, and the original 32/64 ms publication cadence is retained. The target compiler warning for unused `terminal_text_fits_row` is removed. Details and exact profiling expectations are in `docs/ITERATION_55_TERMINAL_GLYPH_ATLAS_2026-08-05.md`.

The packaging environment has no Rust toolchain or macOS GPUI runtime. Dependency-free checks are:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-55.py
```

Mandatory target-Mac gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

## Iteration 54 cold-scroll shaped-row cache note

The 2026-08-05 pass is based on `report53log.md`, the supplied `archive_v53.zip`, and the central roadmap. The log shows 1,749 virtual rows with only 23–31 materialized while top-level render/model timers remain far below a frame budget, so iteration 54 targets the downstream GPUI text path: ordinary single-row ANSI output is shaped once, retained in the same bounded 256-item resident window, and painted directly through `canvas`. Hard-wrap ranges and one-row eligibility now share one grapheme traversal, and pane telemetry reports shaped-cache activity plus shaping latency. The trace also exposed periodic workspace renders with no terminal snapshot updates; the mascot is now capped at 2 FPS and the full topology signature/persistence cadence is reduced from 200 ms to 500 ms. Details and target-Mac acceptance steps are in `docs/ITERATION_54_COLD_SCROLL_SHAPED_ROW_CACHE_2026-08-05.md`.

The supplied runtime log and archive are adjacent but not byte-identical cuts: the log includes `viewport_direct_item_lookups`, while the archive contains the newer viewport-cache counters. The implementation does not depend on that missing field.

The packaging environment has no Rust toolchain or macOS GUI runtime. Dependency-free architecture validation is available with:

```bash
python3 scripts/validate-iteration-54.py
```

These commands remain mandatory on the target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

## Iteration 52 event-driven projection and bounded viewport note

The 2026-08-04 pass is based on `report51logs.md` and `report51comp.md`. The trace showed that the iteration-50/51 prepared-row cache eventually retained all 1,693 virtual items while GPUI materialized only about 20–35, and source inspection found a separate per-session `nexus-snapshot-tick` thread waking the projection worker every 8 ms even with no output. Iteration 52 removes that cadence in favor of real selector deadlines, bounds prepared rows to a 256-item viewport window with guard-band hysteresis, reduces overdraw to two rows, and repairs Bash/path highlighting by removing wildcard Tree-sitter captures. Compiler diagnostics reported for `pane.rs` are also corrected. Details and target-Mac acceptance steps are in `docs/ITERATION_52_EVENT_DRIVEN_PROJECTION_BOUNDED_VIEWPORT_INPUT_COLORS_2026-08-04.md`.

The packaging environment has no Rust toolchain or macOS GUI runtime. These commands remain mandatory on the target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```


## Iteration 51 event-driven render and semantic path note

The 2026-08-04 pass is based on the iteration-50 runtime trace. It removes three frame-coupled costs: the resident viewport cache is no longer scanned on every stable render, the indefinite running-command surface no longer contains an animated spinner or periodic elapsed-time task, and ordinary ANSI log rows no longer rebuild one aggregate `StyledText`/`TextRun` payload on every scroll frame. Cache maintenance is now caused only by model shrink, structural invalidation, explicit reset or over-limit insertion, with `viewport_cache_maintenance_passes` added to pane telemetry. Rich inverse/background/italic/underline/strike rows retain the `StyledText` fallback.

Existing paths in the native composer are now semantic Tree-sitter captures rather than diagnostics. Each pane clones the built-in Bash language under a session-unique name, appends exact captures only for asynchronously validated paths and resets the highlighter only when that token set changes; pending validation keeps the previous exact query so ordinary edits do not rebuild the parser twice. The result is a muted green foreground with no diagnostic underline while preserving the single `InputState` cursor/selection/IME surface. Details and target-Mac acceptance steps are in `docs/ITERATION_51_EVENT_DRIVEN_RENDER_SEMANTIC_PATHS_2026-08-04.md`.

Dependency-free validation is performed in the packaging environment. The following remain mandatory on the target Mac because this environment has no Rust toolchain or macOS GUI runtime:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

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

## Iteration 11 shell-aware composer and stable execution

The 2026-07-30 pass uses `archive_v10.zip` as its source of truth. It enables the bundled Bash Tree-sitter highlighter in the native composer, aligns ghost text by shaping the real draft in the configured terminal font, removes transient key-context dependencies, keeps ordinary local command execution in the block timeline, replaces inferred tail indexes with the tracked scroll bottom, restores Ctrl/Cmd+C transcript copying and adds persistent nonzero-exit card tinting. Details and target-Mac acceptance steps are in `docs/ITERATION_11_COMPOSER_NAVIGATION_TAIL_SELECTION_2026-07-30.md`.

Dependency-free validation is executed in the packaging environment. The mandatory native release gates are:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-features
```

Live GPUI/AppKit behavior must also be verified on macOS. The packaging environment has no Rust toolchain or macOS GUI runtime.

## Iteration 12 GPUI action routing, composer baseline and transcript copy

The 2026-07-31 pass continues from the formatted `archive_v10.zip` candidate matching `current-19.png`. It fixes the supplied GPUI 0.2.2 compile diagnostics by typing both mouse capture events and removing the unavailable `items_stretch()` helper. It then moves Tab/Right/Up/Down/SelectAll/Copy ownership to capture-phase `gpui-component` actions, centers the intrinsic editor line box beside the paint-only ghost, and pins the Bash/Zsh-common Tree-sitter syntax palette to the built-in dark theme. Pane-owned transcript selection now has keyboard and context-menu clipboard paths.

Details and target-Mac acceptance steps are in `docs/ITERATION_12_GPUI_ACTION_ROUTING_COMPOSER_COPY_2026-07-31.md`.

Dependency-free validation is executed in the packaging environment. The mandatory native release gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-features
```

Live GPUI/AppKit behavior must be verified on macOS. The packaging environment has no Rust toolchain, zsh, macOS GUI runtime, AppKit or Metal. Exact per-character selection across independent block `TextView` instances remains an explicit limitation; the implemented cross-boundary fallback is a chronological whole-block transcript range with functional clipboard copy.

## Iteration 13 instant session bootstrap and transcript clipboard routing

The 2026-07-31 pass keeps tab insertion and first paint independent from PTY/shell readiness. A lightweight native composer appears immediately with a typed bootstrap phase and animated spinner; Tree-sitter enhancement occurs only after a verified native prompt. Immutable zsh/bash wrapper assets are prepared once per GUI process, and structured timing now separates profile resolution, PTY creation, child spawn, runtime attachment and first snapshot latency.

Pane transcript selection retains both the ordinary pane and selection key contexts, with copy bindings for focused `Input` and `TextView` descendants. `Cmd/Ctrl+A` followed by `Cmd/Ctrl+C`, `Ctrl+Shift+C`, or the right-click action serializes chronological command/output blocks. Exact per-character endpoints across independent sibling `TextView` instances still require a unified selection surface or an upstream selection API.

Details and target-Mac acceptance steps are in `docs/ITERATION_13_INSTANT_SESSION_BOOTSTRAP_SELECTION_2026-07-31.md`.

Dependency-free checks are performed in the packaging environment. The mandatory native release gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-features
```

Live first-paint timing, GPUI focus transfer, clipboard integration and alternate-screen behavior must be verified on macOS. This environment has no Rust toolchain, zsh, AppKit or Metal runtime.

## Iteration 18 validation note

The unified Workspaces/SSH side-panel candidate is source-validated in the packaging environment. The static contracts verify removal of the separate workspace launcher modal, presence of the two panel sections, local-only Project Workspace forget, file-backed SSH edit state and an SFTP-scoped external file-drop target.

The packaging environment does not contain Cargo, rustc, rustfmt, zsh, AppKit or a macOS drag-and-drop runtime. The following remain mandatory on the target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Manual verification must cover side-panel section switching, project create/open/edit/forget, trust/restricted opening, host field preservation, SFTP drop routing, section-switch state preservation and ordinary Finder drag-and-drop behavior.

## Iteration 28 durable topology, OpenTarget and SSH workflow note

The 2026-08-01 pass makes Workspace Search/Quick Open results actionable, adds empty-Backspace return to Shell, persists bounded open-tab topology with lazy process-free restoration, repairs Remote Edit upload-back for atomic editor saves, broadens Finder drops to the active remote browser, probes OpenSSH masters for live status and compacts the SSH/Workspace/AI side-panel UX. Details are in `docs/ITERATION_28_SESSION_TOPOLOGY_OPEN_TARGET_REMOTE_SYNC_SIDEBAR_2026-08-01.md`.

Dependency-free validation is performed in the packaging environment. The mandatory native release gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Live macOS acceptance must cover editor launch, tab persistence across a real app quit/relaunch, dormant-tab activation, Zed/VS Code atomic saves, SFTP Finder drops, network-loss/ControlMaster status timing, GPUI form focus and Keychain-backed AI settings. The packaging environment has no Rust toolchain, zsh, OpenSSH test host, SFTP server, AppKit, Finder drag-and-drop or macOS GUI runtime.

## Iteration 30 search, SSH lifecycle, semantic IP and side-panel note

The 2026-08-01 pass continues from `archive_v29.zip`. It keeps Workspace Search results stable until checked target activation succeeds, adds empty/left-edge Backspace return to Shell, makes PTY/SSH terminal lifecycle events reliable, derives host presence from live pane state, corrects unread-dot semantics, refreshes SFTP listings after terminal upload completion, adds bounded ANSI-aware IPv4 presentation, and introduces scoped host/Project Workspace delete workflows. SSH, Workspaces and AI now share a fixed compact side-panel width. Details are in `docs/ITERATION_30_SEARCH_SSH_LIFECYCLE_SEMANTIC_IP_SIDEBAR_2026-08-01.md`.

Dependency-free validation is performed in the packaging environment with `scripts/validate-iteration-30.py`. The mandatory native release gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Live macOS acceptance must cover checked file/folder opening, search overlay position retention on opener failure, SSH `exit` and network-loss state transitions, unread markers, ANSI-colored IP output, drag-and-drop SFTP refresh, destructive-action rollback and GPUI tooltip/form behavior. This packaging environment has no Rust toolchain, OpenSSH/SFTP test host, AppKit, Finder drag-and-drop or macOS GUI runtime.

## Iteration 31 search/privacy/sidebar/startup pass

The 2026-08-01 pass continues from the iteration-30 result archive. It makes Workspace Search/Quick Open activation use the operating-system association while retaining picker state during launcher verification, adds empty/left-boundary Backspace exit, percent-decodes and middle-ellipsizes CWD paths, restores labeled Nexus-styled side-panel tabs, separates SFTP browser controls from the SSH host list, and moves the Assistant setup warning onto its settings icon.

Private submission now keeps semantic command text intact while prefixing only the PTY payload; the bundled Bash and zsh integrations enable the corresponding ignore-leading-space history policy. Startup labels are reduced to Connecting/Warming phases and structured timing events were added around profile resolution, PTY spawn, worker readiness, UI attachment, first snapshot and shell-integration timeout. Native fullscreen still uses GPUI/AppKit and retains the explicit exit control; menu-bar/titlebar reveal must be verified on macOS because the packaging environment has no AppKit runtime and the pinned GPUI API has no supported presentation-options control.

Details are in `docs/ITERATION_31_SEARCH_PRIVACY_SIDEBAR_STARTUP_2026-08-01.md`. Dependency-free acceptance is provided by `scripts/validate-iteration-31.py`. Cargo, rustfmt, Clippy, Rust tests and live GPUI/OpenSSH/SFTP behavior remain mandatory target-Mac release gates.

## Iteration 36 internal commands, split Git Review and Search Review

The 2026-08-02 pass introduces application-owned slash-command discovery, corrects Mini-App print-budget accounting, exposes the completion-block preference, adds deterministic side-by-side Git diff rendering and opens Workspace Search/Quick Open results in a state-preserving review surface. Details and target-macOS acceptance steps are in `docs/ITERATION_36_INTERNAL_COMMANDS_GIT_SPLIT_SEARCH_REVIEW_2026-08-02.md`.

Dependency-free validation is available through `scripts/validate-iteration-36.py` and the existing static contracts. The packaging environment still lacks Cargo, rustc, rustfmt, Clippy and a macOS GPUI/AppKit runtime; native build, test, formatting and interactive checks remain mandatory release gates.
