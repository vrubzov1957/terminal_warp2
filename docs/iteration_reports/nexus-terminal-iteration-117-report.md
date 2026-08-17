# Nexus Terminal — iteration 117 report

**Date:** 2026-08-13  
**Project:** `nexus-terminal`  
**Iteration:** `117`  
**Status:** **PARTIAL**

## Input roles and precedence used

- **Main / authoritative source:** `archive_v116.zip` (`SHA-256 37ac462ac72dea98b0abd9ef5f0d1a033be36be28bd2fbe832267d126a176d28`). The repository already contains the iteration-116 implementation and reports, therefore this pass is iteration 117.
- **Architecture reference only:** `warp_v1_big(1).zip` (`SHA-256 26a3e436179fa5620f0ac59a3c5547df2a1a780cfc36010f055217bce8038e05`). No Warp source was copied mechanically into Nexus.
- **Research / design evidence:** `nexus-terminal-iteration-116-research-architecture(1).md` (`SHA-256 f6c9051580d96ba689f255778f6978b7b54fb8b2f9702957757b984e707c32a8`). It was used to check the intended iteration-116 architecture against the actual v116 repository before changing anything.
- **Product acceptance reference:** `ch_roadmap_1-11(1).md`, especially the M1 terminal latency/compatibility gates.
- **Runtime visual evidence:** `1.png`–`6.png` for partial multi-row Rich redraws / disappearing Braille spinner; `cur-115-ic(1).png` for Nexus-vs-Warp symbol/emoji presentation differences.
- **Repository history:** the last five in-repository iteration reports (112–116) were reviewed before implementation.

No alternative archive was merged into the authoritative repository. `warp_v1_big(1).zip` remained a read-only behavioral/architectural reference.

## Why the status is PARTIAL

The code-side iteration scope was implemented and the dependency-free repository validators pass, but this packaging environment has **no Rust toolchain (`cargo`, `rustc`, `rustfmt`, Clippy), `just`, or `zsh`**, and it is Linux rather than the target macOS GPUI environment. Therefore native compilation, Clippy, workspace tests, the exact Rich runtime comparison, Instruments profiling, PTY-to-frame p95 and matched Nexus-vs-Warp CPU cannot be honestly marked passed here. Per repository rules, the persistent `/workspace/projects/nexus-terminal/current` state was not advanced.

There is also an artifact-delivery constraint: the returned result ZIP does not export font binary payloads. The candidate repository itself was inspected and validated against the four authoritative non-empty Hack 3.003 TTF faces from `archive_v116.zip`; when applying the returned package on the target machine, preserve those four `assets/fonts/hack/Hack-*.ttf` files from the authoritative archive.

# What was done

## 1. Fixed the remaining visual-frame boundary exposed by the Rich screenshots

Iteration 116 already had one stable ~60 Hz snapshot cadence, direct terminal selection, row-stable live scene preparation, and a pane-level canvas. The new screenshots point to a different producer/presentation problem: an ordinary non-DEC2026 redraw can span several PTY reads, while a semantic snapshot can be published after an early read. That produces a valid terminal model state but an undesirable *intermediate visual frame* — for example, upper progress rows already updated while lower rows still show the prior update, or a Braille spinner temporarily erased before its replacement arrives.

The session projection path now coalesces a **bounded FIFO burst of already-queued PTY reads before the DEC2026 framer and projection engine**:

- PTY read buffer: `64 KiB`;
- projection burst limit: `256 KiB` and at most `32` chunks;
- physical read order is preserved;
- no PTY bytes or ordered projection snapshots are dropped;
- the existing DEC2026 raw-byte framing remains ahead of projection.

For ordinary output that does not use DEC2026, the presentation gate additionally waits for a **2 ms input quiet window**, but forces publication by the existing ~one-frame budget (`17 ms`). This targets tiny write bursts without introducing the transcript-size-based reduced animation cadence removed in iteration 116. Critical lifecycle publications and completed synchronized frames keep their immediate paths.

