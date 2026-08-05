# Nexus Terminal — отчёт по итерации 51

## Статус: PARTIAL

Изменения итерации реализованы, а все доступные dependency-free проверки прошли. Статус остаётся `PARTIAL`, потому что в среде отсутствует Rust toolchain и macOS GPUI runtime: `cargo fmt`, `cargo check`, `cargo clippy`, `cargo test` и запуск приложения завершились с `cargo: command not found` (exit 127). Фактическое снижение CPU и визуальное совпадение composer необходимо подтвердить на целевой macOS-машине.

## Что сделано

### Диагностика регрессии iteration 50

- Разобран `report50log.md`: найдено 37 performance samples, из них 10 интервалов имели не менее 50 render samples/с при `snapshot_updates=0` и `snapshot_repaints=0`.
- В стабильных интервалах наблюдалось до 300 renders за 5 секунд, до 1 343 resident cache items и нулевые cache evictions. Измеряемое тело `PaneView::render` оставалось около 0,04–0,07 мс, поэтому PTY, model sync и подготовка новых virtual items не объясняли постоянные 60 Hz wakeups.
- Установлены три независимых источника лишней работы iteration 50:
  1. бессрочный `Spinner` в surface выполняющейся команды заставлял окно перерисовываться на частоте дисплея даже при полностью неподвижном сервере;
  2. `TimelineViewportPipeline::begin_frame` на каждом кадре полностью сканировал resident cache, хотя item count и модель не менялись;
  3. fast ANSI renderer на каждом scroll frame заново объединял все runs строки в `String` и `Vec<TextRun>`, затем передавал их в один aggregate `StyledText`; на целевой машине этот путь оказался хуже segmented renderer iteration 49.

### Event-driven viewport pipeline

- Сохранён GPUI `ListState` и bounded resident cache на 4 096 подготовленных virtual items.
- Стабильный `begin_frame` теперь выполняет только O(1) bookkeeping. Полное удаление невалидных элементов происходит при shrink модели, структурная инвалидация — от первого изменённого индекса, полный reset — при typography/structure change.
- Resident-limit eviction запускается только после cache miss и вставки сверх лимита, а не на каждом кадре.
- Добавлена телеметрия `viewport_cache_maintenance_passes`. На стабильной модели она должна оставаться нулевой независимо от количества paint frames.
- Добавлены regression tests, проверяющие отсутствие maintenance passes при неизменном item count и однократное pruning при shrink.

### Adaptive ANSI renderer

- Для обычных Loguru-подобных строк, использующих только foreground, bold и faint, восстановлен segmented fast path непосредственно из уже подготовленного `StyledLine`.
- В common path больше не создаются aggregate `String`, `Vec<TextRun>` и `StyledText` для каждой видимой строки на каждом scroll frame.
- Rich fallback сохранён для background, inverse, italic, underline и strike-through, поэтому терминальная семантика не урезана ради производительности.
- Selection, search, output targets, wrapping и block syntax по-прежнему используют существующий rich transcript path.
- Добавлены тесты выбора segmented path для обычных ANSI-логов и `StyledText` fallback для сложных decorations.

### Idle running command

- Удалён бессрочный animated spinner из UI выполняющейся команды; вместо него используется статическая status dot.
- Удалены `running_elapsed_seconds`, generation и секундный `Timer` task. Running surface обновляется только по lifecycle events, PTY snapshots, вводу, focus и scroll.
- Startup и конечные loading overlays не изменены: их spinners остаются, потому что они не являются бессрочным idle state.
- Устранено предупреждение `unused import: CommandValidityState`: импорт ограничен `#[cfg(test)]`.

### Semantic path coloring в composer

