# Nexus Terminal — отчёт по итерации 18

## Статус

**PARTIAL**

Итерационная задача реализована на уровне исходного кода и упакована в полный репозиторий. Нативные Rust-проверки и запуск GPUI на macOS не выполнены, поскольку в доступной среде отсутствуют Cargo/Rust toolchain, zsh, AppKit и macOS runtime. Поэтому результат является проверенным source candidate, но не объявляется нативно подтверждённым релизом и не продвинут в постоянный `current`.

## Источники и их роль

- `archive_v17.zip` — основной и единственный кодовый срез, источник истины этой итерации.
- `cl_4_sshdir.md` — продуктовые границы Infra-as-Files/SSH MVP.
- `ch_4_sshdir.md` — технические инварианты файлового хранения SSH-конфигурации и SFTP.
- `cl_5_workspaces.md` — продуктовая модель Project Workspaces.
- `ch_5_workspaces.md` — технические инварианты workspace config, env, trust, startup и registry.

Альтернативные архивы не смешивались с `archive_v17.zip`.

## Что сделано

### Единая боковая панель

- SSH-only drawer заменён общей боковой панелью ресурсов.
- В верхней части панели добавлены две вкладки-иконки: **Workspaces** и **SSH**.
- Молния перенесена во вкладку SSH.
- Кнопка в верхней панели теперь отображает нейтральную стандартную форму sidebar-toggle, а не SSH-символ.
- `Cmd+Shift+S` переключает общую панель.
- `Cmd+Shift+N` сохранён как совместимый shortcut: он открывает Workspaces-секцию и фокусирует поиск, но отдельная modal launcher больше не создаётся.
- Переключение секций не закрывает terminal tabs, не сбрасывает SFTP path, transfer queue или поисковые строки.

### Project Workspaces в панели

В Workspaces-секции реализованы:

- поиск по имени и пути;
- ручное обновление registry;
- явное открытие существующего `.nexus/workspace.toml`;
- явное создание минимального project-owned config;
- необязательное имя при создании;
- фокус уже открытой workspace-tab вместо второго процесса;
- открытие authoritative config в системном редакторе;
- локальная операция Forget без удаления или изменения `.nexus/workspace.toml`;
- блокировка Forget, пока workspace-tab остаётся открытой;
- отображение trust/invalid/open state;
- понятные loading/error/status сообщения непосредственно в панели.

Trust review оставлен отдельным диалогом. Это не навигация, а security boundary для environment/startup/task/remote execution.

### SSH hosts как файлы

- Создание, выбор, подключение и SFTP остаются в SSH-секции общей панели.
- Добавлено редактирование сохранённого host из панели.
- Edit начинает работу с существующей моделью хоста, поэтому компактная форма не стирает скрытые поля: auth mode, identity/keychain reference, folder, tags, favorite, ProxyJump, remote defaults, host-key policy, color и другие уже сохранённые настройки.
- Save продолжает использовать file-backed host store и существующую atomic-write модель.
- Результат сохранения, импорта и transfer-операций теперь виден внутри SSH-секции.

### SFTP drag-and-drop без пересечения с Workspaces

- External file drop подключён только к видимому target внутри открытой SFTP-директории.
- Workspaces-секция не имеет drop handler и не создаёт workspace из случайно брошенного файла/каталога.
- В момент drop повторно проверяется, что активна именно SSH-секция.
- Destination фиксируется как текущий host + текущая remote directory.
- За один drop принимается не более 32 обычных файлов.
- Каталоги, неподдерживаемые имена и лишние элементы пропускаются с итоговым сообщением.
- Передачи идут через существующую bounded SFTP queue; progress/cancel/retry сохраняются.
- Drag-hover выполняет только проверку типа и непустого набора, не делает повторный filesystem stat при движении указателя.

### Регрессионные контракты

Static validator дополнен проверками, не позволяющими незаметно вернуть:

- отдельную workspace modal;
- SSH-specific top-level toggle;
- отсутствие Workspaces/SSH sections;
- общий небезопасный drop target;
- потерю SSH edit state;
- удаление workspace config вместо локальной registry row.

## Изменённые и новые файлы

- `crates/nexus-ui/src/actions.rs` → общий `ToggleSidePanel`, обновлённый shortcut contract.
- `crates/nexus-ui/src/workspace.rs` → единая панель, Workspaces UI, SSH edit, SFTP drop routing, edge-case guards.
- `crates/nexus-project-workspace/src/service.rs` → публичная local-only операция Forget и regression test.
- `crates/nexus-project-workspace/src/registry.rs` → удаление только registry row и regression test сохранности config-файла.
- `scripts/static-validate.py` → iteration-18 source contracts.
- `README.md` → актуальный implemented scope.
- `CHANGELOG.md` → запись `0.3.18`.
- `BUILD_AND_VALIDATION_NOTE.md` → обязательные нативные gates и manual matrix.
- `docs/IMPLEMENTATION_STATUS.md` → состояние MVP после итерации 18.
- `docs/ITERATION_18_UNIFIED_SIDEBAR_WORKSPACE_MVP_2026-07-31.md` → описание поведения, edge cases и manual acceptance.
- `docs/adr/0021-unified-resource-side-panel.md` → архитектурное решение общей панели и scoped drop.
- `MANIFEST.sha256` → пересобранный manifest полного source tree.

## Архитектурные решения для следующих итераций

