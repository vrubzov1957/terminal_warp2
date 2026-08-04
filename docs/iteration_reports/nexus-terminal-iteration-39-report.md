# Nexus Terminal — отчёт по итерации 39

**Дата:** 2026-08-02  
**Проект:** `nexus-terminal`  
**Итерация:** 39  
**Статус:** **PARTIAL**

Кандидат подготовлен на базе постоянного среза iteration 38. Основные пользовательские дефекты жизненного цикла восстановленных локальных вкладок, Search Review и Git Review исправлены. Реализован ограниченный интеграционный срез дополнения H: opt-in SSH ephemeral Bash integration, расширенная native completion, typed Mini-App invocation, dual scrollback budget, context-aware local Drag&Drop и OpenRouter preset.

Статус остаётся PARTIAL, потому что в рабочей среде отсутствуют `cargo`, `rustc`, `rustfmt`, Clippy и macOS/GPUI runtime. Поэтому фактическая Rust-компиляция, тесты, Clippy и интерактивная проверка GPUI/OpenSSH не выполнены. Постоянный `/workspace/projects/nexus-terminal/current` не заменён.

## Источники и приоритет

- `/workspace/projects/nexus-terminal/current` — основной кодовый срез iteration 38, использован как source of truth, поскольку нового основного архива в этой итерации не было.
- `run_error37.md` и отчёты 32–38 — историческая диагностика и контекст; исходным кодом не являлись.
- `ch_10_ergo.md` — детальное инженерное ТЗ дополнения H, использовано как основной архитектурный ориентир для SSH, completion, scrollback, persistence и Drag&Drop.
- `cl_10_ergo.md` — продуктовый/ранний ориентир; применён только там, где не конфликтовал с текущей security-моделью и более детальным ТЗ.
- `/lua`, `/script`-эвристика и встроенный updater сознательно исключены согласно заданию пользователя.

Альтернативные архивы не смешивались.

## Что сделано

### 1. Автоматический жизненный цикл восстановленных локальных вкладок

- Удалён устаревший click-to-activate контракт для архивированных Local/Project вкладок.
- Активная восстановленная локальная или проектная вкладка автоматически создаёт новый terminal process при построении Workspace.
- Неактивные восстановленные Local/Project вкладки остаются лёгкими placeholders до выбора; при переключении на них автоматически создаётся отдельная новая сессия и фокусируется native input.
- Архивный output остаётся историей предыдущего `SessionInstanceId`; приложение не изображает старый PTY/process живым.
- Удалены нижний абсолютный hit target и тексты «select/click/Tab to activate».
- Новые, дублированные, переоткрытые и переключаемые локальные вкладки используют единый existing activation path.
- Частота сохранения изменившейся topology уменьшена с 750 до 200 мс; сохранение остаётся debounced и выполняется вне UI thread.
- SSH placeholders сохраняют более консервативный policy-gated lifecycle: соединение создаётся при явном выборе вкладки и проходит текущие host-key/auth правила.

### 2. Workspace Search / Search Review

- Выбор файла больше не вызывает принудительный `file_scroll.set_offset`, поэтому список слева не перескакивает к началу.
- Default width левой панели уменьшен до 164 px.
- Добавлены временные кнопки `−/+` для диапазона 132–320 px; ширина не персистируется.
- Content viewport теперь имеет один вертикальный scroll owner.
- Удалена горизонтальная прокрутка Search Review; длинные строки переносятся.
- Match highlighting и line numbers сохранены при variable-height строках.
- При смене файла сбрасывается только правая preview-прокрутка, а не навигационный список.

### 3. Git Review

- Unified mode переведён на variable-height wrapped rows и отдельный вертикальный scrollbar.
- Split mode сохранил fixed-height pairing и no-wrap, чтобы удалённые/добавленные строки оставались синхронны.
- Для Split добавлен отдельный horizontal `ScrollHandle`.
- Вертикальный wheel/trackpad gesture принадлежит inner virtual list; горизонтальный handle принимает только чисто горизонтальный delta, что убирает диагональный дрейф.
- Переключение layout пересоздаёт только соответствующие scroll handles и row projection.

