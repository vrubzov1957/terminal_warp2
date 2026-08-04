# nexus-terminal — итерация 47

## Статус: PARTIAL

Код подготовлен на основе полного результата итерации 46 (`nexus-terminal-iteration-46-result.zip`). Новый альтернативный архив репозитория в этой итерации не передавался.

Роли дополнительных материалов:

- `render-46.md` — фактическая telemetry PTY projection и GPUI pane при длительной Python/TUI-анимации;
- `current-46-1.png` … `current-46-5.png` — текущие дефекты ширины, переносов, block chrome, tab indicators и Settings layout;
- `warp-46-1.png`, `warp-46-2.png` — визуальный ориентир для геометрии и ANSI-палитры.

Статус PARTIAL обусловлен отсутствием `cargo`, `rustc`, `rustfmt`, Clippy и macOS/Metal runtime в рабочей среде. Доступные статические и структурные проверки пройдены, однако снижение CPU, нативная компиляция и визуальная проверка GPUI должны быть подтверждены на целевом Mac.

## Что сделано

### Устранение лишнего render pressure

По `render-46.md` активный pane строился почти с частотой дисплея: медиана — `259.5` render-вызова за пятисекундный интервал, то есть около `52 Hz`, при медианном времени только тела `PaneView::render` около `0.094 ms`. При этом собственная projection этой сессии публиковала медианно лишь около восьми snapshot за соответствующий интервал, а другая сессия одновременно получала медианно около 115 PTY chunks и 28 snapshot за пять секунд.

Это указывает не на дорогую виртуальную модель, а на лишние GPUI wake-ups после уже выполненной projection-оптимизации. Архитектурно каждый PTY chunk всё ещё уходил двум потребителям:

```text
PTY → ProjectionEngine → видимый виртуальный block timeline
   └→ TerminalView + IPv4 adapter → скрытый terminal grid
```

В native/block mode второй потребитель не отображается, но продолжал разбирать каждый carriage-return update прогресс-бара и обновлять GPUI entity.

Реализован activity-gated terminal mirror:

- `SessionIo` передаёт общий `Arc<AtomicBool>` состояния видимости terminal capture;
- `PaneView` включает немедленную доставку только для активного classic/alternate-screen/явно раскрытого inline capture;
- в обычном block mode скрытый `TerminalView` получает полный упорядоченный поток пакетами до 250 ms или 2 MiB;
- каждые 16 ms проверяется переход в видимый capture, поэтому открытие TUI не ждёт завершения пассивного окна;
- bytes не отбрасываются, transcript retention не уменьшается, projection получает исходные chunks независимо.

Это ограничивает частоту обновлений скрытого terminal grid примерно четырьмя пассивными партиями в секунду вместо уведомления на каждый PTY chunk. На видимом terminal capture доставка остаётся немедленной.

### PTY-геометрия и двойные переносы

- Горизонтальный inset расчёта PTY приведён к фактической структуре виртуального блока: `px_2 + px_3` с каждой стороны, всего 40 px.
- Удалён дополнительный искусственный дефицит `saturating_sub(4)` при hard wrap.
- Виртуальный вывод теперь использует ровно то количество columns, которое сообщается PTY.
- Добавлен regression test границы: строка длиной ровно в terminal width остаётся одной строкой.

Это устраняет ранний повторный перенос уже сформированных `top -c`, Rich/TUI и рамочных отчётов и уменьшает лишний правый отступ.

### Block chrome и вертикальная плотность

- Обычный блок использует тот же `Palette::background()`, что и сессия.
- Удалены внешние верхний и нижний интервалы между соседними блоками: borderless-блоки теперь соприкасаются вертикально.
- Внутренний верхний отступ заголовка сохранён.
- Пустой footer даёт 10 px внутреннего нижнего воздуха на том же фоне, чтобы последняя строка не прилипала к следующей команде.
- Focus/selection/error tint сохранены как состояния, но обычный блок больше не выглядит отдельной более тёмной карточкой.

### Последняя строка и ложное retention-сообщение

Для завершённого, не усечённого блока нормализуется только известная гонка финальной cursor-row: когда advertised total ровно на одну строку больше materialized shared extent. Это убирает ложное `1 newer lines are outside the retained transcript` и не позволяет phantom footer вытеснять реальную последнюю строку.

