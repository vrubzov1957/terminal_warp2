# nexus-terminal — итерация 48

## Статус: PARTIAL

Код подготовлен на основе актуального `current` после итерации 47. Новый основной или альтернативный архив репозитория в этой итерации не передавался.

Роли дополнительных материалов:

- `render-47.md` — фактическая telemetry semantic projection и GPUI pane во время длительного Loguru/TUI-вывода;
- `current-47-1.png` — текущее отображение ANSI-цветов Nexus;
- `warp-47-2.png` — референс Warp для той же Loguru-программы.

Статус PARTIAL обусловлен отсутствием Rust toolchain и macOS GPUI/Metal runtime в рабочей среде. Статические и структурные проверки пройдены, но нативная компиляция, фактическое снижение CPU и визуальная проверка должны быть подтверждены на целевом Mac.

## Что сделано

### Диагностика оставшейся нагрузки

`render-47.md` показывает, что после исправления скрытого `TerminalView` idle-путь уже не является горячим: в спокойных интервалах pane перестраивался примерно 5–9 раз за пять секунд. Во время постоянного progress/log output частота снова выходила на 298–301 `render_samples` за пять секунд, то есть практически ровно 60 Hz.

При этом:

- медианная частота pane render по зарегистрированным интервалам — около `57.1 Hz`;
- максимум — около `60.0 Hz`;
- собственное время тела `PaneView::render` обычно составляло лишь `0.03–0.10 ms`;
- синхронизация виртуальной модели обычно занимала `0.001–0.003 ms`.

Следовательно, основной остаточный расход создавался не хранением истории и не merge виртуальной модели, а слишком частым пробуждением GPUI с последующими text shaping/layout/paint. Small live output всё ещё публиковался semantic projection каждые 16 ms — на частоте дисплея.

### Frame budget для semantic snapshots

- Период обычной публикации small live output изменён с `16 ms` на `32 ms`.
- Для medium output период изменён с `50 ms` на `64 ms`.
- Large/huge интервалы `125/250 ms` сохранены.
- Prompt, block lifecycle, mode, interrupt и прочие critical transitions по-прежнему публикуются немедленно через существующий critical-dirty path.
- PTY bytes, parser и transcript retention продолжают принимать полный поток; ограничивается только частота видимой публикации snapshot.

Целевой результат — около 30 визуальных обновлений в секунду для плавного progress UI вместо постоянных 60 полных GPUI rebuild/paint циклов.

### Подавление repaint невидимого live tail

Ordered snapshots по-прежнему принимаются и сливаются в виртуальную модель без потери строк. Когда пользователь прокрутил историю выше активного хвоста, чистое обновление нижнего running block больше не вызывает явный `cx.notify()`.

Repaint остаётся обязательным при:

- изменении session/block lifecycle;
- смене active block, количества блоков, interaction mode или владельца foreground input;
- bootstrap transition;
- активном выделении или поиске;
- нахождении viewport у live tail.

Добавлены telemetry-поля `snapshot_updates` и `snapshot_repaints`. На следующем target-Mac прогоне они позволят отличить полученные ordered updates от обновлений, реально разбудивших pane.

### Быстрый renderer строк больших логов

Для completed/running blocks с большим обычным ANSI-выводом добавлен capability-gated fast path. Если строка:

- помещается в один terminal row;
- не участвует в selection/search;
- не требует bounded link/IP enrichment;
- использует режим `text` без syntax presentation;
- не имеет активного hovered output target,

то она отображается непосредственно из уже готовых `StyledRun`.

Fast path не выполняет для каждой видимой строки повторно:

- сборку plain-text копии;
- вычисление hard-wrap ranges;
- slicing styled runs;
- построение selection/target/IP/syntax breakpoints;
- повторный поиск стиля для каждого сегмента.

Сохраняются program-owned foreground/background, inverse, bold и faint. Run-элементы запрещено сжимать и переносить внутри уже проверенной terminal row. При любой интерактивной функции или реальном переносе автоматически используется прежний rich path.

Количество удерживаемых строк не уменьшено: retention остаётся 100 000 logical lines, list остаётся viewport-virtualized.

### Статусная точка вкладки

