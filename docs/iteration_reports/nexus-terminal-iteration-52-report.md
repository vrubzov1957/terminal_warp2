# Nexus Terminal — отчёт по итерации 52

## Статус: PARTIAL

Изменения итерации реализованы, а все доступные dependency-free проверки и проверки целостности исходного дерева прошли. Статус остаётся `PARTIAL`, потому что в среде отсутствуют `cargo`, `rustc`, `rustfmt` и macOS GPUI/AppKit/Metal runtime. Поэтому нативные Rust gates и фактическое измерение CPU/latency должны быть выполнены на целевой macOS-машине до признания итерации `SUCCESS`.

## Что сделано

### Диагностика CPU-регрессии iterations 50–51

- Разобран `report51logs.md`: в 11 samples transcript содержит 1 693 virtual items, но GPUI материализует только 23–35 элементов. Это подтверждает, что базовая list virtualization работает.
- При прокрутке resident preparation cache последовательно вырос с 150 до 723, 986, 1 237, 1 421, 1 468 и затем до всех 1 693 элементов. Во всех samples `viewport_cache_evictions=0` и `viewport_cache_maintenance_passes=0`.
- Найдено девять интервалов с нулевыми `snapshot_updates`/`snapshot_repaints`, но со 125–285 pane renders примерно за пять секунд. То есть высокая scroll-нагрузка находится в materialization/layout/text paint path, а не в поступлении PTY snapshots.
- В `nexus-session` найден независимый источник idle CPU: каждая сессия создавала отдельный `nexus-snapshot-tick` thread и будила projection worker каждые 8 мс, даже когда PTY не выдавал данные, команд в control channel не было и snapshot не был dirty.
- Разобран `report51comp.md`; подтверждены две ошибки компиляции в `pane.rs` и три production dead-code warning.

### Event-driven semantic projection

- Полностью удалены `SNAPSHOT_INTERVAL`, `spawn_snapshot_tick`, cadence channel и `WorkerMessage::SnapshotTick`.
- Projection worker теперь рассчитывает только реальные deadlines:
  - shell-integration fallback timeout;
  - confirmation timeout для отправленной, но ещё не подтверждённой команды;
  - adaptive snapshot-publication interval, только когда projection действительно dirty.
- При наличии deadline используется `flume::Selector::wait_timeout` с самым ранним сроком. Если deadlines отсутствуют, worker блокируется на PTY/control receivers через `Selector::wait` без polling.
- Critical lifecycle/shell updates по-прежнему публикуются сразу; непрерывный output сохраняет существующие adaptive publication intervals 32/64/125/250 мс. FPS UI искусственно не ограничивается.
- Удалён один постоянный OS thread на каждую terminal session и постоянные 125 selector wakeups/с на idle-сессию.
- Добавлены regression tests для indefinite blocking без deadline, выбора ближайшего deadline и adaptive snapshot intervals.

### Строго ограниченный viewport preparation cache

- Transcript-sized resident cache iterations 50–51 заменён на фиксированное окно максимум 256 virtual items.
- Окно строится вокруг реально materialized GPUI range и использует:
  - 64 элемента margin;
  - 24 элемента inner guard;
  - hysteresis: recentering только при пересечении guard, model shrink или emergency overflow;
  - немедленное удаление prepared rows вне нового окна.
- Stable viewport не выполняет повторное cache maintenance на каждом кадре.
- Большой jump или последовательный проход по transcript больше не может оставить весь transcript в resident cache.
- GPUI overdraw уменьшен с четырёх terminal rows до двух, чтобы сократить shaping/layout невидимых строк без снижения scroll FPS.
- Добавлены tests для стабильного guard window, shrink, recentering и прохода по 1 502 строкам с cache size `<= 256`.

### Нативная подсветка Bash/Zsh composer и existing path

- Когда подтверждённых path tokens нет, composer использует встроенный GPUI highlighter `bash`, поэтому command, subcommand, option и argument сохраняют обычные Bash-цвета вместо общего серого/белого foreground.
- Для подтверждённых существующих file/directory/executable/symlink создаётся pane-specific копия Bash `LanguageConfig`.
- Exact `@string.special` predicates добавляются только для leaf nodes `word`, `raw_string` и `string`.
- Удалён wildcard capture `((_) ...)`, который мог захватывать enclosing Bash nodes и перекрашивать всю команду.
- Existing path получает приглушённо-зелёный `string.special`; missing path остаётся с обычной Bash-подсветкой.
- Diagnostics для path validation остаются пустыми, поэтому волнистое подчёркивание не возвращается.
- Добавлены tests на built-in Bash fallback, exact leaf captures и запрет wildcard query.

