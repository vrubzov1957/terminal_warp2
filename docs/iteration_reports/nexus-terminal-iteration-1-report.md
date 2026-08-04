# Nexus Terminal — отчёт по итерации 1

**Статус: PARTIAL**

Итерация исправляет заявленные дефекты интерфейса, нативного поиска истории и managed SSH, не начиная этапы Infra-as-Files и Project Workspace. Исходником истины принят `archive_v2.zip`; остальные файлы использованы как ТЗ, roadmap и визуальные референсы.

Статус не может быть `SUCCESS`: в среде исполнения отсутствуют Rust/Cargo, `just` и macOS runtime, поэтому компиляция, Clippy, workspace tests и фактический запуск GPUI/OpenSSH не подтверждены. Кроме того, архив содержит фундамент этапа SSH Manager, но не весь объём SSH Manager 1.0 из ТЗ.

## Что сделано

1. Исправлена вертикальная компоновка терминальной области:
   - активная pane и timeline явно занимают всю доступную высоту;
   - список блоков растягивается и прокручивается;
   - composer не сжимается и закрепляется у нижнего края окна.

2. Исправлена типографика нативных элементов:
   - конфигурация приложения загружается один раз до создания workspace;
   - выбранные terminal font family и font size применяются к глобальной моноширинной теме `gpui-component`;
   - composer, ghost text и строки picker дополнительно используют терминальный monospace font.

3. Переработан UX `Ctrl+R`, completion и `Ctrl+T`:
   - typed picker остаётся нативным и не передаёт клавиши в PTY;
   - picker располагается как компактный bottom sheet над composer, а не как центральное модальное окно;
   - первый результат имеет выбранное состояние сразу;
   - Enter вставляет выбранную команду в draft и не выполняет её, как предписано Ergonomics ADR;
   - добавлен regression test на немедленное принятие первого результата.

4. Исправлен старт managed SSH-сессии:
   - Classic SSH pane сразу переходит в terminal capture и статус Ready;
   - remote login banner и prompt больше не должны зависеть от таймаута локальной/remote shell integration;
   - добавлен unit test на данный lifecycle.

5. Укреплён lifecycle SSH askpass:
   - listener worker теперь принадлежит `AskpassBroker`;
   - ожидание ответа и отправка события поддерживают отмену;
   - Drop останавливает worker, будит Unix listener, выполняет join и освобождает private socket directory;
   - добавлен unit test очистки socket после drop.

6. Сохранена корректная семантика `Ctrl+C`:
   - в active local/SSH capture отправляется ETX (`0x03`) текущему foreground process;
   - SSH-соединение не разрывается неявно;
   - для managed SSH остаётся явное действие Disconnect.

7. Восстановлена привычная команда разработки `just dev` как alias штатного run recipe.

8. Актуализированы implementation status, traceability, changelog, build note и checksum manifest. Документация больше не заявляет весь Stage 3 как завершённый.

## Изменённые и новые файлы

| Путь | Что изменено и зачем |
|---|---|
| `crates/nexus-app/Cargo.toml` | Добавлена прямая зависимость `nexus-domain` для загрузки `AppConfig` в composition root. |
| `crates/nexus-app/src/main.rs` | Однократная загрузка конфигурации, применение global mono theme до создания input entities, передача config в workspace. |
| `crates/nexus-ui/src/workspace.rs` | Новый constructor с готовой конфигурацией; full-height ownership terminal row и active pane. |
| `crates/nexus-ui/src/pane.rs` | Bottom composer, растягиваемый timeline, terminal font в composer, bottom-sheet picker. |
| `crates/nexus-picker/src/lib.rs` | Regression test выбора первого результата для немедленного Enter acceptance. |
| `crates/nexus-terminal/src/projection.rs` | Classic SSH сразу Ready/ClassicTerminalFallback; unit test lifecycle. |
| `crates/nexus-ssh/src/askpass.rs` | Управляемый worker lifecycle, cancellation-aware waits, deterministic shutdown/socket cleanup; unit test. |
| `Cargo.lock` | Синхронизирована локальная dependency graph приложения после добавления `nexus-domain`. |
| `Justfile` | Добавлен `dev: run`, чтобы `just dev` снова был корректной командой запуска. |
| `CHANGELOG.md` | Зафиксирован объём итерации 0.3.2. |
| `BUILD_AND_VALIDATION_NOTE.md` | Зафиксирована граница выполненной и недоступной проверки. |
| `docs/ITERATION_1_UI_SSH_HARDENING_2026-07-29.md` | Новый технический отчёт о решениях текущей итерации. |
| `docs/IMPLEMENTATION_STATUS.md` | Разделены реализованный SSH foundation и оставшиеся Stage 3 gaps. |
| `docs/REQUIREMENTS_TRACEABILITY.md` | Исправлен статус structured SFTP и Enhanced Remote. |
| `MANIFEST.sha256` | Пересчитаны SHA-256 для полного актуального дерева репозитория. |

## Архитектурные решения, важные для следующих итераций

