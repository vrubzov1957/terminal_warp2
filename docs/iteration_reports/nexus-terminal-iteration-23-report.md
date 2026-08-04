# Nexus Terminal — отчёт по итерации 23

## Статус: PARTIAL

Кандидат итерации 23 подготовлен как полное состояние репозитория. Основной дефект Git Review устранён архитектурно: diff больше не строится как retained-дерево из тысяч GPUI-элементов. Вместо этого используется immutable snapshot, компактный индекс строк и виртуализированный fixed-height list, материализующий только видимый диапазон. Дополнительно скрытый terminal/timeline tree вообще не строится, пока полноэкранный Git Review перекрывает pane.

Кандидат не продвинут в `/workspace/projects/nexus-terminal/current/`: в среде отсутствует Rust toolchain, а macOS/GPUI runtime недоступен. Статические, структурные, system-Git, checksum- и package-проверки пройдены. Компиляция, `rustfmt`, Clippy, Cargo tests и измерение FPS/Instruments на macOS остаются обязательными до статуса SUCCESS.

## Исходная точка и роль материалов

- Основной источник этой итерации: `nexus-terminal-iteration-22-result.zip`, то есть полный кандидат предыдущей итерации, который пользователь запустил и протестировал.
- Текст наблюдений пользователя является заданием итерации 23 и имеет приоритет над сохранёнными планами.
- Упомянутые `current-23-input` и `current-23-wait` не были доступны как файлы в build-среде; исправления компоновки выполнены по точному текстовому описанию поведения.
- Архивы `archive_v20.zip` и ранние ТЗ не смешивались заново с текущей кодовой базой: они остаются исторической архитектурной основой, а не новым source-of-truth срезом.

## Что сделано

### 1. Git Review переведён на виртуализированный renderer

Причина вязкости была в UI-пути, а не в `git diff`: прежняя реализация на каждом render:

- глубоко клонировала `GitReviewSnapshot`;
- клонировала выбранный `GitFileDiff`;
- клонировала до 5 000 строк;
- создавала GPUI element subtree для каждой строки, включая невидимые;
- повторяла эту работу при любом repaint: hover меню, mascot frame, window event и других `notify`.

Новая схема:

```text
bounded Git worker
  -> Arc<GitReviewSnapshot>
  -> compact row index: hunk/line coordinates
  -> gpui::uniform_list
  -> materialization only for visible fixed-height rows
```

Реализовано:

- snapshot хранится через `Arc`, без deep clone содержимого diff;
- row cache хранит координаты `hunk_index/line_index`, а не копии строк;
- hunk header, diff line и truncation notice имеют единую высоту 22 px;
- `UniformListScrollHandle` сохраняет стабильную scroll identity;
- word-level spans разворачиваются только для видимых строк и не сортируются/клонируются во время paint;
- смена выбранного файла перестраивает только компактный индекс строк и сбрасывает list handle;
- сохранён hard limit 100 000 строк и отдельные binary/empty states;
- пока Git Review открыт, occluded terminal/capture/timeline tree не строится вообще.

Последний пункт важен: overlay больше не заставляет приложение одновременно рендерить и diff, и полностью скрытую терминальную ленту.

### 2. Добавлен воспроизводимый stress fixture

Добавлен `scripts/git-review-stress-fixture.py`, который создаёт отдельный Git-репозиторий с точным working-tree diff:

- 2 000 additions;
- 400 deletions;
- 2 408 строк unified patch с `--unified=3`.

Fixture проверяет `git diff --numstat` самостоятельно и пригоден для release-build FPS/Instruments gate на macOS.

### 3. Проведён аудит других потенциально больших UI-путей

- Terminal timeline уже ограничен `max_materialized_blocks` и `max_materialized_lines_per_block`; по умолчанию материализуются последние 50 блоков, а не вся история.
- Completion/history/file overlays уже используют малое visible window, а не весь набор результатов.
- Terminal snapshots и worker queues остаются bounded/latest-wins согласно существующей архитектуре.
- Git Review был единственным найденным путём, где тысячи строк безусловно превращались в retained GPUI tree.
- File sidebar Git Review пока остаётся обычным scroll container, поскольку он содержит file metadata, а не тысячи text-layout строк. При подтверждённом сценарии с тысячами changed files его следует перевести на тот же virtual-list primitive отдельной итерацией.
- SSH/workspace inventories также остаются кандидатами на виртуализацию только при реальном профиле нагрузки; сейчас они не были причиной наблюдаемой деградации.

### 4. Убрано stale предупреждение для пустого composer

- Empty и whitespace-only drafts теперь немедленно очищают path decorations, command decorations, ghost suggestion и Input diagnostics.
- После submit editor snapshot обновляется уже после очистки `InputState`, поэтому предыдущий `Missing` diagnostic не переносится в пустое поле.
- `CompletionBroker` также возвращает пустой набор command decorations для whitespace-only текста и для неподтверждённого prompt.
- Late path-validation response проходит generation check, а финальный diagnostic application дополнительно проверяет фактическое содержимое editor.

### 5. Mascot получил фиксированную геометрию

