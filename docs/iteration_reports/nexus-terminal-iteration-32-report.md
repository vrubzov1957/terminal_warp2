# Nexus Terminal — отчёт по итерации 32

## Статус

**PARTIAL**

Основная реализация подготовлена на базе `archive_v31.zip`: устранены два прямых Rust warning из пользовательского лога, скорректирована модель прогрева shell integration и добавлен первый рабочий срез trusted-local Luau Mini-Apps/Skills. Dependency-free проверки новой подсистемы пройдены.

Статус не повышен до SUCCESS, потому что в доступной среде отсутствуют Rust/Cargo, rustfmt, Clippy, zsh и macOS/GPUI runtime. Новый крейт добавляет `mlua`, поэтому `Cargo.lock` должен быть пересобран Cargo на машине с доступом к crates.io. Компиляция, Clippy и нативный dogfood не подтверждены.

## Источник и роль материалов

- `archive_v31.zip` — основной архив и единственный источник кода этой итерации.
- `run_nex1.md` — диагностический лог warning и запуска локальной terminal-сессии.
- `ch_9_skill.md` — общий контракт Skills/Extensions и trusted-local Luau runtime.
- `ch_9.1_skill.md` — приоритетный security baseline для binaries, command profiles, path capabilities и package integrity.
- `cl_skill_v3_base.md` — experimental compatibility draft; использован только там, где он не противоречит security baseline.
- `cl_skill_v4_vers.md` — версия API/binary compatibility и package-manager direction.
- `ch_roadmap_1-11.md` — продуктовый порядок и границы MVP.

Архивы и альтернативные срезы не смешивались.

## Что сделано

### Warning и загрузка terminal-сессии

- Удалены неиспользуемые `WorkspaceView::upload_to_active_host` и `choose_local_file`, которые создавали два прямых `dead_code` warning в `nexus-ui`.
- Лог разобран по фазам: подготовка профиля, PTY, spawn, worker attach и первый snapshot занимали около 15 мс; задержка до NativePrompt возникала после запуска shell, внутри пользовательской zsh/framework-конфигурации и semantic warm-up.
- Managed shell wrapper больше не переходит в ложный ClassicFallback через 1,5 секунды: минимальное окно прогрева увеличено до 5 секунд.
- В wrapper и shell integration добавлены private diagnostic stages:
  - wrapper start;
  - загрузка пользовательского startup-файла;
  - загрузка Nexus integration;
  - готовность первого prompt.
- Diagnostic stages логируются, но не авторизуют OSC 133 и не могут подделать semantic lifecycle.
- В zsh перечисление aliases/functions/builtins/env перенесено после первого marker `B`, то есть после готовности native prompt.
- Обновлён static contract прогрева terminal integration.

### Новый `nexus-skills` crate

Реализован самостоятельный слой, не зависящий от GPUI и PTY:

- TOML manifest `skill.toml` со schema version, package kind, metadata, API floor, capabilities, limits, binary dependencies и command declarations;
- validation-before-load: invalid manifest не запускает Lua;
- package structure `skill.toml` + `main.lua` + `README.md` + optional `compat.json`;
- запрет symlink внутри package, лимиты файлов/размера source/package;
- детерминированный SHA-256 content hash и повторная проверка hash непосредственно перед action;
- discovery из bundled, managed-user, `NEXUS_SKILLS_DIR` и `<cwd>/.nexus/skills` roots;
- verified managed-copy install и uninstall API как фундамент будущего package manager;
- macOS packaging копирует built-in Skills в `Contents/Resources/skills`; предусмотрен Linux-style `share/nexus-terminal/skills` root.

### Luau runtime

- `mlua` с Luau backend; внешний Lua/Luau executable не нужен.
- Fresh VM на каждый action.
- Канонический namespace скриптов: `host.*`.
- Compatibility alias: `nexus.*` указывает на тот же read-only Host API table.
- Удалены ambient `os`, `io`, `package`, `debug`, `load`, `loadstring`, `loadfile`, `dofile`, `require`, `collectgarbage`.
- Read-only Host API tables.
- Memory, instruction, action wall-time, host-call, process-count и output limits.
- Общий action deadline учитывается и при внешнем process invocation.
- Runtime выполняется на отдельном worker thread и не блокирует GPUI thread.
- Ошибки VM/action изолированы и возвращаются как typed diagnostics.

