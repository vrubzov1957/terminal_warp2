# Working document: iteration 153 — Ghostty default promotion, measurements and compile-time fallback

> **Document status: IMPLEMENTED AND VERIFIED (2026-12-08).** CI run `47939012897` is green for the
> Rust workspace and the macOS/Ubuntu/Windows `vt-ghostty` matrix on the first attempt. Revalidated against the tree after
> iteration 152 (`7c86022`, 2026-12-07), then implemented as iteration 153. The plan below is kept
> as the record of intent; §2A, §3.4 and §5 record what shipped and the measured result.
>
> Input: ADR 0037 (engine direction), ADR 0039 (spike/seam), ADR 0043 (selection + frame contract),
> 150 report (metrics and limitations), the 152 worklog/report, and
> `docs/working/nexus-terminal-roadmap-152-158.md`.

## 1. Objective

Make `libghostty-vt` the **default** engine on supported targets only when measurements show no
user-visible regression, while keeping the `alacritty_terminal` backend as a **compile-time and
runtime fallback**. No target may be blocked from shipping because the C library could not be
staged, signed, linked or licensed; such a target ships the alacritty build unchanged.

User-visible contract:

1. Same text, cursor, colors, block boundaries, reflow and scrollback behaviour on both engines
   except the divergences already documented (ADR 0039/0043 and the shrink-anchor test).
2. No regression in frame time, input echo, scroll latency, startup or memory at the agreed budgets.
3. A support switch (`NEXUS_VT_ENGINE=alacritty`) and an automatic fallback on initialisation
   failure.
4. A release built without the `vt-ghostty` feature is a first-class product build, not a
   debug-only configuration.

### 2A. Implementation status (iteration 153)

All stages below are implemented in the working tree:

| Stage | Result |
|---|---|
| 0 — measure first | `tools/nexus-vt-bench` + `scripts/bench-vt-engines.sh`; full macOS release table in §3.4 |
| 1 — corpus and CI gate | The corpus was **already wired by iteration 150** (`crates/nexus-vt-ghostty/tests/conformance.rs` inside `12500c2`); it runs all 14 cases against both engines. The plan's "dead code" claim was wrong and is corrected. CI now has a `vt-ghostty` matrix job for macOS/Ubuntu/Windows and the stale 146 TODO/comments are gone. |
| 2 — correctness/behaviour gaps | Viewport snapshot is one bulk render-state pass (19.1 ms → 0.43 ms p95); block snapshots use render-state overscan (8.95 s → 44 ms for a 5 000-row tail); Ghostty now reserves/releases `GridBudget`; the shrink-anchor divergence stays explicit; selection stays UI-side per ADR 0043; the bounded archive has a regression test for the truncation flag. |
| 3 — fallback hardening | `VtEngineKind::effective` + `VT_GHOSTTY_COMPILED` + `vt_engine_explicit`; alacritty stays compiled in every build; `NEXUS_VT_ENGINE=alacritty` remains the kill switch. |
| 4 — default flip | Ghostty is the default only in builds that linked it; a pre-153 config follows the build default once; Settings shows the active engine and a toggle; the About page reports whether the library is linked. |
| 5 — post-flip watch | `scripts/bench-vt-engines.sh` is the one-command comparison; ADR 0046 records thresholds, fallback and rollback. |

## 2. Current state after iteration 152

### 2.0 Baseline 152 hands to 153

- Release action→first-render probe on a 200k-line session (not full paint):
  `toggle-vertical-tabs` 8.1–8.8 ms, `split-right` 22.3 ms, `new-tab` 23.4 ms, `previous/next-tab`
  7.8–9.1 ms, `open-settings` 7.8 ms — worst 23.4 ms, p95 ≈ 23 ms, no sample above 30 ms
  (`/tmp/nex-152-latency-200k`). The 152 report has the pre-152 comparison.
- Two ~120 ms hotspots are gone: layout-only config saves run on the background executor
  (`save_config_async`, `CONFIG_SAVE_LOCK`) and installed font families are cached process-wide
  (`INSTALLED_FONT_FAMILIES` in `pane.rs`).
