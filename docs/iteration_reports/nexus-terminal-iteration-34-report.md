# nexus-terminal — iteration 34 report

## Статус

**PARTIAL**

Кодовая итерация подготовлена, ошибки и предупреждения из `compile2.md` исправлены на уровне исходников, реализован directory-first запуск Skills/Mini-Apps и локальный каркас пакетного менеджера. Нативные Rust-проверки и запуск GPUI на macOS в текущей среде невозможны: отсутствуют Cargo/Rust toolchain и macOS runtime. Поэтому кандидат не продвинут в постоянный `current`.

## Исходные материалы и роль

- Основной срез: `nexus-terminal-iteration-33-result.zip` — единственный источник кода для итерации.
- `compile2.md` — диагностический лог компиляции, не источник кода.
- Ранее принятые документы Skills v3/v4 — продуктовая модель для manifest-driven binaries, разрешений, локального каталога и version compatibility.

## Что сделано

### 1. Исправлены ошибки и warnings из `compile2.md`

- `OverlayKind::Skills` добавлен в общий enum picker-домена, поэтому все существующие ветки `pane.rs` теперь ссылаются на реальный вариант enum.
- Для block timeline исправлен порядок GPUI builder-вызовов: `track_scroll` применяется к `Div` до преобразования в `Scrollable` через `overflow_y_scrollbar`.
- Удалены неиспользуемые compatibility aliases `LegacyFsScope`, `LegacyPermissionLevel`, `LegacyPermissions`.
- Проверено отсутствие прежнего неправильного порядка scroll API и всех трёх aliases по всему `crates/`.

### 2. Реализован единый CLI-разбор Skills

Поддерживаются команды:

```text
/skill [name-or-directory]
/skill update
/skill upgrade [name]
/skill install <name-or-directory>
/skill uninstall <name>
/skill tap <repository>
/skill-dev <directory> [arguments...]
/skill-dev-init <directory>
/skill-dev-hash <directory>
```

Временно принимается опечатка `ununstall` как alias для `uninstall`. Парсер поддерживает quoted paths и не перехватывает обычные shell-команды, где `/skill` является только аргументом.

### 3. Реализован детерминированный поиск `/skill <reference>`

Порядок разрешения:

1. Явный абсолютный или относительный путь к директории с `skill.toml`.
2. Директория с указанным именем внутри активного CWD локальной терминальной вкладки.
3. Индекс установленных, bundled и workspace-local пакетов.
4. Локальное зеркало каталога, полученное через `/skill update`.
5. Ограниченный fuzzy-поиск по установленным пакетам и локальному каталогу.

Для точного поиска не выполняется линейный scan при каждом запуске. Основной ключ — стабильный manifest `id`; folder name, display name и trigger индексируются как aliases в `BTreeMap`. Индекс пересобирается при смене workspace и после install/uninstall/update/rehash/init.

### 4. Определено локальное размещение пакетов и каталога

Managed packages размещаются в platform-specific `data_local_dir()/skills/<package-id>/`, рядом с существующими локальными БД приложения. Локальное зеркало каталога находится в `data_local_dir()/skills/catalog/`, если путь не переопределён конфигурацией.

Добавлена секция:

```toml
[skills]
enabled = true
catalog_url = ""
# catalog_cache_dir = "/custom/path"
additional_roots = []
```

### 5. Реализован локальный MVP пакетного менеджера

Функционально работают:

- install из локальной директории;
- verified managed copy без symlinks;
- uninstall только managed package directory;
- update из локальной директории-каталога или `file://` mirror;
- upgrade из локального catalog artifact;
- tap registration в `taps.toml`;
- fuzzy suggestions с названием, описанием и готовой `/skill install <id>` командой.

Primary catalog имеет приоритет над tap entry с тем же ID. Удаление пакета не затрагивает системные binaries и пользовательские project files.

HTTP/Git transport не имитируется. Для remote repository `/skill update`, install и upgrade оставляют локальное зеркало неизменным и пишут structured log с источником, который должен обработать будущий transport layer.

### 6. Реализован developer workflow

`/skill-dev-init <directory>` создаёт:

```text
<directory>/
├── skill.toml
├── main.lua
├── README.md
└── compat.json
```

Начальный `id` и display name выводятся из имени директории и остаются редактируемыми в manifest. Шаблон по умолчанию read-only, с CWD-recursive scope и валидным initial SHA-256.

