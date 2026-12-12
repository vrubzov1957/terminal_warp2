# Iteration 127 — generated Warp fallback routing and stable one-cell presentation

- Replaced broad hand-written terminal symbol/emoji/Nerd Unicode buckets with generated exact ranges imported from the supplied Warp `font_fallback.rs` snapshot.
- Added a reproducible importer pinned to the reference source SHA-256; Nexus imports only Noto Sans Symbols 2, Hack Nerd Font and Noto Color Emoji ranges because those are the deterministic fallback families already present in the project.
- Corrected U+26A1 `⚡` to Warp's Hack Nerd Font role; plain mapped fallback scalars may use one semantic-block presentation cell without changing PTY/model width, Unicode scalars or glyph raster scale.
- Explicit VS16/ZWJ/keycap sequences and ordinary CJK/wide text remain model-width. Classic/alternate viewport remains literal model geometry.
- Added fallback-role sampled diagnostics plus iteration-127 fixture/validator and forward-compatible historical validators.

# Iteration 117 validation note

Iteration 117 continues from authoritative `archive_v116.zip`. The remaining Rich flicker is treated as a producer/presentation-boundary problem: ordinary multi-row redraw bytes may cross PTY read boundaries, while a semantic snapshot freezes the state at publication time. The projection worker now drains bounded already-queued PTY bursts before framing/projection and gives ordinary unsynchronized output a 2 ms quiet-window, force-publishing within 17 ms under continuous output. The same iteration adds deterministic symbol/emoji/Nerd fallback selection and removes small per-row direct-paint allocation overhead.

The packaging host still has no Rust toolchain, `just`, `zsh`, macOS GPUI runtime or Instruments. Run on the target Mac before promotion:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build --release --workspace --all-features
python3 scripts/static-validate.py
python3 scripts/validate-iteration-117.py
./scripts/perf-iteration-117.sh
just run
```

Live acceptance must repeat the exact user Rich workload and compare the 1.png–6.png behavior against Warp at matched geometry. Record `pty_read_chunks`, `projection_read_batches`, `projection_coalesced_chunks`, frame-gate counters, direct-paint/glyph counters, CPU and PTY-to-frame p95. The ordinary tiny-write fixture and `--dec2026` fixture must both remain coherent; plain technical/Braille glyphs should use the resolved text-symbol family when available while explicit VS16 remains emoji.

# Iteration 116 validation note

Iteration 116 is based on the authoritative `archive_v15.zip` snapshot and implements the iteration-116 renderer research plan: stable ordinary frame pacing, row-local live-output cache revisions, direct fixed-cell selection overlay, centralized ambiguous-symbol presentation, atomic fixed-geometry font picker, validated line-height editing, and terminal-busy mascot suppression.

The packaging host does not provide `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just`, or `zsh`, so native Rust/macOS build and performance gates cannot be represented as passed here. Dependency-free source contracts, syntax checks, clean-package verification and target-Mac commands are recorded in the iteration report. The authoritative archive's four Hack TTF files are still zero-byte placeholders and remain guarded from renderer registration.

# Iteration 115 validation note

Iteration 115 implements the terminal-layout/render-performance research plan: trusted-shell width policy, Zsh VS16 compatibility, terminal-origin glyph anchoring, raw-byte DEC 2026 framing before projection, terminal frame-request coalescing, change-driven mascot animation, one direct terminal viewport scene, and content-addressed bounded scroll caches. It also adds deterministic Rich and 100k-line performance fixtures.

The packaging host cannot run Rust/macOS profiling, so native correctness and performance remain target-Mac release gates rather than inferred successes:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
cargo build --workspace --all-features
python3 scripts/static-validate.py
python3 scripts/validate-iteration-115.py
./scripts/perf-iteration-115.sh
just run
```

For the performance comparison, use release/profile builds, identical Nexus/Warp window size, PTY rows/cols, terminal font, line height and display refresh; do not enable `NEXUS_SEMANTIC_PAINT_TRACE`. Use Activity Monitor only as coarse evidence and collect Instruments Time Profiler plus Core Animation/Metal frame pacing. Verify the reported Python/Rich workload, synchronized and unsynchronized fixtures, idle/static mascot, and cold/warm 100k-line scroll. The target is roughly <=1.3x Warp sustained CPU without lowering FPS or adding output debounce.

Iteration 115 intentionally retains GPUI `ListState` as the sole scroll owner. A cumulative-height/SumTree/Fenwick replacement is allowed only if target Instruments shows list layout/prepaint remains a material CPU stack after the current cache/scene changes.

# Iteration 114 validation note

Iteration 114 repairs the compile/Clippy failures captured from target macOS for iteration 113 and performs a second research-plan/Warp-reference audit. The corrective pass additionally preserves terminal-model cell-width metadata through wrapping/slicing/hit-testing, hardens SSH-host isolation for Next Command transitions, makes font probing lazy, and validates update asset byte size before integrity/staging.

The packaging host still has no Rust/macOS toolchain, so run on the target Mac:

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
just run
```

Live acceptance remains required for the reported Rich emoji/redraw workload, Next Command across restart and separate SSH hosts, system-font enumeration/fallback, running-block selection, and 80/100/125/150% zoom/titlebar geometry.

# Iteration 113 validation note

Iteration 113 implements the research plan covering contiguous leaf-path search, retryable/persistent Next Command statistics, authoritative emoji cell geometry, DEC 2026 synchronized presentation, running-block selection policy, system monospace discovery, Hack-default/fallback behavior, line-height UX, coherent application zoom, and a typed updater foundation. The packaged Hack TTFs are intentionally zero-byte placeholders permitted by the iteration request; replace all four from one verified official release before distributing embedded font binaries.

Target macOS acceptance remains mandatory:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build --workspace --all-features
python3 scripts/static-validate.py
python3 scripts/validate-iteration-113.py
just run
```

Live acceptance must replay the reported Python Rich workload, verify `A → B` Next Command across restart, installed-font discovery/fallback, line-height and 80/100/125/150% zoom geometry, and running-block whole-selection rejection. The Linux packaging host cannot prove those native/macOS gates.

# Iteration 110 validation note

This candidate continues from iteration 109 with the target-Mac exhaustiveness compile fix, Enhanced SSH MOTD recovery, and Workspace Search picker presentation/geometry corrections. On the target macOS host run:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
python3 scripts/static-validate.py
python3 scripts/validate-iteration-109.py
python3 scripts/validate-iteration-110.py
cargo build -p nexus-app --release
just run
```

Live acceptance must include an Enhanced Ubuntu SSH host with a normal MOTD, `.hushlogin` suppression, and at least 14 Workspace Search results so the final selected row can be verified fully visible. The packaging host is Linux without Cargo/rustc/rustfmt/Clippy/zsh, so these native gates are not claimed here.

# Build and validation note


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

## Iteration 60 terminal UX and session continuity

Iteration 60 uses `archive_v59.zip` as the source of truth and addresses the reported visual/interaction regressions without replacing the established GPUI timeline or PTY/session architecture. The selected tab is now the lighter surface, restored context and the composer are visually flattened, the list owns an always-visible scrollbar, and exact-bottom pointer hit testing has a logical-position fallback. SSH reconnect seeds bounded prior history/draft into a new restored pane with the same tab lineage, rich semantic output preserves terminal underline decoration, PTY `CSI 2J/3J` clears semantic history outside alternate screen, and workspace file search refuses SSH panes rather than scanning the local filesystem.

Dependency-free validation:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-58.py
python3 scripts/validate-iteration-59.py
python3 scripts/validate-iteration-60.py
bash -n scripts/check.sh
bash -n assets/shell-integration/nexus-bash-integration.bash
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

The packaging environment has no `cargo`, `rustc`, `rustfmt` or `zsh` and is Linux, so native Rust compilation, Zsh syntax validation and GPUI/Metal runtime acceptance remain target-Mac gates. Do not promote this candidate to `current` until those checks pass, including real SSH disconnect/reconnect and exact-bottom selection tests.

## Iteration 61 compile repair and modal wheel isolation

Target-macOS compilation of iteration 60 reported `E0599` on `UniformListScrollHandle::offset` and `set_offset`. `gpui-component 0.5.1` provides both through the `ScrollbarHandle` trait, so iteration 61 imports that trait instead of replacing the Git Review scroll architecture. Popup wheel ownership is also tightened: picker overlays move their own selected window and stop propagation; mini-app panels and review/context surfaces stop bubbled wheel events so the terminal block list cannot move from the same gesture.

Dependency-free validation:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-58.py
python3 scripts/validate-iteration-59.py
python3 scripts/validate-iteration-60.py
python3 scripts/validate-iteration-61.py
bash -n scripts/check.sh
bash -n assets/shell-integration/nexus-bash-integration.bash
```