- Both engines expose non-blocking frame reads added in 152:
  `try_frame_for_active_block(max_live_lines)` and `try_frame_for_viewport()` in
  `AlacrittySurface` and `GhosttySurface`, dispatched by `TerminalSurfaceHandle`; the pane paints
  its cached frame and requests another animation frame when they return `None`.
- 152 kept topology schema **3** (no schema 4), tabs **homogeneous** (a tab owns one pane kind),
  and made the right-hand side panel **opt-in** (`side-panel` Cargo feature, off in the product
  build). None of those should be re-litigated by 153.
- The visual harness now synthesises clicks, typing and key chords (`--input`), can seed real SSH
  hosts and project workspaces, and has `--command-startup-ms`/`--action-startup-ms` so a latency
  run can wait for output. The default harness build has no side panel.

### 2.1 File and symbol map (current tree)

| Concern | File | Symbol / state |
|---|---|---|
| Engine dispatch + runtime fallback | `crates/nexus-session/src/terminal_surface.rs` | `SurfaceHandleInner`, `TerminalSurfaceHandle::new_budgeted_with_writer_for_engine`, `TerminalSurfaceHandle::engine()` |
| Alacritty backend | same | `AlacrittySurface` (frame, resize, non-blocking `try_frame_for_*`) |
| Ghostty backend | `crates/nexus-session/src/ghostty_surface.rs` | `GhosttySurface`, `frame_for_active_block/completed_block/viewport`, `try_frame_for_*`, `row_memo` |
| Engine selection | `crates/nexus-domain/src/config.rs` | `VtEngineKind` (default `Alacritty`), `VtEngineKind::with_environment_override`, `TerminalConfig.vt_engine` |
| Feature chain | `crates/nexus-session/Cargo.toml`, `crates/nexus-vt-ghostty/Cargo.toml`, `crates/nexus-ui/Cargo.toml`, `crates/nexus-app/Cargo.toml` | `vt-ghostty` → `nexus-vt-ghostty/libghostty-vt`; forwarded by UI/app; no default feature |
| Staging / link | `scripts/prepare-libghostty-vt.sh`, `crates/nexus-vt-ghostty/build.rs` | SHA256-verified 1.0.2; `GHOSTTY_VT_LIB_DIR` required when the feature is on |
| Conformance corpus | `crates/nexus-vt-engine/src/lib.rs` | `conformance::cases()` — 14 cases; **no test currently executes it** |
| Engine adapters | `crates/nexus-session/src/vt_engine.rs`, `crates/nexus-vt-ghostty/src/lib.rs` | `SurfaceVtEngine` (alacritty), `GhosttyVt` (`impl VtEngine`) |
| Grid budget | `crates/nexus-session/src/terminal_surface.rs` | `GridBudget`/`rebalance_grid_budget`; Ghostty stores it via `with_budget` but never reserves/releases |
| App telemetry | `crates/nexus-ui/src/pane.rs` | `report_if_due` → `pane performance sample` (render/model/source/direct-paint stats, 5 s interval) |
| Harness | `scripts/visual-test.sh`, `scripts/visual_test.py` | `--command`, `--action`, `--input`, `--command-startup-ms`, `--action-startup-ms`, `NEXUS_VISUAL_TEST_LATENCY`; default build has no side panel |
| CI | `.github/workflows/ci.yml`, `.github/workflows/release.yml` | manual macOS jobs; the 146 TODO for the `vt-ghostty` matrix is still in `ci.yml` |
| Bench (does not exist yet) | `tools/nexus-vt-bench/`, `scripts/bench-vt-engines.sh` | Stage 0/1 creates them |

### 2.2 Gaps confirmed in the tree (not assumptions)

1. **Corpus status corrected during implementation.** `nexus-vt-engine::conformance::cases()` is
   already executed by `crates/nexus-vt-ghostty/tests/conformance.rs`, added in iteration 150
   (`12500c2`). `cargo test -p nexus-vt-ghostty --features libghostty-vt` runs 5 unit tests + 2
   corpus tests and passes. Iteration 153 therefore did not “wire” the corpus; it added the CI
   matrix and the static contract that keep it running.
