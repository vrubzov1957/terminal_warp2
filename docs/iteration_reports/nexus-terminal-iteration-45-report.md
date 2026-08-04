# Nexus Terminal — iteration 45 report

## Статус: PARTIAL

Кодовая часть итерации реализована и прошла все доступные dependency-free проверки. Статус не отмечен как `SUCCESS`, поскольку в среде отсутствуют `cargo`, `rustc`, `rustfmt` и `clippy`, установка toolchain заблокирована DNS, а macOS/GPUI runtime и профилирование Instruments здесь недоступны. Поэтому компиляция, нативные Rust-тесты и фактическое подтверждение 60 FPS на целевой машине не выполнены.

## Исходные материалы и их роль

- `archive_v44.zip` — основной архив и единственный источник истины для кода этой итерации.
- `current-44-1.png`, `current-44-2.png` — визуальные свидетельства текущего поведения Nexus с TUI/Loguru.
- `warp-44-1.png`, `warp-44-2.png` — эталон поведения той же нагрузки в Warp.
- Документы итераций 41–44 — контекст ранее реализованных решений и ограничений; они не смешивались с альтернативным кодовым срезом.

Проект определён как Rust workspace с macOS-first приложением на GPUI, `gpui-component` и `alacritty_terminal`. Project ID сохранён как `nexus-terminal`; номер текущей итерации — 45.

## Что сделано

### Настоящая виртуализация ленты

Обычный путь отображения блоков переведён с создания GPUI-дерева для ограниченного хвоста строк на переменно-высотный GPUI `list` с `ListState`. Модель хранит компактный индекс: заголовок блока, логические строки вывода и футер. Элементы создаются только для viewport и ограниченного GPUI overdraw. Старые строки больше не удаляются искусственным UI-лимитом 64/192/256 строк; они доступны до фактического лимита retention.

Старый renderer оставлен только как диагностический A/B fallback через `NEXUS_LEGACY_TIMELINE=1`.

### Инкрементальный поток вывода без повторной сборки истории

`TranscriptBuffer` теперь ведёт абсолютный номер первой сохранённой строки, полный абсолютный размер и диапазон изменённых строк. Запущенная команда публикует только упорядоченный срез, необходимый для append или перерисовки строк через carriage return, cursor-up и erase. Пустая строка внутри диапазона сохраняется как реальное изменение, а уменьшение полного числа строк позволяет UI удалять устаревший хвост после screen erase.

Снимки запущенной команды больше не являются фиксированным newest-tail. Канал снимков стал упорядоченным, поскольку latest-wins семантика несовместима с delta-потоком. Каждый delta-снимок сливается в устойчивую виртуальную модель до того, как GPUI сможет объединить уведомления о repaint.

После завершения команды retained-вывод материализуется один раз и хранится как `Arc<Vec<StyledLine>>`. Последующие snapshots и UI используют общий immutable буфер без покадрового клонирования всей истории.

### Стабильная геометрия PTY

Для native/block режима rows, cols и pixel dimensions вычисляются по фактически измеренному `ListState::viewport_bounds()`, а не по ширине всего окна с title bar, composer и боковой панелью. Ширина ячейки определяется через shaping настроенного моноширинного символа `M`; фиксированные горизонтальные inset блока вычитаются отдельно.

Добавлена retained-подписка `observe_window_bounds`, которая ждёт завершения layout через два `on_next_frame` перед чтением viewport. Это покрывает resize не только во время активного вывода, но и в простаивающей вкладке. Classic terminal и alternate-screen TUI по-прежнему получают геометрию только от `TerminalView`, без конкурирующего resize из block-view.

### ANSI-палитра

Базовые 16 ANSI-цветов semantic transcript приведены к той же normal/bright палитре, которую использует terminal grid. SGR foreground/background, bold, faint, inverse и truecolor остаются программно заданными атрибутами; Loguru-уровни не перекрашиваются эвристикой по тексту.

### Диагностика производительности

Раз в приблизительно пять секунд добавляются два агрегированных отчёта:

- `projection performance sample`: количество PTY chunks/bytes, среднее и максимальное время parser/projection, среднее и максимальное время snapshot, live и retained logical rows;
- `pane performance sample`: среднее и максимальное время построения render tree, синхронизации virtual model, число samples/items и текущая PTY-геометрия.

