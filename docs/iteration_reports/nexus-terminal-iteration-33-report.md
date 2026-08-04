# Nexus Terminal — отчёт по итерации 33

## Статус

**PARTIAL**

Итерация выполнена на базе `archive_v31.zip`. Исправлены известные ошибки из `compile1.md`, а подсистема Mini-Apps/Skills кардинально переработана: удалена модель Rust-owned профилей FFmpeg/ImageMagick/ExifTool и реализован универсальный Luau runtime, в котором разрешённые binaries, их compatibility policy и максимальные полномочия задаются пакетом через `skill.toml`.

Статус не повышен до SUCCESS, потому что в доступной Linux-среде отсутствуют Rust/Cargo, rustfmt, Clippy и macOS/GPUI runtime. Поэтому фактическая компиляция workspace, Clippy и нативный UI/dogfood не подтверждены. `Cargo.lock` также необходимо обновить Cargo на машине с доступом к зависимостям `mlua`/Luau.

## Источники и их роль

- `archive_v31.zip` — основной архив и источник истины для кода.
- `compile1.md` — диагностический лог компиляции; использован только для устранения конкретных ошибок и warning.
- `cl_skill_v3_base.md` — основной продуктовый контракт простого Lua/Luau package, manifest-declared binaries и Android-подобного повышения полномочий.
- `cl_skill_v4_vers.md` — основной контракт binary/API versioning, soft/hard compatibility policy, `compat.json` и направления package manager.
- Ранее предоставленный `ch_roadmap_1-11.md` — границы trusted-local MVP и продуктовая последовательность.

Альтернативные архивы не смешивались.

## Что сделано

### 1. Исправления по `compile1.md`

- В общий enum `OverlayKind` добавлен вариант `Skills`, который уже использовался в `nexus-ui`.
- Для нового scrollable output Mini-App заменён неподдерживаемый вызов на доступный GPUI Component scrollbar API.
- Удалён неиспользуемый вариант ошибки worker, создававший `dead_code` warning.
- Все match-ветки picker/overlay синхронизированы с `OverlayKind::Skills`.

Эти исправления закрывают все конкретные diagnostics из предоставленного лога. Нативный `cargo check` в текущей среде не выполнялся.

### 2. Удалена бинарно-специфичная логика из Rust

Из runtime удалены Rust-owned операции и ID наподобие `media.ffmpeg.convert`, `nexus.ffmpeg.*` и отдельные профили FFmpeg, FFprobe, ImageMagick или ExifTool.

Новая граница:

- Rust знает только универсальный `BinaryRequirement` из manifest;
- package объявляет `id`, bare executable `program`, expected effect class, network requirement и compatibility metadata;
- Lua передаёт binary ID и argv;
- runtime разрешает вызов только при наличии соответствующей записи `[[binaries]]`/`[[dependencies.binaries]]`;
- executable разрешается в точный абсолютный путь и повторно проверяется перед spawn;
- запуск выполняется напрямую через argv, без shell;
- бизнес-логика, флаги и последовательность операций полностью остаются в `main.lua`.

Добавление нового CLI-инструмента больше не требует изменения Rust-кода.

### 3. Новый package contract

Поддерживается пакет:

- `skill.toml` — обязательный manifest;
- `main.lua` или другой package-relative `.lua` entrypoint;
- `README.md` — рекомендуется и используется для inspection/help;
- `compat.json` — опциональные данные curator/CI compatibility.

Manifest включает:

- metadata и SemVer package version;
- `min_api_version` и informational tested-host version;
- `[permissions]` как максимальный потолок полномочий;
- `[limits]` для VM/process/output;
- `[integrity].entrypoint_sha256`;
- generic binary declarations;
- version/capability probes, install/help hints.

Legacy `[[commands]]` и `capabilities.process_profiles` распознаются только для выдачи детерминированной ошибки и не дают полномочий.

### 4. Integrity и защита от подмены

- SHA-256 entrypoint обязателен в manifest.
- Digest проверяется при discovery/load.
- Непосредственно перед каждым action package перечитывается и проверяется повторно.
- Дополнительно вычисляется детерминированный content hash всего package.
- Symlinks внутри package запрещены.
- Ограничены число файлов, размер Lua source и общий размер package.
- Изменение Lua/manifest/docs/compat после подготовки action инвалидирует package и блокирует выполнение.

### 5. Android-подобная модель разрешений

Каждый action начинает с минимального уровня:

- read-only доступ к активному CWD текущей terminal-вкладки;
- никаких заранее выданных write/network/outside grants.

Повышение выполняется по факту операции:

