# Nexus Terminal — iteration 54 report

## Статус

**PARTIAL**

Кандидат репозитория подготовлен, dependency-free проверки и проверка целостности прошли. Нативная Rust-компиляция, `rustfmt`, Clippy, workspace tests и macOS/GPUI профилирование не выполнены: в среде нет `cargo`/`rustc`, а установка toolchain заблокирована DNS. Поэтому заявлять достигнутые CPU/FPS-метрики и переводить staging-срез в постоянный `current` некорректно.

## Входные материалы и их роль

- `archive_v53.zip` — **основной архив / источник истины** для итерации 54.
- `report53log.md` — **дополнительный материал**, runtime/performance trace с целевого Mac.
- `ch_roadmap_1-11.md` — **дополнительный материал**, продуктовые и performance gates.
- `docs/ITERATION_48...52...` внутри репозитория — история последних реализованных оптимизаций. Документ `ITERATION_53` в архиве отсутствует; номер 54 выбран по имени основного архива `v53` и текущему отчёту `report53log.md`.

Лог и архив являются соседними, но не побайтно одинаковыми срезами: в логе присутствует поле `viewport_direct_item_lookups`, которого нет в исходниках архива, тогда как архив уже содержит более новые счётчики bounded viewport cache. Изменения опираются только на общие для обоих срезов признаки.

## Диагноз и измеримая цель

В логе при 1 749 виртуальных строках GPUI материализует только 23–31 строку. Среднее время верхнеуровневого `PaneView::render` находится примерно в диапазоне 0,095–0,14 мс, model sync — около 0,001–0,002 мс, но первый подъём по scrollback ощущается вязким, а CPU при скролле достигает 50–60%. Повторный проход становится плавным.

Это исключает transcript/model synchronization как главный steady-state bottleneck и указывает на работу после построения дерева: layout, text shaping, glyph preparation и paint для впервые показанных строк. Дополнительно спокойные интервалы показывают периодические render samples при `snapshot_updates=0`; source trace выявил отдельные таймеры mascot и полного workspace topology signature.

Целевые показатели для проверки на том же Mac и том же fixture:

- первый подъём по истории без прогрессивной «вязкости»;
- повторный проход: не менее 90% shaped-cache hits внутри resident window;
- `shaped_cache_items <= 256` всегда;
- типичный `shape_average_ms < 0,20`, `shape_max_ms < 2`, расследовать значения `> 8`;
- scroll CPU ниже 35%, stretch target — 30% или меньше;
- idle CPU ниже 2% как промежуточная цель, roadmap gate — ниже 1% одного core;
- foreground non-output-heavy program ниже 8% как промежуточная цель;
- P95 input-to-paint не более 16,7 мс;
- P95 PTY-byte-to-frame не более 33 мс.

## Что сделано

### 1. Однопроходная геометрия terminal row

Hard-wrap ranges и решение «помещается ли строка в один terminal row» теперь вычисляются одним проходом по extended grapheme clusters. Сохранена семантика tab stops, explicit newlines, exact-width строк, wide emoji, modifiers, ZWJ/combining sequences и zero-width clusters. Холодная materialization больше не выполняет два почти одинаковых Unicode-width прохода.

### 2. Bounded cache готовых GPUI `ShapedLine`

В `TimelineViewportPipeline` добавлен второй cache:

- key: virtual item index;
- value: `Arc<gpui::ShapedLine>`;
- hard bound: тот же resident window максимум 256 элементов;
- invalidation: recenter, transcript shrink, `invalidate_from`, typography/structural reset.

На miss ANSI runs агрегируются в один `SharedString` и набор `TextRun`, после чего строка shape-ится ровно один раз через GPUI text system. Пустые строки остаются на проверенном rich path.

### 3. Прямой canvas paint для обычных строк

Обычная однострочная ANSI output-row больше не строит отдельный `Div` на каждый run и не пересоздаёт `StyledText` на кадр. Cached `ShapedLine` рисует background/decorations/glyphs непосредственно через GPUI `canvas`.

Rich renderer остаётся авторитетным для selection/copy mapping, block search, semantic output targets, hover, syntax highlighting, wrapped/multiline rows и small-block semantic enrichment. PTY, projection, snapshots, shell integration, alternate screen и input ownership не менялись.