Mandatory target-Mac gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

The packaging host still has no Rust toolchain/Zsh and is not macOS. The reported trait-scope error is repaired at source level, but the first target-Mac `cargo check` remains authoritative for any diagnostics that were previously hidden behind it.

## Iteration 62 private history, focus, tail selection, Warp transition and block filters

The iteration-61 candidate is the source slice for this pass because the user tested that build directly. Private mode now propagates a durable submission-time flag from session transport into semantic blocks; those blocks are excluded from Nexus history and live prompt-history reuse, while shell transport uses the leading-space history suppression policy already enabled by the bundled Zsh/Bash integrations and Enhanced Remote Bash launcher. The existing private palette is now consumed by the active Private control.

Timeline input ownership is also tightened: ordinary block interaction returns keyboard focus to the NativePrompt composer while preserving transcript selection, except when a popup/mini-app or another explicit text owner is active. Exact-tail pointer hit-testing retains layout-proven visible bounds to cover GPUI's item-count tail sentinel. Composer horizontal geometry and the virtual running-block footer reserve are aligned to reduce the visible Enter transition shown in the supplied current-61 screenshots.

The existing per-block search state now powers a Warp-style output-line filter through a funnel popover. Filtering happens at the displayed virtual-output boundary, so virtualization, selection and copy see the same filtered lines; the legacy fallback receives the same behavior. Popup wheel input is consumed locally.

Dependency-free source validation is run in this packaging environment. Cargo, rustc, rustfmt and zsh are unavailable here, and the host is not macOS, so the mandatory native gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

The candidate must not replace `/workspace/projects/nexus-terminal/current` until those gates and the manual Private/focus/exact-tail/filter acceptance matrix pass on the target Mac.



## Iteration 63 compile repair and compact regex block filter

Target-macOS compilation of iteration 62 exposed three `E0599` diagnostics from `Option<&String>::map(String::trim)`. Iteration 63 keeps the filter architecture intact and replaces those invalid associated-function references with closure-based `str` trimming. The filter popup is also made materially smaller, keeps its per-block state in pane memory when dismissed, and gains an optional `.*` regex mode using the workspace-pinned Rust `regex` crate.

Invalid regex input is intentionally non-destructive: it never hides the block output, reports `regex!`, and does not show the funnel as an active successful filter. A valid non-empty filter keeps the funnel button filled with the theme accent even while the popup is closed. Outside clicks dismiss only the popup; they do not clear the query and do not forcibly take focus from another explicit text owner.