- Existing paths больше не передаются в `DiagnosticSet`; поэтому gpui-component не рисует синюю волнистую линию.
- Для каждого pane регистрируется уникальная Bash/Zsh-compatible Tree-sitter language configuration `nexus-shell-<session-id>`.
- Асинхронный path service остаётся источником истины. Только `ExistingFile`, `ExistingDirectory`, `ExistingExecutable` и `ExistingSymlink` преобразуются в exact Tree-sitter captures `@string.special`.
- `string.special` отображается приглушённо-зелёным `#7bad9b`, как в предоставленном Warp reference. Missing paths не окрашиваются.
- Highlighter reset выполняется только при изменении подтверждённого набора path tokens. Пока новая проверка ожидается, предыдущий exact query остаётся установленным: изменённый token перестаёт совпадать сам, а неизменный не вызывает двойной parser reset на каждом нажатии.
- Path tokens с control characters исключаются, а backslash/quote безопасно экранируются для Tree-sitter query.
- Один `InputState` продолжает владеть текстом, cursor, selection, IME, wrapping и execution; overlay-дублирование editor не добавлялось.

## Изменённые/новые файлы

- `BUILD_AND_VALIDATION_NOTE.md` → добавлены обязательные native gates и краткое описание event-driven render/path architecture iteration 51.
- `CHANGELOG.md` → добавлена версия 0.3.51.
- `crates/nexus-app/src/main.rs` → capture `string.special` изменён на приглушённо-зелёный `#7bad9b`.
- `crates/nexus-ui/src/pane.rs` → event-driven viewport maintenance, adaptive ANSI renderer, статический running status, удаление running timer, semantic Tree-sitter path captures, новая telemetry и regression tests.
- `docs/ITERATION_51_EVENT_DRIVEN_RENDER_SEMANTIC_PATHS_2026-08-04.md` → диагностика, архитектура, source references и macOS acceptance procedure.
- `docs/superpowers/plans/2026-08-04-iteration-51-render-idle-and-semantic-paths.md` → выполненный implementation plan.
- `docs/iteration_reports/nexus-terminal-iteration-51-report.md` → копия отчёта внутри репозитория.
- `scripts/static-validate.py` → legacy running-command contract обновлён на event-driven surface без timer state.
- `scripts/validate-iteration-50.py` → исторический changelog contract сделан совместимым с последующими версиями.
- `scripts/validate-iteration-51.py` → новый dependency-free контракт cache, renderer, running surface и semantic paths.
- `MANIFEST.sha256` → пересоздаётся по финальному дереву перед упаковкой.

## Архитектурные решения, важные для следующих итераций

- Frame rate не ограничивается искусственно. Оптимизация устраняет причины invalidation и работу на кадр, а не снижает отзывчивость.
- GPUI `ListState` остаётся владельцем variable-height layout/materialization. Подготовленный model cache и живые GPUI element trees не смешиваются.
- Resident cache не должен снова сканироваться из `begin_frame` при стабильном item count. Shrink, splice, typography reset и over-limit insert являются событиями обслуживания.
- Меньшее количество GPUI nodes не считается автоматически более быстрым. Для обычных ANSI logs целевая телеметрия показала регрессию aggregate `StyledText`; поэтому renderer capability-gated и основан на реальной стоимости конкретной семантики.
- Сложные ANSI decorations не деградируют: они сохраняют `TextRun` fallback.
- Бессрочные состояния не должны содержать animations или periodic UI timers. Progress animation допустима только для ограниченной по времени операции.
- Valid path — semantic token, а не diagnostic. Diagnostics нельзя возвращать для существующих путей, иначе снова появится underline/popover.
- Bash Tree-sitter config клонируется и регистрируется под стабильным per-pane name; новый parser создаётся только при изменении набора подтверждённых tokens.
- Архитектура Warp использовалась только как ориентир: viewport начинается с позиции, найденной по накопленной высоте, и ограничивает обход видимым диапазоном/overhang. Код Warp не копировался.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Workspace static validation прошла. |
| `for n in $(seq 43 51); do python3 "scripts/validate-iteration-$n.py"; done` | passed | Все актуальные contracts iterations 43–51 прошли. |
| `python3 -m py_compile scripts/*.py` | passed | Все Python validators синтаксически корректны; созданные `__pycache__` удалены до упаковки. |
| Python `tomllib` для `*.toml` | passed | Успешно разобрано 34 TOML-файла. |
| Лексическая проверка изменённых Rust-файлов | passed | Строки, комментарии и скобки сбалансированы; это не замена Rust compiler. |
| `cargo fmt --all -- --check` | failed | `bash: cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | failed | `bash: cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | failed | `bash: cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | failed | `bash: cargo: command not found`, exit 127. |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | failed | `bash: cargo: command not found`, exit 127. |
| Проверка `MANIFEST.sha256` | passed | Проверены SHA-256 для 338 файлов репозитория; manifest по принятому формату не хеширует себя. |
| `unzip -t nexus-terminal-iteration-51-result.zip` | passed | Ошибок сжатых данных не обнаружено. |
| Сверка ZIP с деревом по SHA-256 | passed | 339 файлов совпали по путям и SHA-256; build/cache/.git/.llm/log-артефакты отсутствуют. |

## Как собрать / запустить / проверить вручную

На macOS из корня репозитория:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Dependency-free checks:

```bash
python3 scripts/static-validate.py
for n in $(seq 43 51); do
  python3 "scripts/validate-iteration-$n.py"
