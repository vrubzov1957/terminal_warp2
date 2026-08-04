# nexus-terminal — итерация 46

## Статус: PARTIAL

Код итерации подготовлен на основе актуального состояния итерации 45 (`nexus-terminal-iteration-45-result.zip`), поскольку новый основной архив репозитория в этой итерации не передавался.

Роли дополнительных материалов:

- `error-log-45.md` — точный отчёт о компиляционной ошибке GPUI 0.2.2;
- `render-log-45.md` — предупреждения сборки и CPU-side telemetry виртуального таймлайна;
- `current-45-1.png`, `current-45-2.png` — визуальные дефекты геометрии блоков и пустого footer;
- материалы не смешивались с альтернативными срезами репозитория.

Статус PARTIAL обусловлен отсутствием `cargo`, `rustc`, `rustfmt` и macOS/Metal runtime в рабочей среде. Все доступные статические проверки пройдены, но нативная Rust-сборка и ручная GPUI-проверка должны быть выполнены на целевом Mac.

## Что сделано

### Компиляция и предупреждения

- Исправлена ошибка `E0599` в виртуальном заголовке блока: кликабельная поверхность получила стабильный GPUI ID до регистрации `on_click`, что переводит `Div` в stateful-элемент, требуемый закреплённой версией GPUI 0.2.2.
- `ipv4_segments` ограничен тестовой конфигурацией. Production-библиотека больше не должна выдавать предупреждение `function ipv4_segments is never used`.
- Глобальные `allow(dead_code)` и другие подавления предупреждений не добавлялись.

### Геометрия и UX блоков

- Заголовок команды, строки вывода и служебные уведомления блока переведены на единую горизонтальную геометрию и общий state-derived фон.
- Убран отдельный узкий bordered-header, который визуально не совпадал с шириной вывода.
- Убран пустой outlined-footer под завершёнными блоками: при отсутствии служебных сообщений footer теперь является только небольшим вертикальным интервалом.
- Фокус, текстовое выделение и ошибочный exit status показываются существующими ненавязчивыми tint-цветами, без лишней рамки вокруг каждого блока.
- Удалена отдельная стрелка collapse/expand рядом с синтаксическим режимом. Сворачивание вывода сохранено в контекстном меню блока, поэтому нажатие соседнего элемента больше не должно менять положение команды относительно её вывода.

### Настройка подсветки блока

- Добавлен параметр `[blocks].show_syntax_selector`.
- Значение по умолчанию — `false`.
- В Settings → Terminal добавлен переключатель `Block syntax selector` и соответствующая запись поиска настроек.
- Когда переключатель выключен, виртуальный render state не клонирует map режимов подсветки и не создаёт entity/listener кнопки для каждого заголовка.
- Диагностический legacy-renderer под `NEXUS_LEGACY_TIMELINE` подчиняется той же настройке.

### Правая боковая панель и layering

- Боковая панель исключена из flex-геометрии терминала и закреплена абсолютным overlay справа (`top/right/bottom`, ширина 320 px).
- Открытие и закрытие панели больше не должно изменять ширину виртуальных блоков, terminal wrapping и PTY columns.
- При отсутствии активной сессии панель остаётся привязанной к правому краю, а не становится первым левым flex-элементом.
- Dismiss-layer и контекстное меню блока переведены на GPUI deferred paint с приоритетами 100/101. Контекстное меню должно отображаться поверх боковой панели.

### Проверка производительности по `render-log-45.md`

В логе присутствуют 25 пятисекундных telemetry-срезов для 3 381–3 421 виртуальных элементов:

- медианное построение pane render tree: около `0.034 ms`;
- максимальное зарегистрированное построение render tree: около `1.856 ms`;
- медианная синхронизация virtual model: около `0.0011 ms`;
- максимальная синхронизация virtual model: около `0.204 ms` на стартовом/редком пике.

Это существенно ниже бюджета кадра `16.7 ms` для 60 Hz. Поэтому projection, incremental transcript и variable-height virtualization в этой итерации не переписывались. Внесённые изменения ограничены chrome/layout и отключаемым control path.

Telemetry измеряет CPU-side построение элементов и синхронизацию модели, а не Metal/compositor frame presentation. Для полного FPS-вывода всё ещё нужен Instruments/GPUI runtime на целевом Mac.

## Изменённые и новые файлы

- `crates/nexus-ui/src/pane.rs` → исправление GPUI `on_click`, единая borderless-геометрия виртуальных блоков, удаление inline-collapse, условный syntax selector, deferred layering контекстного меню.
- `crates/nexus-ui/src/workspace.rs` → настройка syntax selector; правая панель переведена в абсолютный overlay и больше не резервирует ширину pane.
- `crates/nexus-ui/src/semantic_output.rs` → `ipv4_segments` компилируется только в тестах.
- `crates/nexus-domain/src/config.rs` → новый persisted-параметр `show_syntax_selector`, default `false`, regression assertion.
- `config/nexus.example.toml` → документирован default нового параметра.
- `scripts/validate-iteration-42.py` → историческая проверка допускает как старую inset-модель, так и новую superseding overlay/deferred-модель.
- `scripts/validate-iteration-46.py` → статические контракты компиляционного исправления, block chrome, settings gating и sidebar layering.
- `docs/ITERATION_46_BLOCK_CHROME_SIDEBAR_OVERLAY_COMPILE_RECOVERY_2026-08-04.md` → архитектурное описание и manual acceptance итерации.
- `CHANGELOG.md` → запись 0.3.46.
- `MANIFEST.sha256` → пересчитан для полного состояния репозитория.

