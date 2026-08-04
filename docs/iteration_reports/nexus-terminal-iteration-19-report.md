# Nexus Terminal — отчёт по итерации 19

## Статус: PARTIAL

Кандидат репозитория собран и прошёл доступные статические и упаковочные проверки. Статус не повышен до `SUCCESS`, потому что в среде сборки отсутствует Rust toolchain, а Linux-среда не позволяет выполнить живую проверку GPUI/AppKit, PTY и SFTP на macOS. Кандидат не продвинут в постоянный `current`.

## Источники и их роль

- Основной кодовый срез: `nexus-terminal-iteration-18-result.zip`, результат предыдущей принятой итерации. Нового основного архива в текущем сообщении не было.
- `cl_6_ergo.md`: продуктовый ориентир для Cmd+Hover, command validity и Remote Edit Phase A.
- `ch_6_ergo-2.md`: основной технический контракт для editor/output interaction ergonomics.
- `ch_6_ergo-1.md`: по фактическому содержимому это документ Project Workspace Tabs, а не второй документ editor ergonomics. Он использован только как ограничение совместимости с уже реализованными workspace environment/trust/history механизмами; дополнительный scope из него не открывался.

## Что сделано

### Боковая панель

- SSH перенесён в первую левую позицию и сделан секцией по умолчанию.
- Убраны emoji/молния из переключателей секций. SSH и Workspaces используют небольшие GPUI-примитивы: plug-подобный знак и сетку workspace.
- Контейнер панели и обе длинные коллекции получили корректную full-height/flex/min-height геометрию и вертикальный scrollbar.
- SFTP drag-and-drop оставлен только на видимой remote-directory поверхности SSH. В Workspaces обработчика drop нет.

### Command validity highlighting

- Добавлен консервативный resolver позиций команд в shell-тексте.
- Поддержаны pipeline/control boundaries, переводы строк, environment assignments и wrappers: `sudo`, `doas`, `env`, `command`, `builtin`, `exec`, `time`, `nohup`, `nice`, `ionice`.
- Dynamic/неоднозначные конструкции не помечаются как ошибки.
- Используются существующие catalog-источники alias/function/builtin и асинхронный PATH index; внешние процессы на каждое изменение текста не запускаются.
- Для Project Workspace построен отдельный PATH catalog, ключом которого служит immutable environment digest. Сканирование выполняется вне UI thread и ограничено 64 environment-кэшами.
- Явные executable paths (`./tool`, `/path/tool`) переданы существующему асинхронному path-validation service: отсутствующий путь, directory и non-executable file дают точный diagnostic.
- Missing command отображается диагностическим underline/error, а loading, remote Classic, dynamic и unknown остаются нейтральными.

### Cmd+Hover, Cmd+Click и контекстные действия

- В terminal projection сохранена exact OSC 8 hyperlink metadata.
- Добавлен bounded fallback recognizer для HTTP/HTTPS/mailto и распространённых `file:line[:column]` форм.
- Cmd+Hover показывает link affordance и status hint; Cmd+Click выполняет default action.
- Обычный click и drag остаются операциями выделения. Активное transcript selection блокирует accidental open.
- Secondary click по target открывает существующее block menu с действиями Open и Copy.
- Relative path резолвится от `cwd_before` конкретного command block, а не от текущего CWD панели.
- Local file с line/column открывается структурированными argv через Zed, затем VS Code; при недоступности используется системный handler.
- URI activation ограничен allowlist `https`, `http`, `mailto`.

### Remote Edit Phase A

- SFTP browser и remote path из вывода используют единый `SshService::start_remote_edit`.
- Реализована typed state model: preparing, downloading, ready, watching, uploading, saved, conflict, failed, closed.
- Remote file скачивается существующим SFTP transport в app-owned private temp directory с Unix permissions `0700/0600`.
- Directory, symlink, special file, binary content и файл больше 20 MiB не входят в text-edit workflow.
- После скачивания локальная копия открывается системным редактором.
- Stable local save определяется по mtime с debounce; upload выполняется существующим SFTP atomic-part/rename путём.
- Перед каждым upload повторно читается remote metadata fingerprint. При изменении remote file upload блокируется, локальная копия сохраняется.
- Повторное открытие того же `host + canonical path` фокусирует существующую локальную копию, а не создаёт второго writer.
- Watcher имеет конечный 12-часовой срок и не остаётся бесконечным фоновым worker.