Dependency-free validation:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-58.py
python3 scripts/validate-iteration-59.py
python3 scripts/validate-iteration-60.py
python3 scripts/validate-iteration-61.py
python3 scripts/validate-iteration-62.py
python3 scripts/validate-iteration-63.py
bash -n scripts/check.sh
bash -n assets/shell-integration/nexus-bash-integration.bash
```

Mandatory target-Mac gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

The packaging host still has no Rust toolchain/Zsh and is not macOS. The reported three `String::trim` diagnostics are repaired at source level, but the next target-Mac `cargo check` remains authoritative for any diagnostics hidden behind them.

## Iteration 64 exact-tail selection and block actions

The target-Mac iteration-63 build exposed a single GPUI exact-tail sentinel failure shared by the disappearing timeline scrollbar, disabled block/text hit-testing and unstable three-dot menus. Iteration 64 keeps `ListState` authoritative but normalizes the item-count sentinel to the final real item, retains the last layout-proven visible bounds for the transition frame and clamps only the scrollbar presentation offset through a ListState-backed `ScrollbarHandle` adapter.

Block selection is now explicitly separate from transcript text selection. Plain click selects one block; Command and Shift support additive/toggle and range selection; right-click/three-dot preserves an existing selected set. The block menu copy surface is reduced to `Copy` and `Copy commands`, with text-selection precedence for `Copy`. Filter chrome is tightened and the redundant retained-line footer is removed.

Dependency-free validation is available through `scripts/validate-iteration-64.py` plus the prior 58–63 validators. This packaging host still lacks Cargo, rustc, rustfmt, zsh and macOS GPUI/Metal, so the mandatory target gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Manual acceptance must cover exact-tail scrollbar visibility, text selection at the newest-list tail, three-dot/right-click menu stability, independent text/block selection, Command/Shift multi-select, simplified clipboard behavior and compact filter rendering. The candidate must not replace `current` until those gates pass.


## Iteration 65 compile repair and exact-tail prepaint geometry

The 2026-08-07 pass repairs the target compiler errors in the iteration-64 `TimelineScrollbarHandle` and corrects the underlying exact-tail architecture. GPUI's bottom-aligned item-count sentinel is preserved rather than normalized away. The always-visible scrollbar remains `ListState`-backed and clamps only the offset presented to `gpui-component`. Exact-tail pointer interaction is recovered from frame-local bounds recorded during each materialized list item's GPUI prepaint, so selection/menu hit testing no longer depends on `ListState::bounds_for_item` in the sentinel representation.

The previous Warp-like block selection/copy and filter contracts remain unchanged. Historical validators 62 and 64 were updated because they encoded the superseded sentinel-normalization/stale-cache mechanism rather than the intended behavior.

The packaging environment has no cargo, rustc, rustfmt, clippy-driver, zsh or macOS GPUI/Metal runtime. Mandatory target gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Target runtime acceptance must again cover the exact-bottom scrollbar, text selection in arbitrary visible blocks, stable three-dot/right-click menus, independent block multi-selection/copy, Private history behavior and persistent block-filter accent state before promotion to `current`.

## Iteration 66 block interaction, copy priority, SSH bulk-close and render-path audit

Iteration 66 continues from the tested iteration-65 candidate. Plain timeline mouse-down no longer creates a transcript selection or forces full-transcript/rich rendering. A click is finalized as whole-block selection, while text selection is activated only after a real pointer drag threshold. Header metadata and command text now participate in the same block-click surface, while filter/syntax/menu and the floating scroll-to-bottom control consume their own pointer events.

Clipboard behavior is centralized as composer text selection, then transcript text selection, then selected whole blocks. Foreground PC `Ctrl+C` copies any explicit Nexus selection and still sends the normal interrupt; macOS `Cmd+C` remains copy-only. Bulk tab-close actions now include SSH session tabs through the existing pane termination lifecycle while preserving confirmation-sensitive local tabs.

The iteration-59 high-output architecture was explicitly re-audited. `TIMELINE_OUTPUT_CHUNK_LINES = 24`, `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`, the direct-output eligibility predicate, bounded viewport/source/paint caches and modifier-scoped semantic enrichment remain intact. The post-59 regression was the later immediate creation of `TimelineSelection` on mouse-down; that path is removed. Structured logs now identify actual semantic/rich-mode transitions and their reason without logging ordinary pointer movement.

Dependency-free validation is provided by `scripts/validate-iteration-66.py` plus the historical 58-65 contracts. The packaging host has no Cargo/rustc/rustfmt/Clippy/zsh and is not macOS, so the native gates remain mandatory:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Manual target acceptance must include clicks on every block region, no click-through from block chrome, clipboard priority, PC copy-plus-interrupt, live SSH bulk close, semantic-mode transition logs and the iteration-59 large-output scrolling/profiling fixture before promotion to `current`.

## Iteration 67 compile repair and live-output stability

Iteration 67 continues from the exact shipped iteration-66 result. The reported `E0277` is repaired by converting the Nexus `ByteRange` to the standard `usize` range expected by `str::get`; no domain trait or unsafe indexing workaround is added.

The supplied `upll.mov` was reviewed frame-by-frame. The static command/header remain stable, while the animated multi-row task surface repeatedly collapses to a few rows and expands again. Source audit shows the live semantic merge was truncating its persistent deque whenever a running snapshot advertised a temporarily lower total. Progress renderers routinely split clear/redraw operations across PTY chunks, so this intermediate publication caused `ListState` row splices and Warp-style bottom-anchor jumps.

Running virtual output now preserves a bounded materialized high-water extent across transient shrink snapshots while still merging blank/rewritten cells in place. The first non-running snapshot remains the authoritative compaction point and replaces the live deque with exact completed output. This keeps the terminal core authoritative, avoids ANSI-specific UI parsing and does not introduce a second scroll model.

Iteration-59 performance invariants remain explicit: 24-line output chunks, the 256-item viewport cache, display-first direct-render predicate and bounded incremental live storage are unchanged. The stabilization removes structural splice churn during erase/redraw animation rather than adding whole-transcript work.

Dependency-free validation is provided by `scripts/validate-iteration-67.py` plus historical iteration 58-66 contracts. The packaging host still has no Cargo/rustc/rustfmt/Clippy/zsh and is not macOS, so the native gates remain mandatory:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Target acceptance must repeat the exact animated Python workload from the video, verify stable running-block geometry and exact compaction on completion, then recheck the iteration-59 large-output fixture and iterations 64-66 exact-tail interaction behavior before promotion to `current`.

## Iteration 68 live-row and floating scroll-control stability

Iteration 68 continues from the exact iteration-67 shipped candidate after target-Mac runtime testing confirmed that running-block height is stable but one animated Python/Rich row can still flash between widths. The live semantic cache now quarantines shrink-only rewrites across erase/partial-redraw transport publications, accepting a repeated shorter row as stable or a non-shrinking row as the redraw barrier, while completion remains exact and authoritative. This closes the remaining erase/redraw presentation flash without changing the VT parser or creating a second terminal state.

The floating per-block scroll-to-bottom control now owns its hover state instead of depending on the parent hover surface it occludes. Its visibility fallback uses the measured visible range rather than GPUI's overdraw/materialized range. Mouse movement/down are consumed locally and deferred block-click state is cancelled. Distant variable-height footers are reached through a bounded `ListOffset` staging pass followed by `scroll_to_reveal_item`; `measure_all` is intentionally not used.

Iteration-59 performance constraints remain unchanged: 24-line output chunks, 256-item bounded viewport caches and the display-first direct renderer. Dependency-free validation is available through `scripts/validate-iteration-68.py` plus historical iteration 58-67 contracts.

This packaging host still has no Cargo/rustc/rustfmt/Clippy/zsh and is not macOS, so mandatory target gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Target acceptance must repeat the animated Python workload, verify the live row no longer flashes in width, hold the pointer motionless over the floating down control, click it against an unmaterialized long-block footer, confirm no click-through block selection, and re-run the iteration-59 large-output performance fixture before promotion to `current`.


## Iteration 69 live-presentation repaint coalescing

Iteration 69 continues from the visually accepted iteration-68 candidate and targets only the remaining CPU gap during animated Python/Rich progress output. The supplied Warp source confirms a mature terminal pattern of coalescing high-frequency wakeups while keeping terminal state lossless. Nexus applies that principle at its existing semantic presentation boundary rather than lowering the projection frame cadence or replacing the renderer.

Every ordered snapshot is still merged immediately. `sync_timeline_virtual_model` now reports whether that merge changed GPUI-visible presentation. Intermediate erase/partial-redraw publications quarantined by iteration 68 therefore update pending live state without scheduling a redundant pane frame; the stable redraw still paints immediately. No-op syncs also skip variable-list item-start recomputation. Lifecycle/semantic changes, tail navigation, selection and active search retain their existing repaint authority.

The adaptive `SNAPSHOT_PUBLISH_*` intervals remain 32/64/125/250 ms, and iteration-59 invariants remain unchanged: 24-row output chunks, 256-item bounded viewport/source/paint caches, GPUI `ListState` and the display-first direct renderer. Performance logs now expose `snapshot_unchanged_presentation_updates` for target measurement.

Dependency-free validation is provided by `scripts/validate-iteration-69.py` plus historical iteration 58-68 contracts. Native Rust and macOS GPUI/Metal gates remain mandatory on the target Mac.


## Iteration 70 exact-submit tail and grapheme-cell width

Iteration 70 continues from the tested iteration-69 candidate with two isolated behavior fixes. Successful native composer submission now schedules a one-shot jump to GPUI's native exact-bottom `ListState` sentinel (`item_ix == item_count`) rather than only revealing part of the final variable-height item. This keeps command submission O(1), preserves the existing single scroll model and allows subsequent running output to inherit normal bottom-follow.

Terminal width estimation now uses grapheme-cell semantics consistently in semantic transcript projection and the direct UI renderer. Multi-scalar emoji/ZWJ/modifier sequences are treated as one grapheme and capped to the terminal-grid maximum of two cells, matching the architectural principle observed in the supplied Warp reference without copying its implementation. No shaping call, new worker, timer or dependency was added to the hot width path.

Iteration-59 and iteration-69 performance invariants remain unchanged: 24-line chunks, 256-item bounded viewport caches, display-first direct rendering, GPUI `ListState`, and repaint coalescing. Dependency-free validation is provided by `scripts/validate-iteration-70.py`; native Rust/macOS gates remain mandatory on the target Mac.

## Iteration 71 local contextual Next Command

Iteration 71 implements the local-only portion of `nexus-terminal-next-command-warp-research-and-tz.md`. A semantic completed user block triggers a bounded off-UI history-transition query; `nexus-ergonomics` ranks the observed next commands with the researched 25-example / 2-observation / 0.25 zero-state and 1-observation / 0.10 prefix thresholds. Prefix edits reuse the cached transition context and existing ghost rendering/Right-Arrow acceptance. Private/sensitive commands are excluded and local/remote history classes are separated. Private also suppresses the older ordinary history ghost path. Schema v4 backfills known legacy SSH rows from the existing `ssh:<host-id>` session-template namespace; the deduplicated persistent fallback assigns one observation per materialized transition rather than treating command-level repeat counts as pair frequency.

No Next Command AI request is made. When local confidence is insufficient, Nexus creates only a bounded/redacted debug preview of the future server context and emits it under `nexus::next_command=debug` with an explicit `HYPOTHETICAL ONLY` marker. Recent output is head/tail sampled and byte-bounded without full transcript materialization.

Dependency-free validation includes `scripts/validate-iteration-71.py`; native Rust/macOS verification remains required on the target machine because the packaging host has no Rust toolchain, Zsh or macOS GPUI runtime.

## Iteration 72 local Cactus/Needle command tips

Iteration 72 continues from the exact shipped iteration-71 candidate and implements the local natural-language Command Tip specification as a separate ergonomics layer. The existing statistical/contextual Next Command remains inline and Right-Arrow-accepted. Cactus/Needle is invoked only after bounded eligibility and 180 ms debounce, receives at most eight first-party tool schemas, and returns only a typed action plus arguments. Nexus validates those arguments and renders the platform/shell command itself; Tab inserts that command into the draft without submitting it.

The new `nexus-local-intent` crate owns catalog parsing, lexical retrieval, typed validation/rendering and a process-wide single-worker state machine. The unsafe native boundary is isolated to `nexus-cactus-runtime`, dynamically loads the documented Cactus Engine v2 API, bridges Cactus INFO+ logs to `nexus::cactus`, shuts down Cactus telemetry before model initialization, disables cloud handoff on every completion, rejects any cloud-handoff response and resets model state between unrelated single-shot requests. Model/runtime discovery is lazy, so absence or failure degrades to existing Nexus ergonomics without affecting terminal startup.

The 25 first-party actions live in `assets/intent/command-recipes.toml`, not Rust code, and include macOS/Linux/Windows renderers plus RU/EN retrieval examples. Generated Cactus/Needle binaries are not committed. `scripts/setup-cactus-needle.sh` checks the explicit Cactus license gate, downloads the pinned Needle CQ4 bundle at a fixed revision, verifies SHA-256, checks out exact Cactus v2.0.1, builds the shared FFI library, and stages both resources for development/macOS packaging.

Cactus Engine v2.0.1 is not unconditional MIT; its upstream license has personal/non-commercial and organization funding/revenue conditions. Production redistribution is therefore a release/legal gate. Needle itself is MIT licensed. Windows rendering/catalog support is present, while the Cactus Windows runtime remains off until native CI proves the upstream runtime.

The packaging host has no Rust toolchain or zsh and is not macOS. Dependency-free/static validators and shell/Python syntax are run here; target native gates remain mandatory before promotion:

```bash
NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' cargo run -p nexus-app
```

Iteration-59 24-line chunks, 256-item viewport caches, GPUI `ListState`, direct output renderer and iteration-69 no-op repaint coalescing are unchanged. The command tip is an absolute composer overlay and does not participate in timeline geometry.
## Iteration 73 polish and iteration-72 QA repair

Iteration 73 uses `archive_v72.zip` as the source of truth and treats `it72cargo.md` as the exact native QA defect list. The source fixes cover the missing `nexus-history` test dependency, stale Project Workspace test type assumptions, missing `nexus-ui` test imports and the Clippy findings recorded for policy/config/skills code. No workspace-wide Clippy suppression was introduced; stable manifest/config structs with intentionally independent booleans use local rationale-bearing allowances, while behavioral warnings were fixed directly.

The user-visible polish is deliberately narrow. Inline ghost presentation now rejects a candidate whose continuation is the complete current draft again, preventing polluted history from producing `commandcommand` without deleting legitimate history. On macOS the initial GPUI launch now mirrors GPUI's native examples and explicitly calls `cx.activate(true)` after opening the first window, so AppKit can switch menu-bar ownership to Nexus. The newest block's floating down button uses the same exact `ListState` tail sentinel as composer submission, which preserves live bottom-follow when new output arrives; older block buttons still reveal only their own footer. The pinned-command `Interrupt` label uses the existing danger/danger-soft palette.

Cactus/Needle remains a separate, non-executing local command-tip layer. The GPUI `IndentInline` capture path now gives a currently visible validated tip priority before file completion, closing the Tab path that bypassed the iteration-72 raw-key handler. The tip overlay no longer has both left/right anchors; it shrink-sizes to content and is bounded by the current window viewport. The lexical retriever no longer turns a numeric address/port into a semantic match for every network recipe. Russian `пропингуй ...` phrases are explicit Ping signals, the original dotted address text is still passed to Needle unchanged, and the catalog now includes a typed `remote.ssh_connect` recipe rendering the system `ssh` client for local DevOps requests.

Dependency-free validation is `python3 scripts/validate-iteration-73.py` plus historical iteration 58-72 contracts. This host still does not provide Cargo/rustc/rustfmt/Clippy/zsh and is not macOS, therefore source work remains a PARTIAL candidate until these authoritative target gates are run:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' just run
```