Это CPU-side telemetry. Она помогает локализовать задержку, но не подменяет GPU frame timing, GPUI tracing и Instruments.

### Проверка пунктов предыдущих итераций

По исходникам и статическим контрактам сохранены решения итераций 41–44: tab management, Enhanced SSH, host-scoped history/completion, notification feed и native bell, empty Enter, typography controls/zoom, terminal hard wrap и исправленная ширина Search Review. Их автоматические статические проверки проходят. Фактическое ручное поведение на macOS не подтверждалось в этой среде, поэтому утверждение «всё отлично работает» без target runtime test не делается.

## Изменённые и новые файлы

- `CHANGELOG.md` → добавлено описание версии `0.3.45` и архитектуры новой ленты.
- `MANIFEST.sha256` → пересчитан для полного состояния репозитория после итерации.
- `crates/nexus-domain/src/block.rs` → immutable Arc-backed output, абсолютные line metadata, совместимые serde defaults и hashable block status.
- `crates/nexus-domain/src/session.rs` → дешёвое клонирование snapshot metadata/Arc вместо повторной обрезки и копирования block output.
- `crates/nexus-session/src/session.rs` → упорядоченный snapshot stream, адаптивный cadence по live-выводу и projection telemetry.
- `crates/nexus-terminal/src/projection.rs` → absolute publication cursor, dirty-slice snapshots, одноразовая финальная materialization и тесты append/rewrite/erase.
- `crates/nexus-terminal/src/transcript.rs` → retention offsets, dirty ranges, точные absolute slices, сохранение пустых изменённых строк и единая ANSI-палитра.
- `crates/nexus-ui/src/pane.rs` → GPUI list virtualization, persistent live-output merge, measured PTY geometry, resize observer, pane telemetry и unit-тесты delta merge.
- `docs/ITERATION_45_TRUE_TIMELINE_VIRTUALIZATION_PTY_GEOMETRY_PROFILING_2026-08-03.md` → техническое описание итерации и manual acceptance.
- `scripts/validate-iteration-42.py` → контракт обновлён с учётом superseding timeline architecture.
- `scripts/validate-iteration-43.py` → контракт обновлён с учётом отказа от capped live-tail как основного пути.
- `scripts/validate-iteration-44.py` → контракт обновлён для новой виртуализации при сохранении требований typography/Search Review/notifications.
- `scripts/validate-iteration-45.py` → новый статический контракт для delta pipeline, GPUI list, PTY geometry, telemetry и palette.

## Архитектурные решения, важные для следующих итераций

1. Авторитетный поток остаётся один: PTY bytes → bounded transcript → semantic snapshot. Отдельная копия полного terminal output в UI не вводится.
2. У работающего блока snapshots являются deltas, а не самодостаточными full-state tails. Их нельзя безусловно отбрасывать по latest-wins схеме.
3. Завершённый output immutable и разделяется через `Arc`; mutation разрешена только в live deque UI-модели.
4. Виртуализация выполнена по логическим строкам. Hard-wrap конкретной строки выполняется только при запросе этой строки GPUI.
5. Размер PTY должен принадлежать видимой terminal surface. Native/block viewport и full terminal capture не должны одновременно отправлять resize.
6. Текущая telemetry измеряет CPU-этапы; отдельный target-macOS этап должен добавить/сопоставить frame presentation, dropped frames и GPU/compositor timing.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 281 файл; TOML/plist/source/package sanity пройдены. |
| `python3 scripts/validate-iteration-33.py` … `python3 scripts/validate-iteration-45.py` | passed | Все 13 iteration-контрактов пройдены. |
| `python3 -m compileall -q scripts` | passed | Python validators синтаксически корректны. |
| Проверка delimiter balance всех Rust-файлов в `scripts/static-validate.py` | passed | Незакрытых строк, комментариев и скобок не найдено. |
| `cargo fmt --all -- --check` | failed | `cargo: command not found`. |
| `cargo check --workspace --all-targets --all-features` | failed | `cargo: command not found`. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | failed | `cargo: command not found`. |
| `cargo test --workspace --all-features` | failed | `cargo: command not found`. |
| Установка rustup через `https://sh.rustup.rs` | failed | `curl: (6) Could not resolve host: sh.rustup.rs`. |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | not-run | Нет Rust toolchain и целевой macOS/GPUI среды. |
| Manual acceptance на 1k/10k/100k строк и Instruments | not-run | Требуется целевой Mac и реальный оконный compositor. |
| Проверка `MANIFEST.sha256` | passed | Все 280 записей совпали с файлами репозитория. |
| `unzip -t nexus-terminal-iteration-45-result.zip` | passed | 281 файл; ошибок compressed data нет, запрещённых build/cache/secret/log entries нет. |

