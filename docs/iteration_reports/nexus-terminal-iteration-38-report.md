# Nexus Terminal — отчёт по итерации 38

**Дата:** 2026-08-02  
**Проект:** `nexus-terminal`  
**Итерация:** 38  
**Статус:** **PARTIAL**

Кандидат подготовлен на базе постоянного состояния iteration 37. Все пять предоставленных diagnostics из `run_error37.md` исправлены на уровне исходников, дополнительно устранён следующий неподдерживаемый GPUI-вызов, который находился в полосе вкладок и не успел появиться в первом логе. Проведён сквозной аудит Skills/Mini-Apps: manifest, discovery, directory-run, dev-init/dev-hash, managed install/uninstall/upgrade, package integrity, Luau compatibility layer, permission gates, filesystem operations, external binaries и host-rendered UI.

Статус остаётся PARTIAL: в доступной среде отсутствуют `cargo`, `rustc`, `rustfmt` и Clippy, поэтому реальная типовая проверка Rust, тесты и запуск GPUI выполнить невозможно. Кандидат **не продвинут** в `/workspace/projects/nexus-terminal/current`.

## Источники и их роль

- `/workspace/projects/nexus-terminal/current` — актуальный сохранённый срез iteration 37 и база кода iteration 38.
- `run_error37.md` — фактический лог компиляции на целевом Mac; использован как обязательный diagnostic gate.
- `cl_skill_v3_base.md` — исходная концепция переносимого Lua/Luau-пакета, совместимых `io`/`os`/`lfs`/`json` фасадов и manifest-driven разрешений.
- `cl_skill_v4_vers.md` — концепция API/binary versioning, capability probes, `compat.json` и package-manager UX.
- отчёты iterations 32–37 — история принятых решений и известных ограничений; более поздние generic-runtime/security решения имеют приоритет над ранней Rust-owned profile model iteration 32.

Альтернативный архив кода в этой итерации не применялся и с текущим проектом не смешивался.

## Что сделано

### 1. Исправление компиляционных regressions iteration 37

Исправлены все diagnostics из пользовательского лога:

- два вызова недоступного `workspace::clear_input` заменены локальным обновлением `InputState` через существующий `set_input_value`;
- `String`-проверка shell diagnostics выполняется до перемещения текста в `Arc<str>`;
- неподдерживаемый `overflow_x_scroll()` в Search Review заменён на доступный `overflow_x_scrollbar()`;
- `track_scroll` применяется к `Div` до преобразования в `Scrollable`;
- такой же неподдерживаемый horizontal-scroll API найден и исправлен в workspace tab strip.

Статический regression-контракт iteration 36 обновлён: он больше не требует API, который отсутствует в используемой версии GPUI Component.

### 2. Package identity и безопасные пути установки

Package ID теперь валидируется одинаково в manifest, catalog и managed service:

- 1–160 ASCII-символов;
- только lowercase;
- начало и конец — буква или цифра;
- внутри допустимы `-`, `_`, `.`;
- запрещены `..`, leading/trailing separators и зарезервированный ID `catalog`.

Это закрывает traversal через `managed_root.join(id)` и конфликт package directory с каталогом служебных metadata.

Catalog entries дополнительно ограничены по размеру имени, описания, aliases, source и local path. Relative `local_path` с parent-компонентами отклоняется, package kind должен быть известным `mini_app` или `agent_skill`.

### 3. Dev workflow

`/skill-dev-init` теперь:

- отказывает для symlink destination;
- не пишет в непустую директорию;
- создаёт пакет в sibling staging directory;
- записывает `skill.toml`, `main.lua`, `README.md`, `compat.json`;
- проверяет сгенерированный package;
- только после этого атомарно публикует directory.

`/skill-dev-hash` теперь:

- проверяет root и `skill.toml` через `symlink_metadata` до чтения;
- ограничивает manifest и entrypoint размером 1 MiB;
- загружает весь package в development mode, поэтому intermediate symlinks и прочие package diagnostics не обходятся;
- изменяет только entrypoint digest;
- использует temporary + backup + rollback replacement для `skill.toml`.