Левая red/green lifecycle-точка теперь скрывается, пока существует реальный foreground command. Поэтому во время новой работающей команды не показывается результат предыдущей команды. После завершения появляется результат уже текущего блока. Connection progress/spinner при установке сессии не удалён.

### Warning cleanup

Удалена неиспользуемая production-функция `block_status_needs_attention`, вызвавшая warning из `render-47.md`. Нужный тестовый predicate локализован внутри `#[cfg(test)]` helper; `#[allow(dead_code)]` не добавлялся.

### Warp-подобный Loguru color mapping

Сравнение пикселей приложенных screenshots показало:

- основной цвет соответствующих Loguru-полей в Nexus: `#7bad9b`;
- основной цвет тех же полей в Warp: `#17e1dc`.

Normal ANSI blue и cyan теперь синхронно отображаются как `#17e1dc`:

- в terminal-grid palette;
- в semantic transcript palette.

Normal green остаётся приглушённым `#7bad9b`, поэтому зелёные timestamps и ярко-бирюзовые module/function/DEBUG segments не сливаются в один цвет. Truecolor и indexed 256-color программы не переопределяются.

## Изменённые и новые файлы

- `crates/nexus-session/src/session.rs` → 32/64 ms semantic publication budget при немедленных critical snapshots.
- `crates/nexus-ui/src/pane.rs` → telemetry update/repaint, off-tail notify suppression, fast one-row ANSI renderer, удаление stale warning helper, regression test.
- `crates/nexus-ui/src/workspace.rs` → скрытие предыдущей lifecycle-точки при active foreground command.
- `crates/nexus-ui/src/theme.rs` → normal ANSI blue/cyan `#17e1dc` для terminal grid.
- `crates/nexus-terminal/src/transcript.rs` → тот же normal blue/cyan mapping для semantic transcript и обновлённый palette test.
- `scripts/static-validate.py` → актуализирован synchronized palette contract.
- `scripts/validate-iteration-44.py` → historical cadence contract приведён к superseding 64 ms medium budget.
- `scripts/validate-iteration-45.py` → historical adaptive cadence contract приведён к 32/64/125/250 ms.
- `scripts/validate-iteration-48.py` → новые статические контракты performance, tab state, warning cleanup и palette.
- `docs/ITERATION_48_SNAPSHOT_REPAINT_BUDGET_FAST_LOG_ROWS_2026-08-04.md` → архитектурное описание и manual acceptance.
- `docs/IMPLEMENTATION_STATUS.md` → актуальный render/runtime status.
- `CHANGELOG.md` → запись `0.3.48`.
- `MANIFEST.sha256` → пересчитан для полного результата.

Новых внешних зависимостей нет.

## Архитектурные решения, важные для следующих итераций

- Retention и число доступных строк не используются как средство снижения CPU.
- PTY ingest, semantic parsing и visible snapshot publication имеют разные cadence; замедлять приём bytes нельзя.
- Critical lifecycle transitions не должны ждать frame budget.
- Когда live tail вне viewport, ordered data необходимо принять и слить, но не требуется перерисовывать невидимый участок.
- Fast rendering включается по отсутствию требуемых возможностей, а не глобальным отключением selection/search/links/syntax.
- Terminal-grid и semantic-transcript ANSI palettes должны изменяться синхронно.
- Если после этой итерации scroll CPU останется высоким, следующий шаг — Instruments Time Profiler и кэширование/переиспользование shaped visible rows, а не line cap.

## Проверки