### 4. SSH ephemeral Bash block integration

- В форме SSH-host добавлен явный opt-in `Enhanced Bash blocks`; default — выключено.
- Удалено использование `remote_shell` как интерполируемого bootstrap-фрагмента в Enhanced mode.
- Перед открытием enhanced terminal выполняется фиксированный bounded Bash probe через уже аутентифицированный OpenSSH ControlMaster.
- Probe имеет timeout 4 секунды, bounded stdout/stderr и проверяет безопасный формат Bash version.
- Process substitution строится внутри inner Bash; final Bash запускается с `-i` и ephemeral `--rcfile`.
- Ephemeral rcfile:
  - не записывает remote files;
  - читает system/user Bash rc при наличии;
  - сохраняет string-form `PROMPT_COMMAND`;
  - захватывает exit status;
  - эмитит OSC 7 и OSC 133 A/B/C/D;
  - эмитит private version/session handshake.
- Любой probe failure приводит к Classic SSH terminal, а не к отказу подключения.
- Причина Enhanced/Classic решения записывается и в `tracing`, и в локальный SSH connection log.
- `SshTerminalSpec` теперь несёт `integration_detail`, чтобы UI показывал фактический режим, а не только запрошенный.
- `Cargo.lock` обновлён для прямого `wait-timeout` dependency без добавления нового crate version.

### 5. Native Tab Completion

- Existing asynchronous CompletionBroker сохранён: generation/cancellation, ranking, dedupe и immutable editor snapshot не заменялись.
- Static command pack расширен до 26 high-value command families:
  - Git, Cargo, Docker, kubectl;
  - npm, pnpm, yarn, bun;
  - GitHub CLI, Homebrew;
  - Go, Python, pip;
  - Terraform, Ansible, ansible-playbook, Helm;
  - Just, Make, jq, ripgrep;
  - ssh, scp, rsync, systemctl, rustup.
- Добавлен `CompletionSource::Project`.
- Добавлены bounded project providers:
  - `package.json` scripts через ограниченный JSON parse;
  - conservative Justfile recipe parse;
  - conservative Makefile target parse без `make -qp`, recipe execution или shell evaluation.
- Providers выполняются в completion worker, не на UI thread.
- Node/TypeScript runtime, dynamic Fig generators и shell completion subprocess per keystroke не добавлялись.
- `serde_json` добавлен как прямой dependency `nexus-ergonomics`; lockfile обновлён существующей версией.
- Добавлены unit tests на static pack и bounded project-task parsing.

### 6. Tailwind-подобная typed invocation для Mini-Apps

Текущая ordered `[[args]]` model расширена, а не заменена.

Новые возможности manifest:

```toml
[[args]]
name = "meta"
type = "enum"
values = ["yes", "no"]
default = "yes"
flag = "--meta"
aliases = { meta-no = "no", meta-yes = "yes" }
```

- Новый тип `enum` с обязательным bounded allowlist.
- Canonical flag по умолчанию `--<name>` либо явно заданный `flag`.
- Compact token разрешён только через явный `aliases` mapping; глобальная эвристика `meta-no` отсутствует.
- Поддерживаются:
  - legacy positional values;
  - `--flag=value`;
  - `--flag value`;
  - `name=value`;
  - bare boolean flag;
  - explicit compact alias.
- Unknown named flags, invalid enum values, duplicate scalar arguments, duplicate flags/aliases, alias/name collision и missing required values отклоняются.
- Нормализация происходит до permission preparation и запуска VM.
- Результат остаётся в manifest order и одинаково передаётся в Lua `arg` и `host.context.arguments()`.
- Existing GUI binder и path Drag&Drop используют тот же manifest order; final service normalization остаётся единственной authoritative validation перед action.
- Добавлены regression tests named/enum/alias/duplicate flows.
- Unrestricted `/lua` не добавлен; personal Lua остаётся обычной shell-командой.

### 7. Scrollback budget