New telemetry distinguishes physical PTY reads from projection batches and records coalescing/max-burst statistics, so the target Mac run can prove whether the exact user workload is actually benefiting from producer-side coalescing.

## 2. Reduced direct-paint per-row overhead without changing renderer architecture

The pane still uses one GPUI canvas and the terminal model still owns cell geometry. Iteration 117 removes a frame-local selection-span `Vec` allocation for every prepared running-row segment. Selection stays in scene-global row coordinates and is translated during paint.

Pane-level paint invariants — content mask, terminal font size, line height and horizontal inset — are sampled once per overlay paint instead of repeatedly for every live-row segment.

This is deliberately a bounded optimization. The implementation does **not** replace GPUI, `ListState`, or the terminal scene with a custom Metal renderer. If target Instruments still shows `paint_glyph` / `paint_emoji` submission as the dominant remaining stack after this iteration, lower-level GPUI batching remains a profiler-gated follow-up.

## 3. Added a deterministic terminal symbol / emoji / Nerd fallback policy

The requested terminal font remains the base family and the terminal model remains authoritative for cell occupancy. Nexus now resolves a terminal-specific renderer-visible fallback stack once and stores it with the pane typography state:

- text symbols prefer `Noto Sans Symbols 2`, `Noto Sans Symbols`, `Apple Symbols`, `Segoe UI Symbol`, then `DejaVu Sans` when installed;
- emoji prefer `Noto Color Emoji`, `Apple Color Emoji`, `Segoe UI Emoji`, then `Twemoji Mozilla` when installed;
- private-use/Nerd symbols prefer `Hack Nerd Font`, `Hack Nerd Font Mono`, `Symbols Nerd Font Mono`, then `Symbols Nerd Font` when installed.

The policy classifies terminal graphemes before shaping:

- explicit VS16, ZWJ/keycap and emoji-range sequences use emoji presentation;
- explicit VS15 uses text-symbol presentation;
- Braille U+2800–U+28FF uses text-symbol presentation (important for Rich/TUI spinners);
- arrows, miscellaneous technical symbols, miscellaneous symbols and dingbats use text-symbol presentation;
- private-use glyphs use Nerd fallback when available;
- ordinary text stays on the configured terminal family.

A plain one-cell symbol that still comes back from the shaper as emoji retains the VS15 retry. Fallback-family identities now participate in the glyph-atlas typography signature, preventing reuse of stale templates if fallback resolution changes. No new Rust dependency and no third-party font payload were added.

## 4. Corrected the Hack payload metadata from the actual authoritative archive

The supplied `archive_v116.zip` differs from the older research snapshot in an important way: it already contains four **non-empty** Hack 3.003 faces. The previous `assets/fonts/hack/manifest.toml` still declared them placeholders.

The four face sizes and SHA-256 values were checked from the authoritative archive and the manifest now records `payload_state = "bundled"` with exact metadata for Regular, Bold, Italic and Bold Italic. Runtime registration remains guarded, so future missing/corrupt font bytes are not silently treated as a successful bundle merely because filenames exist.

## 5. Added iteration-specific fixtures, diagnostics and validation contracts

A new Rich-like atomicity fixture emits a ten-row ANSI redraw as many tiny writes and supports both ordinary output and explicit DEC2026. It includes a Braille spinner to make the reported disappearance visible.

The existing iteration-116 glyph fixture now explicitly covers Braille. A new performance protocol keeps semantic/glyph TRACE off during CPU comparisons and records the new projection-batch telemetry alongside frame/damage/paint metrics.

The iteration-117 validator checks the bounded burst contract, quiet-window/force-deadline policy, no per-row selection allocation, pane paint invariant hoisting, fallback stack/classification/wiring, exact Hack manifest hashes/sizes, fixtures, performance protocol and metadata/check wiring.

# Changed / new files