`/skill-dev <directory>`:

- разрешает отсутствующий/устаревший entrypoint hash;
- не отключает manifest validation;
- не отключает declared-binary allowlist;
- не отключает permission ceilings, path checks, package content hashing и runtime budgets.

`/skill-dev-hash <directory>`:

- вычисляет SHA-256 entrypoint;
- изменяет только `[integrity].entrypoint_sha256` в `skill.toml`;
- повторно валидирует package;
- выводит declared binaries и максимальный permission level для ручной проверки автора.

### 7. Заложен package-kind каркас

Catalog и manifest различают:

- `mini_app` — запускается в bounded Luau runtime;
- `agent_skill` — индексируется и может быть установлен как metadata package, но не передаётся в Luau runtime.

Для Agent Skill возвращается явное уведомление о том, что активация через Agent Runtime является отдельным будущим интеграционным этапом.

### 8. Сохранены security-инварианты итерации 33

- Rust не содержит FFmpeg/ImageMagick/ExiftTool-specific workflow profiles.
- Mini-App может вызвать только binary, объявленный в собственном manifest.
- Normal run требует entrypoint SHA-256.
- Package content hash проверяется перед action.
- Запись, допустимый outside-CWD access и network требуют action-scoped разрешения и не могут превысить manifest ceiling.
- Catalog metadata никогда не исполняется напрямую.
- Package discovery/update не выполняют Lua source.

## Изменённые и новые файлы

- `crates/nexus-picker/src/lib.rs` — общий `OverlayKind::Skills`, устраняющий compile regression.
- `crates/nexus-ui/src/pane.rs` — исправленный GPUI scroll builder; CLI dispatch; Skills notices; запуск directory/package commands.
- `crates/nexus-ui/src/services.rs` — создание `SkillService` из конфигурации приложения.
- `crates/nexus-domain/src/config.rs` — `SkillsConfig`, validation и platform-neutral catalog paths.
- `crates/nexus-skills/src/command.rs` — новый typed parser `/skill*` и developer commands.
- `crates/nexus-skills/src/catalog.rs` — новый schema/index/fuzzy layer локального catalog mirror.
- `crates/nexus-skills/src/development.rs` — init и manifest hash update workflow.
- `crates/nexus-skills/src/service.rs` — resolver, installed index, local package manager, catalog/tap scaffold и package-kind dispatch.
- `crates/nexus-skills/src/package.rs` — verified/development load modes и Agent Skill metadata packages.
- `crates/nexus-skills/src/manifest.rs` — удаление warnings; package-kind-specific validation.
- `crates/nexus-skills/src/runtime.rs` — повторная загрузка в исходном load mode; Agent Skill runtime rejection.
- `crates/nexus-skills/src/lib.rs` — публичные exports новых domain APIs.
- `config/nexus.example.toml` — пример `[skills]`.
- `config/skills-catalog.example.json` — пример локального mirror index.
- `docs/SKILLS_MINI_APPS_QUICKSTART.md` — запуск, resolution order, dev workflow и package-manager MVP.
- `docs/ITERATION_34_SKILL_PACKAGE_MANAGER_FOUNDATION_2026-08-02.md` — архитектурный срез итерации.
- `scripts/validate-iteration-34.py` — dependency-free contract checks итерации.
- `README.md` — актуальный implemented scope.
- `CHANGELOG.md` — запись итерации 0.3.34.

## Архитектурные решения для следующих итераций

1. Manifest package ID — основной identity; имя директории и display name являются aliases, а не источником истины.
2. `/skill` не выполняет network lookup в момент запуска. Он использует стабильное локальное зеркало, обновляемое отдельной командой.
3. Local mirror index является metadata. Execution разрешается только после установки или явного выбора локальной directory package.
4. Managed install — verified copy. Development run — явный режим, а не скрытая ослабленная установка.
5. Remote transport должен быть отдельным adapter layer: Git/HTTP fetch → immutable artifact → hash verification → atomic activation.
6. Agent Skill и Mini-App имеют общий catalog/package layer, но разные execution runtimes.
7. Package manager не управляет системными binaries и не выполняет install hints автоматически.
8. `host.*` остаётся каноническим product-neutral API namespace; `nexus.*` — compatibility alias.

## Проверки