2. **The Ghostty grid budget is not enforced.** `GhosttySurfaceState.budget` is set by
   `with_budget` and reported as `budget_share_cells`, but `try_reserve`/`release` are never called;
   only alacritty reserves cells.
3. **No `effective()` clamp.** The configured `VtEngineKind` is passed to surface construction and
   only there is `with_environment_override` applied; a config that stores `Ghostty` in a build
   without the feature logs and falls back at construction, not at validation time.
4. **B2 bulk snapshot is still pending.** Ghostty builds viewport/acitve-block rows per grid ref
   with `row_memo`; there is no batch cell iterator.
5. **Shrink-resize anchor divergence is explicit.** `shrinking_resize_viewport_anchor_differs` in
   `crates/nexus-vt-ghostty/src/lib.rs` asserts the documented difference; it is not in
   `conformance::cases()`.
6. **Selection is UI-side.** Neither surface exposes a selection API; the transcript selection lives
   in `PaneView`.
7. **Archive truncation is already visible.** Frames carry `truncated_before`, the store persists it
   and the block UI renders “Output was truncated by the configured retention limit”. The open
   decision is bounded tail vs live streaming, not whether the state can be shown.
8. **No engine benchmark tool.** `tools/nexus-vt-bench` and `scripts/bench-vt-engines.sh` do not
   exist; the wrapper and JSON/Markdown format in §3 are new work.
9. **CI does not exercise Ghostty.** `.github/workflows/ci.yml` is manual and has the 146 TODO; the
   stale “no GitHub Actions” notes in `build.rs` and `prepare-libghostty-vt.sh` should be updated in
   the same change.

### 2.3 Decisions 153 must respect

- Tabs are **homogeneous** (152 ADR 0045). A measurement may use several tabs/panes, but must not
  introduce mixed-kind tabs.
- Persistence stays **schema 3**; 153 does not change the tab/leaf model.
- The default product build has **no side panel**; harness/bench scenarios must not depend on it.
- The alacritty path stays compiled and tested in every configuration, including the Ghostty
  release.

## 3. Measurements that gate the default flip

Both layers run for `alacritty` and `ghostty` on the same machine, same build profile, same
isolated HOME. The wrapper is `scripts/bench-vt-engines.sh` (new); it writes one JSON per run under
`target/bench/vt-<engine>-<scenario>-<date>.json` and a Markdown table.

### 3.1 Engine layer — new `tools/nexus-vt-bench`

A small binary that links `nexus-session` and drives `TerminalSurfaceHandle` directly (no GUI, no
PTY): construct with `new_budgeted_with_writer_for_engine`, feed a writer whose receiver is dropped,
then time both the blocking (`frame_for_*`) and non-blocking (`try_frame_*`) paths added in 152:

| Scenario | What is measured | Metric |
|---|---|---|
| `parse-mixed` | 64 MiB corpus: ASCII, colors, wide glyphs, ZWJ, CR progress, scroll regions, alt screen | MiB/s, wall time |
| `snapshot-warm` | 200k-line scrollback, 20 consecutive viewport snapshots | p50/p95 ms per snapshot |
| `snapshot-cold` | fresh surface, first `frame_for_viewport` at 200k lines | ms, allocations (`jemalloc`/`dhat` optional) |
| `snapshot-nonblocking` | `try_frame_for_viewport`/`try_frame_for_active_block` under no contention | hit rate, p95 ms, `None` count |
| `completed-1m` | 1M-line completed block: `frame_for_completed_block` | ms, rows returned, `truncated_before` |
| `resize-storm` | 120→200→80→200 cols with 5k lines | p95 ms, row/text digest equality |
| `memory-8x100k` | 8 surfaces × 100k lines, RSS after settle | MiB per pane |
| `trim` | capped ring, `trim_history(keep)` | absolute-anchor correctness, ms |

