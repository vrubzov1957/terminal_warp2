# Nexus Terminal — iteration 10 report

## Статус: PARTIAL

Итерация подготовлена как полный кандидат репозитория на основе `nexus-terminal-iteration-9-result.zip`. Статус не повышен до `SUCCESS`, потому что в среде отсутствуют Rust/Cargo, zsh и macOS/AppKit: код нельзя было скомпилировать, прогнать Clippy/тесты и проверить живое поведение GPUI. Кроме того, межблочное выделение реализовано как семантический диапазон целых блоков после пересечения границы; точные посимвольные начальная и конечная позиции между независимыми `TextView` остаются ограничением текущего pinned UI-компонента.

## Роль входных материалов

- `nexus-terminal-iteration-9-result.zip` — основной и единственный источник истины для кода этой итерации.
- `current-16.png` — материал ручной визуальной диагностики.
- Базовый ADR и продуктовая карта из предыдущей итерации — архитектурные и продуктовые ограничения.
- Ранее приложенные diff-документы — консультативные материалы; механически поверх репозитория не применялись.

## Что сделано

- Автодополнение перенесено из правого layout-блока в отдельный paint-only ghost-слой поверх composer. Ghost не участвует в расчёте высоты, ограничен одной строкой и визуально обрезается.
- Состояние автоподсказки принимает только точное продолжение всего текущего draft. Подсказки с переводами строк, управляющими символами и частичной заменой токена отбрасываются.
- `Tab` принимает исходный полный текст подсказки. Стрелка вправо принимает подсказку только при курсоре в физическом конце draft; в остальных позициях сохраняется обычное движение курсора.
- Up/Down перехватываются перед generic-действиями AutoGrow: пустой prompt и активный просмотр истории используют историю команд, а открытый `Ctrl+R` — навигацию picker. В многострочном непустом draft сохраняется вертикальная навигация редактора.
- Timeline получил собственный `ScrollHandle`. После submit выполняется deferred scroll к нижнему tail после нового layout. Растущий вывод продолжает следовать за tail только когда пользователь уже находился возле низа; ручная прокрутка вверх не отменяется следующим snapshot.
- Добавлена pane-owned межблочная семантическая selection-модель. Drag через границу блока расширяет диапазон, выделенные блоки подсвечиваются и копируются единым хронологическим transcript.
- `Ctrl+A` и `Cmd+A` выбирают все сохранённые видимые terminal-блоки. `Cmd+C`, `Ctrl+Shift+C` и контекстное меню копируют выбранный диапазон; `Escape` очищает selection.
- Добавлены unit-тесты для вариантов имён клавиш, фильтрации unsafe/multiline suggestions и отделения визуального усечения ghost от принимаемого значения.
- Обновлены changelog, build/validation note и отдельная документация итерации.

## Изменённые и новые файлы

- `crates/nexus-ui/src/pane.rs` → ghost rendering/state validation, Right Arrow acceptance, маршрутизация Up/Down, tail-follow через `ScrollHandle`, межблочная selection/copy, regression tests.
- `crates/nexus-ui/src/actions.rs` → более специфичные prompt/overlay keybindings для Up/Down, Right, Tab и overlay navigation.
- `docs/ITERATION_10_GHOST_HISTORY_TAIL_SELECTION_2026-07-30.md` → поведение, архитектурные ограничения и ручная приёмка итерации.
- `CHANGELOG.md` → запись версии `0.3.9`.
- `BUILD_AND_VALIDATION_NOTE.md` → состояние validation gates для iteration 10.
- `MANIFEST.sha256` → пересчитан для полного состояния кандидата.

Других файлов относительно iteration 9 не изменено; удалённых файлов нет.

## Архитектурные решения для следующих итераций

1. `InputState` остаётся единственным владельцем draft. Ghost является только визуальной проекцией и никогда не записывается в editor state до явного accept.
2. Для автоподсказки используется только exact full-buffer continuation. Это отделяет display truncation от принимаемого текста и исключает скрытый newline/control injection.
3. Доменный порядок блоков остаётся обычным: старые сверху, новые снизу. WhatsApp-подобное поведение достигается scroll-state, а не инверсией block storage или повторным сортированием.
4. Tail-follow условный: submit явно запрашивает bottom, дальнейшие snapshots следуют за tail только если viewport был возле низа.
5. Межблочная selection хранится на уровне pane как диапазон `BlockId`. Внутри одного блока остаётся native character selection `TextView`; после пересечения границы копируется семантический диапазон целых блоков.
6. Новые production dependencies не добавлены.
7. Текущее состояние не продвигается в постоянный `current` до успешного Rust/macOS release gate.