Target-Mac manual acceptance must verify application/menu-bar activation after switching from another app, native menu clickability, newest-active-block live follow after the floating down control, older-block local scrolling, Cactus Tab precedence, content-width tip geometry, the `8.8.8.8` Ping examples and SSH routing before promotion to `current`.



## Iteration 74 target-Mac feedback repair

Iteration 74 uses the iteration-73 candidate that the user actually tested, with `it73log.md` as target-Mac evidence. The log proves eligibility/retrieval reached `net.ping`, then failed before model inference because the new source checkout no longer contained the gitignored Cactus/Needle artifacts; after three `Unavailable` results the old worker also opened its 60-second circuit breaker. The repair therefore targets artifact lifecycle and optional-backend health semantics rather than weakening the command-intent heuristics again.

Release contracts for this iteration:

- `just run` must restore a previously prepared pinned runtime/model from the persistent Nexus Cactus cache before `cargo run`; source-archive replacement must not disable an already set-up local feature.
- Fresh Cactus acquisition/build remains explicitly license-gated. Cache recovery itself performs no network/build/license acceptance.
- Cactus runtime discovery checks the durable cache directly; an unavailable runtime is retryable and cannot by itself trip the inference slow/error circuit breaker.
- Escape cancels a Ready/Debouncing/InFlight command tip and suppresses rescheduling for identical composer text until the next real `InputEvent::Change`.
- The pinned running-command `Interrupt` uses `Palette::danger()` / `Palette::danger_soft()` via the existing compact interrupt helper.
- The native GPUI application is activated, a first application menu named `Nexus Terminal` is installed, and only then is the first window opened. This follows GPUI 0.2.2's own `set_menus` example instead of introducing raw AppKit/custom titlebar code.
- Iteration-59 24-line chunks / 256-item cache / GPUI `ListState`, iteration-69 ordered merge/repaint coalescing and iteration-71/73 suggestion key semantics remain unchanged.

Target-Mac acceptance after source checks:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' just run
```

For a machine that already prepared iteration 72/73 Cactus artifacts, `just run` must report recovery/readiness from the persistent cache and the next eligible query must proceed past `starting local Cactus/Needle command-tip inference` into native runtime/model initialization rather than printing the old `set NEXUS_CACTUS_LIBRARY/NEXUS_NEEDLE_MODEL` error. For a fresh machine, normal interactive `just run` may ask for explicit Cactus license consent; declining must still launch Nexus without command tips.

Manual UI acceptance: with a tip visible press Esc and wait/focus elsewhere—the same tip must remain dismissed; edit one character and it may be scheduled again. Verify the pinned `Interrupt` text is softly red. Launch from another active app and verify the macOS menu bar shows/clicks `Nexus Terminal`, including Services and Quit.

## Iteration 75 — Cactus/Needle DevOps semantic engine v2

The command-tip runtime no longer uses RU/EN keyword lists as production routing authority. It now combines language-neutral technical entities, a compact learned multilingual family router, runtime/platform capability masks, a bounded semantic action set, one Cactus/Needle function call, explicit `nexus_no_match`, semantic/argument grounding and risk-aware application confidence before deterministic command rendering.

Local dependency-free validation includes `scripts/validate-iteration-75.py` and `tools/intent-training/evaluate_router.py`. The shipped family-router corpus/eval assets are reproducible with stdlib-only Python developer tooling and are not runtime dependencies.

This packaging environment does not contain the pinned Rust toolchain or zsh, and it is not macOS. Therefore the mandatory `cargo fmt/check/clippy/test/build`, `zsh -n`, target-Mac Cactus inference quality and GPUI runtime checks remain target-environment gates. The initial confidence artifact must be recalibrated from real held-out Needle results before it is described as statistically calibrated, and a positive DevOps Needle fine-tune remains gated on reviewed exact action/argument labels rather than fabricated family labels.

## Iteration 76 target-Mac compile/clippy repair and semantic-v2 audit

Iteration 76 consumes `it75run.md` as the authoritative target-Mac failure inventory. It repairs the Rust 1.97.1 family-router const-evaluation blocker and every Clippy diagnostic visible in that log, then re-audits `nexus-local-intent` against the semantic-v2 design. The audit hardens the worker to one in-flight + one latest pending request, removes the remaining family-probability dependency from strong typed-entity rescue, keeps open-ended `other` abstention, removes language keyword metadata from the runtime recipe type, validates ontology/renderer ambiguity, and retrains the compact family router as multinomial logistic regression with template-level holdout.

Dependency-free gates pass through iteration 76, including 45/45 reviewed family regressions and generated top-3 holdout recall above 0.97. The packaging host still has no Rust toolchain, `just`, Zsh or macOS runtime, so native cargo/clippy/test/run remain target-Mac gates rather than claimed passes.

Target-Mac commands:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' just run
```

## Iteration 77 Cactus semantic-v2 native repair, editor selection and DevOps action routing

Iteration 77 starts from the iteration-76 candidate and the user's post-clean target-Mac log. The log proves `cargo check --workspace --all-targets --all-features` passed after the targeted clean and then exposes the remaining Clippy warnings plus one local-intent semantic test failure. Those source findings are repaired. The stale `IntentTipConfig.tool_rag_top_k` UI/config transport is absent; production Cactus still fixes `tool_rag_top_k=0` internally.

`Justfile` now provides two explicit cleanup levels. `just clean`/`clean-recent` call `cargo clean --workspace` for workspace-member artifacts. `just clean-full` calls bare `cargo clean`, which Cargo documents as deleting the complete target directory including dependency artifacts. Neither recipe deletes repository source, assets, config or Cactus caches outside Cargo target.

Cactus semantic routing now has two compact learned layers: a high-recall multilingual family router and a new exact action router. Both are offline hashed-Unicode char/token multinomial logistic classifiers. The action router handles close DevOps intents and learned `other` abstention; strong compatible decisions narrow the candidate set, while incomplete SSH/traceroute-style intents fail closed. `net.trace_route` is a dedicated HostLike-grounded action with late `traceroute`/`tracert` rendering.