### 4. Package integrity и загрузка

Усилена единая граница между тем, что проверено, скопировано и может быть исполнено:

- package-root symlink блокируется до canonicalize;
- `skill.toml` должен быть regular non-symlink file и проверяется до чтения;
- каждый компонент entrypoint path проверяется до чтения, включая intermediate directories;
- все Lua-файлы ограничены 1 MiB и обязаны быть UTF-8;
- package остаётся ограничен 256 файлами и 8 MiB;
- symlinks внутри package запрещены;
- `.git`, `.DS_Store`, `cache`, `logs` одинаково исключены из hash, managed-copy и package-local module loader;
- package перечитывается перед action и ещё раз после загрузки entrypoint/modules, до выполнения Lua.

Изменение проверенного package во время подготовки приводит к `PackageChanged`.

### 5. Luau runtime и переносимость Lua 5.1

Сохраняется fresh bounded Luau VM на каждый action; пользователю не нужен системный Lua/Luau.

Compatibility surface расширен и выровнен с обычными Lua-сценариями:

- `io.open`, `io.lines`, read-only `io.popen`;
- file handles: `read`, `write`, `seek`, `lines`, `flush`, `setvbuf`, `close`;
- `os.execute`, `os.rename`, `os.remove`, `os.time`, `os.clock`, безопасные `os.date`/`os.difftime`;
- allowlisted `os.getenv` для PATH, locale, terminal, home/user и temporary-directory переменных;
- `lfs.dir`, `lfs.attributes`;
- `json.encode`, `json.decode`;
- bounded `print`;
- global `arg` и `host.context.arguments()`.

Добавлен bounded package-local `require`:

- `module.lua` и `module/init.lua` внутри проверенного package;
- `require("json")` и `require("lfs")` возвращают host facades;
- module cache и cycle detection;
- недоступны LuaRocks search paths, native modules, `package.loadlib`, dynamic loaders, outside-package paths и ignored runtime directories.

Исправлена семантика `io.open`: режим `r+` требует существующий файл и не создаёт его. `w+` поддерживает seek/read после записи. Ошибка открытия возвращается в стандартном стиле `nil, error`.

Это обеспечивает высокую переносимость для pure Lua 5.1/Luau utility scripts, но не обещает нулевую адаптацию для кода, зависящего от LuaRocks/native modules, unrestricted shell, sockets, debug API, dynamic loading или ambient environment/secrets.

### 6. Permission и filesystem hardening

Manifest permissions остаются потолком, а не pre-grant:

- read — в пределах заявленного CWD scope;
- первая write operation запрашивает action-scoped grant;
- eligible outside path показывает точный resolved resource;
- network требует manifest ceiling и отдельный action-scoped grant;
- закрытый/потерянный permission UI fail-closed.

Path-like arguments external binary теперь fail-closed. Каждый путь должен быть классифицирован как existing path, output с существующим parent либо nested create path. Symlink или неклассифицируемый path блокирует spawn, а не молча передаётся utility.

Host file operations усилены:

- write/copy используют temporary file, sync, backup, activation и rollback;
- overwrite никогда не удаляет destination directory или symlink;
- copy-to-self отклоняется;
- move-to-self является no-op;
- overwrite-move сохраняет прежний destination до успешной активации;
- rollback failure имеет отдельную typed error.

### 7. External binaries и compatibility checks

Runtime остаётся binary-agnostic: Rust не содержит FFmpeg/ImageMagick/Docker-specific workflow logic.

Усилены generic checks:

- `version_regex` обязан содержать capture group;
- version/capability probe argv и capability lists ограничены;
- minimum version блокирует, newer-than-tested soft-warn, explicit maximum блокирует только известный break;
- process-local compatibility cache ограничен 256 записями;
- binary identity включает platform file identity, size, modification time и bounded SHA-256 fingerprint первых/последних 64 KiB;
- identity повторно вычисляется непосредственно перед spawn;
- parser сохраняет empty quoted argv и Windows backslashes, но запрещает shell operators/substitutions;
- child environment очищается и получает только ограниченный набор переменных.

