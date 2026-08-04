# Nexus Terminal — iteration 35 report

## Статус

**PARTIAL**

Кандидат реализован и прошёл доступные статические проверки. Нативные Rust/GPUI-проверки не запускались: в рабочей Linux-среде отсутствуют `cargo`, `rustc`, `rustfmt`, Clippy и macOS runtime. Поэтому кандидат не продвинут в постоянный `current`.

## Исходная точка

- Проект: `nexus-terminal`
- Итерация: 35
- Основной источник: `nexus-terminal-iteration-34-result.zip`
- Роль источника: последнее состояние репозитория после итерации 34
- Дополнительное требование итерации: уточнение UX и архитектуры `/skill`, host-rendered Mini-App GUI, опциональные result blocks и восстановление нижнего якоря терминальной ленты

## Что сделано

### Явный `/skill` launcher

- Автоматическое окно списка открывается только после ввода `/skill `, включая пробел.
- Голый `/` больше не является входом в список Skills.
- В строке пакета показываются название, тип пакета, версия, краткое описание, состояние валидации и диапазон числа позиционных аргументов.
- `Escape` закрывает окно Skills раньше остальных временных поверхностей.
- `Enter` и клик по строке только вставляют `/skill <trigger> ` в native composer; пакет не запускается скрыто.
- Триггеры в manifest теперь являются bare aliases без `/` и пробелов. Канонический запуск остаётся `/skill <name> [arguments...]`.

### Аргументы Mini-App

В `skill.toml` добавлена упорядоченная схема `[[args]]`:

- типы `string`, `path`, `file`, `directory`, `integer`, `boolean`;
- `required`, `multiple`, `default`, `description`;
- проверка порядка обязательных/опциональных аргументов;
- variadic-аргумент допускается только последним;
- проверка default-значений по типу;
- максимум 32 декларации;
- пустая схема сохраняет совместимость со старыми untyped variadic пакетами.

Нормализованные аргументы передаются в Luau через глобальный массив `arg` и `host.context.arguments()`.

### Host-rendered Mini-App GUI

- В правой части строки исполняемого Mini-App добавлена кнопка `GUI`.
- Agent Skills остаются видимыми, но не получают Luau GUI action.
- Manifest может настраивать host form через `[ui]`: title, files/directories, multiple selection.
- Пакет без включённого UI получает стандартный host file launcher.
- Реализованы native file/folder pickers для macOS, Linux и Windows adapters.
- Реализован drag-and-drop системных путей.
- Путь можно удалить из списка; список прокручивается и не раздувает модальное окно.
- Добавлено отдельное поле для не-файловых позиционных аргументов.
- Binder сохраняет manifest order при смешивании scalar и path аргументов и проверяет `file`/`directory` типы до запуска.
- Запуск остаётся явным через кнопку `Run`.

### Результаты Mini-App в terminal blocks

- Добавлена настройка `[skills].emit_completion_block`, по умолчанию `false`.
- Добавлен toggle в General Settings.
- При включении завершённый Mini-App создаёт bounded synthetic block с invocation, output, warnings, duration и exit state.
- Output-free выполнение получает компактную строку завершения вместо пустого блока.
- Панель Mini-App остаётся основной интерактивной поверхностью; block является только опциональной проекцией результата.

### Нижний якорь блоков

- У terminal timeline снова один GPUI scroll owner: `overflow_y_scroll` плюс существующий `ScrollHandle`.
- Перед первым блоком сохранён shrinking flex spacer.
- Короткая история остаётся прижата к composer снизу; при переполнении spacer схлопывается и сохраняется обычный скроллинг.
- Убран конфликт внешнего `ScrollHandle` с wrapper, создаваемым `overflow_y_scrollbar`.

### Built-in packages и документация

- `media-batch-converter` и `workspace-inventory` переведены на bare triggers.
- Добавлены `[[args]]` и `[ui]` metadata.
- Lua-примеры используют positional `arg`.
- SHA-256 entrypoint digests пересчитаны и проверены.
- Обновлены quickstart, changelog и отдельное архитектурное описание итерации.

## Изменённые и новые файлы

- `crates/nexus-skills/src/manifest.rs` → argument/UI schema, validation, bare triggers, argument normalization.
- `crates/nexus-skills/src/package.rs` → package kind, argument bounds и UI metadata в `SkillSummary`.
- `crates/nexus-skills/src/service.rs` → подготовка запуска с позиционными аргументами и manifest normalization.
- `crates/nexus-skills/src/runtime.rs` → Lua `arg`, `host.context.arguments()` и аргументы в result model.
- `crates/nexus-skills/src/lib.rs` → экспорт новых manifest-domain типов.
- `crates/nexus-skills/src/development.rs` → шаблон `/skill-dev-init` с аргументами и host UI metadata.
- `crates/nexus-ui/src/pane.rs` → `/skill ` picker, insert-only acceptance, GUI launch form, drag-and-drop, argument binder, result blocks и bottom anchoring.
- `crates/nexus-domain/src/config.rs` → `skills.emit_completion_block`.
- `crates/nexus-ui/src/workspace.rs` → settings toggles для Skills и Mini-App result blocks.
- `config/nexus.example.toml` → документирование result-block preference.
- `assets/skills/media-batch-converter/skill.toml` → bare trigger, args и UI declaration.
- `assets/skills/media-batch-converter/main.lua` → входные пути через `arg`.
- `assets/skills/workspace-inventory/skill.toml` → bare trigger, directory argument и UI declaration.
- `assets/skills/workspace-inventory/main.lua` → target через `arg[1]`.
- `docs/SKILLS_MINI_APPS_QUICKSTART.md` → новый launcher, arguments, GUI и result-block configuration.
- `docs/ITERATION_35_SKILL_LAUNCHER_GUI_BLOCK_ANCHORING_2026-08-02.md` → архитектурный контракт итерации.
- `scripts/validate-iteration-35.py` → статический regression contract.
- `scripts/validate-iteration-33.py`, `scripts/validate-iteration-34.py` → актуализация устаревших ожидаемых строк и scroll contract.
- `CHANGELOG.md` → запись итерации 35.
- `MANIFEST.sha256` → полный пересчёт integrity manifest.

