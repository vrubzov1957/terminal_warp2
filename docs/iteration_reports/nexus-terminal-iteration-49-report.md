# Nexus Terminal — отчёт по итерации 49

**Дата:** 2026-08-04  
**Проект:** `nexus-terminal`  
**Статус:** **PARTIAL**

Статус PARTIAL выбран не из-за обнаруженной ошибки реализации, а потому что в среде выполнения отсутствует Rust toolchain: все четыре обязательные команды Cargo завершаются до начала проверки с `cargo: command not found` и кодом 127. Доступные dependency-free проверки, контракты итераций и целостность итогового архива прошли.

## Источники итерации

- `archive_v48.zip` — основной архив и источник истины для кода.
- `render48log.md` — дополнительный материал для диагностики рендера и нагрузки.
- `current-48-1.png` — дополнительный визуальный материал для геометрии блоков и ошибки ширины emoji.
- Документы `docs/ITERATION_43...`–`docs/ITERATION_48...` в основном архиве — история последних архитектурных изменений.
- Указанный в задании отдельный `ch_roadmap_1-11.md` среди переданных файлов и в архиве не найден. Для контекста использованы имеющиеся roadmap/spec/ADR-документы репозитория; отсутствующий файл не реконструировался и не подменялся внешним содержимым.

## Что сделано

### Viewport-aware pipeline поверх GPUI

- Сохранён GPUI `ListState` как авторитетный механизм переменно-высотного layout и прокрутки.
- Между callback виртуального списка и `TimelineVirtualModel` добавлен `TimelineViewportPipeline` с ограниченным кэшем подготовленных элементов по стабильному virtual index.
- Для запрошенных output-строк один раз подготавливаются plain text, grapheme-safe диапазоны переносов и признак размещения в одной terminal row; повторные scroll/render-проходы переиспользуют подготовленные значения.
- Кэш инвалидируется с первого изменившегося virtual index при splice и полностью сбрасывается при изменении типографики или полной перестройке модели.
- Фиксированный overdraw `480 px` заменён бюджетом примерно в четыре terminal rows, ограниченным диапазоном `48–96 px`.
- Добавлена телеметрия `materialized_items`, `visible_items`, `viewport_cache_items`, `viewport_overdraw_px`, `viewport_cache_hits` и `viewport_cache_misses`.

Диагноз основан на предоставленном логе: при длинном списке встречаются интервалы примерно по 297–301 pane render samples за пять секунд при `snapshot_updates=0` и `snapshot_repaints=0`; измеряемое тело `PaneView::render` при этом занимает около 0,03–0,04 мс. Поэтому изменение направлено на объём materialization, подготовки текста и downstream layout/paint, а не на снижение FPS или потерю retained output.

### Прокрутка к низу текущего блока

- Timeline определяет блок под указателем по bounds материализованных элементов.
- Когда footer наведённого блока находится ниже viewport, в правой нижней части timeline поверх последнего видимого блока появляется круглая кнопка со стрелкой вниз.
- Нажатие раскрывает footer именно этого блока через `ListState::scroll_to_reveal_item` и не включает глобальный tail-follow.
- Hover-состояние очищается при уходе указателя из timeline; для блока, низ которого уже виден, кнопка не показывается.

### Одноразовый статус фонового завершения вкладки

- Постоянная точка, вычисляемая из последнего exit status, заменена state machine `Idle / Running / Unread / Acknowledged`.
- Завершение команды в неактивной вкладке создаёт unread success/failure result.
- Первое открытие или фокусирование вкладки подтверждает результат и удаляет точку.
- Старый результат не появляется снова после повторного ухода с вкладки; новый индикатор возможен только для более позднего блока.
- Учтён случай позднего поступления exit code: unread success может обновиться до failure до подтверждения.

### Grapheme-correct emoji и Unicode geometry

