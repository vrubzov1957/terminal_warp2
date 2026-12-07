# Iteration 153 report: libghostty-vt default, bulk snapshots and measured fallback

**Project:** Nexus Terminal · **Date:** 2026-12-08 · **Working document:**
`docs/working/nexus-terminal-iteration-153-working.md`
**ADR:** `docs/adr/0046-ghostty-default-and-fallback.md`

## Status

**SUCCESS.** The engine default, the config migration and clamp, the bulk snapshot paths, the Ghostty
grid budget, the benchmark tool/wrapper, the CI jobs and the Settings/About rows are implemented.
Local macOS gates pass, the full benchmark table is recorded, and the manual GitHub Actions run
`47939012897` is green for the Rust workspace and for the `vt-ghostty` matrix on macOS, Ubuntu and
Windows on the first attempt (run `47929532684` needed a macOS rerun after a runner-capacity
failure). Windows links the published DLL through its import library; Linux installs the fontconfig,
freetype, wayland, xkbcommon and XCB development packages; the silent alacritty fallback job is
gone.

## What was done

1. **Ghostty is the default only in builds that link it — done.** `nexus-domain` mirrors the
   `vt-ghostty` feature (`VT_GHOSTTY_COMPILED`). `TerminalConfig::default()` and the one-time
   migration in `AppConfig::validated` select Ghostty when it is compiled; other builds keep
   alacritty. `vt_engine_explicit` keeps a Settings choice, and `VtEngineKind::effective` clamps a
   stored Ghostty value when the library is absent.
2. **Fallback hardening — done.** `NEXUS_VT_ENGINE=alacritty` remains the kill switch; the surface
   constructor still logs and falls back if Ghostty initialisation fails; alacritty is compiled and
   tested in every configuration.
3. **Viewport snapshot is one bulk render-state read — done.** `GhosttyVt::viewport_rows()` iterates
   the render-state row/cell iterator instead of building one grid reference per cell. Hyperlinks use
   a grid reference only when `HAS_HYPERLINK` is set. Warm snapshot p95 fell from 19.1 ms to 0.43 ms.
4. **Completed-block tail uses render-state overscan — done.** `rows_in_screen_range` captures up to
   65 535 rows above the viewport in one update; `snapshot_range` uses it for reachable ranges and
   keeps the per-row path for deeper history. A 5 000-row tail fell from 8.95 s to 44 ms.
5. **Ghostty joins the grid budget — done.** `GhosttySurfaceState` registers with `GridBudget`,
   reserves/releases on resize and trim, clamps an unaffordable history, retries growth on the next
   advance, and releases its claim on drop. The alacritty accounting is unchanged.
6. **Benchmark tool and wrapper — done.** `tools/nexus-vt-bench` drives `TerminalSurfaceHandle`
   without a GUI/PTY for parse, warm/cold/non-blocking snapshots, completed block, resize storm,
   memory and trim. `scripts/bench-vt-engines.sh` runs both engines, optionally runs the release app
   on a 200k-line session, parses `pane performance sample` and writes JSON + `summary.md`.
7. **Corpus and CI are a real gate — done.** The 14-case differential corpus was already wired by
   iteration 150 and runs against both engines. The manual workflow gains a `vt-ghostty` matrix job
   for macOS, Ubuntu and Windows that stages the library, runs the corpus and builds the app; the
   stale iteration-146 TODO and comments are removed. Windows links the import library plus the
   `ghostty-vt.dll` instead of the windows-gnu static archive, so the Windows job really exercises
   Ghostty; the silent fallback job is deleted. Linux installs the development packages the app
   links. The macOS label moved to `macos-latest` because the account rejects `macos-14`.
8. **Settings and About report the engine — done.** Terminal has a libghostty-vt toggle for new
   panes; About shows the active engine and whether the C library is linked. The toggle marks the
   choice explicit so a later config validation cannot override it.
9. **Bounded archive contract — done.** A regression test streams 10 000 lines into a block with a
   64-row completion budget and asserts the newest tail plus `truncated_before` on both engines.
10. **Static contract — done.** `scripts/static-validate.py::iteration_153_contracts()` guards the
    config markers, feature chain, corpus file, bulk/Ghostty budget markers, benchmark scenarios,
    wrapper markers, CI job and Settings labels.

## Changed and new files