### Документация и контроль регрессий

- Добавлен ADR-0022 и отдельный документ итерации 19.
- Обновлены Changelog и Implementation Status.
- Static validator расширен контрактами для порядка/scroll панели, typed targets, selection-safe activation, workspace PATH isolation и SFTP-only Remote Edit.
- Добавлены unit-test cases для command-position parser, output recognizers и remote file classification/temp-name sanitization.

## Изменённые и новые файлы

- `CHANGELOG.md` — запись версии 0.3.19.
- `crates/nexus-ergonomics/src/lib.rs` — command validity model, PATH catalogs, workspace environment scoping.
- `crates/nexus-intelligence/src/lib.rs` — экспорт output-target domain.
- `crates/nexus-intelligence/src/output_target.rs` — typed URI/path recognizers и scheme policy.
- `crates/nexus-intelligence/src/syntax.rs` — command-position/wrapper resolver и тесты.
- `crates/nexus-project-workspace/src/model.rs` — environment digest и PATH snapshot в pane context.
- `crates/nexus-project-workspace/src/service.rs` — передача resolved workspace PATH/digest в session context.
- `crates/nexus-ssh/src/lib.rs` — публичный экспорт Remote Edit domain.
- `crates/nexus-ssh/src/model.rs` — Remote Edit IDs, states, snapshots и event.
- `crates/nexus-ssh/src/service.rs` — Remote Edit Phase A lifecycle, SFTP watch/upload/conflict protection и тесты.
- `crates/nexus-ssh/src/sftp.rs` — структурированный metadata lookup для Remote Edit.
- `crates/nexus-ui/src/pane.rs` — command diagnostics, output target hit-testing, Cmd+Hover/Cmd+Click, target menu и open routing.
- `crates/nexus-ui/src/workspace.rs` — порядок/иконки/scroll side panel, Edit action в SFTP browser и Remote Edit event UX.
- `docs/IMPLEMENTATION_STATUS.md` — фактический статус MVP и границы.
- `docs/ITERATION_19_EDITOR_ERGONOMICS_REMOTE_EDIT_2026-07-31.md` — описание итерации.
- `docs/adr/0022-editor-output-interaction-and-remote-edit-phase-a.md` — архитектурное решение.
- `scripts/static-validate.py` — regression contracts итерации 19.
- `MANIFEST.sha256` — актуальный manifest полного репозитория.

## Архитектурные решения для следующих итераций

- Command semantic analysis расширяет существующий intelligence parser; второй shell parser не вводится.
- Unknown/dynamic/loading/Classic Remote являются neutral states.
- Project Workspace PATH catalog определяется environment digest; process PATH нельзя использовать для окончательного verdict внутри иного workspace env.
- Exact OSC 8 имеет приоритет над heuristic recognizers.
- Output target является typed entity; URI, local path и remote path не смешиваются.
- Selection имеет приоритет над target activation.
- Relative output path использует execution context исходного блока.
- Remote Edit использует только существующий SFTP stack; новый SCP path запрещён.
- Native editor Phase B и Windows/PowerShell/WSL требуют отдельных продуктового gate и ADR.

## Проверки

| Команда / проверка | Результат | Детали |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 189 файлов; TOML/plist/dependencies/source delimiters и contracts 17–19 |
| `PYTHONPYCACHEPREFIX=/tmp/nexus-pycache-19 python3 -m compileall -q scripts` | passed | Python scripts синтаксически валидны, pycache не попал в repo |
| `bash -n` для `scripts/*` и shell integration | passed | Bash syntax passed |
| TOML parse | passed | 21 файл |
| plist parse | passed | 1 файл |
| Changed/new UTF-8 и trailing whitespace | passed | 17 изменённых/новых text files на момент проверки |
| Forbidden build/cache/log artifacts | passed | target/build/dist/node_modules/__pycache__/pyc/log отсутствуют |
| Secret marker scan | passed | private-key/AWS/GitHub-token markers не обнаружены |
| `sha256sum -c MANIFEST.sha256` | passed | 188 записей |
| `unzip -t nexus-terminal-iteration-19-result.zip` | passed | compressed data без ошибок |
| Source ↔ extracted ZIP parity | passed | 189 файлов, byte-identical |
| `cargo fmt --all -- --check` | not-run | `bash: cargo: command not found` (exit 127) |
| `cargo check --workspace --all-targets --all-features` | not-run | `bash: cargo: command not found` (exit 127) |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `bash: cargo: command not found` (exit 127) |
| `cargo test --workspace --all-features` | not-run | `bash: cargo: command not found` (exit 127) |
| Live GPUI/AppKit/PTTY/SFTP test on macOS | not-run | macOS runtime отсутствует в assembly environment |