### 4. Закрыт observability gap

В `pane performance sample` добавлены:

- `shaped_cache_items`;
- `shaped_cache_hits` / `misses` / `evictions`;
- `shape_samples`;
- `shape_average_ms`;
- `shape_max_ms`.

Это измеряет этап, не попадавший в старый `render_average_ms`.

### 5. Снижен периодический workspace overhead

- эффективная частота декоративного ASCII mascot ограничена 2 FPS вместо возможных 8–10 FPS;
- полный topology/persistence signature scan выполняется каждые 500 мс вместо 200 мс.

Это уменьшает timer wakeups на 60–75% без изменения cadence PTY/snapshot/scroll. Компромисс: workspace chrome и persisted topology могут увидеть семантическое изменение до 500 мс позже. Следующий корректный шаг — event-driven semantic revision + debounced persistence, а не возврат к более частому poll.

### 6. Regression coverage и документация

Добавлены unit-тесты для Unicode geometry, shaped-cache invalidation/bounds, same-window programmatic outliers и periodic refresh budget. Добавлены design, implementation plan, iteration note, static architecture validator и новые profiling instructions.

Входной ZIP не сохранил executable bits скриптов. Права `scripts/*.sh` и `scripts/*.py` нормализованы до executable; содержимое существующих скриптов не менялось.

## Изменённые и новые файлы

- `crates/nexus-ui/src/pane.rs` → однопроходная row geometry, bounded `ShapedLine` cache, canvas fast path, telemetry и regression tests.
- `crates/nexus-ui/src/workspace.rs` → mascot/topology refresh budget и тест его границ.
- `docs/ITERATION_54_COLD_SCROLL_SHAPED_ROW_CACHE_2026-08-05.md` → причины, архитектура, метрики, manual profiling и ограничения.
- `docs/superpowers/specs/2026-08-05-cold-scroll-shaped-row-cache-design.md` → design decision record итерации.
- `docs/superpowers/plans/2026-08-05-iteration-54-cold-scroll-shaped-row-cache.md` → выполненный implementation plan и оставшиеся target-Mac gates.
- `scripts/validate-iteration-54.py` → dependency-free architecture contracts для geometry/cache/paint/telemetry/periodic budget.
- `CHANGELOG.md` → запись `0.3.54`.
- `BUILD_AND_VALIDATION_NOTE.md` → актуальные ограничения среды и команды проверки.
- `MANIFEST.sha256` → пересобран для полного состояния репозитория, включая новые файлы.
- `scripts/*.sh`, `scripts/*.py` → восстановлен executable mode, потерянный входным ZIP; содержимое существующих файлов не изменено.

## Архитектурные решения для следующих итераций

1. **Cache хранит post-shape representation, а не ещё один transcript.** Authoritative data остаётся terminal projection; `ShapedLine` — disposable bounded render cache.
2. **Один cache lifetime на один viewport lifetime.** Логические items и shaped rows invalidated совместно, чтобы index-key не мог пережить структурный splice.
3. **Direct paint только для capability-safe строк.** Интерактивные и семантически обогащённые строки не переводятся на урезанный renderer.
4. **Не добавлять speculative unbounded prefetch.** Сначала измерить `shape_max_ms`; pre-shaping допустим только directional, bounded, cancellable и с backpressure.
5. **Не увеличивать resident window ради warm-scroll.** Hard bound 256 является memory/CPU invariant.
6. **Периодический topology scan — временный остаток.** При заметном idle CPU заменить его pane-level semantic revision events и одним debounced persistence worker; не подписывать workspace на каждый hover/scroll notify с полным hash.
7. **Код Warp не переносился.** Использованы только независимо реализованные архитектурные идеи: retained/recycled render data и низкоуровневый GPU-oriented paint. Основные references: официальный Warp repository/`warp-ui` и GPUI 0.2.2 `canvas`, `WindowTextSystem::shape_line`, `ShapedLine::paint`.

## Проверки

