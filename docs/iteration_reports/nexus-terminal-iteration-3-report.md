# Nexus Terminal — отчёт по итерации 3

**Статус:** PARTIAL  
**Дата:** 30 июля 2026 года  
**Проект:** `nexus-terminal`  
**Основной источник кода:** `archive_v3.zip`  
**Сопровождающие материалы:** `current-8.png`, `termius-1.png`, `termius-2.png`, ТЗ и ADR из `docs/` и `docs/specs/`

## Что сделано

1. Исправлена нижняя привязка короткой блочной ленты. Свободное место теперь остаётся над блоками, а последние блоки располагаются непосредственно над composer. При длинной истории spacer сжимается, и лента продолжает работать как обычный scroll-контейнер.

2. Реализован UX восстановления SSH-сессии в той же вкладке:
   - при завершённом, разорванном или упавшем SSH channel поверх терминальной области появляется центральная карточка;
   - карточка предлагает нажать любую клавишу или кликнуть для восстановления;
   - повторное подключение заменяет pane внутри существующей вкладки, а не создаёт новую вкладку;
   - во время подключения отображается spinner в центре и во вкладке;
   - отображается ограниченный журнал стадий: подготовка профиля, ControlMaster, host-key/auth prompt, проверка сокета и готовность нового terminal channel;
   - восстановление не выдаётся за продолжение старого remote process: открывается новый интерактивный SSH channel.

3. Переработано отображение SFTP browser и transfer queue:
   - исправлены невидимые кнопки Back, Forward, Up и Refresh;
   - добавлены устойчивые текстовые badges `DIR`, `FILE`, `LINK`, не зависящие от наличия символа в выбранном шрифте;
   - loading directory теперь имеет spinner и явный текст состояния;
   - у файлов видны состояния активного download и завершённого download;
   - transfer center показывает направление, state, имя, прогресс, объём, скорость, ETA, attempt, ошибку, Cancel и Retry;
   - transport state machine теперь публикует `Queued`, `Connecting`, `Running`, `Finalizing`, `Completed`, `Failed`, `Cancelled`;
   - перед atomic finalize upload/download публикуется отдельное состояние `Finalizing`.

4. Исправлен lifecycle native history picker:
   - Enter/Tab забирает выбранную запись из overlay, закрывает picker, очищает его query, переносит команду в composer, ставит caret в конец и возвращает фокус editor;
   - устранено промежуточное состояние с пустым composer без placeholder;
   - операция принятия результата сделана idempotent относительно уже закрытого overlay.

5. Изменена обработка `Ctrl+C` и `Ctrl+Z`:
   - в `NexusOverlay` сочетание только закрывает picker и восстанавливает исходный draft;
   - в `NexusPrompt` сочетание очищает draft, path decorations и ghost suggestion;
   - в running/capture/TUI режимах эти сочетания не перехватываются prompt layer и остаются terminal input.

6. Добавлен read-only поиск по системной shell history:
   - поддерживаются `$HISTFILE`, `~/.zsh_history`, `~/.zshhistory`, `~/.bash_history` и `ZDOTDIR`;
   - результаты объединяются с Nexus SQLite history;
   - выводятся цветной badge `bash`/`zsh`, имя файла и номер строки;
   - чтение выполняется только при запросе `Ctrl+R`, в отдельном bounded worker;
   - установлен лимит 32 MiB на один history file и лимит результатов;
   - очевидные password/token/API-key команды отбрасываются до показа;
   - внешние записи не импортируются и не записываются в Nexus DB.

7. Усилен Git context:
   - основной путь по-прежнему использует bounded `git` CLI без network/credential prompts;
   - при недоступности или ошибке CLI добавлен filesystem fallback по `.git` directory/worktree marker;
   - fallback определяет repository root, полное имя branch, detached HEAD и operation marker;
   - fallback помечается `stale`, поскольку без успешного `git status --porcelain=v2` нельзя честно показать counts изменений.

8. Улучшена визуальная семантика input/history/output:
   - history rows используют консервативный shell lexer и разные цвета для command, options, strings, variables, operators и comments;
   - native composer сохраняет существующий `code_editor("bash")` syntax layer как безопасный общий baseline для bash/zsh input;
   - существующие пути сохраняют diagnostic underline и дополнительно дают зелёный validation chip;
   - IPv4 addresses подсвечиваются линейным без-regex проходом только в completed semantic blocks и только там, где программа не задала собственный foreground color;
   - live `TerminalView`, alternate screen и TUI hot path не усложнялись.

9. Унифицированы состояния вкладок:
   - выделен фиксированный slot под local/SSH icon;
   - local tab показывает `>_`, SSH tab — remote marker;
   - starting/resolving/authenticating/reconnecting отображаются spinner;
   - exit/disconnect/failure отражаются отдельным status dot;
   - выравнивание title/branch/status не меняется при появлении spinner.

