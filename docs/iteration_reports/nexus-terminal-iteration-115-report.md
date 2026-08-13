# nexus-terminal — iteration 115 report

## Статус: PARTIAL

Iteration 115 выполнена поверх полного состояния iteration 114 по документу `nexus-terminal-iteration-115-render-performance-research-architecture.md`. Реализованы shell-aware terminal width, Warp-compatible Zsh/VS16 behavior, terminal-origin glyph anchoring, настоящий DEC 2026 raw-byte framer перед projection work, UI wakeup coalescing, change-driven mascot, единый direct terminal viewport scene и content-addressed long-history caches с bounded stamped-LRU eviction. Добавлены воспроизводимые Rich/100k-history performance fixtures и target-Mac profiler protocol.

Статус остаётся `PARTIAL`: packaging-host не содержит Rust/Cargo/rustfmt/Clippy/zsh/just и не является macOS. Поэтому новая low-level Rust реализация и заявленные CPU/frame-time gates не могут честно считаться подтверждёнными до native compile/test и matched Nexus-vs-Warp profiling на целевой машине. `/workspace/projects/nexus-terminal/current` не продвигается.

## Входы итерации

- Основная база: `nexus-terminal-iteration-114-result.zip` (`SHA-256 d3b5821dff455a7e8fbb5c7fdf2d0040ec402791adc5e0a7472462928a42a77b`).
- Обязательный implementation plan: `nexus-terminal-iteration-115-render-performance-research-architecture.md` (`SHA-256 6de018a34777cd0d84760d025d6b62fa950d789f4a21f0c7ce1d9767e95bbd2f`).
- Runtime/performance evidence: `it114run.md` (`SHA-256 74fd08bdd371fdc614f06ea21aed717169ce1aaef9f02068586164f1a4430917`).
- Warp reference: `warp_v1_big.zip` (`SHA-256 26a3e436179fa5620f0ac59a3c5547df2a1a780cfc36010f055217bce8038e05`) — только behavioral/architecture reference, не patch source.

## Что сделано