- Нативный editor остаётся единственным source of truth для draft. История, completion и file picker только изменяют editor buffer через typed replacement; они не выполняют команды.
- Composer и picker являются отдельным UI-слоем и не меняют PTY rows/columns.
- Classic Remote и Enhanced Remote должны оставаться разными режимами. Classic Remote обязан работать без remote integration.
- Managed SSH продолжает использовать system OpenSSH, dedicated ControlMaster, короткие private Unix socket paths и отдельные PTY/SFTP execution paths.
- `Ctrl+C` — terminal interrupt, а не disconnect. Разрыв managed connection выполняется отдельной action.
- Не добавлены новые внешние зависимости и не переписаны session/terminal boundaries.
- Этапы 4 и 5 roadmap не затрагивались.

## Проверки

| Команда | Результат | Причина / вывод |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | `Static validation passed: 157 files; workspace manifest bf50e1baf8d3`. Проверены TOML/plist, local dependency paths, shell assets, базовый Rust delimiter scan и обязательные assets. |
| `bash -n assets/shell-integration/*.bash scripts/*.sh` | **passed** | Ошибок синтаксиса shell не обнаружено. |
| `python3 -m compileall -q scripts` | **passed** | Python scripts компилируются; созданный cache удалён перед упаковкой. |
| parse всех `*.toml` через `tomllib` | **passed** | `TOML parse passed`. |
| `unzip -t nexus-terminal-iteration-1-result.zip` | **passed** | Архив читается полностью, повреждённых entries нет. |
| `sha256sum -c MANIFEST.sha256` после распаковки результата | **passed** | Все 156 файлов, перечисленных в manifest, совпадают; полный архив содержит 157 файлов вместе с manifest. |
| `cargo fmt --all -- --check` | **not-run** | `bash: line 1: cargo: command not found` (exit 127). |
| `cargo check --workspace --all-targets --all-features` | **not-run** | `bash: line 1: cargo: command not found` (exit 127). |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | `bash: line 1: cargo: command not found` (exit 127). |
| `cargo test --workspace --all-features` | **not-run** | `bash: line 1: cargo: command not found` (exit 127). |
| `just dev` | **not-run** | `bash: line 1: just: command not found` (exit 127); macOS GPUI runtime также недоступен. |

Компиляция не считается подтверждённой статическим validator. Добавленные Rust tests присутствуют в исходниках, но не выполнялись.

## Контроль целостности результатов

- `nexus-terminal-iteration-1-result.zip`: SHA-256 `7c4bc0454c002488622f26a241ecf418a00aa9ce9a281e0b30cccf489d80544f`.
- Архив не содержит `target`, `build`, `dist`, `node_modules`, `.git`, `__pycache__`, `.pyc` или `.log`.

## Как собрать и запустить

В корне репозитория на macOS:

```bash
just bootstrap
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just dev
```

При отсутствии `just` приложение можно запустить напрямую:

```bash
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Release build:

```bash
cargo build -p nexus-app --release
```

## Ручная проверка на macOS

1. Запустить `just dev`; убедиться, что composer находится у нижней границы окна при пустой и длинной timeline.
2. Проверить Menlo/настроенный monospace font в output, composer, history query и rows.
3. Выполнить несколько команд, открыть `Ctrl+R`, ввести запрос и нажать Enter: команда должна появиться в composer, но не выполниться до следующего Enter в composer.
4. Открыть сохранённый SSH host: должна создаться отдельная tab, появиться server banner/prompt и не возникнуть ошибка длинного `/var/folders/...` Unix socket path.
5. Открыть вторую tab того же host: проверить reuse master и отсутствие повторной аутентификации, когда OpenSSH policy это допускает.
6. В remote shell запустить долгую команду и нажать `Ctrl+C`: foreground process прерывается, SSH tab остаётся подключённой. Затем проверить явный Disconnect.
7. Проверить unknown host, changed host key, password, OTP, agent и key passphrase flows.
8. Проверить remote browser, upload/download, cancel и ошибки сети/диска.
9. Прогнать `vim`, `tmux`, `htop`, `less`, `fzf`, resize и mouse в local и Classic SSH modes.

## Известные ограничения

- Rust API compatibility и отсутствие compiler errors не подтверждены в данной среде.
- Визуальный результат не был снят после изменений, так как GPUI/macOS runtime недоступен.
- Полный SSH Manager 1.0 не завершён. Остаются:
  - Quick Connect;
  - полноценные folders/tags/favorites CRUD;
  - отдельные unknown/changed host-key dialogs;
  - drag-and-drop upload;
  - законченный transfer queue/retry/resume UX;
  - forwarding management UI;
  - reconnect и sleep/wake orchestration;
  - полный Enhanced Remote flow и verified remote integration.
- Askpass helper в штатном протоколе закрывает write side после отправки prompt. Защита от намеренно зависшего, локально подключившегося нештатного клиента может быть дополнительно усилена nonblocking/read timeout.
- Performance budgets, PTY/TUI matrix и soak tests не измерены.

## Что важно для следующей итерации

Первым действием необходимо выполнить все Rust/macOS release gates на целевом Mac и исправить фактические compile/runtime regressions, если они обнаружатся. После этого следует снять обновлённый screenshot и провести ручную проверку layout, history insertion и SSH banner/socket lifecycle. Только затем расширять Stage 3 в порядке: host-key security UX → Quick Connect/host organization → reconnect → transfer queue/drag-and-drop → forwarding UI → Enhanced Remote.