| Path | Change and reason |
|---|---|
| `crates/nexus-session/src/session.rs` | Bounded PTY-read burst coalescing before DEC/projection; 2 ms ordinary-output quiet window with 17 ms force deadline; projection batch telemetry and unit contracts. |
| `crates/nexus-ui/src/font_support.rs` | Central terminal presentation classifier plus deterministic symbol/emoji/Nerd fallback-family resolver and tests. |
| `crates/nexus-ui/src/lib.rs` | Exports the new terminal fallback/presentation policy types and helpers. |
| `crates/nexus-ui/src/pane.rs` | Wires resolved fallback families into pane/typography state and dynamic shaping; removes per-row selection-span allocation; hoists pane paint invariants. |
| `assets/fonts/hack/manifest.toml` | Corrects stale placeholder metadata to the actual non-empty Hack 3.003 payload with exact SHA-256 and byte sizes. Font bytes themselves are unchanged from v116. |
| `tests/fixtures/terminal-burst-atomicity-117.py` | New tiny-write multi-row redraw fixture, with optional DEC2026 and Braille spinner. |
| `tests/fixtures/terminal-glyphs-116.py` | Adds Braille spinner glyph fixture to exercise text-symbol fallback. |
| `scripts/perf-iteration-117.sh` | Target-macOS matched Nexus/Warp protocol; TRACE-off guard; new projection-batch metrics checklist. |
| `scripts/validate-iteration-117.py` | Static/source contracts for the iteration-117 architecture. |
| `scripts/validate-iteration-116.py` | Forward-compatible validation of the evolved glyph policy and project metadata; does not weaken iteration-116 behavioral invariants. |
| `scripts/check.sh` | Runs iteration-117 validator before native Rust gates. |
| `docs/ITERATION_117_RICH_FRAME_ATOMICITY_AND_GLYPH_FALLBACK_2026-08-13.md` | Architecture rationale, Warp comparison, invariants, telemetry and acceptance protocol. |
| `docs/iteration_reports/nexus-terminal-iteration-117-report.md` | This iteration report. |
| `docs/IMPLEMENTATION_STATUS.md` | Registers iteration 117 and its unverified target-runtime gates. |
| `.llm/project.json` | Refreshes stale project metadata to authoritative v116 → candidate iteration 117, commands, hashes and limitations. |
| `.llm/decisions.md` | Records iteration-117 architectural decisions for continuation. |
| `CHANGELOG.md` | Adds the iteration-117 change summary. |
| `BUILD_AND_VALIDATION_NOTE.md` | Adds exact target-machine build/test/runtime verification instructions. |
| `MANIFEST.sha256` | Regenerated after the final candidate state is assembled. |

`Cargo.toml` and `Cargo.lock` are unchanged; iteration 117 adds no dependency.

# Architecture decisions important for following iterations

1. **A kernel/PTTY read is not a presentation-frame boundary.** Nexus may coalesce bounded raw reads before projection, but must preserve FIFO bytes, bounded memory, DEC2026 framing, authoritative terminal state and ordered snapshots.
2. **One stable presentation budget remains the rule.** The 2 ms ordinary-output settle is a micro-burst coherence window with a one-frame force deadline, not a history-size FPS tier or a reduced-cadence CPU workaround.
3. **DEC2026 remains protocol authority when present.** The ordinary settle path is for programs that do not emit synchronized output; it must not weaken explicit synchronized-frame semantics.
4. **Terminal geometry stays model-owned.** Different fallback families may change glyph appearance/bearings, never terminal cell occupancy or next-column placement.
5. **Glyph fallback is a policy boundary, not platform accident.** Base text, technical/text symbols, emoji presentation and Nerd/PUA glyphs are resolved intentionally before GPUI shaping, with platform fallback only as the last safety net.
6. **No bundled third-party fallback font was introduced.** Installed renderer-visible families are preferred. If product requirements later demand pixel-stable cross-machine fallback, licensing/size/security must be reviewed before bundling payloads.
7. **The next renderer optimization remains evidence-driven.** Do not build a Metal renderer or replace `ListState` unless target Instruments demonstrates GPUI scene/glyph submission or list geometry as the remaining dominant stack after producer batching.
8. **The actual v116 Hack payload is real.** Future work should use the corrected manifest and must not reintroduce the older research assumption that the v116 Hack files are placeholders.