## Архитектурные решения для следующих итераций

1. `/skill` является единым namespace; package trigger не содержит `/`.
2. Picker не исполняет package: выбор и выполнение остаются двумя отдельными действиями.
3. Argument schema принадлежит manifest и используется одинаково CLI, GUI и Luau runtime.
4. Empty argument schema означает legacy untyped variadic behavior, а не ноль аргументов.
5. GUI остаётся host-rendered и декларативным; package не получает GPUI callbacks или arbitrary widgets.
6. Agent Skill и executable Mini-App перечисляются вместе, но запускаются разными runtime adapters.
7. Path grants и выбранные пути живут только в пределах action.
8. Synthetic completion block опционален и не является authoritative process state.
9. Timeline использует один scroll owner; scrollbar-wrapper нельзя комбинировать с внешним `ScrollHandle` в этой поверхности.

## Проверки

| Команда / проверка | Статус | Результат |
|---|---|---|
| `python3 scripts/validate-iteration-33.py` | passed | generic Luau permission runtime contract сохранён |
| `python3 scripts/validate-iteration-34.py` | passed | package-manager foundation и исправленный scroll contract сохранены |
| `python3 scripts/validate-iteration-35.py` | passed | launcher, arguments, GUI, result blocks, bottom anchor и hashes проверены |
| `python3 -m compileall -q scripts` | passed | Python validators компилируются |
| `bash -n` для всех `*.sh`/`*.bash` | passed | shell syntax корректен |
| TOML parsing через `tomllib` | passed | все TOML-файлы читаются |
| JSON parsing | passed | все JSON-файлы читаются |
| plist parsing | passed | plist-файлы читаются |
| Built-in `entrypoint_sha256` | passed | digests совпадают с `main.lua` |
| Rust lexical delimiter scan изменённых файлов | passed | незакрытых скобок/строк по статическому scanner не найдено |
| `MANIFEST.sha256` verification | passed | 260 файлов проверены |
| `python3 scripts/static-validate.py` | failed | существующий до итерации 35 контракт iteration 23: `idle mascot breathing is too fast`; такой же failure воспроизводится на исходной iteration 34 |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют в среде |
| `cargo check --workspace --all-targets --all-features` | not-run | Rust toolchain отсутствует |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Rust toolchain отсутствует |
| `cargo test --workspace --all-features` | not-run | Rust toolchain отсутствует |
| macOS GPUI manual test | not-run | Linux packaging environment |

## Как собрать и запустить

На macOS в корне распакованного проекта:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=nexus=info cargo run -p nexus-app
```

При первом разрешении новой `mlua` dependency Cargo должен обновить `Cargo.lock`. После этого lockfile необходимо включить в следующую подтверждённую итерацию и повторить проверки с `--locked`.

## Ручная проверка

1. В активной local terminal tab ввести `/skill` — picker не должен открыться.
2. Добавить пробел: `/skill ` — должен открыться список установленных packages.
3. Проверить name, description, kind и argument badge.
4. Нажать `Escape` — picker закрывается, draft сохраняется.
5. Открыть снова, выбрать строку Enter — в composer вставляется `/skill <name> ` без запуска.
6. Добавить аргументы и нажать Enter — начинается обычный validation/permission/runtime flow.
7. Нажать `GUI`, добавить несколько файлов/папок, перетащить пути, прокрутить список, удалить элемент и нажать Run.
8. Проверить отказ для `file`/`directory` mismatch и недостатка required arguments.
9. Включить `Add mini-app results to blocks`, выполнить package и проверить synthetic block; затем выключить и убедиться, что остаётся только Mini-App panel.
10. Создать 1–3 коротких terminal blocks и менять высоту окна: история должна оставаться над нижним composer, не прыгать к верхнему краю.
11. Проверить long timeline scrolling, tail follow и selection/copy regression.
12. Проверить Agent Skill row: он видим, но кнопка Luau GUI отсутствует.

## Известные ограничения

- Нативная компиляция этой версии не подтверждена в текущей среде.
- `Cargo.lock` пока не содержит `mlua`/Luau dependency graph.
- Host GUI поддерживает schema-driven common controls, но не arbitrary package-defined GPUI layout.
- Scalar values пока вводятся в одном shell-quoted positional field; отдельные controls по каждому manifest argument являются следующим UI refinement.
- Result blocks не персистируются как отдельная Mini-App archive model и существуют в активной pane projection.
- HTTP/GitHub catalog synchronization и remote package installation остаются scaffold-only.
- Trusted-local Luau и разрешённые external binaries не являются kernel-level sandbox.
- Общий static validator имеет старый независимый mascot timing failure.

## Что важно для следующей итерации

- Сначала получить реальный `cargo check/clippy/test` log на macOS и исправить все compiler/API/warning issues без обходных `allow`.
- Зафиксировать обновлённый `Cargo.lock`.
- Провести ручную проверку GPUI picker focus, Escape, row click и GUI drag-and-drop.
- При подтверждении UX заменить raw scalar-argument field на host controls, генерируемые по каждому `[[args]]` type.
- Решить политику persistence synthetic Mini-App blocks и приватного режима.
- Отдельно исправить или официально пересмотреть iteration-23 mascot timing contract.
