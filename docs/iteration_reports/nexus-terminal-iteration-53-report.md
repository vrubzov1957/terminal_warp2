# Nexus Terminal — отчёт по итерации 53

## Статус: PARTIAL

Архитектурная переработка cold-scroll hot path выполнена, dependency-free проверки и проверка целостности репозитория пройдены. Статус не может быть повышен до `SUCCESS`, потому что в среде выполнения отсутствуют `cargo`, `rustc`, `rustfmt`, Clippy и macOS GPUI/AppKit/Metal runtime; нативная компиляция, Rust-тесты и фактические измерения CPU/input latency на целевой машине не выполнялись.

## Что сделано

### 1. Устранена причина «вязкого» первого прохода по длинному transcript

Анализ `report52log.md` показал, что GPUI уже материализует ограниченный viewport: в активных scroll-интервалах одновременно существовало примерно 21–35 строк при 1 693–1 741 виртуальном элементе. Дополнительный Nexus-кэш при этом постоянно готовил и тут же удалял строки: за предоставленный лог зарегистрировано 17 580 preparations и 17 314 evictions; отдельные пятиисекундные интервалы доходили до 2 692 preparations и 2 755 evictions. При повторном посещении уже прогретых строк эти счётчики падали до нуля, что напрямую соответствовало наблюдаемому переходу от медленной первой прокрутки к плавной повторной.

Удалён второй слой кэширования virtual items поверх GPUI `ListState`. `TimelineViewportPipeline` теперь хранит только диапазоны, которые запросил GPUI, и выполняет прямой поиск элемента в модели. В scroll hot path больше нет `HashMap`, resident window, guard-band recentering, полного retain-сканирования, preparations и evictions.

### 2. Убраны повторные клонирования и расчёты строк при прокрутке

Для shared и live output добавлены стабильные `Arc`-ссылки на исходные `StyledLine`. Virtual item больше не клонирует всю строку при каждом запросе списка.

Рядом со строкой один раз сохраняется grapheme-aware ширина в terminal columns. Расчёт учитывает табуляцию, emoji, ZWJ-последовательности, combining marks и переносы строк. Live merge синхронно обновляет строку и её metadata при rewrite, append, truncate и удалении старых строк с начала очереди.

Создание plain text и hard-wrap ranges перенесено из общего viewport path в rich path. Эти данные теперь вычисляются только для selection, search, semantic targets, syntax mode, реального переноса или другого функционала, которому они действительно нужны.

### 3. Сокращена стоимость layout/paint обычных ANSI-логов

Обычная однострочная terminal output с foreground/bold/faint attributes рендерится одним GPUI `canvas`-элементом. Текст формируется через штатный `WindowTextSystem::shape_line`, после чего `ShapedLine::paint` рисует подготовленные runs напрямую.

Это исключает отдельный flex/layout child для каждого ANSI run и сохраняет штатные GPUI glyph/text caches. Строки с background, inverse, italic, underline или strikethrough остаются на проверенном `StyledText` fallback. Selection, search, semantic links, syntax mode и wrapped output продолжают использовать rich renderer.

### 4. Телеметрия приведена в соответствие новой архитектуре

Удалены устаревшие поля:

- `viewport_cache_items`;
- `viewport_cache_hits` / `viewport_cache_misses`;
- `viewport_cache_preparations`;
- `viewport_cache_evictions`;
- `viewport_cache_maintenance_passes`.

Добавлен `viewport_direct_item_lookups`. Сохраняются materialized/visible item counts, overdraw, render/model timings, snapshot updates/repaints и PTY geometry.

### 5. Добавлены регрессионные контракты и тесты

Добавлены проверки:

- direct viewport lookup без удержания строк;
- корректная инвалидация только наблюдавшихся диапазонов;
- стабильные shared/live line references;
- terminal-column metadata для tabs, emoji и multiline input;
- canvas fast path и rich ANSI fallback;
- отсутствие устаревшего `wrap_columns` state в virtual model;
- отсутствие eager plain-text/wrap allocation в list item callback.

Исторические validators итераций 48–52 обновлены только в местах, где новая cache-free архитектура является более строгой заменой прежних контрактов.

## Изменённые и новые файлы

- `crates/nexus-ui/src/pane.rs` → range-only viewport pipeline, stable line references, width metadata, lazy rich preparation, direct canvas paint, новая telemetry и regression tests.
- `scripts/validate-iteration-48.py` → принимает canvas renderer как более новый вариант direct ANSI fast path.
- `scripts/validate-iteration-49.py` → исторический viewport contract адаптирован к cache-free pipeline.
- `scripts/validate-iteration-50.py` → исторические prepared-cache/render contracts допускают более строгую замену итерации 53.
- `scripts/validate-iteration-51.py` → исторические maintenance/segmented-render contracts допускают direct lookup/canvas path.
- `scripts/validate-iteration-52.py` → bounded-cache contract допускает полное отсутствие второго кэша; changelog и test-only helper checks сделаны совместимыми с последующими итерациями.
- `scripts/validate-iteration-53.py` → новый dependency-free контракт архитектуры итерации 53.
- `docs/ITERATION_53_DIRECT_VIEWPORT_ROWS_AND_CANVAS_PAINT_2026-08-05.md` → архитектура, доказательства из performance log и target-macOS acceptance plan.
- `docs/superpowers/plans/2026-08-05-iteration-53-direct-viewport-rows.md` → выполненный implementation plan.
- `CHANGELOG.md` → запись `0.3.53`.
- `BUILD_AND_VALIDATION_NOTE.md` → нативные release gates и ограничения среды.
- `MANIFEST.sha256` → обновлённый manifest полного repository tree, 345 записей.