- первая запись/создание/rename/move/delete внутри CWD вызывает `Allow once / Deny`;
- попытка доступа вне CWD показывает точный resolved path и может быть запрошена только при `fs_scope = "explicit_paths"` или совместимом максимальном уровне;
- network use показывает обнаруженный URL/endpoint либо явное generic network назначение binary;
- grants живут только в рамках одного action;
- закрытие permission UI означает deny;
- runtime никогда не может подняться выше `max_level`, `fs_scope` и `network`, объявленных manifest.

`access = "write"` и `network = true` в конкретной binary declaration являются минимальной effect classification этого binary и не могут быть ослаблены аргументами Lua.

### 6. Generic binary compatibility

Для каждого manifest-declared binary реализовано:

- поиск в frozen process PATH без запуска target binary;
- отказ от workspace-shadowed executable;
- canonical absolute path и file identity;
- fixed bounded `version_probe` либо совместимый `check_cmd`;
- package-provided `version_regex`;
- `min_version` — hard block;
- `tested_version` — soft warning для более новой установленной версии;
- optional `max_version` — hard block только при явно известном breaking change;
- optional `required_capabilities` + `capability_probe`;
- platform install hint, note и help;
- optional `compat.json` evidence.

Кэш в этой итерации process-local и инвалидируется ключом, включающим exact path, file identity и probe policy. SQLite cache остаётся следующей ступенью.

### 7. Luau runtime и compatibility surface

- `mlua` с Luau backend, fresh VM per action.
- Каноническое нейтральное пространство имён: `host.*`.
- `nexus.*` остаётся frozen compatibility alias для ранних пакетов и не является новым публичным названием API.
- Memory, instruction, wall-time, host-call, process-count и output budgets.
- Нет native modules, dynamic load/require, raw PTY, GPUI, SQLite, Keychain или SSH handle.
- `print` и logs перехватываются в bounded result.
- Compatibility shims:
  - `io.open`, `io.lines`, `io.popen`;
  - `os.execute`, `os.rename`, `os.remove`, time/clock/getenv;
  - `lfs.dir`, `lfs.attributes`;
  - `json.encode/decode`.
- `os.execute`/`io.popen` не используют shell: разрешён ровно один объявленный executable, а shell operators, substitutions и undeclared programs отклоняются.

### 8. Filesystem enforcement

- Relative paths разрешаются от активного CWD.
- Existing paths canonicalized и классифицируются как workspace/outside.
- Symlink traversal запрещён.
- Для ещё не существующего output проверяется существующий parent.
- Read/list/stat и write/create/copy/move/remove проходят единый permission gate.
- Outside path показывается пользователю до операции.

### 9. `/` picker и UI action flow

- Ввод `/` открывает Skills/Mini-Apps picker.
- Текст после `/` фильтрует catalog.
- Backspace на пустой границе `/` и Escape закрывают picker и возвращают shell draft.
- Enter выполняет background validation, dependency checks и package preparation.
- Runtime работает на worker thread.
- Typed permission prompt показывает package, operation, binary/argv либо path/network resource.
- Result panel отображает warnings, stdout/logs, progress, process results, duration и VM memory.
- Каналы runtime/UI bounded; закрытие панели с активным prompt приводит к deny.

### 10. Dogfood packages

Tool-specific knowledge сохранено только там, где ему место — в package manifest и Lua:

- `workspace-inventory` — read-only package;
- `media-batch-converter` — Lua workflow с declarative ffmpeg/magick/exiftool requirements, version/help/install metadata и `compat.json`.

Rust runtime не содержит названий или бизнес-правил этих инструментов.

## Изменённые и новые файлы

### Workspace и интеграция

- `Cargo.toml` → подключён `nexus-skills`, добавлены generic runtime dependencies.
- `crates/nexus-picker/src/lib.rs` → добавлен `OverlayKind::Skills`.
- `crates/nexus-ui/Cargo.toml` → dependency на Skills runtime.
- `crates/nexus-ui/src/services.rs` → application-owned `SkillService`.
- `crates/nexus-ui/src/pane.rs` → `/` picker, prepare/run workers, permission flow, result panel и compile-log scrollbar fix.
- `crates/nexus-ui/src/workspace.rs` → сохранены warning/startup исправления предыдущего candidate.

### Новый `nexus-skills`