- `crates/nexus-domain/Cargo.toml`, `crates/nexus-domain/src/config.rs` — feature flag, default
  engine, migration, `effective`, label and tests.
- `crates/nexus-session/Cargo.toml`, `crates/nexus-session/src/ghostty_surface.rs`,
  `crates/nexus-session/src/terminal_surface.rs` — feature forwarding, budget participation,
  overscan `snapshot_range`, bulk/block regression tests.
- `crates/nexus-vt-ghostty/src/lib.rs`, `crates/nexus-vt-ghostty/build.rs` — bulk render-state
  structured rows, overscan range API, updated CI note.
- `crates/nexus-ui/Cargo.toml`, `crates/nexus-ui/src/workspace.rs` — feature forwarding, Terminal
  toggle, About row, settings search entry.
- `tools/nexus-vt-bench/Cargo.toml`, `tools/nexus-vt-bench/src/main.rs` — new engine benchmark.
- `scripts/bench-vt-engines.sh` — new two-layer wrapper; `scripts/prepare-libghostty-vt.sh` comment.
- `.github/workflows/ci.yml` — `vt-ghostty` matrix, Linux link packages, static validation, `macos-latest`.
- `scripts/windows-check.sh` — SSH bench driver for the Windows machine (sync + corpus + app build).
- `scripts/package-macos.sh`, `scripts/package-windows.sh`, `.github/workflows/release.yml` —
  release bundles now compile `vt-ghostty`; Windows stages `ghostty-vt.dll` next to the exe.
- `docs/adr/0046-ghostty-default-and-fallback.md` — decision, measurements, rollback.
- `docs/working/nexus-terminal-iteration-153-working.md`, `CHANGELOG.md` — record.
- `scripts/static-validate.py` — `iteration_153_contracts`.
- `Cargo.toml` — new `tools/nexus-vt-bench` workspace member.

## Key decisions

- **Absolute performance budgets, not sub-millisecond ratios.** Warm 0.43 ms vs 0.11 ms is a 3.8×
  ratio but both are invisible; the 2 ms absolute budget is what the renderer needs. Parse keeps a
  0.85× floor because 141 MiB/s is far above any PTY feed rate; the app-layer 200k stream is the
  input-echo check.
- **Ghostty default only when compiled.** A missing C library must never block a release; the
  alacritty-only build is a product build, not a debug configuration.
- **One migration, no silent override.** `vt_engine_explicit` is the only signal that a user chose
  an engine. New installs follow the build default; old configs are flipped once; Settings writes
  the flag.
- **Overscan has a hard cap.** Ranges deeper than 65 535 rows still use the per-row path. Product
  retention is far below that, so the slow path is only reachable for non-default archives.
- **UI-side selection stays.** ADR 0043 keeps selection in the UI; the render state's selection
  range is not wired in 153.
- **Windows links dynamically.** The 1.0.2 static archive is windows-gnu and MSVC rejects it
  (LNK1143); the same release ships an import library and a DLL that `link.exe` accepts. CI and the
  local bench prove the link; the release packaging copies the DLL next to the executable.
- **Line-based renderer stays incremental.** Text is already shaped per logical line and painted in
  batched spans, but the grid still uses the gpui `ListState` timeline, so scrolling is a pixel
  offset with native momentum. The single `TerminalCanvas` stays a conditional 158 item.

## Verification

- `scripts/cargo-nexus.sh fmt --all -- --check` — passed.
- `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` — passed.
- `scripts/cargo-nexus.sh test --workspace` — 783 passed, 0 failed.
- `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt` —
  5 unit + 2 corpus tests passed.
- `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty` — 82
  passed, 0 failed.
- `scripts/cargo-nexus.sh test -p nexus-domain --features vt-ghostty` — 70 passed, 0 failed.
- `NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh clippy -p nexus-session -p nexus-ui -p
  nexus-vt-ghostty -p nexus-vt-bench --all-targets --features vt-ghostty -- -D warnings` — passed.
- `python3 scripts/static-validate.py` — passed with `iteration_153_contracts()`.
- `./scripts/bench-vt-engines.sh --out /tmp/nexus-bench-153` — full engine table below.
- `./scripts/bench-vt-engines.sh --app --out /tmp/nexus-bench-153-app2` — app layer below.
- Manual visual run (`/tmp/nexus-153-ghostty`): isolated HOME, no explicit config, log contains
  `libghostty-vt terminal surface selected`; `seq 1 200000` screenshot ends at `200000`.