### Исправления компиляции и warnings

- `enhance_composer` использует scoped mutable reborrow `&mut *window`; closure больше не перемещает исходный `window` перед `subscribe_composer`.
- Все ветви placeholder для disabled composer возвращают один тип `&'static str`, совместимый с `running_command_status()`.
- Test-only helpers `cache_maintenance_passes`, `command_decoration_is_direct` и `byte_range_to_input_positions` помечены `#[cfg(test)]`, поэтому production library не должна выдавать указанные dead-code warnings, а тестовый API сохранён.
- Поле `show_syntax_selector` не дублировалось: оно уже существует в domain config. При старом E0609 на целевой машине требуется очистить stale package fingerprint, а не менять schema.

## Изменённые/новые файлы

- `BUILD_AND_VALIDATION_NOTE.md` → добавлена сводка iteration 52 и обязательные target-Mac gates.
- `CHANGELOG.md` → добавлена версия 0.3.52.
- `crates/nexus-session/src/session.rs` → event-driven projection selector, удаление 8 ms cadence thread и новые deadline tests.
- `crates/nexus-ui/src/pane.rs` → bounded viewport window, уменьшенный overdraw, Bash fallback/exact path query, compile fixes и regression tests.
- `docs/ITERATION_52_EVENT_DRIVEN_PROJECTION_BOUNDED_VIEWPORT_INPUT_COLORS_2026-08-04.md` → evidence, архитектура и manual acceptance procedure.
- `docs/superpowers/plans/2026-08-04-iteration-52-event-driven-projection.md` → выполненный implementation plan.
- `docs/iteration_reports/nexus-terminal-iteration-52-report.md` → копия этого отчёта внутри репозитория.
- `scripts/validate-iteration-50.py` → исторический контракт сделан совместимым с последующей bounded-window архитектурой.
- `scripts/validate-iteration-51.py` → исторический контракт принимает superseding iteration-52 cache tests/changelog.
- `scripts/validate-iteration-52.py` → dependency-free contracts event-driven projection, bounded cache, input highlighting и compile fixes.
- `MANIFEST.sha256` → пересоздан по финальному дереву репозитория.

## Архитектурные решения, важные для следующих итераций

- Projection worker не должен иметь постоянный cadence. Wakeup допустим только от PTY/control event или конкретного текущего deadline.
- Snapshot coalescing остаётся adaptive и применяется только после фактического изменения projection. Это не FPS throttling и не polling.
- GPUI `ListState` остаётся владельцем variable-height viewport/layout. Nexus cache хранит только подготовленные model items в небольшом окне и не превращается в full-history render cache.
- Cache maintenance выполняется по событиям и с guard-band hysteresis; stable frame не должен сканировать resident storage.
- Увеличивать cache limit для «плавности» нельзя без профилирования: trace показал, что полный resident transcript не уменьшил CPU и ухудшил memory locality.
- InputState остаётся единственным владельцем draft/cursor/selection/IME. Semantic path color добавляется поверх полной Bash query, а не заменяет её и не моделируется как diagnostic.
- Код Warp использовался только как архитектурный ориентир; AGPL-код не копировался.
- Конкретное снижение CPU не заявляется до одинакового Instruments/Activity Monitor прогона на целевой машине.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Static workspace validation прошла; 343 source files проверены. |
| `for n in $(seq 43 52); do python3 "scripts/validate-iteration-$n.py"; done` | passed | Все актуальные contracts iterations 43–52 прошли. |
| `python3 -m compileall -q scripts` | passed | Python validators синтаксически корректны; `__pycache__` удалён до упаковки. |
| Python `tomllib` для `*.toml` | passed | Успешно разобрано 34 TOML-файла. |
| Лексическая проверка изменённых Rust-файлов | passed | Строки, комментарии и delimiters сбалансированы; это не замена Rust compiler. |
| Анализ `report51logs.md` | passed | Подтверждены 1 693 cached items при 23–35 materialized, нулевые evictions и девять high-render/no-snapshot интервалов. |
| `cargo fmt --all -- --check` | not-run | `bash: line 1: cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | not-run | `bash: line 1: cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `bash: line 1: cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | not-run | `bash: line 1: cargo: command not found`, exit 127. |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | not-run | Среда не содержит Cargo и macOS GPUI runtime. |
| Проверка `MANIFEST.sha256` | passed | Все перечисленные source files совпали по SHA-256; manifest не хеширует себя. |
| `unzip -t nexus-terminal-iteration-52-result.zip` | passed | Ошибок сжатых данных не обнаружено. |
| Сверка ZIP с source tree по SHA-256 | passed | Все упакованные пути и содержимое совпали; build/cache/.git/.llm/входные логи отсутствуют. |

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

Если старая incremental build ошибочно сообщает об отсутствующем `show_syntax_selector`:

```bash
touch crates/nexus-domain/src/config.rs
cargo clean -p nexus-domain
cargo check --workspace --all-targets --all-features
```

Dependency-free проверки:

```bash
python3 scripts/static-validate.py
for n in $(seq 43 52); do
  python3 "scripts/validate-iteration-$n.py"