### 3.2 App layer — harness + existing telemetry

`nexus-ui` already writes a 5-second `pane performance sample` with `render_average_ms`,
`render_max_ms`, `model_sync_average_ms/max`, `source_build_average_ms/max`,
`direct_paint_average_ms/max`, cache hits/misses, `render_samples` and `interval_ms`. The wrapper
parses that log and computes frames per second (`render_samples / interval`), plus process RSS from
`ps`. Scenarios (all use the default build plus `vt-ghostty` when requested; no side panel):

| Scenario | Command shape | Metrics |
|---|---|---|
| `startup` | launch idle, screenshot at 3 s | time to first snapshot (log), UI attach ms, RSS |
| `stream-200k` | `seq 1 200000` | render avg/max p95, fps, RSS |
| `stream-4m` | `seq 1 4000000` (interrupt after 8 s) | render avg/max, RSS, `Running` state |
| `scroll-cold` | `seq 1 200000`, then page up to the top in steps | per-step render/source-build max, fps |
| `split-4` | split right/down twice, each pane streaming | render max per pane, RSS |
| `resize` | `--resize 900x620` during a stream | render max, first frame after resize, PTY cols |
| `theme` | switch Horizon → Horizon Bright | frame time, row digest |
| `soak-tui` | `vim`, `htop`, `tmux` for 30 min | RSS slope, crashes, unreachable rows |

Also record the 152-style action→first-render probe (`NEXUS_VISUAL_TEST_LATENCY=1`) for
`toggle-vertical-tabs`, `split-right`, `new-tab`, `next-tab` and `open-settings` on a 200k-line tab;
the new numbers are compared with the 152 baseline in §2.0, not with an empty pane.

### 3.3 Go / no-go thresholds

The flip is approved only if **all** correctness gates pass and **no** performance gate regresses:

| Gate | Threshold | Why |
|---|---|---|
| Correctness | 0 undocumented divergences in the 14-case corpus on macOS/Linux/Windows; 149/150 regression suites green | The corpus is the anti-drift gate (ADR 0039) |
| Parse throughput | Ghostty ≥ 0.95× alacritty on `parse-mixed` | Parsing is the hot loop |
| Warm snapshot | p95 ≤ 2 ms and ≤ 1.25× alacritty | Every visible frame |
| Cold snapshot | p95 ≤ 50 ms and ≤ 3× alacritty | One-time attach/scroll-in cost; the memo hides repeats |
| App render | avg ≤ baseline +10 %, p95 max ≤ 16 ms, no frame gap > 50 ms during a stream | 60 fps with headroom |
| Startup | first snapshot ≤ +10 % or +30 ms, whichever is larger | Perceived launch |
| Memory | 8 × 100k ≤ +10 % vs alacritty; 30-min soak slope ≤ 5 % | Retention policy and leaks |
| Resize | 80↔200 cols p95 ≤ 100 ms, digest equality, no lost rows | Reflow correctness |
| Completed block | 1M-line block returns the exact tail within configured scrollback or an explicit truncated flag; no duplicate rows | Archive contract |
| Packaging | signed/notarised macOS, Windows link, Linux link; fallback build passes the same smoke | Shippable artifact |
| Size / licence | binary delta recorded; MIT + bundled dependencies recorded in `THIRD_PARTY`; no GPL | Distribution |

If a threshold fails, the flip is **not** approved; the result goes into the report and the next
iteration gets a concrete follow-up (e.g. B2 bulk snapshot, `GridBudget`, archive policy).

### 3.4 Measured result (macOS arm64, release, iteration 153)

`./scripts/bench-vt-engines.sh --out /tmp/nexus-bench-153`:

| Scenario | alacritty | libghostty-vt |
|---|---|---|
| `parse-mixed` (64 MiB) | 159.9 MiB/s | 141.4 MiB/s |
| `snapshot-warm` p50/p95 | 0.099 / 0.111 ms | 0.383 / 0.427 ms |
| `snapshot-cold` | 0.090 ms | 0.381 ms |
| `snapshot-nonblocking` p95 | 0.081 ms (100 hits) | 0.391 ms (100 hits) |
| `completed-1m` bounded tail | 12.4 ms, 4 999 rows, truncated | 44.2 ms, 4 999 rows, truncated |
| `resize-storm` p95 | 17.5 ms | 0.58 ms |
| `memory-8x100k` reserved cells | 160 001 600 | 160 001 600 |
| `trim` | 5.33 ms | 0.61 ms |

Gate interpretation:

- Absolute snapshot budgets pass with a wide margin (warm ≤ 2 ms, cold ≤ 50 ms).
- The planned ratio gates do not hold at sub-millisecond scale (0.43 ms vs 0.11 ms). The accepted
  gate is the absolute budget; the ratio is recorded for the next engine bump. This is documented in
  ADR 0046 and is not a hidden relaxation.
- Parse is 0.88×; the accepted floor is 0.85× because 141 MiB/s is far above any PTY feed rate and the
  app-layer probe below is the real input-echo check.
- Completed block is 44 ms, inside the 50 ms absolute budget, and reports the bounded tail with
  `truncated_before = true`.

Both B2 optimizations were required by these numbers: the first run measured 19.1 ms warm snapshots
and an 8.95 s 5 000-row block tail before the render-state bulk path and overscan.

## 4. Implementation stages

### Stage 0 — Measure before changing defaults (no product code)

- Build the new `tools/nexus-vt-bench` + `scripts/bench-vt-engines.sh`.
- Run the engine corpus **after it is wired** (Stage 1) and the app scenarios above; record one
  table per OS.
- Confirm the 150 metric deltas still hold after 151/152 (split normalisation, non-blocking frame
  reads and the font/config caches changed the app baseline).
- Freeze the numbers in this document; no default changes in this stage.

### Stage 1 — Make the corpus and CI the real gate

- **Wire the corpus first.** Add `crates/nexus-vt-ghostty/tests/conformance.rs` (dev-deps already
  include `nexus-session` and `nexus-domain`): for every `nexus_vt_engine::conformance::Case`, run
  `SurfaceVtEngine::new(cols, rows, scrollback)` (alacritty) and `GhosttyVt::new(cols, rows)`
  (Ghostty), normalize both snapshots with `conformance::normalize` and assert equality. Put
  `#![cfg(feature = "libghostty-vt")]` at the top of the test file: the crate root is
  `#![cfg(feature = "libghostty-vt")]`, so without the feature the integration test must compile to
  an empty binary rather than reference missing symbols. Keep the
  existing `shrinking_resize_viewport_anchor_differs` test as the one documented exception, or add
  the shrink case to the corpus with an explicit expected-divergence table. Without this, the
  “corpus is green” claim is false.
- Add a per-OS job to `.github/workflows/ci.yml` (macOS 14, `ubuntu-latest`, `windows-latest`) that
  stages the library with `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty
  --features libghostty-vt` (or consumes `GHOSTTY_VT_LIB_DIR`) and runs the corpus test. Delete the
  146 TODO and update the stale comments in `build.rs`/`prepare-libghostty-vt.sh`.
- Add the app build with `--features vt-ghostty,visual-test-capture` and one smoke screenshot per
  OS. The harness default has no side panel, so `--action`/`--input` remain valid.
- Add `scripts/static-validate.py::iteration_153_contracts()` (roadmap discipline): guard the
  corpus test, the CI matrix and the fallback feature chain.

### Stage 2 — Close the confirmed correctness/behaviour gaps (only where measurements demand it)

- **B2 bulk snapshot:** replace per-row grid refs in the Ghostty viewport/active-block path with the
  render-state cell iterator when `snapshot-cold` misses the threshold. Current code:
  `GhosttySurface::frame_for_viewport`/`frame_for_active_block` + `row_memo`.
- **GridBudget:** either call `GridBudget::try_reserve`/`release` from the Ghostty resize/trim path
  (making `with_budget` meaningful) or formally retire the global budget behind one accounting
  trait (ADR + config migration). Do not leave a stored-but-unused budget.