## Как собрать и запустить

На целевом macOS из корня репозитория:

```bash
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Release build:

```bash
cargo build -p nexus-app --release
```

A/B сравнение только для диагностики старого renderer:

```bash
NEXUS_LEGACY_TIMELINE=1 RUST_LOG=nexus=info cargo run -p nexus-app
```

Performance telemetry:

```bash
RUST_LOG=nexus_ui=debug,nexus_session=debug,nexus_terminal=debug cargo run -p nexus-app
```

## Как проверить вручную

1. Запустить workload с 1 000, 10 000 и 100 000 строками. Во время вывода непрерывно печатать и редактировать composer, скроллить timeline и открывать title/sidebar controls.
2. Уйти со скролла от tail к старым строкам во время и после команды. Убедиться, что строки доступны до configured retention, а не исчезают на 64/192/256.
3. Проверить progress-output с `\r`, cursor-up и erase: существующие строки должны заменяться, а не дублироваться.
4. Непрерывно менять ширину/высоту окна с активным TUI. Сравнить сообщаемые приложению rows/cols с Warp и убедиться в отсутствии осцилляции размеров.
5. Сравнить Loguru/ANSI normal, bright, background, bold, faint и inverse между Nexus block mode, Nexus authoritative terminal capture и Warp.
6. Собрать `projection performance sample` и `pane performance sample`, затем снять Instruments Time Profiler/Core Animation или эквивалент GPUI trace для frame pacing.
7. Повторить пункты предыдущих итераций: restore активной/SSH вкладки до переключения, remote history arrows, apt completion на Ubuntu, typography settings и zoom, Search Review width, notification bell/feed, empty Enter, new-tab CWD/insertion и window-close confirmations.

## Известные ограничения

- Компиляционная корректность не доказана без `cargo check`; доступные проверки не заменяют Rust compiler.
- Цель «не менее 60 FPS на сотнях тысяч строк» не доказана без target-macOS run и profiler.
- Retention по-прежнему ограничен настройками (по умолчанию порядка 100 000 logical lines и memory budget); устранён UI-cap, но не введена бесконечная история.
- Snapshot channel сейчас unbounded, чтобы не терять deltas. Adaptive cadence ограничивает нормальный поток, но при длительной полной блокировке UI очередь может расти. Следующая итерация должна рассмотреть acknowledged/backpressured delta transport или coalescing с гарантированным contiguous range.
- Виртуализация идёт по логическим строкам. Одна патологически длинная строка размером в мегабайты всё ещё hard-wrap/materialize внутри одного list item и может быть отдельным hotspot.
- Точное визуальное совпадение с Warp для 256-color/truecolor зависит от SGR, который выдаёт программа; Nexus не должен переопределять program-owned color.
- Первый native/block frame до измерения viewport сохраняет startup dimensions намеренно; финальный resize приходит после layout.

## Что важно для следующей итерации

Сначала выполнить полный macOS build/test и устранить любые compiler/clippy замечания. Затем провести воспроизводимый benchmark 1k/10k/100k строк с логами telemetry и Instruments. Основные точки проверки: рост snapshot queue, стоимость hard-wrap очень длинной строки, частота `ListState::splice`, render-tree assembly, compositor frame pacing и стабильность PTY rows/cols в idle и under-load режимах. Только после этого можно подтверждать целевой FPS и решать, нужен ли backpressure protocol или дальнейшая декомпозиция логической строки на виртуальные visual rows.