- Kill switch (`/tmp/nexus-153-alacritty`): `NEXUS_VT_ENGINE=alacritty` logs no Ghostty selection and
  runs the same command.
- Binary delta: Ghostty release 69 284 640 bytes vs fallback 68 771 056 bytes, +513 584 bytes (0.75 %).
- Manual GitHub Actions matrix: run `47939012897` — Rust workspace, Ghostty macOS, Ghostty Ubuntu and
  Ghostty Windows all green on the first attempt; run `47929532684` was green after a macOS rerun.
- Windows MSVC bench (`scripts/windows-check.sh`): 5 unit + 2 conformance tests pass in 6 s warm;
  `nexus-app` with `vt-ghostty` builds in 7m21s and `nexus-terminal.exe` imports `ghostty-vt.dll`.
- Release packaging: `package-macos.sh` builds `--features vt-ghostty` with the staged xcframework;
  the packaged binary logs `libghostty-vt terminal surface selected` with an isolated `HOME`.
  `package-windows.sh` copies `ghostty-vt.dll` next to `nexus-terminal.exe` (release build 5m46s)
  and produces the portable zip.
- Linux link check in Docker: `pkg-config` resolves fontconfig, freetype2, wayland-client,
  wayland-cursor, xkbcommon and xkbcommon-x11; `-lxcb` and `-lxkbcommon-x11` symlinks exist.

### Engine layer (macOS arm64, release)

| Scenario | alacritty | libghostty-vt |
|---|---|---|
| `parse-mixed` (64 MiB) | 159.9 MiB/s | 141.4 MiB/s |
| `snapshot-warm` p50/p95 | 0.099 / 0.111 ms | 0.383 / 0.427 ms |
| `snapshot-cold` | 0.090 ms | 0.381 ms |
| `snapshot-nonblocking` p95 | 0.081 ms, 100 hits | 0.391 ms, 100 hits |
| `completed-1m` bounded tail | 12.4 ms, 4 999 rows, truncated | 44.2 ms, 4 999 rows, truncated |
| `resize-storm` p95 | 17.5 ms | 0.58 ms |
| `memory-8x100k` reserved cells | 160 001 600 | 160 001 600 |
| `trim` | 5.33 ms | 0.61 ms |

### App layer (release, 200k lines, `virtual_items=200002`)

| Run | render avg / max (ms) | fps |
|---|---|---|
| alacritty / stream-200k | 0.893 / 8.202 | 4.1 |
| libghostty-vt / stream-200k | 0.920 / 7.954 | 4.1 |
| alacritty / startup | 0.049 / 0.348 | 2.8 |
| libghostty-vt / startup | 0.042 / 0.113 | 2.8 |

## Commands

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"
scripts/cargo-nexus.sh fmt --all -- --check
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh test --workspace
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt
./scripts/bench-vt-engines.sh --out /tmp/nexus-bench-153
./scripts/bench-vt-engines.sh --app --out /tmp/nexus-bench-153-app2
python3 scripts/static-validate.py
```

## Notes for the next iteration

- Rex-style line scrolling (whole rows, native momentum, optional `smooth` pixel mode) was evaluated
  against the shipped Rex app and is scheduled as iteration 154 together with the settings rebuild
  and the Rex theme port. It is a scroll-model flag, not part of the 153 renderer; the A2 canvas
  stays conditional at 158.
- Accepted limits: a history range deeper than 65 535 rows keeps the per-row Ghostty path; pointer
  drags and a true mixed-kind tab are still not product shapes (iterations 152 and ADR 0045); the
  Linux/Windows app-layer benchmark is not executed, only the corpus and the app build.
- The release bundles now include Ghostty; the first packaged build still needs a manual smoke
  run on each OS before it replaces the alacritty-only artifact.
- Re-run `scripts/bench-vt-engines.sh` before pinning `libghostty-vt` 1.1 and compare the same table.
- Iteration 155 (sessions) should build on a settled engine default; the daemon does not need to
  carry two engines.
- If the archive retention cap ever exceeds 65 535 rows, revisit the overscan path or add a bulk
  history iterator; do not silently fall back to the per-row path in a visible frame.