A previously hidden capability race is fixed: an empty dependency cache while PATH completion data is still loading is no longer treated as authoritative binary absence. The known-command boundary also now consults static CLI specs so `docker ps` remains shell input while `docker процессы` may reach semantic routing. No RU/EN runtime keyword table was added.

Composer mouse selection is normalized through public Input APIs: double-click selects a complete Unicode word, triple-click selects the whole draft.

Dependency-free validation includes both learned-router evaluators and iteration validators through 77. The packaging host still lacks Rust/cargo/rustfmt/clippy/just/zsh and macOS/AppKit, so a fresh target-Mac `fmt/check/clippy/test/build/just run` remains mandatory before promotion.

## Iteration 78 — selective Cactus command-tip QA and target repair

Iteration 78 consumes the target-Mac `it77compile.md` inventory. The unresolved gpui-component `SelectRight` import is replaced with the public `SelectToNextWordEnd` action used by the composer double-click normalization. Every Clippy item shown in the supplied log across `nexus-session`, `nexus-testkit` and `nexus-local-intent` is repaired in source rather than hidden behind workspace-wide lint suppression.

The Cactus path is now intentionally asymmetric. Normal typing is a high-precision selective prediction surface: the exact action router must be confident and separated from alternatives before Needle is invoked. Explicit `Cmd+Enter` on macOS (`Ctrl+Enter` elsewhere) asks Cactus to inspect the current draft deliberately and allows a broader bounded semantic neighborhood while preserving missing-argument, entity-grounding, risk and renderer gates. Plain Enter, Tab, Right Arrow and Escape keep their existing ownership.

Enhanced SSH tips use the trusted remote shell-integration marker (`platform` + `shell`) when it is NexusVerified and session-matched. A Nexus process running on macOS may therefore render Linux/Debian commands for an enhanced Debian SSH pane. The local PATH cache is not reused as remote dependency authority; remote command availability remains unknown until Nexus has a bounded remote executable catalog.

The catalog includes bounded cross-platform recipes for ffmpeg/ffprobe, ImageMagick and pandoc. Conversion output defaults are derived by Nexus as safe sibling filenames so the model never needs to fabricate an output path. Platform-specific syntax remains a late deterministic renderer concern.

Cactus upstream describes Needle as a small single-shot function caller and explicitly frames tool calling as retrieval-and-assembly rather than general reasoning. The implementation therefore keeps one bounded Needle call, mandatory no-match, zero-temperature/tool-RAG-disabled local inference and application-owned semantic validation. Upstream references reviewed for this iteration:

- https://cactuscompute.com/blog/needle
- https://docs.cactuscompute.com/latest/docs/cactus_engine/
- https://huggingface.co/Cactus-Compute/needle
- https://doc.rust-lang.org/cargo/commands/cargo-clean.html

The packaging host still lacks Cargo/rustc/rustfmt/Clippy/just/zsh and is Linux, so authoritative target gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' just run
```

## Iteration 79 — pre-Cactus ML product gate and training pipeline

Iteration 79 adds a dedicated three-way learned TipGate before Family/Action routing. It is deliberately precision-first: normal typing may stop before semantic routing/Cactus, while explicit Cmd+Enter/Ctrl+Enter can request broader bounded interpretation. The gate is a ~49 KiB classical linear model; all three pre-Cactus release model binaries total about 1.10 MiB and are committed/embedded for deterministic offline builds.

Developer/release training is under `tools/intent-training/`. `just intent-ml-train` rebuilds from tracked curated corpora; `just intent-ml-train-external` optionally fetches tldr/Fig/NL2Bash into ignored `.intent-data/`, conservatively maps only existing actions, trains/evaluates, and records provenance; `just intent-ml-train-locked` reproduces recorded external commits. Raw third-party data and `.venv-intent/` are not runtime or source-archive dependencies.

On this packaging host the complete stdlib training/evaluation pipeline and dependency-free validators can run, but Cargo/rustfmt/Clippy/just/zsh and macOS GPUI/Cactus execution remain unavailable. Target-Mac release validation must still run `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --all-features`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`, release build and `just run` manual Cactus checks before promotion.

## Iteration 80 — target-Mac it79 validation repair and safe intent-ML promotion

Iteration 80 использует `it79check.md` и `it79train.md` как authoritative target evidence. В native log iteration 79 `cargo check --workspace --all-targets --all-features` завершился успешно; оставшиеся `clippy -D warnings` относятся к unused/dead observability field, nested or-pattern и workspace-search ownership/reader/extension checks. Эти места исправлены source-level без broad lint suppression.

Training log отдельно показал, что curated модели проходят свои gates, а прямое добавление 3059 external weak rows ухудшает Family/Action Router и TipGate. Более серьёзная проблема iteration 79 — model files записывались до evaluation failure, поэтому после rejected external experiment Rust tests могли видеть degraded weights. Новый `train_pipeline.py` обучает во временном staging tree и atomically promotes candidate только после всех evaluators и `validate_model_bundle.py`. External weak data ограничено и down-weighted; TipGate его не получает.

Ручной command-tip gesture теперь `Ctrl+Y` в active Nexus prompt/input. `Cmd+Enter` и `Ctrl+Enter` не связаны с `RequestIntentTip` и остаются modified Enter gestures input widget.

Target-Mac повторная проверка iteration 80:

```bash
just intent-ml-setup
just intent-ml-train
just intent-ml-eval
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG='nexus=info,nexus::intent_tip=debug,nexus::cactus=debug' just run
```

Optional external experiment:

```bash
just intent-ml-train-external
cat .intent-data/last-training-report.json
just intent-ml-eval
```

Если external candidate не проходит quality gates, это штатный rejected experiment: release `.bin` должны остаться прежними. Для CI используется `just intent-ml-train-external-strict`.

## Iteration 81 — Cactus online fallback and input/tab/settings polish

Iteration 81 is based on `archive_v80.zip`. It adds an explicit-only, local-first online Cactus fallback, named AI provider profiles, independent main-chat/Cactus selectors, settings separation, composer placeholder/wheel/alignment fixes and tab-vs-window drag ownership. The wheel repair follows an audit of pinned `gpui-component 0.5.1`: CodeEditor includes a bottom scroll margin, so Nexus uses a bounds-scoped GPUI capture listener to stop fitted-editor wheel events before Input can change its internal offset. The terminal-side complex-emoji width implementation is intentionally unchanged because iteration 70 already measures composed graphemes in terminal cells and carries exact multi-emoji regressions.

Dependency-free gates for this iteration:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-81.py
python3 -m compileall -q scripts tools/intent-training
bash -n scripts/setup-cactus-needle.sh
bash -n scripts/prepare-cactus-needle.sh
bash -n scripts/run-dev.sh
bash -n scripts/dev-macos.sh
bash -n scripts/package-macos.sh
```

Mandatory native target gates:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
just run
```

Manual macOS acceptance must include: wheel over an empty/one-line composer; simultaneous empty-buffer Next Command vs placeholder; visual prompt/text centering; dragging a tab across siblings vs dragging blank titlebar space; explicit local Cactus success; explicit local abstention with online fallback success/failure/timeout; `Tab` insertion without execution; provider add/remove/select; search preview off/on; and the existing composed-emoji fixtures in a real PTY application.
## Iteration 82 target-log repair and diagnosable Cactus fallback

Iteration 82 uses the exact iteration-81 result package plus the user's `it81run.md` as target-Mac evidence. It repairs the test-scope compile failures and Clippy warnings shown there, makes local-Cactus rejection and the complete optional provider transport observable, replaces AI Keychain storage with a deliberately weaker but prompt-free encrypted local store, and repairs the tab selection/reorder gesture ownership introduced by the transparent macOS titlebar. Architectural details are in `docs/ITERATION_82_CACTUS_TRACE_PROVIDER_ROUTING_TABS_CREDENTIALS_2026-08-10.md` and ADR 0025.

The diagnostic launch command for the next target-Mac Cactus test is:

```bash
just run-ai-trace
```

Normal INFO logs show safe routing/transport metadata. The trace mode additionally logs the exact Cactus online system instruction, structured request and returned structured text under `nexus::ai_payload=debug`; credentials are never logged.

The packaging environment still has no Rust toolchain/`just`/`zsh` or macOS GPUI runtime, so native fmt/check/Clippy/test and live AppKit interaction remain release gates rather than inferred successes.

## Iteration 83 target-Mac compile preflight