- `crates/nexus-skills/Cargo.toml` → crate dependencies и test dependency.
- `crates/nexus-skills/src/lib.rs` → публичный API подсистемы.
- `crates/nexus-skills/src/manifest.rs` → manifest schema, permission ceiling, generic binary/version policy и validation.
- `crates/nexus-skills/src/package.rs` → discovery/load, entrypoint SHA-256, package hash, symlink/size constraints, docs/compat.
- `crates/nexus-skills/src/binary.rs` → generic resolver, identity, fixed probes, version/capability checks и cache.
- `crates/nexus-skills/src/process.rs` → direct-argv bounded runner и shell-free compatibility parser.
- `crates/nexus-skills/src/path_guard.rs` → CWD-rooted path classification и guarded file operations.
- `crates/nexus-skills/src/runtime.rs` → bounded Luau VM, compatibility shims, permission broker и generic Host API.
- `crates/nexus-skills/src/service.rs` → catalog, dependency preparation, local verified install/uninstall и action lifecycle.

### Packages, docs и validation

- `assets/skills/workspace-inventory/*` → read-only reference package.
- `assets/skills/media-batch-converter/*` → manifest-driven media dogfood package.
- `docs/ITERATION_33_GENERIC_LUAU_PERMISSION_RUNTIME_2026-08-02.md` → актуальное архитектурное решение.
- `docs/SKILLS_MINI_APPS_QUICKSTART.md` → authoring guide для generic binaries и permissions.
- `docs/ITERATION_32_TRUSTED_LUAU_SKILLS_2026-08-01.md` → помечена предыдущая профильная модель как superseded.
- `scripts/validate-iteration-33.py` → dependency-free acceptance validator.
- `scripts/validate-iteration-32.py` → historical wrapper на актуальный validator.
- `scripts/package-macos.sh` → упаковка bundled skills.
- `README.md`, `CHANGELOG.md` → новый фактический контракт.
- `MANIFEST.sha256` → пересчитан перед итоговой упаковкой.

### Ранее подготовленная startup instrumentation

- `assets/shell-integration/nexus-bash-integration.bash`.
- `assets/shell-integration/nexus-zsh-integration.zsh`.
- `config/nexus.example.toml`.
- `crates/nexus-domain/src/config.rs`.
- `crates/nexus-session/src/bootstrap.rs`.
- `crates/nexus-session/src/profile.rs`.
- `crates/nexus-terminal/src/projection.rs`.
- `scripts/static-validate.py`.

Эти файлы входят в candidate, поскольку `archive_v31.zip` был базой для незавершённой итерации Skills и startup diagnostics; архитектура binary runtime в них не зашита.

## Архитектурные решения для следующих итераций

1. **Manifest является source of executable intent.** Rust не содержит каталога поведения сотен CLI utilities.
2. **Binary declaration — одновременно allowlist и minimum effect metadata.** Необъявленный executable всегда отклоняется.
3. **`host.*` — канонический API.** Брендовый `nexus.*` только временный alias.
4. **Permission fields — потолок, не pre-grant.** Action начинает с read-only CWD и повышается только по конкретной операции.
5. **Package integrity проверяется до каждого action.** Manifest digest и whole-package content hash являются частью trust state.
6. **Compatibility принадлежит package/curator.** Rust лишь исполняет generic probes и policy.
7. **No shell.** Compatibility Lua surface сохраняется, но command line разбирается в один executable + argv и не поддерживает shell composition.
8. **Trusted-local only.** In-process Luau и external utility allowlist не дают OS-level isolation.
9. **`current` не обновлён.** Candidate не promoted без нативных Rust/macOS gates.

## Проверки

| Команда / проверка | Результат | Причина / покрытие |
|---|---|---|
| `python3 scripts/validate-iteration-33.py` | passed | compile1 contracts, generic binary model, no Rust hardcoded utility names/profiles, permission/integrity/package/UI contracts |
| `python3 scripts/validate-iteration-32.py` | passed | historical wrapper делегирует текущему validator |
| `python3 -m py_compile scripts/*.py` | passed | Python syntax |
| `bash -n` для shell/zsh/bash scripts | passed | shell syntax |
| TOML parsing всех `*.toml` | passed | manifests/workspace/config syntax |
| JSON parsing всех `*.json` | passed | `compat.json` и прочие JSON assets |
| entrypoint SHA-256 reference packages | passed | exact digest совпадает с manifest |
| static scan: binary-specific names в Rust Skills runtime | passed | ffmpeg/ffprobe/magick/exiftool/profile IDs отсутствуют в Rust implementation |
| static scan: `WorkerStopped` и новый unsupported scroll call | passed | diagnostics из `compile1.md` удалены |
| `unzip -t nexus-terminal-iteration-33-result.zip` | passed | ZIP structure/integrity |
| fresh extract + `MANIFEST.sha256` verification | passed | все 252 repo files совпали с digest; validator и TOML/JSON повторно пройдены |
| `cargo fmt --all -- --check` | not-run | Rust toolchain/rustfmt отсутствуют |
| `cargo check --workspace --all-targets --all-features` | not-run | Cargo/Rust и dependency resolution недоступны |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Clippy отсутствует |
| `cargo test --workspace --all-features` | not-run | Rust toolchain отсутствует |
| macOS GPUI/Luau/manual dogfood | not-run | нет macOS runtime и системных binaries |