- `python3 scripts/static-validate.py` → **passed**, 287 файлов.
- `python3 scripts/validate-iteration-33.py` … `python3 scripts/validate-iteration-48.py` → **passed**.
- `python3 -m py_compile scripts/*.py` → **passed**; созданный `__pycache__` удалён до упаковки.
- `find scripts -type f -name '*.sh' -print0 | xargs -0 -r -n1 bash -n` → **passed**.
- Поиск production-кода на `block_status_needs_attention`, старые `16 ms` cadence marker и удалённое `unread_output` → **passed**.
- `sha256sum -c MANIFEST.sha256` → **passed** после пересчёта manifest (286 файлов репозитория, сам manifest исключён из самопроверки).
- `unzip -t nexus-terminal-iteration-48-result.zip` → **passed**; CRC ошибок нет.
- Повторная `sha256sum -c MANIFEST.sha256` после распаковки ZIP → **passed**.
- Проверка ZIP на `target/build/dist/node_modules/__pycache__`, `*.pyc`, `.env`, ключи и agent logs → **passed**, запрещённых путей нет.
- `cargo fmt --all -- --check` → **not-run**: `bash: cargo: command not found`.
- `cargo check --workspace --all-targets --all-features` → **not-run**: `bash: cargo: command not found`.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` → **not-run**: `bash: cargo: command not found`.
- `cargo test --workspace --all-features` → **not-run**: `bash: cargo: command not found`.
- `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` → **not-run**: Rust toolchain и целевой macOS GPUI/Metal runtime отсутствуют.

## Как собрать / запустить / проверить вручную

На целевом Mac из корня распакованного репозитория:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Статические контракты и manifest:

```bash
python3 scripts/static-validate.py
for n in $(seq 33 48); do
  python3 "scripts/validate-iteration-$n.py"
done
sha256sum -c MANIFEST.sha256
```

Performance run:

```bash
RUST_LOG=nexus=info,nexus_session=info,nexus_ui=info \
  cargo run -p nexus-app 2>&1 | tee render-48.md
```

Ручная проверка:

1. Запустить ту же Python/Loguru summarizer программу у live tail. Ожидается примерно 150–170 `render_samples` за пять секунд вместо стабильных 298–301 при сохранении плавной анимации.
2. Быстро прокрутить большой блок вверх, пока программа продолжает работать. `snapshot_updates` должны расти, а `snapshot_repaints` — заметно отставать, когда tail не виден.
3. Сравнить Activity Monitor Nexus/Warp при одинаковом окне и одинаковом workload: отдельно live tail, быстрый scroll, background tab и alternate-screen capture.
4. Прокрутить completed block с тысячами ANSI-строк; selection/search/link hover должны по-прежнему автоматически включать rich path.
5. После failed command запустить новую долгую команду: красная точка предыдущего результата должна исчезнуть до завершения новой команды.
6. Сравнить Loguru с Warp: module/function и DEBUG-colored segments — ярко-бирюзовые `#17e1dc`, timestamps — приглушённые зелёные.
7. Открыть `top`, `htop` или Vim после длительного block output и убедиться, что lossless terminal mirror корректно принимает управление.

## Известные ограничения

- Фактическое снижение CPU после 32 ms cadence и fast-row renderer в этой среде не измерено.
- Telemetry измеряет Rust-side построение pane/model, но не отдельно GPUI text shaping, layout, Metal paint и compositor time. Для оставшегося разрыва с Warp нужен Instruments Time Profiler.
- Fast path намеренно не применяется к строкам с selection/search/syntax/semantic targets или требующим hard wrap; такие строки используют более дорогой rich renderer.
- Off-tail optimization подавляет явный pane notify. Фактическое поведение GPUI list invalidation необходимо подтвердить native runtime trace по новым `snapshot_updates/snapshot_repaints`.
- Cargo может продолжить показывать отдельное future-incompatibility notice для транзитивных `block 0.1.6` и `proc-macro-error2 2.0.1`; dependency upgrade не смешивался с render iteration.
- Точное визуальное соответствие anti-aliasing и gamma Warp зависит от шрифта/CoreText и не может быть подтверждено по Linux-среде.

## Что важно для следующей итерации

- Прислать полный вывод `fmt/check/clippy/test` и новый `render-48.md`.
- В новом логе сравнить `render_samples`, `snapshot_updates` и `snapshot_repaints` на live tail и выше tail.
- Зафиксировать CPU Nexus/Warp в Activity Monitor на одинаковом workload.
- Если render frequency снизится, но CPU при scroll останется близок к 100%, снять Instruments call tree для GPUI text shaping/layout/paint; следующим кандидатом будет bounded cache shaped rows/ANSI element trees.
- Не возвращать грубое ограничение в сотни строк: проблема находится в cadence и стоимости paint видимого viewport, а не в retention history.