The iteration-82 target log stops in `nexus-ai` because its new `tracing::` diagnostics were shipped without a direct `tracing` manifest dependency. Iteration 83 repairs the crate manifest and local lock entry and adds dependency-free guards for this class of archive defect. Re-run all native gates on macOS; the packaging environment cannot execute Cargo. The same target log also records transitive future-incompatibility warnings for `block 0.1.6` and `proc-macro-error2 2.0.1`; these require deliberate dependency-stack maintenance rather than an unverified source patch.

## Iteration 84 — Cactus/OpenRouter target trace gate

Target `it83run.md` reaches OpenRouter and receives 200 responses, but the previous normalizer produces no `TextDelta` and the tip parser sees `response_bytes=0`. The old 128-token cap is fully consumed in repeated requests and one request also misses the old 5 s response-header deadline. Iteration 84 disables reasoning for the OpenRouter one-command fallback, raises the bounded command-output allowance to 512–1024 tokens, requires supported structured-output parameters and logs response shape/token accounting/finish reasons before parsing.

After native gates pass, reproduce with:

```bash
just run-ai-trace
```

For a single explicit `Ctrl+Y` request, preserve the correlated lines for local routing, online preparation, provider payload, HTTP headers/body, `AI provider non-stream response shape decoded`, assistant-content extraction, parser outcome and final Cactus state. API credentials must never appear in the log.

## Iteration 85 validation note

The iteration-84 target log shows the app and structured OpenRouter fallback working. Iteration 85 is a source candidate that optimizes the proven path and replaces tab drag with GPUI 0.2.2 native DnD. The packaging host still has no Rust toolchain or macOS runtime, so the authoritative target sequence remains:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run-ai-trace
```

Dependency-free validators and archive integrity are run on the packaging host. `/workspace/projects/nexus-terminal/current` must not be replaced until the native sequence succeeds.

## Iteration 86 validation note

The iteration-85 target Mac reaches a concrete GPUI compile error before startup and reports a broad Clippy inventory. Iteration 86 repairs the supplied `E0282` and every Clippy diagnostic present in `it85compile.md` while keeping the workspace pedantic lint policy enabled. The packaging host still has no Rust toolchain or macOS runtime, so the authoritative target sequence is:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run-ai-trace
```

The supplied Clippy run aborted while dependency crates still had errors, so a fresh full run is required to expose any later crate that was not reached previously. `/workspace/projects/nexus-terminal/current` must not be replaced until the native sequence succeeds.

## Iteration 87 — 2026-08-10

Target-Mac `it86compile.md` exposed one compile blocker in `nexus-context` and a second small Clippy layer in `nexus-ergonomics`/`nexus-ssh`. Iteration 87 fixes the supplied inventory and adds a repository-wide same-class static audit. Native Rust/macOS gates remain unavailable on the packaging host; rerun the full target matrix before promotion.

## Iteration 88 validation note

The iteration-87 target log reports a single GPUI `on_drop` type-inference compile blocker and four `nexus-context` Clippy findings. Iteration 88 repairs that complete supplied inventory without weakening the lint policy. The packaging host has no Rust toolchain or macOS runtime, so the authoritative target sequence remains `fmt -> check(all targets/features) -> clippy -D warnings -> test(all features) -> just run-ai-trace`. `/workspace/projects/nexus-terminal/current` must not be replaced until that sequence succeeds.

## Iteration 89 — target-Mac tab DnD / MCP / intent validation note

`it88test.md` establishes that iteration 88 passes full workspace `cargo check`, while Clippy reaches `nexus-mcp` and reports seven first-party diagnostics, and the test matrix reaches runtime tests with two `nexus-local-intent` failures for incomplete SSH/traceroute intents. Iteration 89 repairs exactly that supplied native inventory.

The live tab issue is treated as a GPUI presentation/ownership problem rather than a reason to abandon native typed DnD. The fixed `188×34` drag card is replaced by a preview matching the dynamic source width and 42 px height. A GPUI-event-driven presentation state hides the source as an in-flow placeholder and moves that placeholder through the strip, so neighboring tabs reflow around the intended insertion point. Raw `pressed_button` polling remains forbidden. Blank `WindowControlArea::Drag` zones are disabled only while the tab drag is active.

Packaging-host validation remains dependency-free because this environment has no Rust toolchain or macOS runtime. Promotion requires a fresh target-Mac `fmt -> check -> clippy -D warnings -> test -> live DnD` pass.

## Iteration 93 validation note — semantic highlighter renderer lifecycle

Iteration 93 does not claim a runtime semantic-color fix. It proves that pinned `gpui-component 0.5.1` is being used as an unsupported dynamic styling transport: Nexus calls `set_highlighter` after the text-change highlighter update, and that method clears the live highlighter without scheduling the full render rebuild. The only accepted runtime continuation is a compile-verified exact-version byte-range decoration seam; mutating text to force `_pending_update`, reconstructing the editor, or adding another overlay/query hack is not an acceptable release path.

Before promotion, run the dependency audit against the local crate source, then the full workspace fmt/check/clippy/test gates and the target-macOS semantic acceptance matrix documented in the iteration-93 architecture note.

## Iteration 94 validation note — live semantic highlighter rebuild

Iteration 94 ships a Rust runtime compatibility repair for the exact `gpui-component 0.5.1` lifecycle diagnosed in iteration 93. When semantic captures change, Nexus now keeps desired/applied token state separate and only applies the query while the composer is focused, selection is collapsed and IME is inactive. `set_highlighter` is followed by an identical-value `set_value`/cursor restore so the framework's code-editor pending rebuild is armed before paint; the resulting same-text `InputEvent::Change` is explicitly consumed before the normal input/intelligence pipeline.

Enable the dedicated trace during target-Mac testing:

```bash
RUST_LOG='nexus::composer_semantics=debug,nexus_ui=info' cargo run -p nexus-app
```

A healthy `github-backup` trace should show an input snapshot, `KnownAlias`, `CommandExact`, `variable.special`, semantic query registration and `semantic highlighter applied and synchronously armed for rebuild`. For a definitive local miss the semantic kind/capture should become `CommandMissing` / `constant.special`; known subcommands use `function`; positive existing paths use `string.special`. Password/token-like drafts are redacted.

Mandatory native release gates remain:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

The packaging host still has no Cargo/rustfmt/Clippy/zsh/macOS GPUI runtime, so source contracts are not a substitute for those gates or the live color matrix.


## Iteration 95 direct semantic-range renderer

Iteration 95 replaces semantic foreground query injection with presentation-only UTF-8 byte ranges in the existing native Input renderer. All Rust build/check/test/run commands that resolve dependencies must use the repository wrapper so exact `gpui-component 0.5.1` is copied to `target/`, narrowly patched and supplied through a local-only Cargo config. `cargo fmt` remains raw because it does not resolve dependencies.

Target-Mac semantic debug run:

```bash
just run-semantic-trace
# equivalent:
NEXUS_SEMANTIC_TRACE=1 ./scripts/run-dev.sh
```

The trace target `nexus::composer_semantics` must show, in order, input snapshot/classification, published semantic ranges, `gpui input accepted custom semantic highlight ranges`, `gpui input semantic paint pass`, and per-range paint logs. A paint pass with `custom_range_count=0` is intentionally observable so setter/layout failures can be separated from classifier failures.

Mandatory native gates:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
just run-semantic-trace
```

The project pins Rust/Cargo 1.97.1. The wrapper uses Cargo 1.97+ `resolver.lockfile-path` so the local path override can resolve without modifying the repository `Cargo.lock`. Native compilation and GPUI visual/IME/selection acceptance cannot be inferred from dependency-free source validation.

## Iteration 96 — target-Mac semantic stability and latency verification (2026-08-11)

Iteration 96 changes the semantic hot path based on iteration-95 runtime traces. The packaging host cannot run native GPUI, so repeat all native gates on the target Mac:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
python3 scripts/validate-iteration-96.py
just run-semantic-trace
```

Use DEBUG semantic tracing for normal verification. Iteration 96 intentionally moves `gpui input semantic paint pass` / `paint range` to TRACE so high-frequency renderer logging does not contaminate typing-latency observations.

Required live cases:

- `freeb` (with `freebuff` in catalog) → stable green live prefix;
- `freeb ` → red committed missing command;
- `freebuff` and `freebuff ` → stable green exact command;
- impossible first-token prefix → red, without path-validation events for the plain token;
- `uv run summaries /REAL/EXISTING/PATH/ --modes ...` → green / turquoise / neutral / pale green / neutral;
- missing path argument → neutral;
- rapid type/backspace/paste + Unicode/IME/selection/undo → no semantic flicker and no added sticky input.

If low-level renderer evidence is required, temporarily set `nexus::composer_semantics=trace`; do not use that mode for responsiveness measurements.

## Iteration 97 candidate — 2026-08-11

Packaging-host source/contracts pass, but promotion remains blocked by the missing Rust/macOS toolchain. `cargo`, `zsh`, and `just` return exit 127 here.

Target Mac must run:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
just run
```

Iteration-97 live acceptance must cover: native AutoGrow for soft wraps + Shift+Enter lines, full-composer 50% window cap, internal wheel scrolling past the cap, cursor auto-reveal/navigation, resize and font-size reflow, no history interception while visually multiline, semantic `path-cache` reuse without colour regression, and exact Cyrillic/emoji preservation in the executed shell command, Nexus SQLite history and zsh history. Measure typing responsiveness without per-frame paint TRACE; `just run-semantic-paint-trace` is renderer diagnostics only.

Detailed rationale: `docs/ITERATION_97_COMPOSER_AUTOGROW_UTF8_LATENCY_2026-08-11.md`.

## Iteration 98 candidate — 2026-08-11

The supplied `it97compile.md` is the target-Mac repair input. It showed both real Rust/Clippy source failures and a dependency-graph mismatch: `just run-semantic-paint-trace` used the prepared Nexus copy of `gpui-component 0.5.1`, while raw `cargo clippy` read the registry copy and therefore could not see `set_custom_highlights` / `nexus_*` methods. Iteration 98 fixes the source findings and unifies post-bootstrap Cargo resolution.

Run on the target Mac after extracting the iteration-98 archive:

```bash
./scripts/bootstrap-macos.sh
just native-rust
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
just run-semantic-paint-trace
```

The exact expanded Rust gates are:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

After bootstrap, these ordinary Cargo commands and the wrapper use the same `.cargo/config.toml` path patch plus `target/nexus-third-party/Cargo.lock`. `scripts/cargo-nexus.sh` is still preferred for normal development because it verifies/materializes the generated source before executing Cargo.

Target acceptance should also repeat iteration-97 live checks (semantic colors, multiline AutoGrow/scroll, UTF-8 command/history) to prove the compile/Clippy cleanup did not change behavior.

Detailed repair note: `docs/ITERATION_98_NATIVE_COMPILE_CLIPPY_CARGO_GRAPH_2026-08-11.md`.

## Iteration 99 candidate — 2026-08-11

Authoritative source: `archive_v98.zip` (SHA-256 `4199c698660018b5f70cefe0f648761338f8b7b46818ce84dbaf3a0a9613c2d6`). Target compile evidence: `it98compile(1).md` (SHA-256 `b9e2501c034226fc0d32e795b1182b31e1599315cab9e3828306bc44a96e3c89`).

The supplied compile log shows that patch materialization succeeded but Cargo did not resolve the prepared crate: all nine failures are missing methods that the Nexus patcher adds to exact `gpui-component 0.5.1`. Iteration 99 repairs resolution rather than changing the semantic/AutoGrow callers.

On the target Mac run:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
just native-rust
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
just run-semantic-paint-trace
```

`just verify-gpui-patch` uses Cargo metadata twice: once through ordinary Cargo (checked-in `.cargo/config.toml`) and once through `scripts/cargo-nexus.sh` (generated absolute-path `--config`). Both must resolve exactly one `gpui-component 0.5.1` at `target/nexus-third-party/gpui-component-0.5.1` with a path source. The wrapper remains self-contained even if a future merge drops the checked-in patch section; native/release gates still treat loss of raw-Cargo parity as a failure.

The canonical compile/run path is still `scripts/cargo-nexus.sh`; no compatibility shim was added to `nexus-ui`.

Detailed repair note: `docs/ITERATION_99_GPUI_COMPONENT_RESOLUTION_REPAIR_2026-08-11.md`.

## Iteration 101 candidate — 2026-08-11

Authoritative source is `archive_v99.zip` (SHA-256 `131b9a85503b24c439ac650ed509d27fedb7de8f76a77c0e39620970b5d55af1`). Runtime evidence is `it100run.md` (SHA-256 `13e9269eb31dd1991e886b818980ac23531bbaab651ef73cb0c8c8833437b981`) plus `curresnt-100-1.png` (SHA-256 `dc47394819014185c4bf6c9530e8805bb9e6da0f563ae49d5ab3c624d92d7c70`).

Run the target-Mac gates after extraction:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
just run-semantic-trace
```

Live acceptance matrix:

1. One-line baseline: type `uv`. Typed text, caret, left `❯` prompt and gray inline history suffix must share one visually level baseline. Clear and refill repeatedly.
2. AutoGrow: type/paste a long command until it soft-wraps through several rows, then delete back through 4 → 3 → 2 → 1 rows. The composer must shrink symmetrically. Continue beyond 50% of the window and verify native wheel/cursor scrolling remains internal.
3. History state machine: `uv` → Up → Up → Down → Right. Repeat with multiline history candidates. Left or mouse placement must leave browsing and expose normal caret navigation; Escape must restore the frozen draft/cursor; Up/Down should enter history only at the relevant top/bottom visual boundary while editing.
4. zsh history UTF-8: place/locate commands containing `Документы`, `Р`, `ь`, other Cyrillic and emoji in `.zsh_history`, including zsh-metafied bytes. Nexus history restore must contain no `�`, `Ѓ�` or `у�`, and the restored path must classify against the real filesystem spelling.
5. Bash history UTF-8: valid UTF-8 Cyrillic/emoji commands must round-trip exactly. A synthetic invalid legacy byte record should be omitted rather than shown with replacement characters.
6. Semantic coloring in both one-row and soft-wrapped commands: definitely missing first token such as `ds` red; live known prefix such as `u` green; exact `uv` green; known second `run` turquoise; ordinary `summaries`/flags/value neutral; exact existing filesystem path pale green; missing path neutral.
7. Performance: use `just run-semantic-trace` for typing observations. One text mutation should produce one semantic snapshot publication on history preview/clear/Shift+Enter paths. `just run-semantic-paint-trace` is deep renderer diagnostics only and must not be used as a latency benchmark.

Detailed rationale: `docs/ITERATION_101_COMPOSER_ALIGNMENT_HISTORY_ENCODING_AUTOGROW_SEMANTICS_2026-08-11.md`.

## Iteration 103 target-Mac acceptance — aliases and hot-path audit

Run after a clean extraction:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
NEXUS_SEMANTIC_TRACE=1 ./scripts/run-dev.sh
```

Alias acceptance after the first prompt/catalog refresh:

- `github-backup` exact alias -> `KnownAlias` / green `CommandExact`;
- a live prefix of that alias may be green while uncommitted;
- a definitive non-command/non-prefix remains red;
- log `composer shell catalog refreshed` should report a non-zero `alias_count` without dumping user alias contents.

For renderer evidence only, use `just run-semantic-paint-trace`. It intentionally logs every paint pass/caret blink and must not be used as a latency benchmark. For responsiveness measurements use normal or `run-semantic-trace` mode.


## Iteration 104 target-Mac acceptance — zsh catalog lifecycle

`it103run.md` proves the previous build had 10 semantic input snapshots, 30 deep paint-pass trace lines, two `github-backup -> Missing` classifications, but **zero** shell-catalog refresh/final-frame events. This is not a resolver failure.

Run after clean extraction:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
NEXUS_SEMANTIC_TRACE=1 ./scripts/run-dev.sh
```

Expected startup evidence after the first prompt:

1. `shell catalog final frame committed` appears for `aliases` with a non-zero `committed_count`;
2. `composer shell catalog refreshed` appears with non-zero `alias_count`;
3. typing `github-backup` produces `KnownAlias` then green `CommandExact`;
4. there must be no catalog enumeration tied to individual keypresses.

If step 1 is missing, investigate shell integration/hook execution. If step 1 exists but step 2 is missing, investigate snapshot generation propagation. If steps 1–2 exist but `github-backup` is still `Missing`, the next diagnostic target is catalog contents/alias-name transport rather than renderer paint.

## Iteration 105 target-Mac acceptance — startup/catalog batching

`it104run.md` confirms alias recognition is now correct and hot-path render/model telemetry is already sub-millisecond. The observed bootstrap reaches Ready at about 2.403 s, while PTY/backend startup and first snapshot remain fast. The supplied trace does not identify when the first zsh `precmd` starts, so iteration 105 adds one startup-only timing marker and removes proven catalog-refresh duplication rather than guessing at the remaining startup interval.

Run after clean extraction:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
NEXUS_SEMANTIC_TRACE=1 ./scripts/run-dev.sh
```

