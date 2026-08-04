# Nexus Terminal — отчёт по итерации 17

## Статус: PARTIAL

Итерация выполнена на базе постоянного рабочего дерева после итерации 16. Новый основной архив в этой итерации не передавался. Реализован прагматичный фундамент двух крупных этапов: файлового владения SSH-конфигурацией и Project Workspaces. Полный объём приложенных ТЗ не заявляется завершённым: технические документы оценивают эти направления как самостоятельные многонедельные этапы с отдельными trust, watcher, fleet, remote-edit, restore и hardening слоями.

## Исходные материалы

- `cl_4_sshdir.md` — продуктовая модель Infra-as-Files для SSH.
- `ch_4_sshdir.md` — техническая архитектура Infrastructure Workspaces.
- `cl_5_workspaces.md` — продуктовая модель Project Workspaces.
- `ch_5_workspaces.md` — техническая архитектура Project Workspace Tabs, environment и startup.
- Постоянное дерево проекта после итерации 16 — исходная кодовая база.

Копии четырёх ТЗ сохранены в `docs/specs/` без изменений; SHA-256 совпадает с загруженными файлами.

## Что сделано

### 1. SSH-хосты переведены на файловый source of truth

- Реализован Infrastructure Workspace с manifest `nexus.workspace.toml` и отдельными `*.host.toml` файлами в `hosts/`.
- По умолчанию workspace создаётся в каталоге данных Nexus; путь можно заменить через `NEXUS_INFRA_WORKSPACE`.
- Дерево физических папок внутри `hosts/` сохраняется в существующем поле folder и отображается текущим SSH UI.
- UI CRUD и импорт `~/.ssh/config` теперь записывают те же TOML-файлы, которые можно редактировать внешним редактором.
- Реализованы атомарные записи: временный файл в той же директории, `sync_all`, rename и синхронизация каталога.
- Конфликтные, некорректные и неподдерживаемые файлы не создают подключение; ошибки публикуются как диагностика, остальные валидные хосты продолжают работать.
- Симлинки не обходятся; относительные директории с traversal отклоняются.
- Внешние изменения обнаруживаются bounded polling fingerprint-проверкой и публикуются через существующий `SshEvent::HostsChanged`.
- Активные SSH-соединения не мутируются изменением файла; новая конфигурация применяется при новом соединении/reconnect.

### 2. SQLite перестал быть владельцем SSH-конфигурации

- Runtime SQLite хранит только `last_connected_at` и состояние миграции.
- Старый `ssh.sqlite3` читается только для одноразового недеструктивного экспорта хостов в файлы.
- Исходные legacy-записи не удаляются.
- Повторный запуск миграции идемпотентен через runtime metadata.

### 3. Credential references отделены от переносимых host files

- `keychain_ref` не входит в сериализуемую модель `HostFile`.
- Device-local references хранятся в `workspace-bindings/<workspace-id>.toml` вне Infrastructure Workspace.
- Добавлен regression test, проверяющий отсутствие credential reference в host TOML и наличие только в local bindings.

### 4. Добавлен отдельный Project Workspace domain/runtime crate

Новый crate `nexus-project-workspace` реализует:

- authoritative config `<project>/.nexus/workspace.toml`;
- стабильный UUID workspace;
- создание минимального config;
- поиск ближайшего marker до Git boundary;
- schema version и typed parsing;
- diagnostics и блокировку merge-conflicted/invalid config;
- rebuildable SQLite registry известных путей, cached metadata и local trust;
- execution digest и состояние `ExecutionChanged` при изменении исполняемой части config;
- restricted/trusted session planning;
- immutable definition/environment generation.

### 5. Реализован безопасный environment resolver

Поддержаны:

- inheritance системного environment;
- workspace variables;
- per-session variables;
- explicit unset;
- `${env:NAME}`;
- `${env:NAME|default}`;
- `${workspaceRoot}`;
- `${workspaceConfigDir}`;
- `${workspaceId}`;
- `${workspaceName}`;
- `${pathSeparator}`;
- `${home}`;
- ограниченная legacy-форма `${NAME}`.

Добавлены ограничения на количество переменных, размер значения, общий размер и глубину expansion; реализована cycle detection и запрет NUL. Результат фиксируется в immutable `EnvironmentSnapshot` с digest и source trace.

Secret references парсятся, но affected session блокируется до появления отдельного device-local binding subsystem. Значения секретов не записываются в registry или project config runtime state.

### 6. Реализована базовая Workspace Trust модель