### 8. Package manager lifecycle

Managed install теперь сериализован внутри процесса и выполняется транзакционно:

1. source package полностью валидируется;
2. copy создаётся в `.transactions`, которая не участвует в discovery;
3. copy перечитывается и сравнивается по content hash;
4. прежний package переводится в backup;
5. новый package активируется и повторно валидируется;
6. при ошибке выполняется rollback.

Catalog artifact перед установкой должен совпасть с index по ID, version и package kind. Upgrade применяется только для более новой SemVer и откладывается, если изменились permissions/capabilities/binary declarations либо текущие required binaries несовместимы. Uninstall принимает только валидный ID и отказывается удалять symlinked managed destination.

Tap count, source length и `taps.toml` size ограничены. HTTP/Git transport по-прежнему не симулируется.

### 9. Host-rendered Mini-App UI

Сохранён безопасный host-owned интерфейс:

- native file/folder pickers;
- drag-and-drop;
- contained path-list scrolling;
- removable argument tags;
- manifest-order argument binder;
- explicit Run;
- bounded result panel и optional completion block.

`[ui]` расширен декларативными полями:

- `title`;
- `description`;
- `run_label`;
- `drop_label`;
- accepted files/directories;
- multiple selection.

Вместе с typed `[[args]]` и `host.ui.heading/markdown/progress`, `host.log.*` это даёт базовый package-specific интерфейс без прямого доступа к GPUI.

Mini-App не может создавать arbitrary GPUI tree, сохранять entities/callbacks, держать background VM или обходить host Run/permission flow. Rich form/table/event API остаётся отдельным будущим декларативным слоем.

### 10. Agent Skills

`agent_skill` остаётся отдельным package kind. Он может индексироваться и устанавливаться как metadata package, но никогда не исполняется в Luau Mini-App runtime. Активация требует отдельного Agent Runtime adapter.

## Изменённые и новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-ui/src/pane.rs` | Исправление пяти diagnostics из `run_error37.md`; корректный GPUI scroll order/API; manifest-driven UI description/labels. |
| `crates/nexus-ui/src/workspace.rs` | Исправление второго неподдерживаемого horizontal-scroll API в tab strip. |
| `crates/nexus-skills/src/manifest.rs` | Строгие package IDs, entrypoint normalization, metadata/probe/capability bounds, UI labels, unsupported storage rejection. |
| `crates/nexus-skills/src/package.rs` | Pre-read symlink/type/size checks, component-wise entrypoint validation, Lua UTF-8/size constraints, aligned ignore policy. |
| `crates/nexus-skills/src/runtime.rs` | Package-local `require`, Lua compatibility methods, corrected file modes, allowlisted env, fail-closed process paths, final package/binary identity rechecks. |
| `crates/nexus-skills/src/path_guard.rs` | Transactional write/copy/move, backup/rollback, directory/symlink preservation, edge-case tests. |
| `crates/nexus-skills/src/binary.rs` | Bounded compatibility cache, stronger executable fingerprint/identity. |
| `crates/nexus-skills/src/process.rs` | Bounded shell-free parser, empty quoted argv и Windows-path preservation. |
| `crates/nexus-skills/src/command.rs` | Bounded internal-command parser, empty quoted argv и Windows-path preservation. |
| `crates/nexus-skills/src/catalog.rs` | Catalog identity/metadata/path/kind validation. |
| `crates/nexus-skills/src/development.rs` | Transactional `/skill-dev-init` и `/skill-dev-hash`. |
| `crates/nexus-skills/src/service.rs` | Transactional managed install, catalog artifact checks, safe upgrade/uninstall/taps, mutation serialization. |
| `assets/skills/media-batch-converter/skill.toml` | Declarative description, Run/drop labels. |
| `assets/skills/workspace-inventory/skill.toml` | Declarative description, Run/drop labels. |
| `docs/SKILLS_MINI_APPS_QUICKSTART.md` | Точный portability, lifecycle, UI и security contract iteration 38. |
| `docs/ITERATION_38_COMPILE_RECOVERY_SKILLS_RUNTIME_HARDENING_2026-08-02.md` | Архитектурный срез и acceptance-команды iteration 38. |
| `scripts/validate-iteration-36.py` | Удалено устаревшее требование unsupported GPUI API. |
| `scripts/validate-iteration-38.py` | Новый dependency-free regression contract. |
| `CHANGELOG.md` | Запись iteration 38. |
| `MANIFEST.sha256` | Полный пересчёт 266 source entries. |