ZIP SHA-256:

`59f752606b929f1fce5300ca685d27ae1c86f50eb33fa6b36bdc70bb1746c17d`

## Как собрать и запустить

На macOS из распакованного репозитория:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run
```

Для backtrace:

```bash
RUST_LOG=nexus=info RUST_BACKTRACE=1 cargo run -p nexus-app
```

## Как проверить вручную

1. Открыть общую side panel. Убедиться, что SSH расположен первым, обе секции используют не-emoji icons, а длинные host/workspace lists прокручиваются колесом и trackpad.
2. Проверить SFTP drop: файл принимается только над открытой remote directory в SSH; при переключении на Workspaces drop не создаёт workspace и не запускает upload.
3. В native composer проверить `git status`, `gti status`, `sudo git status`, `env DEBUG=1 cargo test`, `echo ok | gti status`, `$TOOL --version`, `./missing-script` и non-executable local file.
4. Открыть Project Workspace с изменённым `PATH` и убедиться, что workspace-only executable распознаётся после фонового catalog build, а executable из process PATH, исключённый workspace environment, не получает ложное подтверждение.
5. Вывести URL и source location, например `printf 'https://example.com\nsrc/main.rs:42:7\n'`. Проверить Cmd+Hover, Cmd+Click, right-click Open/Copy и отсутствие открытия при обычном выделении текста.
6. Выполнить команды из двух разных CWD и проверить, что относительный путь в старом block открывается относительно CWD этого block.
7. Подключиться к SSH host, открыть SFTP browser и выбрать Edit у text file. Изменить локальную копию и проверить SFTP upload.
8. Повторить edit того же remote path: должна открыться существующая локальная копия.
9. Изменить remote file отдельно после download, затем сохранить local copy: Nexus должен показать conflict и не перезаписать remote file.
10. Проверить rejection directory, symlink, binary file и файла больше 20 MiB.

## Известные ограничения

- Нативная Rust-компиляция и live macOS validation не выполнены; это основной блокер `SUCCESS`.
- Полное stitching/indexing всех off-screen soft-wrapped logical lines ещё не реализовано как отдельный persistent target index. Exact OSC 8 и текущие projected lines поддерживаются.
- Tooltip с полным resolved executable source/path заменён текущим diagnostic/status UX; отдельный catalog diagnostics panel отсутствует.
- Выбор editor пока прагматичный: Zed → VS Code → system handler. Настраиваемый typed editor adapter/settings UI не завершён.
- Remote Edit Phase A не содержит встроенного diff viewer, overwrite/rebase conflict wizard и recovery center. При конфликте remote не перезаписывается, local copy сохраняется.
- Upload-on-save policy пока фиксирован для Phase A; per-workspace ask/manual policy не реализована.
- Remote relative path открывается только при наличии зафиксированного CWD блока; advisory base-directory picker отсутствует.
- Enhanced Remote command catalog не реализован; Classic/unknown remote validity остаётся нейтральной.
- Remote Edit Phase B и Windows/PowerShell/WSL сознательно не выполнялись.

## Что важно для следующей итерации

- Сначала прогнать native Cargo matrix и исправить любые GPUI 0.2.2/type/lifetime расхождения, не меняя принятые domain boundaries.
- Выполнить живую проверку pointer hit-testing, text selection и context-menu propagation на macOS.
- Проверить watcher/editor atomic-save behavior на Zed, VS Code и стандартных macOS editors.
- После стабилизации добавить typed configurable editor adapters и ask/manual upload policy.
- Отдельно решить приоритет полного logical-line target index и conflict/recovery UX; не смешивать это с embedded editor Phase B.

## Файлы результата

- `nexus-terminal-iteration-19-result.zip`
- `nexus-terminal-iteration-19-report.md`