- Неисполняемый минимальный workspace открывается без отдельного executable trust.
- Environment, unsets, startup, нестандартные session templates и commands требуют local trust.
- Trust связан с execution digest.
- При изменении исполняемой конфигурации состояние становится `ExecutionChanged`.
- Restricted mode создаёт обычный shell в корне проекта без workspace env, startup, secrets, tasks и SSH auto-connect.
- UI показывает путь, environment/startup/session summary и команды до `Trust and open`.

### 7. Startup подключён к обычному block lifecycle

- Legacy `init_command` принимается только как migration shorthand и преобразуется в видимый startup step.
- Не используется `NEXUS_WORKSPACE_INIT_CMD`, hidden `eval`, wrapper execution или синтетический посимвольный ввод.
- Startup ждёт `SessionBootstrapPhase::Ready` и verified `NativePrompt`.
- Каждый step отправляется через `queue_submit_with_source(..., CommandSource::WorkspaceBootstrap)`.
- Для step работают timeout, interrupt, exit code и `stop`/`continue`; `ask` пока деградирует в stop с явной ошибкой.
- При отсутствии verified shell integration startup не выполняется автоматически и переходит в pending/manual diagnostic, не блокируя classic terminal навсегда.
- Обычный пользовательский ввод блокируется только на время реально выполняющегося bootstrap.

### 8. История изолирована по Project Workspace

- History schema повышена до v2.
- Добавлены `project_workspace_id`, `session_template_id`, `workspace_generation` и индексы.
- Миграция существующей SQLite выполняется через безопасный `ensure_column`.
- Recording получает workspace context от pane.
- `Ctrl+R` в project pane по умолчанию фильтруется по stable workspace ID.
- Startup commands исключены из normal history по умолчанию.
- Deduplication не объединяет одинаковую команду из разных workspaces.

### 9. Добавлен базовый unified Session Launcher

- `Cmd+Shift+N` открывает общую поверхность для Project Workspaces и SSH hosts.
- Можно открыть известный workspace, открыть path или создать минимальный `.nexus/workspace.toml`.
- Повторное открытие workspace с тем же stable ID переключает на уже существующую tab, не создаёт процесс и не повторяет startup.
- Новый project pane получает собственный CWD, environment snapshot, history scope, draft и startup state.

Это пока общий launcher surface, а не законченный fuzzy ranking engine из полного ТЗ.

### 10. Документация и examples

Добавлены:

- ADR по file-backed SSH inventory;
- ADR по Project Workspace contexts;
- iteration note;
- example Infrastructure Workspace manifest/host;
- example `.nexus/workspace.toml`;
- source-contract проверки в `scripts/static-validate.py`.

## Изменённые и новые файлы

### Workspace и dependency graph

- `Cargo.toml` → подключён `nexus-project-workspace`.
- `Cargo.lock` → зафиксирован новый local crate и TOML dependency для `nexus-ssh`.
- `crates/nexus-project-workspace/Cargo.toml` → новый domain/runtime crate.
- `crates/nexus-ui/Cargo.toml` → UI использует Project Workspace service.
- `crates/nexus-ssh/Cargo.toml` → file-backed TOML storage.

### Project Workspace

- `crates/nexus-project-workspace/src/model.rs` → schema/domain types, trust, startup, sessions и immutable contexts.
- `crates/nexus-project-workspace/src/environment.rs` → bounded placeholder graph, unsets, digest, tests.
- `crates/nexus-project-workspace/src/registry.rs` → rebuildable SQLite registry и execution-digest trust.
- `crates/nexus-project-workspace/src/service.rs` → create/open/validate/trust/restricted/session planning и activation detection.
- `crates/nexus-project-workspace/src/lib.rs` → public crate boundary.

### SSH Infra-as-Files

- `crates/nexus-ssh/src/store.rs` → TOML host store, manifest, atomic writes, local bindings, refresh и legacy migration.
- `crates/nexus-ssh/src/service.rs` → periodic refresh/event publication и file-store CRUD.

### Session, history и command lifecycle

- `crates/nexus-session/src/profile.rs` → per-session environment overlays/unsets и workspace session construction.
- `crates/nexus-session/src/session.rs` → runtime variables применяются к custom session commands.
- `crates/nexus-domain/src/block.rs` → `CommandSource::WorkspaceBootstrap`.
- `crates/nexus-history/src/lib.rs` → schema v2, workspace columns/filtering/dedupe/tests.
- `crates/nexus-ergonomics/src/lib.rs` → compatibility update тестового `HistoryEntry`.

### UI

- `crates/nexus-ui/src/actions.rs` → `OpenSessionLauncher`, `Cmd+Shift+N`.
- `crates/nexus-ui/src/services.rs` → shared `ProjectWorkspaceService`.
- `crates/nexus-ui/src/workspace.rs` → registry loading, launcher, trust review, project-tab creation/deduplication.
- `crates/nexus-ui/src/pane.rs` → workspace context, startup controller, history scope и project title.