10. Исправлено положение контекстного меню блока: меню трёх точек открывается вверх и не уходит под нижний composer.

11. Подключена иконка для development launch на macOS:
   - `just dev` теперь собирает временный `.app` в `target/dev/Nexus Terminal.app`;
   - в bundle копируются `Info.plist`, `NexusTerminal.icns`, themes и shell integration assets;
   - выполняется ad-hoc codesign при наличии `codesign`;
   - `just run` сохранён как raw `cargo run` для отладки запуска без bundle.

12. Проверена архитектура terminal core. Переносить проект с собственного terminal state на `alacritty_terminal` не требуется: authoritative live terminal surface уже создаётся через `gpui_terminal::TerminalView`, который является адаптером над `alacritty_terminal`. Локальный `vte` остаётся только в bounded semantic projection для OSC/CWD/block metadata и не владеет live terminal grid.

## Изменённые и новые файлы

| Путь | Что и зачем |
|---|---|
| `Justfile` | `just dev` переведён на запуск development `.app` bundle с иконкой. |
| `scripts/dev-macos.sh` | Новый безопасный macOS dev launcher с bundle assembly и ad-hoc signing. |
| `docs/DEVELOPMENT.md` | Документировано различие `just dev` и raw `just run`. |
| `crates/nexus-intelligence/src/shell_history.rs` | Новый bounded read-only provider системной bash/zsh history. |
| `crates/nexus-intelligence/src/lib.rs` | Экспорт shell-history provider. |
| `crates/nexus-intelligence/src/git.rs` | Filesystem fallback для repository root/branch/detached state/operation. |
| `crates/nexus-ssh/src/openssh.rs` | Подробные connection-stage events для progress UI. |
| `crates/nexus-ssh/src/service.rs` | Публикация transfer state `Queued`. |
| `crates/nexus-ssh/src/sftp.rs` | Публикация `Finalizing` перед atomic rename/finalization. |
| `crates/nexus-ui/src/actions.rs` | Context-aware bindings для очистки prompt/закрытия overlay. |
| `crates/nexus-ui/src/services.rs` | Подключение `ShellHistoryService`. |
| `crates/nexus-ui/src/pane.rs` | Bottom anchoring, history acceptance fix, system history, syntax preview, path state, IPv4 decoration, overlay/menu fixes. |
| `crates/nexus-ui/src/workspace.rs` | SSH reconnect UX, stage logs, tab spinner/status, SFTP browser, transfer cards/state/actions. |
| `MANIFEST.sha256` | Пересчитан после всех изменений. |

## Архитектурные решения, важные для следующих итераций

1. **Reconnect создаёт новый channel, а не обещает восстановление процесса.** Живой remote command может пережить сеть только через explicit tmux/screen reconnect profile; Nexus не replay-ит keystrokes и не повторяет команды.

2. **Connection progress строится из typed lifecycle events.** UI не парсит произвольный stderr как state machine. Короткий stderr/detail используется только как диагностическая строка внутри уже известного этапа.

3. **System shell history — дополнительный read-only provider.** Она не импортируется автоматически в SQLite, не модифицируется и не участвует в Nexus deletion action.

4. **Live terminal renderer не обогащается regex-парсингом.** IPv4 decoration ограничена completed block representation. Это сохраняет основной byte-to-frame path и TUI compatibility.

5. **Path highlighting остаётся безопасным.** Проверяются только вероятные path tokens; не выполняются glob, command substitution, process substitution, sourcing или shell expansion.

6. **`alacritty_terminal` уже является authoritative terminal core.** `nexus-terminal`/`vte` не следует расширять до второго terminal emulator; его роль — presentation-safe semantic projection.

7. **Server-side ZIP directory download не добавлялся.** Запуск `zip`/`tar` на сервере потребовал бы отдельного typed background-command boundary, remote free-space limits, timeout/cancel, temporary-file ownership и crash cleanup. До такого ADR directory download должен оставаться SFTP-recursive задачей, а не скрытой shell-командой.

## Проверки