## Проверки

| Команда / проверка | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Проверено 166 файлов; workspace manifest согласован. |
| `python3 -m py_compile scripts/static-validate.py scripts/generate-icons.py` | passed | Python-скрипты синтаксически корректны; созданные `__pycache__` удалены. |
| `bash -n scripts/*.sh assets/shell-integration/*.sh` | passed | Bash-совместимые scripts прошли синтаксическую проверку. |
| `sha256sum -c MANIFEST.sha256` | passed | Все 165 manifest entries совпали. |
| Source assertions + delimiter scan для `pane.rs` | passed | Ключевые элементы iteration 10 найдены; скобки/разделители сбалансированы статическим сканером. |
| Сравнение с iteration 9 | passed | Изменены только 4 существующих файла, добавлен 1 документ; удалений нет, кроме ожидаемого пересчёта manifest. |
| Whitespace check изменённых файлов | passed | Trailing whitespace и whitespace errors не обнаружены. |
| `cargo fmt --all -- --check` | failed | `cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | failed | `cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | failed | `cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | failed | `cargo: command not found`, exit 127. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | failed | `zsh: command not found`, exit 127. |
| Живой GPUI/AppKit smoke test | not-run | Среда не является macOS и не предоставляет GUI runtime. |
| Ручная проверка мыши/клавиатуры | not-run | Требуется запуск собранного приложения на целевом Mac. |

Компиляция не заявляется как успешная. Статические проверки не заменяют Rust type-check и живую приёмку GPUI.

## Как собрать и запустить

На macOS из корня распакованного репозитория:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
bash -n assets/shell-integration/nexus-bash-integration.bash
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
just dev
```

Альтернативный обычный запуск без `.app`-обёртки:

```bash
RUST_LOG=nexus=debug cargo run -p nexus-app
```

Release build:

```bash
cargo build -p nexus-app --release
```

## Ручная приёмка на macOS

1. Ввести короткий prefix с длинной исторической подсказкой. Ghost должен оставаться на одной строке, не менять высоту composer и визуально обрезаться справа.
2. Принять одну и ту же подсказку `Tab` и стрелкой вправо в конце draft. Переместить курсор в середину: стрелка вправо должна только двигать курсор.
3. Проверить, что принятый command не содержит неожиданного `\n`, `\r` или символа визуального многоточия.
4. В пустом prompt нажать Up несколько раз, затем Down до исходного draft. Открыть `Ctrl+R` и проверить перемещение выбранной строки Up/Down.
5. Создать достаточно блоков для scrolling, отправить новую команду и проверить, что newest block остаётся внизу. Во время длинного output viewport должен следовать за ним только пока пользователь сам не прокрутил вверх.
6. Начать mouse drag в completed block и пересечь следующий block. Диапазон должен подсветиться; `Cmd+C` и `Copy selected blocks` должны скопировать единый transcript.
7. Нажать `Ctrl+A` и `Cmd+A`, затем скопировать. В clipboard должны находиться все retained non-hidden blocks в хронологическом порядке.
8. Повторно проверить обычное native выделение внутри одного блока, контекстное меню, collapsed/hidden blocks и отсутствие регрессии `Shift+Enter`/обычного `Enter`.

## Известные ограничения

- Rust-код не был type-checked или отформатирован `rustfmt` в этой среде.
- Реальное поведение `ScrollHandle`, focus/key contexts, mouse capture и clipboard требует проверки на pinned GPUI под macOS.
- Межблочная selection после пересечения границы является block-granular. Частичный текст первого и последнего блока не сохраняет точные character endpoints.
- `Ctrl+A` намеренно выбирает все retained non-hidden blocks, включая блоки, не materialized в текущем viewport. Скрытые пользователем и удалённые из timeline блоки исключаются.
- Визуальная длина ghost ограничена приблизительным лимитом символов и доступной шириной; принимается всегда исходная неусечённая suggestion.
- Точная доступность `Ctrl+A` при фокусе во вложенном selectable `TextView` должна быть подтверждена на macOS; timeline-level capture handler добавлен для этого сценария.

## Что важно для следующей итерации

- Сначала выполнить полный Cargo gate и исправить любые API/type errors без ослабления `-D warnings`.
- Пройти ручную macOS-матрицу из этого отчёта и приложить screenshots/logs для каждого непрошедшего сценария.
- Если требуется точное посимвольное выделение через несколько блоков, нужен единый selection adapter/canvas с глобальными text offsets; это отдельная архитектурная задача, а не дальнейшее расширение block-range workaround.
- После успешных Cargo и macOS checks можно повысить candidate до `current` и начать следующую iteration от него.