| Команда / проверка | Результат | Причина / детали |
|---|---|---|
| `python3 -m py_compile scripts/static-validate.py scripts/validate-iteration-54.py` | passed | Python validators синтаксически корректны. |
| `python3 scripts/static-validate.py` | passed | 350 файлов; TOML/plist/local-dependency/source delimiter/shell/package contracts прошли. Первый запуск выявил потерянные ZIP executable bits; после восстановления final run passed. |
| `python3 scripts/validate-iteration-54.py` | passed | 11/11 architecture contracts passed. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax valid. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` отсутствует в packaging environment. |
| `sha256sum -c MANIFEST.sha256` | passed | 349/349 repository entries verified. |
| Build/cache/secret packaging scan | passed | Нет `target/build/dist/node_modules/__pycache__`, `.env`/key files, private-key markers и symlinks. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found` (exit 127). |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found` (exit 127). |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found` (exit 127). |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found` (exit 127). |
| Rust toolchain bootstrap | failed | `curl: (6) Could not resolve host: sh.rustup.rs`. |
| macOS GPUI runtime / Instruments | not-run | Packaging host — Debian Linux, без macOS window/runtime/profiler. |
| `unzip -t nexus-terminal-iteration-54-result.zip` и повторные проверки после extraction | passed | 433 ZIP entries; compressed data без ошибок; extracted tree повторно прошёл static validator, iteration-54 validator и 349/349 manifest hashes. |

## Как собрать, запустить и проверить вручную

### Быстрые статические проверки

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-54.py
sha256sum -c MANIFEST.sha256
```

### Обязательные Rust gates на target Mac

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

### Сборка и запуск

```bash
cargo build -p nexus-app --release
RUST_LOG=nexus=info cargo run -p nexus-app
```

Release binary:

```bash
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

### Ручной performance fixture

1. Запустить новый процесс приложения и восстановить/создать не менее 1 700 ANSI output rows.
2. Использовать те же font/size, окно и PTY geometry, что в исходном сравнении (в логе около 153 × 37).
3. Снять 30 секунд idle CPU.
4. Одним непрерывным движением пройти от tail к самым старым строкам; записать CPU, frame hitches и `pane performance sample`.
5. Пройти обратно и повторить ещё два раза.
6. Запустить тот же foreground program, что использовался при сравнении с Warp, и снять 30 секунд.
7. Проверить: `shaped_cache_items <= 256`; cold misses растут только на новых строках; повторные движения внутри resident window в основном hits.
8. Открыть search, начать selection, hover/click output target и сузить окно до wrap; убедиться, что включается rich path и поведение не изменилось.
9. Проверить `vim`, `less`, `htop`/аналог, inline passthrough и alternate screen.
10. В Instruments Time Profiler сравнить GPUI text shaping/layout/glyph atlas/paint и Nexus timeline callbacks между первым и повторным проходом.

Рекомендуемый запуск Time Profiler после release build:

```bash
xcrun xctrace record --template 'Time Profiler' --launch -- ./target/release/nexus-terminal
```

## Известные ограничения

- Изменения не скомпилированы в этой среде; возможные type/API/rustfmt/Clippy ошибки должны быть исключены target-Mac gates.
- Фактическое снижение CPU/FPS не измерено; приведены acceptance targets, а не заявленные результаты.
- Первый shape miss всё ещё синхронный на UI thread. Background pre-shape не добавлен без доказательства, что `shape_max_ms` остаётся существенным.
- Full topology signature остаётся timer-based на 2 Hz. Это дешевле исходного 5 Hz, но не является конечной event-driven архитектурой.
- Mascot FPS cap изменяет декоративную плавность, но не состояние/семантику.
- `current/` в постоянной ФС не обновлён, поскольку обязательные native checks не пройдены; candidate сохранён в staging и упакован отдельно.

## Что важно для следующей итерации

1. Сначала выполнить все Rust gates и исправить только реальные compiler/Clippy findings.
2. Снять идентичные cold/warm scroll profiles до/после и сохранить новые performance logs.
3. По telemetry решить следующий шаг:
   - высокий `shape_max_ms` → bounded directional pre-shaping;
   - shaping дешёвый, но layout/paint горячий → custom retained terminal row element / glyph atlas analysis;
   - idle CPU выше цели → event-driven topology revision + debounced single persistence worker;
   - running CPU выше цели → отделить mascot/workspace renders от terminal snapshot/paint stacks.
4. Не увеличивать cache limit и не возвращать frequent polling как способ скрыть cold latency.
5. После успешных native gates и manual compatibility matrix продвинуть candidate в `/workspace/projects/nexus-terminal/current/`.
