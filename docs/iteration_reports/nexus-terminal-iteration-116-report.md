# nexus-terminal — iteration 116 report

## Статус

**PARTIAL**

Исходный код iteration 116 реализован поверх актуального пользовательского `archive_v15.zip` и проходит доступные source/static/contract проверки. Статус не повышается до SUCCESS, потому что packaging-host не содержит Rust toolchain и не является целевым macOS-хостом: обязательные `cargo fmt/check/clippy/test/build` и matched Nexus-vs-Warp performance/visual acceptance здесь выполнить невозможно.

## Что сделано

- Устранено предупреждение `snapshot_dirty`: мёртвое присваивание в DEC 2026 watchdog-path удалено без изменения атомарности synchronized-output.
- Убраны transcript-size cadence tiers. Обычная terminal presentation публикация использует одну стабильную границу ~60 Hz (`16.667 ms`); producer updates внутри периода схлопываются, PTY/model mutation не замедляются sleep/throttle-логикой.
- Сохранён raw-byte DEC 2026 framer до `ProjectionEngine::advance`; добавлена/сохранена диагностика PTY reads, projection advances, synchronized frames/bytes/timeouts/capacity flushes, snapshot publications и frame-gate requested/emitted/coalesced.
- Для running Rich/progress output введена row-stable prepared-scene/cache модель: активная строка имеет собственную content revision и меняет только собственное source/paint представление, а не инвалидирует соседние строки через block-wide generation.
- `TimelineOutputMerge` теперь хранит ограниченный changed-row диапазон и корректно учитывает structural shrink/reset, чтобы удалённые строки тоже попадали в damage.
- Старые revisions активных строк физически удаляются из source/paint caches; при завершении блока active-row entries освобождаются до перехода к immutable completed/history caching.
- Completed/history output продолжает использовать bounded content-addressed immutable chunk cache; новая live-модель не создаёт второй terminal model.
- Text selection больше не переводит terminal output в отдельный rich-selection renderer. Выделение рисуется fixed-cell overlay в том же direct terminal scene с теми же origin/cell width/line height, что glyph/background/hit-test.
- Selection transcript материализуется лениво и переиспользуется в течение активного выделения; whole-block selection работающей программы остаётся запрещённым, text selection внутри неё разрешён.
- Централизована terminal glyph presentation policy: модель остаётся владельцем cell occupancy; для неоднозначного one-cell символа при emoji-shaped fallback выполняется renderer-only VS15 text-presentation retry. Явные VS16/ZWJ/wide sequences сохраняют emoji semantics.
- Dynamic glyph placement нормализовано к началу model-owned terminal cell, чтобы platform shaping не добавлял горизонтальный сдвиг и не менял column occupancy.
- Font discovery начинается до открытия picker, собирает кандидатов приватно и публикует snapshot атомарно. Picker больше не растёт по 1–2 шрифта и не двигает Settings layout.
- Font picker переведён в фиксированный overlay с собственным scroll-area, stable Loading state, search по уже опубликованному каталогу и keyboard ownership Escape/Up/Down/Enter.
- Добавлен фильтр очевидных symbol/icon/emoji-only families до conservative renderer width probes. Candidate labels рисуются UI-шрифтом, а не самим проверяемым terminal font.
- Реальный/доступный Hack сортируется первым; runtime fallback не сохраняется как ручная пользовательская настройка. Нулевые Hack placeholders из входного архива по-прежнему никогда не передаются renderer.
- Line height централизован: default `1.20`, допустимый диапазон `0.90..2.50`, ручной input с `.`/`,` decimal separator, finite validation, Enter/Blur commit, Escape restore, reset и clean `0.05` snapping (`1.17 + -> 1.20`, `1.17 - -> 1.15`).
- Workspace mascot clock замораживается при active running terminal job, чтобы workspace-wide periodic `notify` не попадал в sustained terminal-render budget.
- Сохранён один pane-level GPUI canvas как terminal paint boundary. Custom Metal renderer и замена GPUI `ListState` не вводились: research-документ оставляет такие изменения profiler-gated после row-damage/selection fixes.
- Добавлены deterministic glyph fixture, iteration-116 performance protocol с trace-off guard и source-contract validator.

## Изменённые/новые файлы