- Default `scrollback_lines` изменён на 50 000.
- Добавлен `scrollback_max_estimated_mib = 64`.
- `TerminalConfig::effective_scrollback_lines()` применяет меньший из line cap и консервативного byte-derived cap.
- Terminal grid остаётся единственным владельцем cell data; Blocks не получают копию полного scrollback.
- Settings показывает оба ограничения.
- Example config обновлён.

### 8. Drag & Drop

- Local/Project terminal pane принимает `ExternalPaths` только в `NativePrompt`.
- Пути shell-family-aware quoted через существующий `quoter_for`.
- Несколько путей вставляются в исходном порядке в текущую cursor position без Enter/submit.
- Cursor после вставки остаётся сразу после добавленного текста.
- Mini-App typed path drop остаётся в existing host form.
- SSH terminal pane не вводит скрытый SCP path; существующий Files/SFTP browser сохраняет confirmation/TransferService flow.

### 9. OpenRouter preset

- Добавлена кнопка `Use OpenRouter preset` в AI settings.
- Используется существующий `OpenAiCompatible` adapter.
- Устанавливаются `profile_id = "openrouter"` и endpoint `https://openrouter.ai/api/v1`.
- API key остаётся в существующем OS Keychain flow.
- Новый runtime, sidecar, hidden provider fallback или updater не добавлялись.

## Изменённые и новые файлы

| Путь | Что и зачем |
|---|---|
| `Cargo.lock` | Добавлены уже разрешённые lock dependencies `serde_json` для ergonomics и `wait-timeout` для SSH. |
| `crates/nexus-ui/src/workspace.rs` | Automatic restored Local/Project activation, 200 ms topology persistence debounce, explicit SSH Enhanced toggle, integration diagnostics, OpenRouter preset UI. |
| `crates/nexus-ui/src/pane.rs` | Search Review scroll/width/wrapping, Unified Git wrapping, Split wheel ownership, removal of archived activation UI, Local/Project path drop insertion. |
| `crates/nexus-ssh/Cargo.toml` | Direct bounded process timeout dependency. |
| `crates/nexus-ssh/src/model.rs` | `SshTerminalSpec.integration_detail`. |
| `crates/nexus-ssh/src/openssh.rs` | Fixed Bash probe, ephemeral inner-Bash rcfile launcher, OSC markers, Classic fallback, diagnostics and tests. |
| `crates/nexus-ergonomics/Cargo.toml` | Direct bounded JSON parser dependency for package scripts. |
| `crates/nexus-ergonomics/src/lib.rs` | Expanded static completion pack, Project source, package/Just/Make providers and tests. |
| `crates/nexus-skills/src/manifest.rs` | Enum/flags/aliases schema, named argument normalization, collision/duplicate validation and tests. |
| `crates/nexus-domain/src/config.rs` | Dual scrollback configuration and effective cap. |
| `config/nexus.example.toml` | 50k/64 MiB scrollback example. |
| `docs/SKILLS_MINI_APPS_QUICKSTART.md` | Typed named/enum/compact alias authoring guide. |
| `docs/ITERATION_39_RESTORE_REVIEW_AND_H_ERGONOMICS_2026-08-02.md` | Architecture, invariants, limitations and target validation. |
| `scripts/validate-iteration-39.py` | Dependency-free iteration contract. |
| `README.md` | Corrected restored-session behavior. |
| `CHANGELOG.md` | Iteration 39 release notes. |
| `MANIFEST.sha256` | Regenerated complete source integrity manifest. |

## Архитектурные решения для следующих итераций

1. Restored history and a new process are two separate identities. Active/selected Local/Project tabs start automatically, but old PID/PTY is never presented as resumed.
2. Search navigation and preview scrolling have independent owners. A preview refresh must not mutate sidebar position.
3. Variable-height wrapping is enabled only where vertical alignment is not cross-column. Split Git remains fixed/no-wrap until a measured synchronized variable-height design is implemented.
4. SSH Enhanced integration is an explicit host policy and a capability, not a requirement for a usable SSH terminal.
5. Remote bootstrap code is fixed/versioned. Host labels, usernames, paths and arbitrary TOML shell fragments are never interpolated into it.
6. Completion remains a native bounded data pipeline. External corpora are future build-time inputs, not runtime JavaScript.
7. `[[args]]` is the single invocation schema for CLI, GUI, paths and runtime. Compact syntax must be explicit and non-ambiguous.
8. Scrollback uses line and memory ceilings, but the terminal grid remains the only authoritative cell buffer.
9. Drag&Drop resolves by pane/composer context; no gesture may silently start a transfer or execute a command.
10. OpenRouter is a preset of the existing OpenAI-compatible adapter, not a fourth provider runtime.