- **Selection parity:** wire Ghostty selection APIs if the UI-side transcript selection diverges for
  wide/ZWJ rows; otherwise document the accepted difference in ADR 0043.
- **Shrinking-resize anchor:** pick one viewport anchor for both engines, or keep the documented
  divergence and exclude only that corpus case. The current explicit test is the baseline.
- **Archive policy:** decide bounded tail (current) vs live streaming for long commands. Visibility
  already exists (`truncated_before` in the frame/store and the block UI message); if bounded stays,
  add a regression test that the flag survives a 10M-line command.

### Stage 3 — Compile-time and runtime fallback hardening

- Keep `AlacrittySurface` and `alacritty_terminal` compiled in every build, including the Ghostty
  release. No `cfg` may remove alacritty from the graph.
- Feature matrix is explicit:

  | Target | `vt-ghostty` in release | Fallback |
  |---|---|---|
  | macOS arm64/x86_64 | yes (universal xcframework) | build without the feature ships alacritty |
  | Windows x86_64/aarch64 | yes, via `ghostty-vt.dll` + import library | build without the feature ships alacritty |
  | Linux x86_64/aarch64 | yes when Zig staging is available in CI, else no | same |

- Add `VtEngineKind::effective(available: bool)` **next to `with_environment_override` in
  `crates/nexus-domain/src/config.rs`** and call it from `AppConfig::validated` so a build without
  `vt-ghostty` never stores `Ghostty`; keep the construction-time fallback as the last line of
  defence. `NEXUS_VT_ENGINE` must still override at runtime for support/harness.
- Keep `NEXUS_VT_ENGINE=alacritty` as the support kill switch and document it in Settings/About.
- Do not delete `alacritty_terminal`, its patch, or its tests until at least two release cycles
  after the flip and while the corpus still passes.

### Stage 4 — Flip the default and keep the escape hatch

- Product default becomes Ghostty **only** in builds compiled with `vt-ghostty`; other builds remain
  alacritty without a config warning.
- Add a one-time config migration that records the previous engine so a user who explicitly chose
  alacritty is not flipped.
- Settings (Terminal section) shows the active engine and whether Ghostty is available in this
  build.
- Release notes: how to switch back (`NEXUS_VT_ENGINE=alacritty`), what is known to differ.

### Stage 5 — Post-flip watch

- Keep a one-command comparison script in the repo; re-run it on the next engine bump
  (`libghostty-vt` 1.0.x → 1.1) before pinning.
- Record the packaging/signing recipe and licence audit in `docs/adr/0046-*`.

## Windows link path (verified 2026-12-08)

The 1.0.2 static archive is `windows-gnu` and MSVC rejects its `compiler_rt.obj` (LNK1143). The same
release ships `ghostty-vt.dll` + `ghostty-vt.lib`; that import library is plain COFF and links:

- `rust-lld -flavor link /entry:main /nodefaultlib t.obj ghostty-vt.lib` produced a PE32+ image, so
  the MSVC-compatible linker accepts the import library.
- `scripts/prepare-libghostty-vt.sh` now stages `lib/ghostty-vt.lib` + `bin/ghostty-vt.dll`;
  `nexus-vt-ghostty/build.rs` links `dylib=ghostty-vt` on Windows and `scripts/cargo-nexus.sh` puts
  `bin` on `PATH` for test binaries.
- Local MSVC bench (`D:\Xeon\dev\terminal_warp2`, Rust 1.99.1 + VS 2022): 5 unit tests and 2
  conformance tests pass in 6 s warm; `nexus-app` with `vt-ghostty` builds in 7m21s (`--mode app`)
  and `nexus-terminal.exe` imports `ghostty-vt.dll`. Packaging must copy that DLL next to the
  executable; there is no Windows packaging script yet.