### Документация/примеры/валидация

- `scripts/static-validate.py` → source contracts для file-backed SSH, trust, safe env, normal bootstrap path и history schema.
- `docs/ITERATION_17_INFRA_FILES_PROJECT_WORKSPACES_2026-07-31.md` → границы реализации.
- `docs/adr/0019-file-backed-infrastructure-hosts.md` → архитектурное решение SSH storage.
- `docs/adr/0020-file-backed-project-workspaces.md` → архитектурное решение Project Workspace.
- `docs/specs/*.md` → неизменённые входные ТЗ.
- `examples/infrastructure/**` → пример file-backed host inventory.
- `examples/project-workspace/.nexus/workspace.toml` → пример Project Workspace.
- `docs/IMPLEMENTATION_STATUS.md`, `CHANGELOG.md` → актуальный статус и изменения.

## Архитектурные решения для следующих итераций

1. **Configuration files are authoritative.** SQLite не должен снова стать скрытым владельцем host/project definitions.
2. **Infrastructure Workspace и Project Workspace — разные домены.** Первый описывает серверы/операционные сущности, второй — project context и его sessions/env/startup.
3. **Active process/session uses immutable snapshot.** Config reload не мутирует живой shell или SSH master.
4. **Secrets are local bindings.** В переносимых TOML допустимы только logical references.
5. **Trust is execution-digest based.** Metadata-only изменения не должны требовать повторного разрешения; executable changes должны.
6. **Startup uses normal SubmitCommand.** Запрещены hidden eval, direct raw PTY injection и synthetic key typing.
7. **No startup without verified prompt.** Classic fallback остаётся usable, startup становится pending/manual.
8. **History remains runtime SQLite.** Она получает stable project dimension, но не записывается в `.nexus`.
9. **External tools are delegated.** Nexus обнаруживает direnv/mise/asdf, но не делает `allow`, install или network operations.
10. **Full two-level navigation remains a separate stage.** Текущая project tab — совместимый foundation, но не финальный Workspace Strip/Session Tab manager.

## Проверки

| Команда / проверка | Статус | Результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 188 files; TOML/plist/local dependencies/Rust delimiter scan/shell syntax/assets/source contracts passed |
| `python3 -m compileall -q scripts` | passed | Python scripts compile |
| `bash -n scripts/*.sh assets/shell-integration/nexus-bash-integration.bash` | passed | Bash syntax valid |
| Python `tomllib`/`plistlib` full parse | passed | 21 TOML и 1 plist parsed |
| SHA-256 comparison of four source specifications | passed | repository copies byte-identical |
| Changed/new source trailing-whitespace check | passed | 0 findings |
| Forbidden build/cache/secret/log artifact scan | passed | 0 findings |
| SQLite v1→v2 history migration simulation | passed | workspace columns/indexes created |
| Project registry/SSH runtime DDL simulation | passed | tables and basic operations valid |
| `sha256sum -c MANIFEST.sha256` | passed | 187 repository payload files verified |
| `unzip -t nexus-terminal-iteration-17-result.zip` | passed | ZIP central directory and compressed data valid |
| Extracted ZIP versus promoted repository SHA-256 comparison | passed | 188/188 files; 0 missing, 0 extra, 0 changed |
| Extracted ZIP `MANIFEST.sha256` verification | passed | all payload files verified |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found` |
| `cargo check --workspace --all-targets` | not-run | Rust toolchain is absent |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Rust toolchain is absent |
| `cargo test --workspace --all-features` | not-run | Rust toolchain is absent |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh: command not found` |
| `RUST_LOG=nexus=info RUST_BACKTRACE=1 cargo run -p nexus-app` | not-run | no Rust toolchain and no macOS AppKit runtime |
| macOS GPUI/PTY manual matrix | not-run | assembly environment is not macOS |
| 24-hour soak/performance budgets | not-run | requires built native application and reference Mac |

Compilation is not claimed. Static validation cannot prove Rust type correctness, GPUI API compatibility, PTY behavior or runtime UX.

## Как собрать и запустить

На macOS с Xcode Command Line Tools и Rust toolchain:

```bash
cd nexus-terminal
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=nexus=info RUST_BACKTRACE=1 cargo run -p nexus-app
```

Эквивалентная проектная проверка:

```bash
./scripts/check.sh
```

## Ручная проверка итерации 17

### SSH Infra-as-Files

1. Запустить Nexus и создать/изменить SSH host через текущий SSH sidebar.
2. Найти Infrastructure Workspace в application data или задать перед запуском:

```bash
NEXUS_INFRA_WORKSPACE="$HOME/Dev/nexus-infra" cargo run -p nexus-app
```