### Host API и разрешения

MVP API:

- `host.context.current`;
- workspace-scoped `files.list/read_text/stat/write_text/create_directory/copy/move/remove_file`;
- `host.process.invoke` только по manifest command ID;
- `host.ui.heading/markdown/progress`;
- `host.log.*`;
- bounded `print`.

Защитные свойства:

- absolute paths, `..`, NUL и symlink traversal отклоняются;
- новые output paths проверяются через существующего parent;
- file move/copy/delete выполняются typed Rust API, без выдачи `mv`/`cp` binary;
- network API отсутствует и manifest с network capability отклоняется;
- raw shell string и arbitrary argv отсутствуют;
- UI, context, read, write/move/delete и process capabilities проверяются независимо;
- write/process выполняются только после Run once review;
- child process запускается по exact canonical executable path;
- workspace-shadowed executable отклоняется;
- executable identity повторно проверяется перед spawn;
- child environment очищается, stdin отключён, stdout/stderr и timeout ограничены.

### Built-in process profiles

Добавлены Rust-owned profiles:

- `media.ffprobe.inspect/v1`;
- `media.ffmpeg.convert/v1`;
- `media.magick.convert/v1`;
- `media.exiftool.inspect/v1`;
- `media.exiftool.copy_metadata/v1`.

FFmpeg получает fixed non-interactive flags, local protocol allowlist, typed input/output paths, validated codec/quality и explicit overwrite policy. ExifTool metadata copy также выполняется typed profile, а не raw command.

### `/` modal и GPUI integration

- Ввод `/` в пустом Shell composer открывает Skills/Mini-Apps picker.
- Последующий текст фильтрует catalog.
- Enter готовит выбранный package в background worker.
- Read-only app запускается сразу.
- App с write/move/delete/process capabilities показывает package identity, hash, active root и run-once permission plan.
- Cancel не выполняет side effects.
- Backspace на границе `/` и Escape возвращают исходный Shell draft.
- Running/completed/error panel показывает progress, VM memory, duration, process profile rows и bounded text output.

### Dogfood packages

- `Workspace Inventory` — read-only listing текущего CWD.
- `Media Batch Converter` — video/image conversion в `_processed`, FFmpeg/ImageMagick profiles и ExifTool metadata copy.

## Изменённые и новые файлы

- `Cargo.toml` → workspace member и pinned `mlua`/`semver` dependencies.
- `CHANGELOG.md` → запись итерации 32.
- `README.md` → фактический trusted-local Mini-App scope.
- `MANIFEST.sha256` → пересчитан полный content manifest.
- `config/nexus.example.toml` → 5-секундный semantic warm-up default.
- `assets/shell-integration/nexus-zsh-integration.zsh` → prompt-ready stage и catalog после marker B.
- `assets/shell-integration/nexus-bash-integration.bash` → prompt-ready diagnostic stage.
- `assets/skills/media-batch-converter/*` → первый process-based dogfood package.
- `assets/skills/workspace-inventory/*` → read-only dogfood package.
- `crates/nexus-domain/src/config.rs` → новый default integration timeout.
- `crates/nexus-picker/src/lib.rs` → `OverlayKind::Skills`.
- `crates/nexus-session/src/bootstrap.rs` → wrapper-stage diagnostics.
- `crates/nexus-session/src/profile.rs` → effective managed warm-up policy и timing logs.
- `crates/nexus-terminal/src/projection.rs` → bootstrap diagnostics без semantic authorization и regression test.
- `crates/nexus-skills/Cargo.toml` → новый crate manifest.
- `crates/nexus-skills/src/manifest.rs` → typed manifest, limits, legacy normalization, profile allowlist.
- `crates/nexus-skills/src/package.rs` → package loading, validation, optional docs/compat, integrity hash.
- `crates/nexus-skills/src/path_guard.rs` → workspace-relative file adapter и typed operations.
- `crates/nexus-skills/src/binary.rs` → exact binary resolver, identity, version probes and version policy.
- `crates/nexus-skills/src/process.rs` → built-in typed profiles и bounded process runner.
- `crates/nexus-skills/src/runtime.rs` → bounded Luau VM, Host API, PEP integration and results.
- `crates/nexus-skills/src/service.rs` → discovery, preparation, dependency checks, install/uninstall foundation.
- `crates/nexus-ui/Cargo.toml` → dependency on `nexus-skills`.
- `crates/nexus-ui/src/services.rs` → application-owned `SkillService`.
- `crates/nexus-ui/src/pane.rs` → `/` picker, permission flow, background execution and Mini-App panel.
- `crates/nexus-ui/src/workspace.rs` → удалены два dead-code источника warning.
- `scripts/package-macos.sh` → package built-in skill assets.
- `scripts/static-validate.py` → актуализирован managed warm-up contract.
- `scripts/validate-iteration-32.py` → dependency-free acceptance checks новой подсистемы.
- `docs/ITERATION_32_TRUSTED_LUAU_SKILLS_2026-08-01.md` → архитектура, security boundary, dogfood и remaining work.
- `docs/SKILLS_MINI_APPS_QUICKSTART.md` → минимальный authoring guide.