Более крупные разрывы не скрываются: они остаются отдельной диагностикой `retained output lines are not materialized`. Настоящий `output_truncated_after` также сохраняется.

### Warp-подобная ANSI-палитра

По предоставленным reference screenshots синхронно обновлены terminal grid и semantic transcript:

- background `#2a3b4d`;
- default terminal foreground `#9fa3a7`;
- normal green/blue/cyan `#7bad9b`;
- bright green `#5ee561`;
- bright cyan/cursor `#17e1dc`;
- более сдержанные red/yellow/magenta/white.

Unstyled semantic output теперь использует отдельный terminal foreground, а не общий UI-muted цвет. Program-owned ANSI, indexed 256-color и truecolor остаются авторитетными; Nexus не перекрашивает Loguru levels по текстовым эвристикам.

### Git/CWD badges

- Border opacity снижена до 18–24%.
- Background и text emphasis снижены.
- Active-state больше не создаёт яркую насыщенную рамку.

Функциональность badges не менялась.

### Settings layout

Общие builders строк настроек переведены на width-safe flex contract:

- строка занимает `w_full` и имеет `min_w_0`;
- title/description владеют shrinking/wrapping колонкой;
- toggle, stepper и value controls имеют стабильную невыдавливаемую область;
- длинные значения ограничены и ellipsize вместо расширения viewport.

Длинное описание `Block syntax selector` больше не должно выталкивать toggle за правую границу.

### Tab indicators

- Полностью удалено состояние `unread_output` и его accent dot.
- Удалён отдельный running-marker `◌` справа от title.
- Сохранён единственный компактный lifecycle/status dot слева рядом с типом сессии.

## Изменённые и новые файлы

- `crates/nexus-session/src/io.rs` → activity-aware lossless batching скрытого terminal mirror; тесты active/passive reader.
- `crates/nexus-session/src/session.rs` → shared capture-activity flag в `SessionIo` и подключение нового reader path.
- `crates/nexus-ui/src/pane.rs` → маршрутизация activity flag, точная PTY-ширина, block background/spacing, off-by-one normalization, terminal default foreground, subdued badges, regression tests, удаление unread state.
- `crates/nexus-ui/src/workspace.rs` → удаление unread/running indicators; width-safe builders Settings.
- `crates/nexus-ui/src/theme.rs` → Warp-reference background, terminal foreground и synchronized terminal palette.
- `crates/nexus-terminal/src/transcript.rs` → та же ANSI base palette в semantic transcript и synchronization test.
- `scripts/static-validate.py` → исторический palette-contract обновлён на superseding synchronized mapping.
- `scripts/validate-iteration-45.py` → проверка итерации 45 допускает актуальную synchronized palette.
- `scripts/validate-iteration-47.py` → статические контракты activity gate, geometry, block chrome, Settings, tabs и palette.
- `docs/ITERATION_47_TERMINAL_MIRROR_RENDER_BUDGET_GEOMETRY_2026-08-04.md` → архитектурное описание и manual acceptance.
- `docs/IMPLEMENTATION_STATUS.md` → актуальный статус runtime/render архитектуры.
- `CHANGELOG.md` → запись `0.3.47`.
- `MANIFEST.sha256` → пересчитан для полного результата.

Новых внешних зависимостей нет.

## Архитектурные решения для следующих итераций

- Semantic projection остаётся единственным видимым renderer обычных command blocks.
- `TerminalView` сохраняется как lossless state mirror для classic/alternate-screen takeover, но не имеет права будить GPUI на каждый PTY chunk, пока не отображается.
- Activity gate относится к видимости terminal capture, а не к наличию процесса: running block сам по себе не включает immediate terminal parsing.
- PTY columns и block hard wrap должны происходить из одной геометрии без скрытых compensating columns.
- Обычные borderless blocks являются продолжением background сессии; внешний gap не используется, только внутренние paddings.
- Metadata расхождения нормализуются узко: только доказанная one-line cursor race. Более крупные gaps не маскируются.
- Terminal ANSI mapping и semantic transcript mapping обязаны изменяться вместе.

## Проверки