done
```

Performance run:

```bash
RUST_LOG=nexus_ui::pane=info,nexus_session::session=info,nexus_terminal::projection=info \
  cargo run -p nexus-app
```

Ручная приёмка:

1. Открыть длинный transcript и оставить terminal полностью idle минимум 60 секунд. Проверить обычный idle CPU.
2. Запустить server, дождаться отсутствия новых логов минимум 60 секунд. Projection thread не должен иметь 8 ms cadence; CPU должен вернуться близко к idle shell.
3. Пролистать тот же transcript на 1 500–2 000 строк в одну сторону и обратно. `viewport_cache_items` не должен приближаться к `virtual_items`; ожидаемый hard limit — 256.
4. Во время длинного прохода проверить рост `viewport_cache_evictions`; внутри небольшого стабильного диапазона `viewport_cache_maintenance_passes` не должен расти каждый frame.
5. Сравнить iteration 49, 51 и 52 на одинаковых window size, display refresh rate и font settings. Измерить CPU, frame time и input latency через Instruments, а не только визуально.
6. Ввести `uv run summaries /Users/user/Desktop/Валом/subtitles/ --modes ...`. Проверить раздельную Bash-подсветку tokens и приглушённо-зелёный цвет только существующего directory path без underline.
7. Изменить path на несуществующий и проверить возврат к обычной Bash-подсветке.
8. Проверить cursor, selection, IME, autocomplete, history, submit, SSH, classic fallback, ANSI backgrounds/inverse/underline и alternate screen.

## Известные ограничения

- Rust formatter/compiler/Clippy/tests не запускались из-за отсутствия toolchain; dependency-free checks не доказывают компилируемость.
- GPUI/AppKit/Metal и macOS Instruments недоступны, поэтому фактические CPU percentages и frame latency не измерены.
- Bounded cache уменьшает resident preparation и overdraw, но окончательная стоимость GPUI text shaping/paint должна быть подтверждена profiler trace на target Mac.
- Exact semantic path capture зависит от того, что Bash Tree-sitter представляет token как `word`, `raw_string` или `string`; command substitutions и другие сложные shell constructs требуют ручной проверки.
- Adaptive dirty-snapshot intervals сохранены; при непрерывном output CPU закономерно выше, чем у полностью idle server.

## Что важно для следующей итерации

- Сначала выполнить полный Rust gate и устранить любые compile/clippy/test failures до новых performance-изменений.
- Снять отдельные traces для idle shell, idle server, continuous output, one-way scroll и repeated bidirectional scroll.
- Добавить к trace thread-level samples для `nexus-projection-*`, GPUI main thread, text shaping и Metal submission; сравнивать одинаковые интервалы.
- В новом runtime log подтвердить: resident cache `<= 256`, evictions растут при traversal, projection worker не просыпается без events/deadlines.
- Если scroll CPU всё ещё существенно выше Warp при bounded cache и отсутствии projection polling, следующий доказательный шаг — low-level GPUI `Element` с persistent `ShapedLine`/paint cache для materialized rows. Не возвращать full-transcript cache и не снижать FPS без профиля.