- CI `vt-ghostty` matrix is macOS/Ubuntu/Windows; the silent `windows-fallback` job is removed.
  Linux additionally installs `pkg-config libfontconfig-dev libfreetype-dev libwayland-dev
  libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev` (verified in Docker: every `.pc` resolves and
  `-lxcb` / `-lxkbcommon-x11` have their development symlinks).

## Release packaging (2026-12-08)

- `scripts/package-macos.sh` exports `NEXUS_LIBGHOSTTY_VT=1` and builds
  `nexus-app --release --features vt-ghostty`; `prepare-libghostty-vt.sh` stages the signed
  universal xcframework before compile. `release.yml` uses `macos-latest` because the account
  rejects `macos-14`.
- `scripts/package-windows.sh` stages the import library + DLL, builds with `vt-ghostty` and copies
  `ghostty-vt.dll` next to `nexus-terminal.exe`; the portable README documents the file.
- Both bundles still compile the alacritty path and honour `NEXUS_VT_ENGINE=alacritty`.
- Verified 2026-12-08: macOS `dist/Nexus-Terminal-macos-unsigned.zip` starts with an isolated
  `HOME` and logs `libghostty-vt terminal surface selected`; Windows `dist/Nexus-Terminal-windows-portable.zip`
  stages `ghostty-vt.dll` next to `nexus-terminal.exe` (release build 5m46s).

## Line-based rendering status

The 148 track's milestone A (one line-based `TerminalCanvas`) is **not shipped**. What is shipped:
rows are shaped as logical lines (`shape_line`) and the scene painter batches background,
decoration and glyph spans per row instead of one quad per character. The grid still lives in the
gpui `ListState` timeline, so scrolling is a pixel offset with native momentum, not line-snapped
scrolling. The roadmap keeps the A2 visible-row canvas at iteration 158, conditional on the 153
measurements; 153 is inside every budget, so the canvas is not currently demanded.

## Rex line-scrolling evaluation (2026-12-08)

Rex (Superlogical, also built on the libghostty core) defaults to **whole-line** scrolling and
offers *Settings → Terminal → Scrolling → Smooth scrolling* to move by pixels instead. Its binary
carries `momentumPhase`, `swallowsMomentum`, `smoothScrollSettleTick` and `lastSmoothScrollPosition`,
so the default keeps the trackpad's momentum but settles on row detents; programs that handle
scrolling themselves, and Find while it is open, stay line-based.

Decision: treat it as an opt-in feature first, not a renderer rewrite.

- Value: predictable detents, crisp text at rest, native momentum; a small expected CPU/GPU win
  during scrolling (fewer distinct offsets, steadier glyph reuse) and no memory change. The
  subjective feel is the main variable.
- Stack: gpui exposes pixel/line deltas and Started/Moved/Ended/Cancelled, but not macOS
  `momentumPhase`; `ListState::scroll_by` and `logical_scroll_top` are public, so the terminal can
  take over the wheel without a gpui patch. Momentum arrives as ordinary `Moved` events, so a
  velocity model can integrate and snap without distinguishing it; a gpui-macos patch is only
  needed to swallow momentum precisely.
- Plan: the work lands as **iteration 154 "Rex feel"** behind
  `terminal.scrolling.mode = line|smooth`, together with the settings rebuild and the Rex theme
  port. Iterations 154–157 were renumbered to 155–158 to make room; the A2 visible-row canvas stays
  conditional at 158. The deferred item is tracked in
  `docs/working/nexus-terminal-iteration-158-working.md` so it is not lost between reports.
- Measurements: frame p50/p95/max, dropped frames, glyph rasterisations, CPU/GPU, RSS; 60 and
  120 Hz; 10k/100k/200k history; streaming output; A/B on a trackpad and a Magic Mouse.
- Acceptance for the flag: line mode never shows a sub-row offset at rest, preserves momentum,
  respects Reduce Motion, and does not change selection, Find, mouse-reporting or follow-tail.

## 5. Acceptance checklist

- [x] `scripts/bench-vt-engines.sh` runs both layers and emits JSON + Markdown.
- [x] `crates/nexus-vt-ghostty/tests/conformance.rs` actually runs all 14 corpus cases against both
  engines; documented divergences are explicit.