Expected startup evidence:

1. one `bootstrap-precmd-ready` marker on the first prompt;
2. one `shell catalog generation committed ... batched=true` containing final alias/function/builtin/environment counts;
3. one `composer shell catalog refreshed` for that generation, not four sequential refreshes;
4. no catalog-driven empty semantic-range publication while the composer is empty;
5. `github-backup` remains `KnownAlias -> CommandExact` and a live prefix remains green.

For actual latency measurements, do not set `NEXUS_SEMANTIC_PAINT_TRACE`; that deep mode intentionally logs every paint pass/caret redraw.

## Iteration 106 target-Mac acceptance — editable startup draft

The supplied `it105run.md` shows that backend/PTY attachment is not the ~2 s bottleneck: the remaining interval is user-shell startup before first `precmd`, while shell-catalog commit follows that marker in under 1 ms. Iteration 106 therefore does not bypass zsh startup semantics. It keeps the native local draft editor editable while startup continues and delays path/history/semantic/Cactus adornments until verified `Ready`; Enter must remain non-executing before that point.

Run the canonical native gates and then `NEXUS_SEMANTIC_TRACE=1 ./scripts/run-dev.sh` (without `NEXUS_SEMANTIC_PAINT_TRACE` for latency judgment). Verify immediate draft editing, preserved pre-Ready Enter, post-Ready semantic reprocessing, and `github-backup -> KnownAlias -> CommandExact`.


## Iteration 108 target-Mac acceptance — alternate-screen PTY geometry

Iteration 108 fixes the ownership handoff between measured native/block PTY geometry and `gpui-terminal` capture geometry. The hidden terminal mirror now tracks block-mode rows/columns, and both PTY resize owners share the last issued winsize so entering and leaving Vim/tmux cannot inherit a stale grid merely because one owner missed the other's update.

Run:

```bash
python3 scripts/validate-iteration-108.py
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
just run
```

Manual runtime proof must cover native/block → alternate screen → native/block, live resize while the TUI is active, macOS fullscreen enter/exit, and the supplied current-vs-Ghostty case. `stty size`/Vim rows+columns should follow the visible capture while the TUI is active and return to the measured block viewport after exit. Ordinary non-fullscreen block wrapping must remain unchanged.

## Iteration 109 target acceptance — SSH history, welcome and desktop completion notifications

Iteration 109 changes three lifecycle boundaries without altering PTY rendering: fresh SSH pane identity before history prefetch, pre-terminal OpenSSH greeting preservation, and focus-aware desktop completion dispatch.

Run the mandatory gates:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-109.py
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
just run
```

Manual proof must use at least two SSH tabs for host A, one tab for host B and one local tab. Same-host A history must propagate across open tabs and survive reopen/restart while B/local entries never appear in A Up/Down. Connect to a server with SSH Banner and/or Ubuntu MOTD and verify one separate `Remote server welcome` card before command blocks. Finally, complete successful and failing structured commands with the owning GPUI window unfocused and focused; only the unfocused case should emit a system toast, and the notification must not expose raw command/output text. macOS sound/Notification Center behavior, Linux notification-daemon behavior and Windows toast behavior are platform runtime gates.

## Iteration 111 target-macOS acceptance

Iteration 111 repairs the two `render_overlay_match_text` call sites reported by `it110comp.md` (`Rgba` passed to an `Hsla` parameter) with local `.into()` conversions. The supplied diagnostic contains no Clippy warning text, so Clippy must be rerun on the target Mac rather than inferred from the compile failure.

Run the normal native gates, then verify Workspace Search interactively:

1. `Cmd+Shift+F` with 8+ hits: rank 1 is the bottom row directly above the composer; Up moves visually upward to rank 2 and Down returns toward rank 1. Wheel direction follows the same visual order.
2. Enter Search Review: the result sidebar is hidden initially and the narrow left arrow reveals it without resizing/corrupting the preview.
3. Content result: matched-context rows remain highlighted. `Full file` shows the entire readable text file, highlights every literal query occurrence, initially seeks near the first match, and remains responsive on a file near the configured preview-size limit.
4. `Matches` returns to bounded context. Changing selected files must not show stale preview/highlights from an earlier generation.
5. Verify compact row spacing and the bottom status strip (`lines · characters · extension`) on files with/without extension and trailing newline.
6. Path-only result: Full file may be displayed, but query text occurring coincidentally in the file body must not be highlighted as a content-search hit.
7. Profile scroll/selection in Full file mode: only visible `uniform_list` rows should materialize; there must be no per-frame filesystem read/query rescan and no continuous idle repaint caused by Search Review.


# Iteration 112 target-macOS acceptance

Iteration 111 is user-confirmed to compile. Iteration 112 changes Workspace Search grouping/key routing and Search Review chrome, so the exact candidate must still pass native formatting/type/Clippy/tests and live GPUI interaction before `current` is advanced.

Run from a clean extraction:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
python3 scripts/static-validate.py
python3 scripts/validate-iteration-111.py
python3 scripts/validate-iteration-112.py
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
bash -n assets/shell-integration/nexus-bash-integration.bash
cargo build -p nexus-app --release
just run
```

Focused acceptance:

1. Open `Cmd+Shift+F` and search `func` in a project where an ancestor directory contains fuzzy `f/u/n/c` characters but a leaf such as `service.py` does not. That leaf must not appear with a `path` badge solely because of its parents. A real leaf such as `function_helpers.rs` may appear.
2. For a path result, first line is only the leaf file/directory name with query highlighting; the muted second line is only its parent directory and has no query highlight.
3. For a file with four content matches, only one row is shown. The counter starts at `1/4` immediately before `rg`/`scan`; pressing plain Tab cycles `2/4`, `3/4`, `4/4`, `1/4` and changes the first-line excerpt/location while the selected file does not move.
4. While the Workspace Search overlay is active, Tab must never indent the composer, accept a ghost/Cactus suggestion, open completion, or submit the command. With zero/one variant it is still consumed by the search overlay.
5. With results bottom-anchored, rank `1/N` remains the initial/lowest visible choice. Up/Down/wheel behavior remains iteration-111 behavior after repeated Tab cycling.
6. Enter opens Search Review on the currently active variant. The top chrome is one compact row: left context `Search · query · path:line:column · N files`; right controls are `Open`, `Folder`, `Full`/`Matches`, `Esc`, with `Esc` rightmost. There is no second selected-file toolbar.
7. Search Review sidebar is hidden initially and remains user-toggleable from the narrow left rail.
8. In `Matches` and `Full`, verify all expected matched areas remain highlighted. Rapidly switch result files and toggle modes while tracing: stale preview generations must not replace the active file, filesystem reads/match discovery must remain in the preview worker, and idle/scroll paint must not become a continuous rerender loop.
9. Test repeated UTF-8/Cyrillic matches. Highlight byte ranges must not split code points or panic.
10. Test a high-result query and rapidly press Tab. Interaction should remain immediate; grouping is one-pass over the bounded result set and must not exhibit result-count-squared latency.

## Iteration 118 authoritative terminal surface and Rich coherence

Iteration 118 intentionally supersedes the live-output implementation mechanics from iterations 67–69 and 115–117. Running cells are sourced from one `TerminalSurfaceHandle` / `alacritty_terminal::Term`; semantic snapshots no longer carry ordinary running cells. Presentation uses a capacity-1 latest-wins wakeup and ~60 Hz gate. The 2 ms settle and pending live-row rewrite quarantine are removed.

Dependency-free gate: `python3 scripts/validate-iteration-118.py`.
Target native gates remain `cargo fmt --all -- --check`, workspace check, Clippy `-D warnings`, workspace tests and release build. Fallback TTF slots may be empty in source handoff; replace all six files under `assets/fonts/fallback/` with the real payloads before visual parity testing.