## Архитектурные решения для следующих итераций

1. **`host.*` — канонический API namespace.** Он не содержит временное имя продукта. `nexus.*` остаётся alias на период совместимости.
2. **Mini-App = trusted-local Luau, а не public-untrusted sandbox.** Публичный произвольный код требует будущей Wasm/process-isolation архитектуры.
3. **Security baseline приоритетнее experimental v3.** Нет `os.execute`, `io.popen`, raw shell, arbitrary argv, `full`, network или ambient filesystem.
4. **Binary dependency не является execution permission.** Manifest command ссылается на Rust-owned typed profile; package не определяет реализацию profile.
5. **File move/copy/delete — Host API.** Generic `mv`/`cp` не выдаются скрипту.
6. **Package source и content hash являются authority.** Изменение package после approval блокирует action.
7. **Fresh VM per action.** Нет persistent state, background timers и cross-package Lua state.
8. **UI — общий GPUI surface.** Lua не получает callback closures/GPUI entities; текущий первый срез ограничен picker + permission/result panel.
9. **Managed shell readiness не равна PTY startup.** PTY backend остаётся быстрым; user shell/framework warm-up измеряется отдельными diagnostic stages.
10. **`current` не обновлён.** Candidate не продвигается в постоянную verified FS без Cargo/macOS gates.

## Проверки

| Команда/проверка | Результат | Примечание |
|---|---|---|
| `python3 scripts/validate-iteration-32.py` | passed | manifest/package/security/UI/startup contracts |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash syntax |
| `bash -n scripts/package-macos.sh` | passed | packaging script syntax |
| `python3 -m compileall -q scripts tools` | passed | Python syntax |
| `python3 scripts/static-validate.py` | failed | единственный оставшийся failure — pre-existing iteration-23 mascot `frame_hold=4`, тогда как stale contract требует `>=8`; исходный `archive_v31.zip` уже имел это расхождение |
| TOML parsing всех `*.toml` | passed | входит в iteration-32 validator |
| JSON parsing built-in `compat.json` | passed | входит в iteration-32 validator |
| Rust delimiter/source sanity | passed с указанным contract failure | static validator не обнаружил повреждённых Rust delimiters/unfinished macros |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют |
| `cargo check --workspace --all-targets --all-features` | not-run | Rust toolchain и dependency download недоступны |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Rust/Clippy отсутствуют |
| `cargo test --workspace --all-features` | not-run | Rust toolchain отсутствует |
| `cargo report future-incompatibilities --id 1` | not-run | Cargo отсутствует |
| zsh syntax/runtime | not-run | zsh отсутствует |
| GPUI/macOS/AppKit/OpenSSH/SFTP dogfood | not-run | Linux packaging environment |

### Warning status