## Архитектурные решения для следующих итераций

1. Manifest, catalog и managed paths используют один package-ID contract.
2. Проверяемая execution boundary должна совпадать с copy/load boundary: ignored/unhashed content не копируется и не загружается.
3. Package-local `require` допускает только заранее проверенные `.lua` modules и safe preloads; ambient module search отсутствует.
4. Compatibility facades повторяют привычные Lua signatures там, где это не расширяет authority.
5. External binary path arguments fail-closed; ошибку классификации нельзя трактовать как «не путь» и пропускать.
6. File/package replacement является транзакцией с сохранением предыдущего состояния до подтверждённой активации.
7. Custom Mini-App UI остаётся host-owned и declarative. Arbitrary GPUI и persistent package runtime запрещены.
8. Trusted-local Luau sandbox и kernel isolation — разные уровни. Публичный untrusted ecosystem нельзя заявлять до process/Wasm isolation.
9. Agent Skill и Mini-App имеют общий package/catalog слой, но разные execution runtimes.
10. Постоянный `current` обновляется только после реального `fmt/check/clippy/test` и target-macOS запуска.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | `Static validation passed: 267 files; workspace manifest 71d84d77ca9f` |
| `python3 scripts/validate-iteration-33.py` | **passed** | Generic Luau runtime/security contract сохранён. |
| `python3 scripts/validate-iteration-34.py` | **passed** | Directory/package-manager foundation contract сохранён. |
| `python3 scripts/validate-iteration-35.py` | **passed** | Launcher, args, host GUI и completion-block contracts сохранены. |
| `python3 scripts/validate-iteration-36.py` | **passed** | Internal commands/Git/Search contract сохранён с корректным GPUI API expectation. |
| `python3 scripts/validate-iteration-37.py` | **passed** | Input/search/settings/mini-app UX contracts сохранены. |
| `python3 scripts/validate-iteration-38.py` | **passed** | Compile-recovery и Skills hardening contracts присутствуют. |
| `python3 -m compileall -q scripts tools` | **passed** | Python syntax. |
| TOML parse | **passed** | 34 файла. |
| JSON parse | **passed** | 3 файла. |
| plist parse | **passed** | 1 файл. |
| `bash -n` для `*.sh`/`*.bash` | **passed** | Shell syntax. |
| Built-in entrypoint SHA-256 | **passed** | Оба bundled packages совпадают с manifest digest. |
| `MANIFEST.sha256` verification | **passed** | 266 entries существуют и совпадают. |
| Source scan предоставленных compiler regressions | **passed** | Нет private `clear_input` call, unsupported `overflow_x_scroll()`, reverse scroll order или borrow-after-move pattern. |
| `cargo fmt --all -- --check` | **failed** | `cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | **failed** | `cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **failed** | `cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | **failed** | `cargo: command not found`, exit 127. |
| `cargo run -p nexus-app` | **failed** | `cargo: command not found`, exit 127; GPUI требует target macOS. |
| Manual macOS acceptance | **not-run** | Нет AppKit/GPUI target runtime. |

## Как собрать и запустить

На целевом macOS из корня распакованного результата:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info,nexus_skills=debug} cargo run -p nexus-app
```

После первого зелёного цикла повторить с lockfile enforcement:

```bash
cargo check --workspace --all-targets --all-features --locked
cargo test --workspace --all-features --locked
```