1. **Zsh-aware terminal width policy.** Добавлен `TerminalWidthPolicy`: standard presentation и `ZshCompatible`. После trusted session-matched Nexus shell marker Zsh не расширяет one-cell base только из-за VS16; Bash/unknown сохраняют standard behavior, inherently-wide emoji остаются 2-cell. Уже сохранённый scrollback не reflow-ится задним числом.
2. **Единый source of truth для cell geometry.** `TranscriptBuffer` остаётся владельцем occupancy, `StyledRun::cell_widths` используется в renderer/wrap/slice/hit-testing. Zsh-specific rule не перенесён в UI.
3. **Emoji/fallback glyph anchoring.** GPUI shaping используется для выбора glyph/font и relative offsets, но cluster нормализуется по первому glyph origin относительно первого terminal cell. Это убирает искусственное горизонтальное центрирование, не используя shaper advance как terminal width.
4. **Bounded opt-in diagnostics.** Добавлены `NEXUS_TERMINAL_WIDTH_TRACE` и `NEXUS_TERMINAL_GLYPH_TRACE`; они не включены по умолчанию и не должны использоваться для performance measurements.
5. **True DEC 2026 framing before projection.** Новый `SynchronizedOutputFramer` буферизует raw PTY bytes до `ProjectionEngine::advance`: split markers, repeated open/deadline refresh, normal close, timeout, capacity и shutdown. Limits: 150 ms и 2 MiB. Forced flush синтезирует reset, поэтому terminal mode не может остаться stuck.
6. **Projection/PTY telemetry.** Разделены `pty_read_chunks/bytes`, `projection_advance_calls/bytes`, synchronized frames/bytes/flush reasons и snapshot publications. Это позволяет на target Mac проверить, что Rich DEC2026 уменьшает model work, а не только snapshots.
7. **Terminal UI wakeup coalescing.** Pane удерживает максимум один pending terminal-output wakeup до следующего GPUI render; последующие requests считаются coalesced. Hard 30 FPS cap, output sleep/debounce не добавлены.
8. **Change-driven mascot.** Static mascot states больше не владеют periodic timer/repaint. Animated clock разрешён только transient states и прекращается при inactive window, reduced motion, disabled animation или возвращении к static state.
9. **Single direct terminal viewport scene.** 24-row chunks сохраняются как data/cache/virtualization units, но больше не являются отдельными terminal paint canvases. Их реальные GPUI bounds записываются frame-locally, после чего один pane-level canvas рисует все direct terminal chunks в content mask. Rich/selection/search interaction fallbacks остаются typed GPUI paths.
10. **Zoom-correct overlay geometry.** Direct scene horizontal inset масштабируется тем же application zoom, что и GPUI spacing, поэтому `Cmd +/-` не разводит overlay и virtual-item layout.
11. **Content-addressed long-history caching.** Удалены redundant virtual-index `item_cache` и resident-window recenter ownership. Source/paint cache key содержит block id, output allocation identity, explicit live `output_generation`, source range, wrap columns и typography signature.
12. **Bounded stamped-LRU/byte budgets.** Source и paint caches имеют entry/estimated-byte limits. На hit/insert записывается stamped LRU touch; eviction обычно pop-front O(1), stale touches пропускаются, очередь периодически compaction-ится. Defensive min-scan остаётся только для legacy/test state без touch records, а не normal cold-scroll path.
13. **Reduced overdraw.** Вместо полного 24-row extra chunk на обе стороны используется bounded eight-row prefetch margin (96–256 px), при этом GPU paint остаётся clipped content mask.
14. **Conditional ListState decision выполнен как задано research plan.** Custom cumulative-height/SumTree/Fenwick owner не внедрён вслепую: plan прямо требует target Instruments proof, что после остальных изменений `ListState` layout/prepaint остаётся dominant stack. GPUI `ListState` остаётся единственным scroll-position owner до этого gate.
15. **Performance fixtures.** Добавлены deterministic Rich-like fixture (DEC2026 on/off + VS16/inherently-wide emoji), 100k-line history fixture и `scripts/perf-iteration-115.sh` с matched Nexus/Warp measurement protocol.
16. **Historical validator evolution.** Validators 59, 66–75 и 77 изменены только в механизме, который iteration 115 намеренно supersede-ит: они продолжают проверять 24-row chunking/display-first/virtualization/repaint intent, но больше не требуют удалённый 256-index resident cache. Validators 113/114 остаются forward-compatible с новыми DEC/terminal boundaries.

## Изменённые/новые файлы

- `.llm/project.json` → iteration 115, source hashes, candidate path, target-Mac/performance gates и ограничения.
- `.llm/decisions.md` → зафиксированы terminal-width, DEC framer, single-scene, stamped-LRU и profiler-gated scroll decisions.
- `BUILD_AND_VALIDATION_NOTE.md` → iteration-115 native/performance verification protocol.
- `CHANGELOG.md` → запись `0.3.115`.
- `crates/nexus-terminal/src/lib.rs` → exports width policy и synchronized-output framer.
- `crates/nexus-terminal/src/transcript.rs` → authoritative `TerminalWidthPolicy`, Zsh VS16 semantics, width trace и regression tests.
- `crates/nexus-terminal/src/projection.rs` → trusted shell marker → width-policy handoff без retrospective reflow; regression test.
- `crates/nexus-terminal/src/synchronized_output.rs` → новый bounded iterative DEC2026 raw-byte framer и split/repeated/timeout/capacity/shutdown tests.
- `crates/nexus-session/src/session.rs` → framer before projection, timeout integration, one-frame projection/publish path и PTY/model telemetry.
- `crates/nexus-ui/src/pane.rs` → glyph-origin normalization; one pending terminal wakeup; single viewport scene; stable content cache keys; stamped bounded LRU; reduced overdraw; associated tests/telemetry.
- `crates/nexus-ui/src/workspace.rs` → change-driven mascot clock and regression test.
- `tests/fixtures/rich-render-performance.py` → deterministic live redraw/emoji/DEC2026 fixture.
- `tests/fixtures/long-history-100k.py` → deterministic large-scrollback fixture.
- `scripts/perf-iteration-115.sh` → target-Mac matched Nexus/Warp profiler instructions.
- `scripts/validate-iteration-115.py` → dependency-free contracts for iteration 115.
- `scripts/check.sh` → iteration-115 validator wired before native Rust gates.
- `scripts/validate-iteration-59.py`, `66.py`–`75.py`, `77.py` → historical performance contracts evolved to accept the explicitly superseding content-cache/single-scene architecture while preserving their original correctness intent.
- `scripts/validate-iteration-113.py`, `scripts/validate-iteration-114.py` → forward-compatible source contracts for later candidate behavior.
- `docs/ITERATION_115_TERMINAL_RENDER_PERFORMANCE_2026-08-13.md` → implementation architecture and acceptance gates.
- `docs/iteration_reports/nexus-terminal-iteration-115-report.md` → этот отчёт.