- `.llm/project.json` → iteration/source lineage, команды/ограничения и candidate metadata для 116.
- `.llm/decisions.md` → архитектурные решения iteration 116 для следующих итераций.
- `BUILD_AND_VALIDATION_NOTE.md` → актуальный validation note.
- `CHANGELOG.md` → changelog iteration 116.
- `crates/nexus-domain/src/config.rs` → единый line-height domain, parser/normalizer/step snapping и тесты.
- `crates/nexus-session/src/session.rs` → stable frame gate, DEC warning cleanup и projection/frame telemetry.
- `crates/nexus-ui/src/font_support.rs` → terminal text/emoji presentation policy и font-family usability policy.
- `crates/nexus-ui/src/lib.rs` → экспорт font-policy boundary.
- `crates/nexus-ui/src/pane.rs` → row-level live caching/damage, direct selection overlay, cell-origin glyph policy, cache retirement и render telemetry.
- `crates/nexus-ui/src/workspace.rs` → early/atomic font catalog, fixed overlay picker, line-height editor и active-job mascot suppression.
- `scripts/check.sh` → iteration-116 validator до native Rust gates.
- `scripts/validate-iteration-66.py` … `scripts/validate-iteration-71.py` → forward-compatible historical contracts для нового direct-selection/stable-frame механизма без ослабления их пользовательских инвариантов.
- `scripts/validate-iteration-113.py`, `scripts/validate-iteration-114.py`, `scripts/validate-iteration-115.py` → forward-compatible source contracts после superseding architecture 116.
- `scripts/validate-iteration-116.py` → новый source/architecture contract suite.
- `scripts/perf-iteration-116.sh` → matched Nexus/Warp performance protocol и запрет TRACE при CPU comparison.
- `tests/fixtures/terminal-glyphs-116.py` → deterministic plain/VS15/VS16/hourglass/adjacent/flag/ZWJ glyph fixture.
- `docs/ITERATION_116_TERMINAL_GEOMETRY_PERFORMANCE_2026-08-13.md` → implementation architecture note.
- `docs/iteration_reports/nexus-terminal-iteration-116-report.md` → этот отчёт.

## Архитектурные решения, важные для следующих итераций

- Terminal model, а не renderer/font fallback, остаётся единственным владельцем terminal cell occupancy.
- Selection — overlay над тем же direct terminal scene; выделение не имеет права переключать layout/shaping renderer.
- Mutable running output и immutable completed history используют разные cache policies: row-local live revisions против content-addressed completed chunks.
- Presentation cadence отделена от transcript size; CPU экономится damage/caching/coalescing, а не искусственным снижением Rich animation до 30–40 FPS.
- DEC 2026 по-прежнему буферизуется до projection, а не только до snapshot publication.
- Font catalog публикуется атомарно; picker не является владельцем discovery work и не участвует в Settings document flow.
- Hack считается bundled только если все четыре face payload реально непустые и успешно регистрируемые; имена файлов/placeholder manifest не считаются наличием шрифта.
- GPUI pane-level `canvas` и `ListState` сохраняются. Более низкоуровневый glyph batching или иной scroll owner допустимы только после Instruments evidence.
- Static overdraw остаётся малым bounded prefetch из iteration 115. Более глубокая velocity-specific ListState/overdraw замена — profiler follow-up, а не speculative rewrite.

## Проверки

- `git diff --check` → **passed**.
- `python3 scripts/static-validate.py` → **passed** (`1412 files`, до добавления финального manifest/release staging).
- `python3 scripts/validate-iteration-66.py` … `78.py` → **passed** для проверенного forward-compat диапазона.
- `python3 scripts/validate-iteration-108.py` … `116.py` → **passed**; iteration 113 `30/30`, 114 `24/24`, 115 `27/27`, 116 `26/26`.
- Python AST + JSON + TOML parsing → **passed** (`115` Python, `11` JSON, `42` TOML до финального release staging).
- `bash -n` для repository shell scripts → **passed** (`14` файлов).
- `./scripts/check.sh` → **failed** на historical iteration-79 baseline contract: `raw external corpora and training venv are ignored while release models are not`. Этот `.gitignore`/training-corpora debt уже присутствует во входном authoritative archive и не относится к renderer/font/selection scope 116; release staging исключает `.intent-data` независимо от baseline ignore policy.
- `cargo fmt --all -- --check` → **not-run / unavailable**, exit `127`: `cargo: command not found`.
- `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` → **not-run / unavailable**, exit `127`: `[nexus-semantic-input] cargo: command not found`.
- `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` → **not-run / unavailable**, exit `127`: `[nexus-semantic-input] cargo: command not found`.
- `./scripts/cargo-nexus.sh test --workspace --all-features` → **not-run / unavailable**, exit `127`: `[nexus-semantic-input] cargo: command not found`.
- `./scripts/cargo-nexus.sh build --release --workspace --all-features` → **not-run / unavailable**, exit `127`: `[nexus-semantic-input] cargo: command not found`.
- Matched macOS Instruments Nexus-vs-Warp profiling → **not-run**, packaging-host не macOS.