- Два project-owned warning из `run_nex1.md` устранены удалением мёртвого кода.
- Future-incompat notices `block 0.1.6` и `proc-macro-error2 2.0.1` остаются транзитивными зависимостями GPUI/stacksafe. Они не подавлялись и не «лечились» рискованным обновлением GPUI без компиляции/визуальной regression matrix.
- Новые compiler/Clippy warning нельзя честно исключить до нативного запуска.

## Как собрать и проверить

На macOS из корня репозитория:

```bash
rustup show
cargo generate-lockfile
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=nexus=info cargo run -p nexus-app
```

Для future-incompat details:

```bash
cargo report future-incompatibilities --id 1
```

Для package build:

```bash
./scripts/package-macos.sh
```

### Ручная проверка terminal startup

1. Открыть новую local tab.
2. Проверить, что PTY/first snapshot появляются без промежуточного ClassicFallback на 1,5 секунде.
3. В логах сравнить время между:
   - `bootstrap-wrapper-start`;
   - `bootstrap-user-zshenv-loaded`;
   - `bootstrap-integration-loaded`;
   - `bootstrap-prompt-ready`.
4. Если основная задержка находится между user startup и prompt-ready, профилировать `.zshrc`, Oh My Zsh/plugins/theme отдельно.

### Ручная проверка Skills

1. В пустом composer ввести `/`.
2. Выбрать `Workspace Inventory`; убедиться, что permission card не показывается.
3. Выбрать `Media Batch Converter`; проверить package ID/hash/root и перечисление requested profiles.
4. Нажать Cancel и убедиться, что `_processed` не создан и процессы не запущены.
5. Установить `ffmpeg`, `magick`, `exiftool`, повторить и нажать Run once.
6. Проверить, что output остаётся внутри `_processed`, overwrite по умолчанию запрещён, metadata copy отображается отдельным profile row.
7. Изменить `main.lua` после появления permission card; запуск должен завершиться `package changed after approval`.
8. Подложить workspace-local fake `ffmpeg` первым в PATH; preparation должна заблокировать shadowed executable.

## Известные ограничения

- `Cargo.lock` не содержит новый `mlua` dependency graph и должен быть пересобран Cargo; без этого `--locked` build невозможен.
- Полная компиляция/format/Clippy/test не выполнялись.
- Текущий path adapter консервативно запрещает symlinks, но ещё не является `cap-std/openat` directory-handle boundary и не закрывает весь TOCTOU класс.
- Run once review пока привязан к declared capability/profile plan action, а не к предварительно материализованному exact списку каждой path/argv операции.
- Нет outside-workspace native file-picker grants.
- Нет process-group cleanup потомков, OS-level network sandbox и kernel confinement внешних binaries.
- `required_capabilities`/`capability_probe` fields читаются manifest, но capability probing/cache ещё не реализованы.
- Package manager UI (`update/install/upgrade/uninstall`, locks, rollback, taps, registry) не реализован; есть только service foundation для local folder install/uninstall.
- Нет declarative forms/tables, serialized multi-step events, storage и cancellation button для уже запущенного action.
- Нет public registry и нет заявления о безопасности произвольного недоверенного Luau.
- FFmpeg/ImageMagick/ExifTool profiles требуют target-macOS dogfood на реальных media fixtures.
- Транзитивные future-incompat warnings требуют отдельного GPUI/dependency-upgrade PR с полной visual/terminal regression matrix.

## Что важно для следующей итерации

1. На macOS пересобрать lockfile и выполнить fmt/check/clippy/test.
2. Исправить все фактические compiler/Clippy diagnostics, не маскируя их allow attributes.
3. Выполнить startup trace на plugin-heavy zsh и определить конкретный пользовательский startup bottleneck.
4. Перевести filesystem boundary на directory capabilities и добавить adversarial symlink/TOCTOU tests.
5. Добавить plan-first/exact-operation approval или coroutine request/response flow.
6. Добавить process-group cancellation/cleanup и UI cancel.
7. Реализовать action-only native file-picker grants.
8. Добавить version/capability probe cache и package lock records.
9. Добавить минимальные declarative forms/events для конвертеров, чтобы параметры не были только захардкожены в Lua.
10. Только после этого начинать local package-manager UI и curated catalog.