- `TranscriptBuffer` переведён с модели «один Unicode scalar на слот» на leading grapheme cell плюс continuation cells для дополнительных terminal columns.
- Combining marks, variation selectors, skin-tone modifiers, regional indicators и ZWJ-компоненты присоединяются к предыдущему extended grapheme cluster, когда это подтверждает Unicode segmentation.
- Materialization выводит grapheme ровно один раз и пропускает continuation cells, устраняя искусственные пробелы после широких emoji.
- Перезапись, backspace, позиционирование курсора и erase-операции не оставляют половину wide grapheme.
- Terminal wrapping, проверка single-row и преобразование terminal column → byte offset теперь работают по grapheme clusters и не разрезают многоскалярный emoji.

## Изменённые и новые файлы

- `CHANGELOG.md` → добавлена запись `0.3.49` с итогами viewport, UX и Unicode изменений.
- `crates/nexus-terminal/Cargo.toml` → подключена уже существующая workspace-зависимость `unicode-segmentation`.
- `crates/nexus-terminal/src/transcript.rs` → grapheme/continuation cell model, wide-cell overwrite и Unicode regression tests.
- `crates/nexus-ui/Cargo.toml` → подключена уже существующая workspace-зависимость `unicode-segmentation`.
- `crates/nexus-ui/src/pane.rs` → viewport pipeline, подготовленный row cache, overdraw, телеметрия, блоковая кнопка прокрутки, background completion state machine, grapheme-safe wrap/hit-testing и unit contracts.
- `crates/nexus-ui/src/workspace.rs` → tab dot теперь отображает только непрочитанный результат фонового завершения.
- `docs/ITERATION_49_VIEWPORT_PIPELINE_BLOCK_NAVIGATION_GRAPHEME_STATUS_2026-08-04.md` → архитектура, диагностика, тестовые и ручные сценарии итерации.
- `docs/superpowers/specs/2026-08-04-viewport-aware-terminal-timeline-design.md` → утверждённый дизайн.
- `docs/superpowers/plans/2026-08-04-viewport-aware-terminal-timeline.md` → план реализации.
- `scripts/validate-iteration-49.py` → dependency-free structural contract итерации.
- `MANIFEST.sha256` → пересчитан для актуального содержимого репозитория; 290 контролируемых файлов, как и ранее без `docs/iteration_reports/**` и самого manifest.

Новых внешних библиотек не добавлено: `unicode-segmentation = 1.12.0` уже находилась в workspace dependencies.

## Архитектурные решения для следующих итераций

1. **GPUI list остаётся основой.** Итерация не вводит собственный layout/paint engine и не копирует код Warp. Оптимизация сосредоточена на подготовке только реально запрошенных элементов и ограничении off-screen materialization.
2. **Индекс виртуального элемента является ключом кэша.** Это безопасно только при обязательной инвалидации от первого splice index; полная перестройка/типографика очищают кэш целиком.
3. **Retained model и materialized viewport разделены.** Большое `virtual_items` допустимо; ключевой показатель нагрузки — небольшие `materialized_items`/`visible_items` и высокий reuse кэша.
4. **Overdraw задаётся типографикой, а не размером истории.** Текущий диапазон 48–96 px является начальным архитектурным бюджетом и должен корректироваться только по телеметрии на целевой macOS машине.
5. **Статус вкладки — событие внимания, а не постоянное состояние процесса.** Подтверждение связано с конкретным `BlockId`, что предотвращает повторное появление старого результата.
6. **Terminal geometry основана на extended grapheme clusters.** Внутреннее число Rust `char` или UTF-8 bytes больше не используется как визуальная ширина.

## Проверки

| Команда | Результат | Причина / наблюдение |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | Проверены TOML/plist, локальные crate paths, отсутствие незавершённых macros, баланс Rust delimiters и встроенные архитектурные контракты; 331 файл. |
| `for n in $(seq 33 49); do python3 "scripts/validate-iteration-$n.py"; done` | **passed** | Все поддерживаемые контракты итераций 33–49 прошли, включая 48 и новый 49. |
| Проверка `MANIFEST.sha256` повторным SHA-256 расчётом | **passed** | 290/290 manifest entries существуют и совпадают. |
| Проверка ZIP через `ZipFile.testzip()` | **passed** | 331 файл, CRC без ошибок, обязательные файлы присутствуют, запрещённые build/cache директории отсутствуют. |
| `cargo fmt --all -- --check` | **failed** | Команда не стартовала: `cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | **failed** | Команда не стартовала: `cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **failed** | Команда не стартовала: `cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | **failed** | Команда не стартовала: `cargo: command not found`, exit 127. |
| Запуск GPUI приложения и ручная проверка на macOS | **not-run** | Текущая среда не содержит Rust toolchain и целевой macOS GUI/runtime. |

## Как собрать и запустить

На целевой macOS машине из корня распакованного репозитория:

```bash
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Альтернативные нативные команды репозитория:

```bash
just check
just run
just dev
cargo build -p nexus-app --release
```

Dependency-free проверка архива:

```bash
python3 scripts/static-validate.py
for n in $(seq 33 49); do
  python3 "scripts/validate-iteration-$n.py"
done
sha256sum -c MANIFEST.sha256
```

`sha256sum -c MANIFEST.sha256` следует запускать из корня репозитория; manifest намеренно не включает исторические файлы `docs/iteration_reports/**`.

## Ручная проверка

1. Повторить длинный вывод из `render48log.md`, остановить output и оставить вкладку без взаимодействия. Сопоставить `virtual_items`, `materialized_items`, `visible_items` и CPU в Activity Monitor.
2. Интенсивно прокрутить длинный список. Проверить отсутствие пропавших/переставленных строк и рост `viewport_cache_hits` существенно быстрее misses после прогрева.
3. Сравнить короткий и длинный блок в покое: retained `virtual_items` могут различаться, но materialized/visible window должен оставаться близким к размеру viewport.
4. Навести указатель на блок, footer которого ниже экрана. Проверить появление кнопки справа снизу и выравнивание низа именно этого блока после клика.
5. Запустить команду, уйти на другую вкладку, дождаться завершения. Проверить одноразовую зелёную/красную точку, её исчезновение при первом открытии и отсутствие повторного появления для того же `BlockId`.
6. Вывести и выровнять `💩`, `👍🏽`, `👨‍👩‍👧‍👦`, `🇷🇺`, `é`; проверить переносы, carriage-return overwrite, backspace и selection.
7. Повторить smoke tests selection/search, links/IP enrichment, syntax modes, SSH, inline passthrough и alternate-screen fallback.

## Известные ограничения

- Rust-код не был отформатирован, скомпилирован, проверен Clippy или выполнен в этой среде из-за отсутствия `cargo`; dependency-free проверки не заменяют компилятор.
- Фактическое снижение CPU относительно iteration 48 и Warp необходимо измерить на той же целевой macOS машине, с тем же длинным блоком и одинаковым режимом анимации.
- Геометрия кнопки прокрутки и визуальное выравнивание emoji требуют GPUI pixel-level проверки на целевом font stack.
- Счётчики cache hits/misses являются накопительными для жизни viewport pipeline; при анализе последовательных пятисекундных samples следует сравнивать разницу значений.
- Итерация сознательно не устраняет внешний источник 60 Hz render wakeups и не снижает FPS; она уменьшает работу materialization/layout на каждом таком проходе.

## Что важно для следующей итерации

- Сначала выполнить четыре обязательные Cargo-команды и исправить любые compiler/Clippy/test ошибки до дальнейших UX изменений.
- Снять новый лог с тем же сценарием и добавить CPU, `materialized_items`, `visible_items`, cache delta и overdraw рядом с iteration-48 baseline.
- Настраивать cache/overdraw только по измерениям. Если materialized window уже мал, а idle CPU остаётся высоким, профилировать text shaping/paint/compositor и источник непрерывных GPUI renders отдельно.
- Не возвращаться к char-count/byte-count для terminal width; все новые selection/search/semantic offsets должны сохранять grapheme boundaries.

## Итоговые файлы

- `nexus-terminal-iteration-49-result.zip` — полный репозиторий, 331 файл, SHA-256 `dfb348dd868905f98ca80b7be253cf42ae81771a863a244d4ac568f652c965ff`.
- `nexus-terminal-iteration-49-report.md` — этот отчёт.