# Checks

| Command / check | Result | Evidence / reason |
|---|---|---|
| `python3 scripts/validate-iteration-113.py` | **passed** | 30/30. |
| `python3 scripts/validate-iteration-114.py` | **passed** | 24/24. |
| `python3 scripts/validate-iteration-115.py` | **passed** | 27/27 after keeping the session source free of the historical validator's literal reduced-FPS sentinel. |
| `python3 scripts/validate-iteration-116.py` | **passed** | 26/26; validator was made forward-compatible with the dedicated iteration-117 glyph-policy boundary while retaining 116 invariants. |
| `python3 scripts/validate-iteration-117.py` | **passed** | 16/16. |
| `python3 scripts/static-validate.py` | **passed** | Static validation passed on the final candidate source state (`655` files). |
| Parse/compile all repository `*.py` with Python `compile()` | **passed** | 117 Python files parsed/compiled without creating bytecode artifacts. |
| `python3 tests/fixtures/terminal-burst-atomicity-117.py --frames 2` | **passed** | Ordinary tiny-write fixture completed; output contained Braille glyph bytes and no DEC2026 markers. |
| `python3 tests/fixtures/terminal-burst-atomicity-117.py --frames 2 --dec2026` | **passed** | DEC fixture completed with 2 matched open/close synchronized-output markers and Braille glyph bytes. |
| `bash scripts/perf-iteration-117.sh` | **passed** | Protocol/TRACE guard script executes and prints the target-macOS benchmark procedure; this does not constitute the benchmark itself. |
| Parse all `*.json` with Python stdlib | **passed** | 14 JSON files. |
| Parse all `*.toml` with `tomllib` | **passed** | 42 TOML files. |
| `bash -n` over repository `*.sh` | **passed** | 15 shell files. |
| `bash scripts/check.sh` | **failed** | Aggregate chain reaches historical iteration 79, then stops on `raw external corpora and training venv are ignored while release models are not`; this pre-existing `.gitignore`/training-corpora policy debt prevents the chain reaching native gates in this environment. |
| `cmp Cargo.toml` / `cmp Cargo.lock` against v116 baseline | **passed** | Both unchanged; no dependency change. |
| Verify every `MANIFEST.sha256` entry against file content | **passed** | 650 release-source files verified; generated `.intent-data`, cache files and the manifest itself are outside the manifest convention. |
| Strict merge-conflict-marker scan | **passed** | No `<<<<<<< ...` / `>>>>>>> ...` markers. |
| Trailing-whitespace scan over changed/new text files | **passed** | No trailing whitespace in the checked iteration files. |
| `cargo fmt --all -- --check` | **not-run** | `cargo: command not found` (exit 127). |
| `cargo check --workspace --all-features` | **not-run** | `cargo: command not found` (exit 127). |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | `cargo: command not found` (exit 127). |
| `cargo test --workspace --all-features` | **not-run** | `cargo: command not found` (exit 127). |
| `cargo build --workspace --all-features` | **not-run** | `cargo: command not found` (exit 127). |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not-run** | `zsh: command not found` (exit 127). |
| Exact Rich program vs Warp, same macOS geometry/font/power state | **not-run** | Requires target Mac and the user's workload. |
| Instruments CPU / frame-time / PTY-to-frame profiling | **not-run** | Requires target macOS Instruments. |

The full `scripts/check.sh` run was executed and failed at the known historical iteration-79 training-corpora / `.gitignore` policy gate before it could reach later/native checks. The exact failing contract is recorded above rather than being treated as an iteration-117 success.

# How to build / run / verify manually

Run these from the repository root on the target macOS machine with the project's pinned Rust toolchain available.