## Проверки

| Команда | Результат | Детали |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | Общий source/structure validator. |
| `python3 scripts/validate-iteration-33.py` | **passed** | Luau permission/runtime contract. |
| `python3 scripts/validate-iteration-34.py` | **passed** | Package resolver/manager foundation. |
| `python3 scripts/validate-iteration-35.py` | **passed** | Skill launcher/UI/argument foundation. |
| `python3 scripts/validate-iteration-36.py` | **passed** | Internal commands/Git/Search contracts. |
| `python3 scripts/validate-iteration-37.py` | **passed** | Input/search/settings contracts. |
| `python3 scripts/validate-iteration-38.py` | **passed** | Runtime/package hardening contracts. |
| `python3 scripts/validate-iteration-39.py` | **passed** | Restore/review/SSH/completion/typed args/scrollback/drop/OpenRouter contracts. |
| `python3 -m compileall -q scripts` | **passed** | Python syntax. |
| `bash -n` для `*.sh/*.bash/*.zsh` | **passed** | Shell syntax. |
| TOML parsing (`tomllib`) | **passed** | Все TOML-файлы. |
| JSON parsing | **passed** | Все JSON-файлы. |
| plist parsing | **passed** | Все plist-файлы. |
| `git diff --check` | **passed** | Нет whitespace errors. |
| `MANIFEST.sha256` verification | **passed** | 268 source files. |
| Clean ZIP extraction + repeat validators | **passed** | 269 packaged files; all validators 33–39 and static validation passed after fresh extraction. |
| ZIP integrity / SHA-256 | **passed** | `c5fc53278cf967068590722dfb0fd5e2040ddcab305e3285c3196eefeede5625`. |
| `cargo fmt --all -- --check` | **not-run** | `cargo: command not found`. |
| `cargo check --workspace --all-targets --all-features --locked` | **not-run** | Rust toolchain отсутствует. |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | **not-run** | Cargo/Clippy отсутствуют. |
| `cargo test --workspace --all-features --locked` | **not-run** | Cargo отсутствует. |
| `RUST_LOG=... cargo run -p nexus-app --locked` | **not-run** | Cargo и macOS GPUI runtime отсутствуют. |
| Manual macOS/SSH matrix | **not-run** | Требуются target Mac и реальные remote hosts. |

## Как собрать и запустить

На target macOS:

```bash
cd /path/to/nexus-terminal
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
RUST_LOG=${RUST_LOG:-nexus=info,nexus_ssh=debug} cargo run -p nexus-app --locked
```

Dependency-free checks:

```bash
python3 scripts/static-validate.py
for f in scripts/validate-iteration-{33,34,35,36,37,38,39}.py; do python3 "$f"; done
```

Release build после зелёных gates:

```bash
cargo build -p nexus-app --release --locked
```

## Ручная проверка