## Архитектурные решения, важные для следующих итераций

- Shell-specific cell-width compatibility belongs only in terminal domain and is authorized only by trusted integration metadata.
- Renderer/shaper geometry never replaces terminal occupancy. Any future emoji/font optimization must preserve authoritative cell widths through paint, wrap, copy and hit-testing.
- DEC2026 coalescing occurs before model mutation; snapshot suppression alone is insufficient for CPU reduction.
- One terminal state and one scroll owner remain hard invariants. Framer/cache/scene are projections/boundaries, not duplicate terminal/list models.
- Direct terminal chunking may remain for cache identity and virtualization even when paint submission is one pane-level scene.
- Stamped LRU is used so cold history does not perform a full cache scan on every normal eviction after reaching the cache limit.
- Do not replace `ListState` merely to imitate Warp. First collect target Instruments stacks after this iteration; implement cumulative-height owner only if list layout/prepaint remains measurable bottleneck.
- Do not add a 30 FPS cap, output sleep or larger snapshot interval as the primary CPU fix.
- No custom Metal renderer is justified yet. A lower-level batch path requires a separate profiler/API audit after single-scene target measurements.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Dependency-free repository validation passed: 641 files. |
| `python3 scripts/validate-iteration-58.py` … `78.py` | passed | Historical contracts through iteration 78 pass after forward-compatible evolution of superseded renderer/cache assertions. |
| `./scripts/check.sh` | failed | Correctly reaches pre-existing iteration-79 baseline failure: `raw external corpora and training venv are ignored while release models are not`; native Rust gates are therefore not reached by the canonical script. |
| `python3 scripts/validate-iteration-81.py` … `91.py` | passed | Later historical contracts in this range pass. |
| `python3 scripts/validate-iteration-104.py` … `106.py`, `108.py` … `115.py` | passed | Current product-line regression contracts, including iteration 115 (27/27), pass. |
| Python AST parse of all `*.py` | passed | 113 Python files parsed without generating persistent bytecode. |
| TOML parse via `tomllib` | passed | 42 TOML files. |
| `bash -n` for all repository `*.sh` files | passed | 13 shell/Bash files. |
| Rich fixture smoke (`--frames 3 --no-sleep`, sync and unsync) | passed | Both variants produced bounded deterministic output. |
| Long-history fixture smoke (`--lines 1000`) | passed | 1000 deterministic lines produced; release protocol uses 100000. |
| Final `sha256sum -c MANIFEST.sha256` | passed | 640/640 payload files verified before packaging. |
| Final ZIP integrity (`unzip -t`) | passed | 641 repository files in the archive; no compressed-data errors. |
| Clean-unpack verification | passed | Manifest 640/640, `static-validate.py` 641 files, validators 108–115 passed, forbidden build/cache/log artifact scan empty. |
| `cargo fmt --all -- --check` | not-run | `bash: cargo: command not found`. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | not-run | `[nexus-semantic-input] cargo: command not found`. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `[nexus-semantic-input] cargo: command not found`. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | not-run | `[nexus-semantic-input] cargo: command not found`. |
| `cargo build --workspace --all-features` | not-run | `bash: cargo: command not found`. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `bash: zsh: command not found`. |
| `just verify-gpui-patch` | not-run | `bash: just: command not found`. |
| Matched Nexus/Warp Instruments + Activity Monitor perf gates | not-run | Requires target macOS GUI/display and supplied real workload; static inspection is not performance proof. |