- `python3 scripts/static-validate.py` → **passed**, 285 файлов.
- `python3 scripts/validate-iteration-33.py` … `python3 scripts/validate-iteration-47.py` → **passed**.
- `python3 -m py_compile scripts/static-validate.py scripts/validate-iteration-{33..47}.py` → **passed**.
- Поиск production-кода на удалённые `unread_output`, старое `newer lines are outside...` и four-column wrap deficit → **passed**; совпадения остаются только в historical docs/tests либо в несвязанном search-scroll коде.
- `sha256sum -c MANIFEST.sha256` → **passed** после финальной упаковки.
- Проверка ZIP CRC и отсутствия `target/build/dist/node_modules/__pycache__`, секретов и agent logs → **passed** после финальной упаковки.
- `cargo fmt --all -- --check` → **not-run**: `cargo/rustfmt` отсутствуют.
- `cargo check --workspace --all-targets --all-features` → **not-run**: `cargo` отсутствует.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` → **not-run**: `cargo/clippy` отсутствуют.
- `cargo test --workspace --all-features` → **not-run**: `cargo` отсутствует.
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

Для полного performance log во время повторного теста:

```bash
RUST_LOG=nexus=debug,nexus_session=debug,nexus_ui=debug cargo run -p nexus-app 2>&1 | tee render-47.md
```

Статические контракты:

```bash
python3 scripts/static-validate.py
for n in $(seq 33 47); do
  python3 "scripts/validate-iteration-$n.py"
done
sha256sum -c MANIFEST.sha256
```

## Как проверить вручную

1. Запустить ту же Python/TUI программу и сравнить Activity Monitor с итерацией 46 и Warp. Проверить active block mode, active classic capture и background tab.
2. В `render-47.md` убедиться, что pane render samples больше не держатся около `245–300` за пять секунд только из-за скрытого terminal mirror.
3. После длительного block output открыть Vim/top/другой alternate-screen TUI. Capture должен появиться без потери terminal state и без заметной задержки.
4. Запустить `top -c`, уменьшать и увеличивать окно. Строка, помещающаяся в reported PTY width, не должна визуально делиться на две.
5. Повторить framed summary report и сравнить с Warp: вертикальные рамки, progress columns и правая граница должны оставаться ровными.
6. Проверить, что обычные blocks имеют фон сессии, соприкасаются между собой и имеют одинаковый внутренний воздух сверху и снизу.
7. Завершить TUI-команду после финального cursor rewrite: не должно быть ложной жёлтой one-line надписи, последняя строка должна сохраняться.
8. Сравнить Loguru с Warp: default gray, muted normal teal и bright cyan/green. Проверить, что truecolor/256-color output программы не переопределяется.
9. Проверить CWD, branch и changes badges: границы и текст должны быть менее насыщенными.
10. Сузить Settings: длинные descriptions должны переноситься, а switches/steppers оставаться видимыми.
11. Запустить долгую команду в active/background tabs: справа от title не должны появляться cyan unread dot и `◌`; левый status dot остаётся.

## Известные ограничения

- Фактическое снижение CPU не измерено после изменений в данной среде. Архитектурная причина подтверждается source flow и supplied telemetry, но результат требует Activity Monitor/Instruments на целевом Mac.
- Скрытый `TerminalView` всё ещё losslessly разбирает весь поток, только пакетами. Если CPU останется существенно выше Warp, следующий шаг — отделённый headless terminal state без GPUI entity notifications, а не уменьшение retention.
- Passive batching допускает до 250 ms накопления, но переход в видимый capture проверяется каждые 16 ms.
- ANSI mapping выведен из предоставленных screenshots; indexed 256-color и truecolor намеренно оставлены program-owned.
- Cargo продолжит показывать future-incompatibility notice для транзитивных `block 0.1.6` и `proc-macro-error2 2.0.1`. Обновление dependency graph не смешивалось с render/UI итерацией.
- Native GPUI layout, hit testing, font metrics и Metal presentation невозможно проверить в текущей Linux-среде.

## Что важно для следующей итерации

- Прислать полный вывод `fmt/check/clippy/test` и `render-47.md` с тем же Python workload.
- Зафиксировать CPU в Activity Monitor для Nexus/Warp на одинаковом окне и одинаковом числе строк, отдельно active block, background tab и alternate-screen capture.
- В telemetry сравнить render samples/5 s до и после. Если они упали, но CPU остаётся высоким, нужен Instruments Time Profiler с call tree `gpui-terminal`/text shaping/layout/paint.
- Не возвращаться к грубой обрезке строк: retention и viewport virtualization не являются причиной наблюдавшегося near-display-cadence wake-up.