done
```

Performance run:

```bash
RUST_LOG=nexus_ui::pane=info,nexus_terminal::projection=info cargo run -p nexus-app
```

1. Открыть тот же transcript на 1 500–2 000 virtual items и оставить окно без ввода. После warm-up проверить низкий idle CPU и `viewport_cache_maintenance_passes=0`.
2. Запустить сервер, который не печатает новые строки минимум 30 секунд. При `snapshot_updates=0` running state не должен удерживать примерно 300 renders за 5 секунд.
3. Пролистать большой Loguru-style transcript в обе стороны. Сравнить iteration 49, 50 и 51 на одной машине/окне. Проверить мгновенный response и CPU; ordinary rows теперь идут через segmented path.
4. Проверить строки с ANSI background, inverse, italic, underline и strike-through: их оформление должно сохраниться.
5. Протестировать transcript больше 4 096 items: cache ограничен, `viewport_cache_evictions` растёт, порядок/содержимое строк не меняются.
6. Ввести существующий absolute/relative путь, Unicode path, quoted path, symlink и executable path. Проверить приглушённо-зелёный foreground без underline.
7. Изменить token на missing path: он должен вернуться к обычной shell coloring.
8. Проверить cursor, selection, IME, autocomplete, history, command submit, SSH и classic fallback.

## Известные ограничения

- Rust formatter/compiler/Clippy/tests не запускались из-за отсутствия `cargo`; dependency-free checks не доказывают компилируемость.
- GPUI/AppKit/Metal и Activity Monitor недоступны, поэтому конкретный CPU percentage не заявляется до target-Mac run.
- Native measurement должен подтвердить, что static running surface действительно убрал idle display-rate paints и adaptive ANSI path вернул отзывчивость iteration 49 или лучше.
- Первое посещение строки всё ещё создаёт prepared virtual item; resident cache оптимизирует повторное использование, а не отменяет необходимую первоначальную подготовку.
- Истории больше 4 096 prepared items закономерно вытесняют старые строки.
- Exact semantic capture зависит от Bash Tree-sitter node, совпадающего с validated token; unusual shell constructs необходимо проверить вручную.
- Цветовое совпадение оценивается по предоставленному screenshot и зависит от display color profile.

## Что важно для следующей итерации

- В первую очередь выполнить полный Rust gate и исправить любые compile/clippy/test issues.
- Снять новый `report51log.md` отдельно для: idle empty shell, idle long-running server, continuous output, one-way scroll и repeated bidirectional scroll.
- В логах проверить `render_samples`, `snapshot_updates`, `viewport_cache_preparations`, `viewport_cache_evictions` и `viewport_cache_maintenance_passes` вместе с CPU.
- Если idle server всё ещё держит 60 Hz, снять Instruments signpost/Core Animation trace и найти оставшийся animation owner вне pane running surface.
- Если preparations/maintenance равны нулю, но scrolling CPU остаётся выше Warp, следующий profiler focus — GPUI layout/paint и text shaping materialized rows; не возвращаться к PTY cadence или FPS throttling без доказательств.
- Не увеличивать resident limit и не создавать full-history paint cache без измерения memory/latency.

## Контрольные суммы артефактов

- `nexus-terminal-iteration-51-result.zip`: `1d83689efff0a7b2726061c2bf2bc2fbc7404805538a2ebc64c5dd2b4d2eff14` (SHA-256).