## Как собрать / запустить / проверить вручную

На target macOS из корня распакованного результата:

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

Manual/performance acceptance:

1. Local **Zsh**: запустить проблемную Python/Rich программу и fixture с парой `☁️☁️`; сравнить terminal cols/window/font/line-height с Warp. One-cell base + VS16 не должен раньше Warp сдвигать wrap; inherently-wide `💩` должен оставаться 2 cells.
2. Bash / Enhanced SSH Bash: повторить emoji matrix и убедиться, что standard wide presentation не сломана.
3. `NEXUS_TERMINAL_WIDTH_TRACE=1` и `NEXUS_TERMINAL_GLYPH_TRACE=1` использовать только для короткого correctness trace, затем выключить перед CPU measurement.
4. Rich DEC2026: сравнить telemetry `pty_read_chunks` и `projection_advance_calls`; внутри synchronized workload advances должны приближаться к числу completed frames, а не к числу raw reads.
5. Idle/static terminal: убедиться, что mascot не создаёт periodic terminal paint. Unfocus window и reduced-motion также должны остановить mascot animation clock.
6. Direct renderer: в pane telemetry при warmed ordinary terminal ожидать один `terminal_chunk_layers` scene boundary на pane frame, без per-24-row terminal canvases.
7. Long history: `python3 tests/fixtures/long-history-100k.py --lines 100000`, затем cold scroll tail→old history, warm reverse и repeated fast scroll. Проверить bounded cache bytes/evictions без старого 256-index recenter cliff.
8. Instruments Time Profiler + Core Animation/Metal: одинаковые Nexus/Warp window size, PTY rows/cols, font, line height и refresh rate; release/profile build, **без** `NEXUS_SEMANTIC_PAINT_TRACE`. Target sustained CPU — ориентир `<= ~1.3× Warp`, без ухудшения frame pacing/input latency.
9. Проверить search/selection/OSC8/rich fallback, resize, alternate screen/TUI и scroll while live output after single-scene change.
10. Проверить zoom 80/100/125%: direct terminal scene должна оставаться горизонтально выровнена с GPUI block padding.

## Известные ограничения

- Native Rust build/fmt/check/Clippy/tests не выполнялись на packaging-host из-за отсутствия toolchain.
- macOS GPUI, Core Animation/Metal и реальный CPU comparison не могут быть проверены на Linux host.
- User-reported exact Python/Rich workload остаётся обязательным acceptance fixture; synthetic fixture не заменяет реальную программу.
- `ListState` cumulative-height replacement сознательно не реализован без target Instruments proof, как требует research plan.
- Четыре Hack `.ttf` из iteration 113 остаются нулевыми replacement slots и не регистрируются как fonts.
- `scripts/check.sh` имеет независимый исторический iteration-79 `.gitignore`/training-corpora debt.
- `current` не продвигается до native + target runtime/performance gates.

## Что важно для следующей итерации

- Сначала прислать target-Mac `cargo check/clippy/test` diagnostics iteration 115, если они появятся; не обходить lint/API errors broad `allow`-ами.
- Приложить два target profiler captures: Rich redraw и 100k cold-scroll, плюс matching Warp captures с одинаковой geometry.
- Решение о custom cumulative-height viewport принимать только по stack evidence. Если `ListState` после iteration 115 не dominant, не переписывать scroll model.
- Если direct terminal scene всё ещё остаётся CPU-hot, следующий шаг — audit доступного pinned GPUI low-level batching/atlas submission, а не per-cell component tree или отдельный Metal renderer без измерений.