Исторические validators итераций 23–31 не являются acceptance gate этой итерации: часть из них проверяет устаревшие literal strings и прежнюю архитектуру. Текущий validator 33 содержит актуальные контракты и повторно запускается после распаковки результата.

## Как собрать и запустить

Из корня репозитория на macOS:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
python3 scripts/validate-iteration-33.py
RUST_LOG=nexus=info cargo run -p nexus-app
```

Первый Cargo-run после этой итерации должен обновить `Cargo.lock` для `mlua`/Luau. После успешной проверки обновлённый lockfile необходимо закоммитить в следующий verified source slice.

## Ручная проверка

1. Открыть terminal tab и ввести `/`; убедиться, что появился Skills picker.
2. Запустить `Workspace Inventory`; read-only package не должен показывать write prompt.
3. Запустить package, который делает `host.files.write_text`; первый write должен запросить `Allow once`.
4. Отклонить prompt; файл не должен появиться или измениться.
5. Попытаться прочитать/записать `../...` при `cwd_recursive`; operation должна быть denied без повышения выше manifest.
6. Повторить при `explicit_paths`; prompt должен показать точный resolved outside path.
7. Вызвать undeclared binary из Lua; runtime должен отклонить его до OS spawn.
8. Объявить отсутствующий binary; preparation должна показать install/help guidance и не запускать script.
9. Проверить binary ниже `min_version`; action должен блокироваться.
10. Проверить binary выше `tested_version`; должна появиться warning, action продолжает работу.
11. Изменить `main.lua` без обновления digest; package должен стать invalid.
12. Изменить package после preparation, до run; content-hash recheck должен блокировать action.
13. Проверить network URL при `network = false`; вызов должен быть denied.
14. Разрешить network в manifest; action должен запросить explicit grant, а deny не должен запускать process.
15. Закрыть permission panel; request должен завершиться fail-closed.

## Известные ограничения

- Native Rust compilation и warnings/Clippy не проверены в этой среде.
- `Cargo.lock` пока не содержит подтверждённый новый `mlua` dependency graph.
- Разрешённый external binary не находится в kernel sandbox: он теоретически может читать собственные config-файлы, запускать helpers или использовать сеть вне того, что можно вывести из argv.
- Network permission является host/runtime policy, а не OS firewall. Прямой Lua network API отсутствует, но гарантированно изолировать network behavior стороннего executable этот MVP не может.
- Для совместимости PATH передаётся child process; основной executable запускается по exact absolute path, но delegated helper behavior остаётся свойством внешней utility.
- Path enforcement использует canonicalization, symlink rejection и parent validation, но ещё не переведён на directory-handle/openat/cap-std модель. TOCTOU hardening остаётся обязательным перед более сильными security claims.
- Path/network detection в generic argv является эвристикой. Для opaque utilities автор обязан честно объявить `access = "write"`/`network = true`; curated review и будущая OS isolation остаются дополнительными слоями.
- Binary probe cache пока process-local, не SQLite.
- Package manager пока ограничен local discovery, managed-copy install и uninstall. `update/upgrade/tap/pin` и каталог не реализованы.
- Нет native picker для выдачи opaque outside-path grants; текущий prompt показывает resolved path из попытки operation.
- Нет process-group descendant cleanup и отдельного worker process.
- Нет fuzzing, independent security review и публичной untrusted-package модели.

## Что важно для следующей итерации

1. На macOS выполнить `cargo fmt/check/clippy/test`, приложить полный лог и исправить все реальные compiler/API diagnostics.
2. Пересобрать и зафиксировать `Cargo.lock`.
3. Провести ручной permission matrix: read/write/outside/network/deny/close/stale package.
4. Проверить `mlua` VM budgets на infinite loop, memory flood и repeated actions.
5. Добавить handle-relative filesystem adapter (`cap-std`/openat equivalent) без изменения Lua API.
6. Добавить persistent binary compatibility cache по exact path + file identity/mtime.
7. Реализовать native file/directory picker для action-scoped outside grants.
8. Добавить process-group cleanup и shutdown/cancel tests.
9. После стабилизации runtime — базовые `/skill install`, `/skill uninstall`, `/skill update`, `/skill upgrade` поверх immutable package artifacts.
10. Не добавлять binary-specific Rust behavior; исключения возможны только как отдельный, явно принятый security/platform policy, а не business logic package.