1. Боковая панель — единый navigation shell, а не новый source of truth.
2. Project Workspace definition остаётся в `<project>/.nexus/workspace.toml`.
3. SSH host definition остаётся в отдельном `*.host.toml` Infrastructure Workspace.
4. Registry и runtime state остаются локальными/перестраиваемыми.
5. Workspace security review остаётся модальным и не смешивается с обычной навигацией.
6. Section switch не должен мутировать или уничтожать runtime state другого раздела.
7. Generic folder/file drop на Workspaces намеренно отсутствует; workspace creation остаётся явной операцией.
8. SFTP drop принадлежит конкретному remote browser target и не регистрируется на уровне всего окна/панели.
9. Для MVP не введены новые зависимости и не переписаны terminal, SSH или project-workspace domain boundaries.

## Проверки

| Команда / проверка | Результат | Детали |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 186 файлов; Rust delimiter/source contracts, Cargo/local deps, TOML/plist, Bash и executable bits |
| `python3 -m compileall -q scripts` | passed | Python scripts синтаксически корректны; созданный cache удалён |
| TOML parse через Python `tomllib` | passed | 21 файл |
| plist parse через Python `plistlib` | passed | 1 файл |
| `bash -n` для scripts и shell integration | passed | Bash syntax принят |
| changed/new-file trailing whitespace scan | passed | 11 изменённых/новых source/doc файлов; manifest пересобран отдельно |
| full-tree trailing whitespace scan | failed (inherited) | Найдены trailing spaces в неизменённых документах из `archive_v17.zip`, включая `docs/TZ_ADR_Nexus_Terminal_Ergonomics_Addendum_v1.md` и `docs/PATCH_STAGE3_APPLIED.md`; они не переписывались как несвязанный scope |
| forbidden build/cache/secret artifact scan | passed | Нет `target/build/dist/node_modules`, кэшей, `.DS_Store`, `.log`, `.pem`, `.key` |
| `sha256sum -c MANIFEST.sha256` | passed | 185 entries; сам manifest не self-hashится |
| ZIP integrity (`unzip -t`) | passed | Архив читается полностью |
| archive → extracted tree hash comparison | passed | 186/186 файлов побайтно совпадают с рабочим репозиторием |
| archive SHA-256 | passed | `ac57469ba430e3873b2ac6e712266f8a3737b07a92d0908867b1d22d670a1f4b` |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found`, exit 127 |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found`, exit 127 |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found`, exit 127 |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found`, exit 127 |
| macOS GPUI/AppKit live test | not-run | Среда Linux, отсутствуют AppKit/Metal/Finder drag-and-drop runtime |
| zsh integration syntax/runtime | not-run | `zsh` отсутствует |

## Как собрать и запустить

На целевом Mac:

```bash
unzip nexus-terminal-iteration-18-result.zip
cd nexus-terminal-iteration-18-result
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Если архив распакован без внешней директории, перейти непосредственно в созданный каталог репозитория.

## Ручная проверка

1. Открыть/закрыть общую боковую панель верхней кнопкой и `Cmd+Shift+S`.
2. Проверить Workspaces/SSH tabs и отсутствие молнии в top bar.
3. Создать минимальный workspace, открыть его, повторно нажать Open и убедиться, что фокусируется существующая tab.
4. Проверить env/startup из `.nexus/workspace.toml` в trusted режиме и plain shell в restricted режиме.
5. Открыть Edit config и проверить системный редактор.
6. Попытаться Forget при открытой tab; затем закрыть tab, Forget и проверить сохранность config-файла.
7. Отредактировать SSH host и сравнить TOML до/после: скрытые поля должны сохраниться.
8. Открыть SFTP, перетащить файлы из Finder, проверить queue/progress/cancel/retry.
9. Переключиться на Workspaces во время transfer и обратно; состояние должно сохраниться.
10. Перетащить файл/папку на Workspaces-секцию; никакое создание workspace или upload не должно произойти.

## Известные ограничения

- Нативная компиляция и GPUI/macOS runtime не подтверждены в этой среде.
- Project folder пока вводится путём; нативный folder picker не добавлялся.
- Базовые env/startup правила редактируются в authoritative TOML через действие Edit config; полноценный field-level env editor не добавлялся, чтобы не ввести разрушающую comments/format rewrite модель.
- Project Workspace registry refresh в этом MVP явный/при открытии; полный event-driven watcher остаётся дальнейшим этапом.
- SFTP drop поддерживает только обычные файлы, максимум 32 за операцию; recursive folder upload не входит в MVP.
- Duplicate workspace IDs в клонах/worktrees, persistent layout/drafts, task/SSH template UI и crash restore не завершены.
- Полный Infra Workspace scope — groups, snippets, runbooks, policies, fleet execution и Remote Edit — не заявляется готовым.
- Полный Project Workspace scope — Workspace Strip, multiple session templates, local secret binding UI и automatic config reload — не заявляется готовым.
- Старые неизменённые документы содержат trailing whitespace; это не влияет на сборку, но остаётся repository hygiene debt.

## Что важно для следующей итерации

1. Сначала прогнать обязательные Cargo gates на macOS и исправить любые реальные GPUI type/API diagnostics без расширения scope.
2. Проверить Finder drag-and-drop, focus routing и SFTP destination на живом окне.
3. Проверить сохранение всех advanced SSH fields при compact edit на реальных `*.host.toml`.
4. Проверить trusted/restricted workspace env и startup на zsh/Bash.
5. После подтверждения MVP рассмотреть native folder picker и event-driven workspace refresh; не начинать fleet/runbooks/Workspace Strip до стабилизации этой навигации.

## Результаты

- `nexus-terminal-iteration-18-result.zip`
- `nexus-terminal-iteration-18-report.md`