1. Перезапустить приложение с несколькими сохранёнными Local/Project tabs. Активная вкладка должна сразу создать новую сессию и сфокусировать input без сообщения/клика активации.
2. Переключиться на другую dormant Local/Project вкладку. Она должна автоматически создать независимую сессию и не закрыть уже запущенную вкладку.
3. Закрыть/создать/дублировать/переоткрыть вкладки, force-quit и проверить сохранённый порядок/active tab/history/draft без имитации старого process.
4. В Search Review прокрутить длинный список вниз, выбрать несколько файлов и убедиться, что sidebar не прыгает вверх. Проверить `−/+`, vertical wheel и wrapped lines.
5. В Unified Git проверить wrapped long lines и vertical scroll. В Split проверить horizontal trackpad/Shift-wheel и отсутствие диагонального движения при обычном vertical wheel.
6. Создать SSH host с Enhanced toggle выключенным: должен запуститься Classic SSH.
7. Включить Enhanced для Bash host: в log должны быть Bash version и `Enhanced Bash integration active`; проверить native bottom input, blocks, CWD и exit codes.
8. Повторить на host без Bash/с restricted shell: соединение должно остаться usable Classic SSH, а log — объяснить fallback.
9. Проверить custom `.bashrc`, string `PROMPT_COMMAND`, Unicode/space CWD, tmux и disconnect.
10. Ввести `docker `, `kubectl `, `terraform ` и нажать Tab; проверить static subcommand/option popup.
11. В project с `package.json`, Justfile и Makefile проверить scripts/recipes/targets; убедиться, что recipe не исполняется.
12. Создать test Mini-App с enum/flag/aliases и проверить positional, `--meta=no`, `--meta no`, `meta-no`, invalid enum, duplicate flag.
13. Drop несколько путей в Local/Project composer в середину draft; проверить shell quoting, cursor position и отсутствие submit.
14. Проверить Mini-App path drop и existing SSH Files/SFTP confirmation flow.
15. В Settings применить OpenRouter preset, сохранить model/key и проверить, что provider остаётся OpenAI-compatible с Keychain credential.
16. Сгенерировать >50k строк/64 MiB equivalent и проверить bounded terminal behavior, selection/search и отсутствие UI freeze.

## Известные ограничения

- Rust type correctness и GPUI API correctness не подтверждены реальной компиляцией в текущей среде.
- SSH capability probe пока выполняется при каждом открытии Enhanced terminal; persistent cache по host-key/profile/version/TTL ещё не реализован.
- Ephemeral Bash integration требует реальной матрицы Bash 3/4/5, array-form `PROMPT_COMMAND`, existing DEBUG traps, tmux/nested SSH и restricted shells.
- Static completion pack написан непосредственно в Rust. Pinned build-time importer/attribution pipeline для Fig/Amazon Q пока отсутствует.
- Remote SFTP path completion не добавлен; remote completion использует static knowledge, а remote paths остаются в existing SFTP browser.
- Just provider использует conservative static parsing в этой итерации; bounded cached `just --dump --dump-format json` on file-generation change остаётся дальнейшим улучшением.
- Scrollback имеет per-pane line + estimated-byte cap, но cross-pane `ScrollbackBudgetManager`/LRU memory-pressure eviction пока отсутствует.
- Open topology продолжает использовать существующий atomic file-backed topology service, а не новую SQLite schema. Lifecycle и lazy activation исправлены, но storage migration не выполнена.
- Search Review width регулируется кнопками, а не drag handle, и не сохраняется после закрытия viewer.
- Split Git остаётся no-wrap для надёжного column alignment.
- Drop непосредственно в SSH terminal не показывает upload card; подтверждённая загрузка остаётся в existing Files/SFTP browser.
- HTTP/Git remote Skills catalog transport, signatures/revocation и public-untrusted isolation не входят в эту итерацию.

## Что важно для следующей итерации

1. Первым действием выполнить полный `fmt/check/clippy/test --locked` на target Mac и исправить все реальные diagnostics до нового scope.
2. Провести ручной GPUI regression pass по auto-restored tabs, Search/Git variable-height rows и wheel ownership.
3. Прогнать SSH matrix и зафиксировать реальные logs Enhanced/Classic fallback; затем добавить persistent capability cache и handshake-time degradation.
4. Вынести static completion pack в versioned Completion IR/import pipeline с pinned upstream attribution; добавить RemoteSftpPathProvider.
5. Решить cross-pane scrollback memory manager после измерения реальной cell-cost, не по текстовым байтам.
6. Мигрировать topology в SQLite только отдельной транзакционной итерацией с import последнего file snapshot и crash-loop protection.
7. Добавить schema-generated controls для enum/bool/integer в Mini-App host form, сохранив один authoritative normalizer.
8. Добавить SSH pane drop action picker/confirmation поверх existing TransferService без нового SCP implementation.