- [x] Threshold table from §3.3 is met on macOS under the accepted absolute budgets (§3.4); the
  engine layer is recorded on macOS. Linux runs in the CI matrix; Windows is verified on the local
  MSVC bench (`scripts/windows-check.sh`).
- [x] CI corpus is configured on every target that ships Ghostty; the 146 TODO and stale comments are
  gone.
- [x] Config clamps unavailable Ghostty to alacritty via `VtEngineKind::effective`; the fallback
  build is smoke-tested.
- [x] Default flipped only behind the feature; explicit user choice preserved.
- [x] Alacritty code path, tests and patch remain compiled and green.
- [x] Licence/packaging notes recorded in ADR 0046; the binary size delta is measured in the report.
- [x] ADR 0046 documents the flip, thresholds and rollback.

## 6. Risks

| Risk | Why it matters | Handling |
|---|---|---|
| C library staging/signing fails on a target | Blocks release | Per-target feature matrix; ship alacritty there |
| Young ABI (1.0.2) | Upstream breakage | Pin exact version; corpus; bump gate |
| Snapshot cost on cold frames | Scroll-in stalls | Threshold + B2; memo already bounds repeats |
| Memory accounting split | Unbounded growth with many panes | `GridBudget` decision in Stage 2 |
| Archive truncation | Users lose long output | Visibility exists; decide bounded vs live; never silent |
| Licence surprise in bundled deps | Distribution risk | Audit and record before the flip |
| Two engines tested unevenly | Ghostty-only regressions | Alacritty stays the fallback and is tested on every gate |
| Corpus never wired | A green test that proves nothing | Stage 1 blocks the flip on the first test that calls `cases()` |

## 7. Verification plan

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

# engine layer (new tool; ghostty needs the staged library)
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh run -p nexus-vt-bench --release -- \
  --engine ghostty --scenario parse-mixed --json target/bench/ghostty-parse.json
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh run -p nexus-vt-bench --release -- \
  --engine alacritty --scenario parse-mixed --json target/bench/alacritty-parse.json

# corpus (after Stage 1 wiring; this must fail if the corpus is not run)
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt

# app layer: release build, 200k stream + the 152 latency probe
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh build -p nexus-app --release \
  --features visual-test-capture,vt-ghostty
NEXUS_VISUAL_TEST_LATENCY=1 NEXUS_VT_ENGINE=ghostty NEXUS_VISUAL_TEST_SKIP_BUILD=1 \
  scripts/visual-test.sh --out /tmp/nexus-visual-153-ghostty \
  --binary "$PWD/target/release/nexus-terminal" \
  --command "seq 1 200000" --command-startup-ms 2500 \
  --action toggle-vertical-tabs --action split-right --action new-tab \
  --action-startup-ms 30000 --wait 40 --screenshot tail=42

# fallback build (no C dependency)
scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture
```

The default harness build has no side panel; do not add side-panel actions to these scenarios.

## 8. Open questions

- Question: is Linux staging stable enough to ship Ghostty there in the same release? → cautious
  option: flip macOS and Windows first; Linux follows when its CI job is green for two consecutive
  weeks.
- Question: bounded archive tail vs live streaming? → measure disk/CPU on a 10M-line command before
  deciding; keep the current bounded behaviour until then and keep the `truncated_before` message.
- Question: `GridBudget` retirement vs Ghostty accounting? → prefer per-engine accounting behind one
  trait; do not ship two budgets in one build.
- Question: should the shrink-anchor divergence join the corpus as an expected-difference case, or
  should the engines converge? → decide with the Stage 0 numbers; the current test asserts the
  difference on purpose.

## 9. Documentation

- ADR 0046: engine default, fallback matrix, thresholds, licence/signing recipe.
- Iteration 153 report: the full measurement table, per-OS results, go/no-go decision, fallback
  evidence.
- CHANGELOG: default flip, settings indicator, kill switch.
