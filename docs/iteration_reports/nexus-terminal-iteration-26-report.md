# Nexus Terminal — iteration 26 report

## Статус

**PARTIAL**

Основным источником итерации является `nexus-terminal-iteration-25-result.zip`. Дополнительных архивов и новых скриншотов для этой итерации не было. Кандидат подготовлен как полное исходное дерево, но не перенесён в `/workspace/projects/nexus-terminal/current`: в доступной Linux-среде отсутствуют Rust toolchain и macOS/GPUI runtime, поэтому типовая совместимость и фактическая доставка клавиатуры в PTY должны быть подтверждены на целевой системе.

## Что сделано

### Единый ввод в foreground-процесс для обоих layouts

Выполняющаяся локальная команда теперь получает отдельного владельца клавиатурного фокуса на уровне pane. Ввод больше не зависит от того, существует ли на экране заблокированный composer и смонтирован ли `TerminalView`.

Foreground ownership активируется, когда текущий блок находится в `Submitted`, `Running` или `RunningUnconfirmed`, а также при `InlinePassthrough`. Это закрывает промежуток сразу после Enter, когда блок уже создан, но shell integration ещё может показывать `NativePrompt`.

В foreground PTY направляются:

- обычный UTF-8-текст;
- Enter, Escape, Backspace, Tab и Shift+Tab;
- стрелки, Home/End, PageUp/PageDown, Insert/Delete;
- F1–F12;
- Ctrl-комбинации, включая `Ctrl+Z`, `Ctrl+\` и `Ctrl+D`;
- Alt-ввод и модифицированные xterm navigation/function sequences;
- bounded clipboard paste с bracketed-paste framing при активном terminal mode.

`Ctrl+C` сохраняет отдельный session interrupt path, чтобы ETX и lifecycle блока оставались согласованными. Системные macOS shortcuts остаются приложению; `Cmd+V` обрабатывается отдельным scoped foreground-paste action.

### Полный Warp-style lifecycle

Режим **Warp-style blocks** теперь реализован как отдельная компоновка, а не как скрытие только editor surface:

1. После submit полностью исчезает нижний footer: CWD, Git badges, поле ввода и его служебная строка.
2. Активный running block занимает освободившееся нижнее место.
3. Его минимальный начальный бюджет равен однострочному footer: 92 px с учётом существующего верхнего интервала блока.
4. При появлении вывода блок растёт вверх внутри bottom-anchored timeline.
5. После завершения готовый блок остаётся в timeline, а CWD/Git/input возвращаются ниже него.

Никакого перехода в full-terminal по таймеру или длительности команды нет.

### Pinned command bar

Режим **Pinned command bar** сохраняет CWD/Git и заблокированное поле с сообщением `Command is running… Press Ctrl+C to stop (Ns)`. Он использует тот же pane-level input router, что и Warp-style режим; различается только представление.

### Защита alternate-screen приложений

`AlternateScreenCapture` остаётся авторитетным terminal protocol state. При входе Vim, Neovim, tmux, htop или другой fullscreen программы pane-level block input отключается, отображается существующий `TerminalView`, а фокус передаётся его terminal entity. Настройка running-command layout не может переопределить alternate screen.

## Изменённые и новые файлы

- `crates/nexus-ui/src/actions.rs` → foreground paste action и scoped `Cmd+V` binding для выполняющейся программы.
- `crates/nexus-ui/src/pane.rs` → pane-owned foreground focus, active-block input ownership, terminal key encoder, modified key sequences, bounded bracketed paste, полное удаление footer в Warp mode, эквивалентная геометрия running block, alternate-screen routing и unit tests.
- `scripts/static-validate.py` → iteration 26 contracts для focus ordering, key routing, Warp geometry, paste и отсутствия timed terminal handoff.
- `docs/ITERATION_26_FOREGROUND_INPUT_AND_WARP_FLOW_2026-08-01.md` → архитектурный контракт, UX-последовательность и ручная матрица проверки.
- `README.md` → актуализированное поведение foreground input и Warp-style lifecycle.
- `CHANGELOG.md` → запись версии 0.3.26.
- `docs/IMPLEMENTATION_STATUS.md` → состояние реализации и оставшиеся native gates.
- `docs/VALIDATION_REPORT.md` → фактические source/package checks итерации 26.
- `MANIFEST.sha256` → пересозданный checksum manifest итогового дерева.

## Архитектурные решения для следующих итераций

1. Владелец клавиатуры foreground-процесса — pane-level focus handle, а не disabled input и не скрытый terminal widget.
2. Input ownership определяется lifecycle активного блока и terminal protocol state, а не видимостью UI-элемента.
3. Pinned и Warp-style layouts обязаны использовать один PTY input path; настройка меняет только геометрию.
4. Во время foreground ownership timeline selection contexts отключаются, чтобы `Ctrl+A`, `Ctrl+C` и другие terminal control keys не перехватывались историей блоков.
5. Platform shortcuts остаются у приложения. Терминальные control/text/navigation keys принадлежат foreground-процессу.
6. Alternate screen всегда сильнее product layout и использует существующий `TerminalView` без дополнительных terminal instances.
7. Warp running block заменяет стабильный вертикальный budget footer и растёт вверх; завершённый block не перемещается при возврате footer.
8. Запрещён автоматический full-terminal handoff по таймеру.

## Проверки

| Команда / проверка | Результат | Причина / примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 207 файлов; local dependencies, TOML/plist, assets, Rust lexical scan, shell syntax и iteration 17–26 contracts. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration синтаксически корректна. |
| `bash -n scripts/*.sh` | passed | Bash-скрипты синтаксически корректны. |
| Python source compilation | passed | Все Python-источники скомпилированы из текста без создания cache artifacts. |
| TOML/plist parse | passed | Все TOML и plist успешно разобраны стандартными Python parsers. |
| `python3 scripts/git-review-stress-fixture.py --force /tmp/nexus-git-review-iteration26-fixture` | passed | Fixture: 2000 additions, 400 deletions, 2408 patch lines. |
| `git diff --no-index --check <iteration-25> <iteration-26>` | passed | stdout/stderr пусты; status 1 соответствует различию деревьев, whitespace diagnostics отсутствуют. |
| Foreground key source audit | passed | Dedicated focus, active-block ownership, ordinary/modified key encoding, Shift+Tab, interrupt и bracketed paste присутствуют. |
| Warp lifecycle source audit | passed | Весь footer удаляется на время running block; initial budget эквивалентен footer; timed handoff отсутствует. |
| Alternate-screen source audit | passed | Alternate screen исключён из block-input ownership и продолжает рендерить/focus существующий `TerminalView`. |
| Secret/cache/build artifact scan | passed | Common credential patterns и запрещённые target/build/dist/node_modules/cache paths не обнаружены. |
| `MANIFEST.sha256` verification | passed | Все 206 перечисленных файлов совпадают с checksum manifest; сам manifest исключён из самохэширования. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found` в packaging environment. |
| `cargo check --workspace --all-features` | not-run | `cargo: command not found`. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found`. |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found`; добавленные Rust unit tests не выполнены. |
| zsh syntax/runtime | not-run | `zsh` отсутствует в контейнере. |
| macOS GPUI/AppKit/PTY/Vim manual matrix | not-run | Нужны целевая macOS, Metal/AppKit, реальный keyboard dispatch и PTY. |

## Как собрать и запустить

На Apple Silicon macOS 14+ из корня распакованного проекта:

```bash
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
python3 scripts/static-validate.py
cargo run -p nexus-app
```

## Как проверить вручную

1. Открыть Settings → General → Running command layout.
2. Выбрать **Pinned command bar**, выполнить `ping 8.8.8.8` и проверить, что поле заблокировано, timer обновляется раз в секунду, а `Ctrl+C` завершает команду.
3. Во время running command проверить печатный ввод, Enter, Escape, Backspace, Tab/Shift+Tab, arrows, Home/End, PageUp/PageDown, F-keys, `Ctrl+Z`, `fg`, `Ctrl+D` и `Ctrl+\` в программах, которые читают stdin.
4. Кликнуть по output running block и повторить клавиши: focus должен остаться у foreground process.
5. Вставить multiline clipboard content в программу с bracketed paste и без него.
6. Выбрать **Warp-style blocks**. После Enter должны одновременно исчезнуть CWD, Git badges и input; running block должен занять их нижний budget без скачка предыдущих блоков и расти вверх.
7. Завершить или прервать команду: completed block остаётся над вернувшимися badges/input.
8. Запустить Vim/Neovim, tmux и htop; проверить full-screen rendering, Escape, insert/normal modes, arrows, Ctrl-клавиши, resize и выход обратно в block timeline.
9. Повторить пункты 2–8 для короткой команды, долгой команды, команды без вывода и команды с непрерывным выводом.

## Известные ограничения

- Rust type/API compatibility не подтверждена, поскольку Cargo отсутствует в текущей среде.
- Реальная очередность GPUI key binding, capture phase и pane focus должна быть подтверждена на macOS.
- `Cmd`-комбинации намеренно остаются системными; отдельно нужно проверить `Cmd+V`, `Cmd+C`, `Cmd+W` и IME в AppKit.
- Не проведены native tests alternate-screen переходов и Vim/tmux keyboard matrix.
- Геометрия 92 px проверена source-level contract и unit test, но требует визуального теста на фактическом font scale и нескольких размерах окна.
- Кандидат не заменяет persistent `current` до прохождения Cargo и macOS gates.

## Что важно для следующей итерации

- Сначала предоставить полный вывод `cargo fmt/check/clippy/test`; при ошибке GPUI API исправлять текущий pane-owned router, не возвращать hidden composer или второй `TerminalView`.
- Записать короткое видео Pinned и Warp-style режимов с `ping`, stdin-reading program и Vim.
- Проверить, что никакой global/timeline binding не перехватывает control/navigation keys во время running block.
- При проблемах с отдельными key combinations расширять общий terminal encoder contract и его tests, не добавлять ad-hoc handlers в layouts.
- После функциональной приёмки измерить input-to-PTY latency и проверить отсутствие repaint/timer нагрузки в Warp mode.