Новых внешних зависимостей нет.

## Архитектурные решения для следующих итераций

- Правая панель — overlay chrome, а не участник layout терминала. PTY и timeline не должны пересчитываться при её открытии.
- Контекстное меню блока является более близким к пользователю слоем, чем side panel, и рисуется через GPUI deferred priority.
- Collapse/expand является block action в контекстном меню; отдельная стрелка в header не используется.
- Per-block syntax presentation остаётся опциональным presentation layer. По умолчанию control отсутствует в render tree.
- Обычный блок визуально borderless; состояние кодируется tint-цветом, а не отдельными несовпадающими рамками header/footer.
- Высокопроизводительная архитектура итерации 45 не изменялась без telemetry-признаков регрессии.

## Проверки

- `python3 scripts/static-validate.py` → **passed**.
- `python3 scripts/validate-iteration-33.py` … `python3 scripts/validate-iteration-46.py` → **passed**, все доступные итерационные валидаторы.
- `python3 -m py_compile scripts/validate-iteration-42.py scripts/validate-iteration-46.py` → **passed**.
- Проверка балансировки скобок изменённых Rust-файлов отдельным lexical scanner → **passed**.
- `sha256sum -c MANIFEST.sha256` → **passed**, 282 записи.
- Проверка состава полного ZIP и отсутствия исключаемых build/cache/secret-путей → **passed**.
- `cargo fmt --all -- --check` → **not-run**: `cargo/rustfmt` отсутствуют в среде.
- `cargo check --workspace --all-targets --all-features` → **not-run**: `cargo` отсутствует в среде.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` → **not-run**: `cargo/clippy` отсутствуют в среде.
- `cargo test --workspace --all-features` → **not-run**: `cargo` отсутствует в среде.
- `cargo run -p nexus-app` → **not-run**: требуется целевой macOS GPUI/Metal runtime.

## Как собрать и запустить

На целевом Mac из корня распакованного репозитория:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Для локальных статических контрактов:

```bash
python3 scripts/static-validate.py
for n in $(seq 33 46); do
  test -f "scripts/validate-iteration-$n.py" && python3 "scripts/validate-iteration-$n.py"
done
sha256sum -c MANIFEST.sha256
```

## Как проверить вручную

1. Запустить ту же Python/Loguru программу и проверить, что metadata header, команда и output имеют одинаковые левый и правый края.
2. Проверить отсутствие пустой рамки между завершённым выводом и следующим блоком.
3. Убедиться, что рядом с syntax mode нет отдельной collapse-стрелки; collapse/expand работает из контекстного меню.
4. Открыть Settings → Terminal: selector по умолчанию выключен. Включить, проверить появление `text/bash/python`, выключить снова.
5. Открывать и закрывать правую панель при длинной строке/TUI. Ширина terminal content и reported PTY columns не должны меняться.
6. Закрыть последнюю вкладку при открытой панели: панель должна остаться справа.
7. Открыть контекстное меню блока у правого края: меню должно перекрывать панель.
8. Повторить нагрузку 1k/10k/100k+ строк и сравнить telemetry с итерацией 45.

## Известные ограничения

- Нативная компиляция после исправления `E0599` не подтверждена в данной среде.
- Cargo продолжит сообщать отдельный future-incompatibility notice для транзитивных `block 0.1.6` и `proc-macro-error2 2.0.1`, пока не будет выполнена отдельная безопасная ревизия dependency graph. Этот notice не подавлялся.
- Однократная AppKit-строка `Window move completed without beginning` из supplied runtime log не является начальным Rust warning и не воспроизводилась в этой среде; изменение window-drag contract без воспроизведения не выполнялось.
- Deferred layering и абсолютное позиционирование панели требуют ручной проверки на macOS, особенно hit testing при открытом контекстном меню.
- Панель намеренно перекрывает правую часть terminal content, но не вызывает reflow. Это соответствует заданной overlay-модели.

## Что важно для следующей итерации

- Сначала прислать полный вывод четырёх Cargo-проверок с целевого Mac; возможные следующие compiler errors исправлять по фактическому API GPUI 0.2.2.
- Приложить скриншоты блока с выключенным и включённым syntax selector, а также меню поверх side panel.
- Зафиксировать PTY columns до/после открытия панели и убедиться, что значение неизменно.
- Для производительности собрать Instruments Time Profiler/Core Animation trace на 100k+ строках: текущая telemetry подтверждает только CPU-side model/render construction.
- Future-incompatibility транзитивных crates выносить в отдельную dependency-итерацию, не смешивая с UI-layout исправлениями.