| Команда | Результат | Примечание |
|---|---|---|
| `unzip -t /mnt/data/archive_v3.zip` | passed | Основной входной архив цел. |
| `python3 scripts/static-validate.py` | passed | Проверены workspace structure, required assets, shell syntax и terminal-core contract. |
| `bash -n scripts/*.sh` | passed | Включая новый `scripts/dev-macos.sh`. |
| `python3 -m py_compile scripts/*.py` | passed | Python scripts синтаксически корректны; generated cache удалён. |
| TOML parse всех `Cargo.toml` через Python `tomllib` | passed | Workspace и crate manifests читаются. |
| Rust delimiter scan всех `crates/**/*.rs` | passed | Проверены парные `{}`, `[]`, `()` с исключением strings/comments. Это не заменяет компилятор. |
| `git diff --check` | passed | Нет whitespace errors/conflict markers. |
| `sha256sum -c MANIFEST.sha256` | passed | Все 159 tracked payload files совпадают с manifest. |
| obvious-secret scan | passed | Private-key/password/token literals в payload не обнаружены. |
| `cargo fmt --all -- --check` | not-run | В execution environment отсутствуют `cargo` и `rustfmt`. |
| `cargo check --workspace --all-targets --all-features` | not-run | В execution environment отсутствует Rust toolchain. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | В execution environment отсутствует Rust toolchain/Clippy. |
| `cargo test --workspace --all-features` | not-run | В execution environment отсутствует Rust toolchain. |
| `just dev` | not-run | В execution environment отсутствуют `just`, Rust toolchain и macOS GUI runtime. |

## Как собрать и запустить

На macOS из корня репозитория:

```bash
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just dev
```

Raw запуск без `.app` bundle:

```bash
RUST_LOG=nexus=info cargo run -p nexus-app
```

Release bundle:

```bash
just package-macos
```

## Ручная проверка

1. Открыть локальную вкладку, выполнить 1–3 короткие команды и убедиться, что блоки находятся у нижнего края над composer.
2. Проверить `Ctrl+R` → выбрать Nexus/bash/zsh запись → Enter: команда должна оказаться в composer и не выполняться автоматически.
3. Открыть `Ctrl+R` или `Ctrl+T`, нажать `Ctrl+C`: picker закрывается, исходный draft возвращается.
4. Ввести draft и нажать `Ctrl+C`/`Ctrl+Z`: draft очищается. В running/TUI режиме `Ctrl+C` должен по-прежнему уйти в PTY.
5. В Git repository проверить branch и `+N/~N/?N/!N`; затем временно сделать `git` недоступным и убедиться, что branch остаётся виден с `stale`.
6. Подключиться через SSH Manager и проверить spinner/stage log во время host-key/authentication.
7. Завершить remote shell командой `exit`, вернуться на вкладку и нажать любую клавишу: должна восстановиться та же вкладка с новым SSH channel.
8. Открыть SFTP browser, проверить Back/Forward/Up/Refresh, file-kind badges и loading spinner.
9. Скачать файл и проверить последовательность `Queued → Connecting → Running → Finalizing → Completed`, progress card, Cancel и Retry при ошибке.
10. Выполнить команду с IPv4 в обычном output и проверить accent только после формирования semantic block; цвет, заданный самой программой, должен сохраняться.
11. Запустить `just dev` и проверить иконку Nexus Terminal в Dock/Application Switcher.

## Известные ограничения

1. Rust-компиляция и запуск на macOS не были доступны в этой среде. Поэтому статус остаётся `PARTIAL`, даже при пройденных статических проверках.
2. Reconnect не восстанавливает живой remote process и не может продолжить незавершённый `htop`, `ping`, shell job или editor без tmux/screen.
3. Bash/zsh history parser является bounded line-oriented MVP. Сложные multiline zsh entries могут отображаться отдельными строками.
4. Filesystem Git fallback показывает root/branch/detached/operation, но не вычисляет counts; при fallback они остаются нулевыми и context помечается `stale`.
5. Native input component предоставляет syntax layer и diagnostic underline, но произвольная окраска каждого существующего path token в зелёный потребует отдельного custom text-decoration adapter. В этой итерации добавлены diagnostic underline и зелёный validation chip.
6. IPv4 decoration применяется к completed block output. Она не применяется к live `TerminalView`, alternate screen или программам, уже задавшим собственный foreground color.
7. SFTP directory archive/download, recursive folder transfer, persisted transfer recovery и resumable transfer остаются незавершёнными требованиями SSH Manager 1.0.
8. Полные этапы Infra-as-Files и Project Workspace Tabs из roadmap не реализовывались в этой итерации.

## Что важно для следующей итерации

1. Первым действием выполнить полный macOS build/fmt/clippy/test и исправить возможные расхождения API конкретных pinned GPUI/gpui-component версий.
2. Провести screenshot-driven pass для central SSH card, tab alignment, SFTP browser и transfer cards на реальном scale factor macOS.
3. Добавить integration tests для history acceptance/focus restoration и reconnect state transitions.
4. Определить отдельный ADR для recursive SFTP folder download и crash-safe partial cleanup; не использовать скрытый remote `tar`/`zip` без typed policy.
5. После стабилизации Classic Remote перейти к verified Enhanced Remote integration, не пытаясь угадывать remote prompt.