| Команда / проверка | Результат | Примечание |
|---|---|---|
| `python3 scripts/validate-iteration-33.py` | passed | Регрессии manifest/runtime модели итерации 33 не найдены. |
| `python3 scripts/validate-iteration-34.py` | passed | Compile2 contracts, command surface, index, package kinds, config, hashes. |
| Python AST parse всех `*.py` | passed | Синтаксис корректен. |
| `bash -n` для shell scripts | passed | Синтаксис корректен. |
| TOML parse всех `*.toml` | passed | Все manifest/config файлы читаются. |
| JSON parse всех `*.json` | passed | Catalog/compat metadata корректны. |
| `plutil -lint packaging/macos/Info.plist` | passed | plist корректен. |
| Built-in package entrypoint hash verification | passed | Проверяется validator итерации 34. |
| Static Rust delimiter/source sanity | passed | Незавершённые macros и повреждённые delimiters не найдены. |
| Полный `python3 scripts/static-validate.py` | failed | Только ранее существовавший, несвязанный contract итерации 23: idle mascot breathing speed. |
| `cargo fmt --all -- --check` | not-run | Rust toolchain отсутствует в среде. |
| `cargo check --workspace --all-targets --all-features` | not-run | Rust toolchain и dependency fetch отсутствуют. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Clippy отсутствует. |
| `cargo test --workspace --all-features` | not-run | Cargo/Rust отсутствуют. |
| macOS GPUI manual run | not-run | Среда Linux без AppKit/GPUI target runtime. |

## Как собрать и проверить на macOS

Из корня репозитория:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=nexus=info,nexus_skills=debug cargo run -p nexus-app
```

Первый обычный `cargo check` должен разрешить и записать отсутствующие `mlua`/Luau lock entries. После успешной проверки обновлённый `Cargo.lock` необходимо сохранить в репозитории; затем повторить проверки с `--locked` в CI.

### Ручная проверка developer workflow

```text
/skill-dev-init ./hello-skill
/skill-dev ./hello-skill
/skill-dev-hash ./hello-skill
/skill ./hello-skill
```

Проверить:

- создаются четыре ожидаемых файла;
- normal run блокируется после ручного изменения `main.lua`;
- dev run допускает mismatch, но не обходит permissions;
- hash command обновляет manifest;
- normal run после rehash запускается;
- write/outside/network prompts показывают точный resource и не превышают manifest ceiling.

### Ручная проверка локального каталога

1. Создать directory mirror с `index.json` и package directories.
2. Указать local path или `file://` URL в `[skills].catalog_url`.
3. Выполнить:

```text
/skill update
/skill <catalog-name>
/skill install <catalog-id>
/skill <catalog-id>
/skill upgrade <catalog-id>
/skill uninstall <catalog-id>
```

4. Для HTTPS/Git source проверить, что команда не скачивает и не исполняет ничего, а пишет structured deferred-transport log.

## Известные ограничения

- Нативная компиляция текущего candidate не подтверждена в этой среде.
- `Cargo.lock` ещё не содержит dependency graph нового `mlua`/Luau crate.
- HTTP/Git catalog synchronization, immutable remote artifact download и remote install/upgrade не реализованы.
- `tap` сохраняет source, но remote fetch adapter отсутствует.
- Нет package lock DB, rollback UI, signatures, revocation и curator trust UI.
- Positional arguments распознаются CLI parser, но ещё не передаются в typed Lua action context.
- Agent Skill activation через AI Agent Runtime отсутствует.
- Trusted-local Luau и разрешённые binaries не являются kernel sandbox.
- Capability filesystem пока использует canonical/symlink guards; handle-relative `openat`/`cap-std` hardening остаётся отдельным security gate.
- Старый iteration-23 mascot validator остаётся красным и не относится к текущему scope.

## Что важно для следующей итерации

1. Сначала выполнить полный Cargo cycle на target Mac и исправить любые реальные compiler/Clippy diagnostics без suppressions.
2. Зафиксировать обновлённый `Cargo.lock`.
3. Перед remote package transport определить immutable catalog artifact schema: source URL/ref, content hash, manifest hash и package kind.
4. Реализовать fetch adapter без shell/Git hooks/submodules и с atomic local mirror replacement.
5. Добавить package lock records, previous-version retention и rollback.
6. Передавать manifest-defined typed arguments в Luau action context.
7. Добавить отдельный Agent Skill adapter, не смешивая его с Luau runtime.
8. Перевести path enforcement на directory capabilities до расширения trusted scope.