## Архитектурные решения, важные для следующих итераций

- GPUI `ListState` остаётся единственным владельцем variable-height virtualization, viewport и cumulative item geometry. Повторный Nexus-кэш virtual items возвращать не следует.
- Доступ к строке во время прокрутки должен быть прямым и не должен создавать persistent per-row state.
- Производные данные, не зависящие от viewport, вычисляются при входе/изменении строки в модели; expensive rich data вычисляются только по требованию функционала.
- Обычная terminal output использует low-node-count direct paint path; функционально сложные строки остаются на rich renderer.
- Не вводится искусственное ограничение FPS. Оптимизация направлена на уменьшение работы каждого кадра и числа лишних wakeups.
- Код Warp не копировался. Использована самостоятельная адаптация его архитектурных принципов к GPUI. Изучены `block_list_viewport.rs` и `block_list_element.rs` в публичном репозитории Warp, а также документированные GPUI 0.2.2 `canvas`, `WindowTextSystem::shape_line` и `ShapedLine::paint`.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 346 файлов; Rust delimiter/source sanity, assets, TOML/Plist/local dependency contracts прошли |
| `for n in $(seq 43 53); do python3 scripts/validate-iteration-$n.py; done` | passed | все контракты последних итераций 43–53 прошли |
| `PYTHONPYCACHEPREFIX=/tmp/nexus-pycache-iteration53 python3 -m py_compile scripts/*.py` | passed | все Python validators синтаксически корректны; кэши не включены в репозиторий |
| Python `tomllib` для всех `*.toml` | passed | 34 TOML-файла успешно разобраны |
| `sha256sum -c MANIFEST.sha256` | passed | 345/345 записей подтверждены |
| `unzip -t nexus-terminal-iteration-53-result.zip` | passed | ошибок в compressed data не обнаружено |
| сравнение repository tree и ZIP по путям/SHA-256 | passed | 346 файлов в дереве и 346 файлов в ZIP; missing/extra/mismatched = 0/0/0 |
| `cargo fmt --all -- --check` | not-run | `bash: cargo: command not found`, exit 127 |
| `cargo check --workspace --all-targets --all-features` | not-run | `bash: cargo: command not found`, exit 127 |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `bash: cargo: command not found`, exit 127 |
| `cargo test --workspace --all-features` | not-run | `bash: cargo: command not found`, exit 127 |
| GPUI/macOS manual performance run | not-run | в среде нет AppKit/Metal, Activity Monitor и Instruments |

## Как собрать, запустить и проверить вручную

Из корня репозитория:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Dependency-free проверки:

```bash
python3 scripts/static-validate.py
for n in $(seq 43 53); do python3 scripts/validate-iteration-$n.py; done
sha256sum -c MANIFEST.sha256
```

Ручная performance-проверка на macOS:

1. Открыть ту же сессию с 1 700+ строками и сразу после запуска быстро прокрутить от низа к верху.
2. Сравнить первый проход с повторным: не должно быть отдельной фазы «прогрева» или заметной вязкости.
3. Проверить, что новые логи содержат `viewport_direct_item_lookups`, но больше не содержат cache preparations/evictions/maintenance sawtooth.
4. Измерить fast-scroll CPU и frame pacing в Instruments на той же частоте дисплея, размере окна и transcript, что использовались для Warp.
5. Оставить серверную программу без нового output минимум на 60 секунд и измерить CPU, wakeups, snapshots и repaints.
6. Визуально проверить обычные и decorated ANSI rows, emoji, wrapped lines, selection, search, semantic links и block syntax modes.

## Известные ограничения

- Без нативной Rust-сборки нельзя доказать отсутствие compiler/Clippy regressions; dependency-free contracts не заменяют компилятор.
- Без запуска на целевой macOS нельзя подтвердить фактическое снижение 50–60% scroll CPU до уровня Warp или измерить input-to-frame latency.
- Canvas baseline, font fallback и color fidelity требуют визуальной проверки в Metal renderer.
- `viewport_direct_item_lookups` показывает число запросов GPUI, но для точной атрибуции оставшегося CPU всё ещё нужен Instruments Time Profiler/Core Animation trace.

## Что важно для следующей итерации

- Приложить новый performance log после iteration 53 и Instruments trace с отдельными stacks для layout, text shaping, paint и platform event handling.
- Главный критерий — одинаковая отзывчивость первого и повторного прохода, а не только средний CPU.
- Если direct pipeline устранит cold-scroll lag, но scroll CPU останется выше Warp, следующая оптимизация должна опираться на профиль: вероятные кандидаты — stable whole-line shaping keys/paint cache или специализированный GPUI terminal-row element, но только после доказательства конкретного hot stack.
- Возвращать prepared-row cache или снижать FPS без профиля нельзя.