- Variable-width текст `ready/completed/...` удалён из компактного title-bar control.
- Весь mascot control имеет фиксированную ширину 66 px.
- Face slot имеет фиксированную ширину 52 px.
- Смена состояния и ширины Unicode-кадра больше не двигает mascot и соседние controls.
- Состояние остаётся видно через face, tint/border и AI/activity panel по клику.
- Idle breathing замедлено: `frame_hold = 8` при максимальном clock 10 Hz, то есть кадр меняется примерно 1,25 раза в секунду.
- Reduced Motion и отключённая animation по-прежнему фиксируют static pose.

### 6. Composer остаётся стабильным во время выполнения команды

Для локального non-fullscreen `InlinePassthrough` больше не используется отдельный footer с `...`.

Сохраняются:

- CWD chip;
- Git branch chip;
- `+−` Git Review chip;
- высота и рамка composer;
- control zone справа.

При этом:

- реальный `InputState` не рендерится и не получает focus;
- поле показывает `Command is running…`;
- доступны `Terminal input` и `Interrupt`;
- после следующего verified prompt возвращается обычный editable composer;
- alternate-screen/full capture по-прежнему полностью заменяет timeline/composer, как требует terminal compatibility.

Команда и её block lifecycle не подменяются фиктивной анимацией: pending output остаётся частью уже созданного command block.

## Изменённые и новые файлы

| Путь | Что и зачем |
|---|---|
| `CHANGELOG.md` | Добавлен раздел 0.3.23 с фактическим scope итерации. |
| `MANIFEST.sha256` | Пересобран checksum manifest полного repository state. |
| `README.md` | Обновлены описание виртуализированного Git Review, mascot geometry и running composer. |
| `assets/mascot/nexus-mascot.toml` | Замедлены breathing frames и уточнены idle poses. |
| `crates/nexus-ergonomics/src/lib.rs` | Whitespace-only и unconfirmed drafts исключены из command validity diagnostics. |
| `crates/nexus-ui/src/pane.rs` | `Arc` snapshot, row-index cache, `uniform_list`, hidden-tree suppression, blank diagnostic cleanup и стабильный locked composer во время команды. |
| `crates/nexus-ui/src/workspace.rs` | Удалён variable-width state label, зафиксированы mascot/control widths и скорректирован top-bar budget. |
| `docs/IMPLEMENTATION_STATUS.md` | Зафиксировано состояние hardening итерации 23. |
| `docs/ITERATION_23_GIT_REVIEW_VIRTUALIZATION_COMPOSER_STABILITY_2026-08-01.md` | Полное инженерное описание причины, решения и manual acceptance. |
| `docs/VALIDATION_REPORT.md` | Добавлены iteration-specific validation gates. |
| `docs/benchmarks/README.md` | Добавлен сценарий профилирования большого Git diff. |
| `scripts/git-review-stress-fixture.py` | Новый детерминированный `+2000/-400` performance fixture. |
| `scripts/static-validate.py` | Контракты виртуализации, locked composer, blank diagnostics и fixed mascot geometry. |

## Архитектурные решения для следующих итераций

1. Большой text list в GPUI не должен строиться как полный retained subtree. Для fixed-height rows используется `uniform_list`; для variable-height content требуется отдельная виртуализированная модель с height cache.
2. Render state хранит immutable domain snapshot через `Arc`; UI cache хранит IDs/indices, а не дублирует payload.
3. Word-level/syntax decoration вычисляется для visible rows или заранее вне paint, но не для всей коллекции при каждом repaint.
4. Full-pane surface не строит occluded UI под собой.
5. Mascot clock не является причиной для пересборки тысяч скрытых элементов; mascot остаётся shared projection, но тяжёлые pane surfaces обязаны быть виртуализированы/изолированы.
6. Reduced Motion управляет motion, но не должен быть способом «лечить» производительность основного renderer.
7. Empty editor является отдельным invariant: он не имеет command/path diagnostics и ghost suggestion.
8. Running local command сохраняет composer chrome, но editable input остаётся запрещён до verified prompt.
9. Alternate-screen и explicit terminal capture остаются приоритетнее декоративной стабильности composer.
10. До реального release-build профиля нельзя заявлять конкретный FPS или latency target как достигнутый.

## Проверки

| Команда / проверка | Результат | Причина / вывод |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 204 файла; workspace/local dependencies, TOML/plist, Rust lexical scan, shell assets и iteration contracts прошли. |
| Python AST parse для `scripts/*.py` | passed | Все Python scripts синтаксически разобраны без создания cache files. |
| TOML parse всех `*.toml` | passed | Успешно разобраны 25 TOML-файлов. |
| `bash -n scripts/*.sh` | passed | Bash-compatible scripts синтаксически валидны. |
| `git diff --no-index --check /tmp/nexus22 /tmp/nexus23` | passed | Команда вернула обычный exit 1 из-за наличия diff, но не вывела whitespace errors. |
| `python3 scripts/git-review-stress-fixture.py /tmp/nexus-git-review-stress --force` | passed | Fixture создал и подтвердил `2000 additions / 400 deletions`; patch length 2 408 lines. |
| `sha256sum -c MANIFEST.sha256` | passed | Все 203 manifest entries совпадают. |
| Artifact hygiene scan | passed | Нет `target/build/dist/node_modules`, cache directories, logs, `.DS_Store`, symlinks или private-key/API-key markers. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found`, exit 127. |
| GPUI release-build FPS/Instruments | not-run | Текущая среда Linux, без AppKit/Metal/macOS runtime. |

Компиляция и runtime performance success не заявляются.

## Как собрать и запустить

На Apple Silicon macOS 14+ из корня распакованного репозитория:

```bash
rustup toolchain install 1.90.0 --profile minimal --component rustfmt --component clippy
rustup override set 1.90.0

cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features

RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Короткая команда проекта:

```bash
just run
```

## Как проверить вручную на macOS

### Большой Git Review

```bash
python3 scripts/git-review-stress-fixture.py /tmp/nexus-git-review-stress --force
cd /tmp/nexus-git-review-stress
```

1. Запустить Nexus в release-сборке либо открыть этот repository в приложении.
2. Нажать `+−`.
3. Прокрутить весь 2 408-line patch.
4. Одновременно открывать/закрывать menus, двигать mouse и переключать selected file/mode.
5. Проверить, что mascot animation on/off и Reduced Motion не меняют responsiveness Git Review.
6. В Instruments записать Main Thread, Core Animation FPS и allocations.
7. Убедиться, что количество одновременно materialized diff-row элементов соответствует viewport с небольшим overscan, а не полному patch.
8. Повторить с 20 000+ строк и убедиться, что viewer остаётся responsive; hard-limit state должен быть явным.

### Empty diagnostic

1. Ввести несуществующую команду и дождаться warning.
2. Очистить field через Backspace/Cmd+A/Delete.
3. Проверить, что popup/underline исчезают сразу и не возвращаются после late async response.
4. Повторить с field, содержащим только пробелы.
5. Submit несуществующую команду и проверить, что очищенный composer не наследует diagnostic.

### Stable running composer

1. Выполнить `sleep 3` или команду с задержкой до первого output.
2. Проверить, что CWD, branch и `+−` не исчезают.
3. Проверить, что composer не меняет высоту и показывает `Command is running…`.
4. Убедиться, что field не получает caret/focus и новый draft нельзя ввести до prompt.
5. Нажать `Interrupt` и проверить `Ctrl+C` lifecycle.
6. Нажать `Terminal input` для команды, реально ожидающей stdin.
7. Запустить Vim/htop/tmux и проверить, что alternate-screen capture по-прежнему заменяет composer.

### Mascot

1. Переключить Idle/Working/Success/Error/AI states.
2. Убедиться, что face и соседние title-bar controls не сдвигаются.
3. Проверить breathing в Idle, затем Reduced Motion и `Animate mascot = off`.
4. Проверить, что disabled mascot не оставляет пустую ширину в top bar.

## Известные ограничения

- Rust source не прошёл native `rustfmt`, type-check, Clippy и Cargo tests в этой среде.
- GPUI 0.2.2 API compatibility `uniform_list`/scroll handle должна быть подтверждена компилятором.
- Плавность и отсутствие frame stalls не измерены на macOS; архитектура устранена по source-path analysis, но performance acceptance требует Instruments.
- File sidebar Git Review пока materializes все changed-file metadata rows. Это не было причиной `+2000/-400` line diff lag, но repository с тысячами changed files требует отдельного profile.
- Terminal timeline ограничен caps, но не является полноценным variable-height virtual list; очень большие значения пользовательских caps могут ухудшать render cost.
- Syntax highlighting внутри diff по-прежнему не является full language grammar pipeline; текущий viewer использует line/status colors и bounded word-level spans.
- During local `InlinePassthrough` composer остаётся locked. Очередь нескольких native commands до возврата prompt не добавлялась.
- SSH panes и явно expanded inline capture продолжают показывать terminal surface вместо composer — это намеренная compatibility policy.
- Mascot text label удалён; accessible/activity state должен оставаться продублирован в соответствующей panel/status UI.

## Что важно для следующей итерации

1. Сначала выполнить Rust 1.90.0 quality gates и исправить все type/rustfmt/Clippy/test failures.
2. Провести release-build Instruments profile именно на `+2000/-400`, затем на 20k и 100k line cases.
3. Зафиксировать метрики: main-thread frame time P50/P95/P99, allocations per scroll frame, visible row count, RSS и time-to-first-diff.
4. При обнаружении давления от file sidebar перевести его на отдельный fixed-height virtual list.
5. Отдельно профилировать terminal timeline с максимальными разрешёнными block/line caps; при необходимости внедрить variable-height virtualization с measured-height cache.
6. Проверить focus routing locked composer/Terminal input/alternate-screen на macOS.
7. После успешных gates продвинуть iteration-23 candidate в `/workspace/projects/nexus-terminal/current/` и сохранить предыдущий verified state для rollback.
8. Не добавлять Git mutation или AI side effects до подтверждения отзывчивости read-only Git Review и базового terminal UI.