3. Проверить `nexus.workspace.toml` и `hosts/**/*.host.toml`.
4. Убедиться, что host file не содержит `keychain_ref`/password/private key.
5. Изменить label/hostname внешним редактором и проверить обновление sidebar примерно в течение секунды.
6. Записать invalid TOML/conflict markers в один host file: приложение не должно падать, файл должен быть исключён, warning — показан.
7. Переместить host через UI между folders и проверить отсутствие старого duplicate file.
8. На профиле со старым `ssh.sqlite3` проверить недеструктивный одноразовый экспорт и сохранность старой БД.

### Project Workspaces

1. Нажать `Cmd+Shift+N`.
2. Ввести project folder и выбрать `Create config and open`.
3. Проверить созданный `.nexus/workspace.toml` и stable UUID.
4. Добавить `[environment.variables]`, `unset` и startup step.
5. Открыть workspace: должен появиться trust review с executable summary.
6. Выбрать Restricted: shell открывается в project root без env/startup.
7. Закрыть tab, снова открыть и выбрать Trust: environment должен присутствовать только в новом shell.
8. Проверить, что startup запускается после verified prompt как обычный block, имеет exit code и не попадает в normal `Ctrl+R`.
9. Переключиться на другую tab и обратно: процесс/draft сохраняются, startup не повторяется.
10. Изменить executable config и переоткрыть: состояние должно быть `ExecutionChanged`, требуется review.
11. Проверить `${workspaceRoot}`, `${env:PATH}`, default placeholder, cycle error и explicit unset.
12. Открыть два workspaces, выполнить одинаковую команду и проверить scoped `Ctrl+R`.
13. Отключить shell integration: startup не должен скрытно отправляться в PTY; classic terminal остаётся доступен с pending diagnostic.

## Известные ограничения

### Project Workspaces

- Нет финального двухуровневого `Workspace Strip → Session Tabs`; project context пока представлен специализированной tab в существующей полосе.
- Нет persistent per-workspace layout/session restore и crash restore preview.
- Parsed task/SSH templates ещё не создаются/auto-open; активен только local entry shell.
- Нет project config file watcher, stale-session marker и generation-aware reload UI.
- Нет device-local project secret bindings/Keychain resolver.
- Нет отдельного local override file.
- `StartupFailurePolicy::Ask` пока останавливает sequence с диагностикой; decision UI/retry failed отсутствуют.
- Startup parent summary block и step grouping пока не реализованы; используются обычные child blocks/status.
- Session launcher пока не имеет окончательный fuzzy ranking, keyboard navigation и источники recent/local profiles/infra workspaces.
- Нет persistent draft storage; draft сохраняется только пока pane жив.
- direnv/mise/asdf обнаруживаются пассивно; глубокий status adapter UI отсутствует.

### Infrastructure Workspaces

- Реализован file-backed host slice, а не полный typed schema всех entities.
- Нет multiple mounted Infra Workspaces и UI выбора их корневой папки; используется default workspace или `NEXUS_INFRA_WORKSPACE`.
- Нет group/auth/forward/snippet/runbook/environment/policy files как source of truth.
- Нет rebuildable FTS entity index, comment-preserving `toml_edit`, optimistic external-edit form conflict UI и watcher overflow/polling modes.
- Нет полного Workspace Trust/secret scanner для Infra Workspace.
- Нет FleetRunPlan/multi-host execution, Remote Edit, runbooks и safety policies.
- Текущий refresh — bounded polling, не platform watcher.
- Host schema остаётся совместимой с текущим SSH UI и не является окончательной public 1.0 schema из полного ТЗ.

### Общие release gates

- Rust compilation/type checks не выполнены.
- GPUI actions/layout/runtime не проверены на macOS.
- PTY/TUI/SSH/SFTP regressions не прогнаны.
- Performance, memory, accessibility, crash restore, security review и soak не выполнены.

## Что важно для следующей итерации

1. Сначала устранить все `cargo fmt/check/clippy/test` ошибки на macOS/Rust 1.90+ и приложить полный build log.
2. Прогнать ручной smoke для host CRUD/external reload/legacy migration и workspace trust/env/startup/history.
3. После compile gate реализовать настоящий `WorkspaceContextManager` и двухуровневую navigation model без перезапуска процессов.
4. Добавить project watcher, immutable generation reload и stale-session UI.
5. Добавить device-local project bindings и Keychain secret resolution.
6. Активировать local task и typed project-attached SSH session templates.
7. Расширить Infra Workspace до manifest + typed hosts/groups/auth/forward и multiple mounted workspaces.
8. Затем отдельно реализовывать bounded multi-host, Remote Edit, snippets/runbooks и hardening; не смешивать их с terminal-core исправлениями.