Dependency-free проверки:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-33.py
python3 scripts/validate-iteration-34.py
python3 scripts/validate-iteration-35.py
python3 scripts/validate-iteration-36.py
python3 scripts/validate-iteration-37.py
python3 scripts/validate-iteration-38.py
```

## Ручная проверка

1. Запустить приложение и подтвердить отсутствие diagnostics из `run_error37.md`.
2. Ввести `/`, выбрать `/skill`, проверить insert-only flow и отсутствие shell binary diagnostic.
3. Выполнить `/skill-dev-init ./test-package`, изменить `main.lua`, проверить normal hash failure, dev-run и `/skill-dev-hash`.
4. Проверить explicit directory run: `/skill ./test-package` и folder-name resolution из active CWD.
5. Создать package с `helper.lua`, `helper/init.lua`, `require("json")`, `require("lfs")`; проверить module cache и rejection для `cache/hidden.lua`.
6. Проверить `io.open` modes `r`, `r+`, `w+`, `a+`, `seek`, `lines`; `r+` не должен создавать отсутствующий файл.
7. Проверить read/write/outside/network allow/deny/close flows и отсутствие сохранения grants между actions.
8. Передать binary symlink-path и неклассифицируемый path-like argv; process не должен запускаться.
9. Подменить разрешённый executable после preparation; identity recheck должен блокировать spawn.
10. Установить local package поверх существующего и искусственно вызвать failure activation; предыдущая версия должна восстановиться.
11. Проверить catalog artifact с несовпадающим ID/version/kind; установка должна блокироваться.
12. Проверить host GUI title/description/drop/run labels, files/folders, contained scroll, drag-and-drop, argument tags и Run.
13. Проверить long output/error: полный текст только в panel, compact footer не ломает layout.
14. Проверить Agent Skill: виден в каталоге, но не получает Luau execution/GUI action.

## Известные ограничения

- Нативная Rust-компиляция и Clippy этой итерации не подтверждены в текущей среде.
- GPUI input/scroll/focus/title-bar behavior требует target-macOS запуска.
- Filesystem adapter использует canonicalization и symlink guards, а не directory-handle/openat/cap-std confinement; TOCTOU-класс не закрыт полностью.
- Разрешённый внешний binary не находится в kernel sandbox и может запускать helpers либо использовать сеть вне анализа argv.
- Timeout гарантирует kill прямого child, но не всей process group/descendants.
- Package mutation lock process-local; cross-process lock отсутствует.
- HTTP/Git immutable artifact transport, signatures, revocation, pin, qualified tap names и rollback UI не реализованы.
- `compat.json` остаётся частью whole-package content hash; curator-only compatibility refresh пока инвалидирует package hash, хотя package version менять не требуется.
- Rich declarative forms/tables/events и persistent package storage отсутствуют; текущий custom UI ограничен безопасным common launcher и bounded result presentation.
- Legacy Lua modules/native C extensions/LuaRocks, unrestricted environment, sockets и dynamic code loading сознательно не поддерживаются.
- Public arbitrary-untrusted package safety не заявляется.

## Что важно для следующей итерации

1. Первым действием выполнить полный Rust 1.97.1 `fmt/check/clippy/test` на target Mac и приложить полный лог.
2. Исправить любые фактические type/API/Clippy diagnostics без `allow`-подавлений и без расширения scope.
3. Выполнить adversarial runtime tests: symlink swap, package mutation, binary replacement, permission UI close, output/memory/instruction/time limits.
4. Перевести filesystem boundary на handle-relative capability API до повышения trust tier.
5. Добавить process-group cancellation/descendant cleanup.
6. Разделить executable content hash и curator metadata hash, если `compat.json` должен обновляться независимо.
7. Спроектировать richer declarative form/event API только поверх существующих typed args, action lifecycle и PEP; не выдавать пакетам GPUI entities.
8. До реализации remote transport зафиксировать immutable artifact schema, signatures/revocation и cross-process package lock.