## Как собрать / запустить / проверить вручную

На целевом Mac из корня распакованного результата:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build --release --workspace --all-features
```

Обычный запуск — штатной repository-командой, указанной в `Justfile`/`.llm/project.json`. Diagnostic trace можно запускать отдельно, но не использовать его CPU как benchmark.

Для iteration-116 acceptance:

```bash
bash scripts/perf-iteration-116.sh
python3 tests/fixtures/terminal-glyphs-116.py
```

Проверить вручную:

- тот же Python Rich workload, что сравнивается с Warp, при отключённых semantic/glyph TRACE;
- стабильность frame pacing и CPU в matched geometry/font/line-height/power-mode;
- `⏩`, `⏩︎`, `⏩️`, hourglass, adjacent emoji, flag и ZWJ fixture — отсутствие лишних terminal columns/горизонтального дрейфа;
- drag-selection: glyph positions до/во время/после выделения идентичны, rich-selection fallback отсутствует;
- long 100k history cold/warm scroll без blank gaps и без cache growth;
- font picker: фиксированный overlay, один атомарный список, Settings rows не двигаются, symbol-only false positive отсутствует, Hack первый только если реально доступен;
- line-height: ручные `1.20`, `1,33`, invalid/NaN-like input, Escape, Blur, reset и off-grid +/-.

Performance targets из research-документа: sustained Rich CPU приблизительно `<= 1.3x Warp` на том же Mac/configuration, p95 input-to-paint `<= 16.7 ms` при нормальной нагрузке, p95 PTY-to-frame `<= 33 ms`, selection без renderer fallback и long-history cold/warm scroll без регрессии.

## Известные ограничения

- На packaging-host отсутствуют Rust compiler/toolchain и `zsh/just`; native compilation/lint/tests этой iteration не подтверждены локально.
- Matched target-macOS Instruments profile не выполнен, поэтому нельзя честно утверждать достижение CPU target только по source/static contracts.
- В authoritative `archive_v15.zip` все четыре `assets/fonts/hack/Hack-*.ttf` имеют размер `0` и manifest `payload_state = "placeholder"`. Runtime guard не регистрирует их; system-installed Hack остаётся доступным через catalog. Для реального bundled Hack нужно заменить все четыре файла проверенным единым upstream release и приложить требуемые license notices.
- В доступном GPUI boundary нет уже используемой fixed-pitch metadata API, поэтому system-font classification применяет conservative renderer width/character probes после symbol-family gate. Runtime visual acceptance на macOS остаётся обязательным.
- Historical iteration-79 `.gitignore`/training-corpora policy debt остаётся во входном archive; `.intent-data` исключена из deliverable независимо от него.
- Profiler-gated custom `ListState`, custom Metal renderer и speculative glyph batching не добавлялись.

## Что важно для следующей итерации

- Первый приоритет — прислать точный macOS compile/Clippy log, если новый source выявит API/type mismatch; исправлять по фактическим diagnostics, а не гадать.
- Провести один matched Instruments run Rich + selection + 100k cold/warm scroll с trace выключенным и сохранить counters iteration 116. Это определит, остался ли bottleneck в `paint_glyph/paint_emoji`, GPUI list/layout, cache preparation или frame publication.
- Если selection direct-frame ratio остаётся около 100% и геометрия стабильна, не возвращать rich-selection renderer.
- Если glyph submission остаётся главным CPU stack после row-damage, исследовать batch/shaped-run API внутри текущего pane canvas; custom Metal только при отдельном profiler proof.
- Если cold/warm scrolling всё ещё выше target и Instruments показывает ListState/overdraw materialization, тогда отдельно вводить velocity-aware prefetch без замены terminal model.
- Для bundled Hack заменить четыре placeholders реальными совместимыми face-файлами перед release validation.