## Native quality gates

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build --release --workspace --all-features
```

If the wrapper is not desired, the corresponding direct workspace gates are:

```bash
cargo check --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build --workspace --all-features
```

## Repository validators

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-113.py
python3 scripts/validate-iteration-114.py
python3 scripts/validate-iteration-115.py
python3 scripts/validate-iteration-116.py
python3 scripts/validate-iteration-117.py
bash -n scripts/check.sh
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
```

## Run the app

```bash
cargo build -p nexus-app --release
./target/release/nexus-app
```

or, where the project `just` tooling is installed:

```bash
just run
```

## Reproduce the iteration-117 visual atomicity fixture

Ordinary non-DEC output:

```bash
python3 tests/fixtures/terminal-burst-atomicity-117.py
```

Explicit DEC2026:

```bash
python3 tests/fixtures/terminal-burst-atomicity-117.py --dec2026
```

The ordinary fixture deliberately flushes rows as many tiny writes. Capture video or frame-by-frame screenshots and verify that the upper/lower progress region is not persistently presented as different logical updates and that the Braille spinner does not disappear because erase/replacement bytes straddle a Nexus snapshot boundary.

## Exact matched performance run

```bash
bash scripts/perf-iteration-117.sh
```

Follow the script's environment and geometry requirements. Use the same base Hack font, font size, line height, window dimensions, shell, Python command/input and power mode in Nexus and Warp. Performance comparison must have semantic-paint and glyph TRACE diagnostics disabled.

Record at minimum:

- CPU average and p95 over sustained Rich animation;
- PTY-to-frame latency p95;
- `pty_read_chunks`, `projection_read_batches`, `projection_coalesced_chunks`, max batch chunks/bytes;
- snapshot/frame-gate requests, emitted and coalesced;
- changed/prepared/painted rows and direct glyph submissions;
- direct paint time;
- frame pacing/stutters;
- idle CPU;
- exact glyph presentation for `⏩`, hourglass, Braille, VS15/VS16, ZWJ and PUA fixtures.

# Known limitations

- Native Rust formatting/compilation/Clippy/tests are unverified in this Linux packaging environment.
- Target macOS GPUI visual behavior and Instruments performance are unverified here; compilation is not a substitute for those runtime gates anyway.
- The 2 ms quiet window is a bounded heuristic for ordinary non-DEC programs. It cannot create true application-level atomicity when a producer intentionally spreads one logical redraw across longer than the one-frame force deadline; explicit DEC2026 remains the protocol solution where applications support it.
- The deterministic fallback stack only selects families that are renderer-visible and installed. It does not guarantee identical symbol artwork on every OS because no new cross-platform fallback font payload is bundled.
- Plain U+23E9/U+23F3/Braille are intentionally eligible for text-symbol presentation; explicit emoji presentation remains distinct. The exact target Mac screenshots still need to confirm the resulting family choice looks acceptably Warp-like.
- Per-glyph GPUI scene submission is still present. Optimize it only if target profiling proves it remains dominant after this producer/presentation work.
- `current` was not updated because native validation cannot run here.
- Returned artifact packaging does not include font binary payloads; retain/copy the four authoritative Hack TTF files from `archive_v116.zip` when applying the result.

# What matters for the next iteration

1. Run all native Rust gates first; fix any compile/rustfmt/Clippy issue before drawing performance conclusions.
2. Run the exact user's Rich command under Nexus and Warp with identical target-Mac geometry. Confirm whether `projection_coalesced_chunks` is non-zero and whether visual vertical synchronization materially improves.
3. Record whether the real Rich workload emits DEC2026. Do not assume it from the library name.
4. Compare CPU after this change. If Nexus remains materially above Warp, use Instruments to determine the dominant remaining stack; only then decide between GPUI glyph batching, terminal row visibility/paint reduction, or another producer-side path.
5. Inspect the actual resolved font IDs for `⏩`, hourglass and Braille with a short diagnostic run, then turn glyph tracing off before CPU measurement.
6. Keep the iteration-116 direct-selection path and row-stable live scene architecture intact; do not regress to rich text layout, obsolete animation-frame caches, or transcript-size FPS tiers.
7. Do not advance persistent `current` until the target-machine gates pass.
