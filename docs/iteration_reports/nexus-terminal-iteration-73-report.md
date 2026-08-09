# Nexus Terminal — Iteration 73 report

## Статус

**PARTIAL**

Итерация 73 выполнена поверх `archive_v72.zip`, который принят как единственный основной source-of-truth срез. Исправлены зафиксированные в `it72cargo.md` ошибки `cargo check`/`cargo test` и перечисленные там Clippy-дефекты, добавлены регрессии для дублирующей ghost-подсказки, доработаны native-app activation, live-tail scroll-follow, `Interrupt` styling и Cactus/Needle command-tip UX/эвристика.

Статус остаётся PARTIAL не из-за известного незавершённого кода, а из-за невозможности выполнить обязательные нативные Rust/macOS gates на текущем host: здесь отсутствуют `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just`, `zsh`, а также macOS AppKit/GPUI runtime. Поэтому candidate не продвигается в `/workspace/projects/nexus-terminal/current` до target-Mac проверки.

## Источник и роль материалов

- **Основной архив:** `archive_v72.zip` — источник истины для iteration 73.
  - SHA-256: `4a91a46f0b1c1d65e631b40470525d272d422d1ee1d8ea12af0e1ef7812e9fd0`
- **Доп. материал:** `it72cargo.md` — точный список наблюдавшихся после iteration 72 ошибок `cargo check`, `cargo clippy -D warnings`, `cargo test`.
  - SHA-256: `c5d903352b3ae3f77cbe9ee208490424012688c63e59b55eb6ca8528ffff38e5`
- **Доп. материал:** `ch_cactus.md` — архитектурный и UX-контекст для шлифовки Cactus/Needle command tips; не заменяет код iteration 72.
  - SHA-256: `de1e95f907d1f31edc64d28b255b2135a9a9f7fb5c72aa384110bdc8e2bec77b`
- **Доп. материал:** `ch_roadmap_1-11(1).md` — общий продуктовый/архитектурный ориентир.
  - SHA-256: `bbea9183ad587b14ca51b1d3aaafabceedb649adae764f413e463347d77f61c1`
- **Визуальный референс:** `current-72-1.png` — текущий внешний вид; только для UX-контекста.

Смешивания с альтернативным репозиторием/срезом не производилось.

## Что сделано

### 1. Исправления из `it72cargo.md`

Исправлены конкретные compile/test blockers:

- `nexus-mcp` получил недостающую dev-зависимость на `nexus-history`, используемую тестами.
- Project Workspace test приведён к актуальному контракту `WorkspaceFile.description: String` вместо устаревшего `Option<String>`.
- В тестовом модуле `nexus-ui::pane` восстановлены необходимые imports для `virtual_output_total_lines`, `exact_timeline_tail_offset`, `styled_line_display_width`, `SharedString`; удалён неиспользуемый `HashMap`.

Clippy-ошибки из предоставленного лога исправлены непосредственно в затронутых местах: объединены одинаковые match arms/or-patterns, исправлены `must_use`, float comparison, `map_or_else`, case-insensitive extension check, `LazyLock`, redundant closures, `if let`, расположение items/test helpers, ненужная передача owned values, ссылки на Lua tables/process args, nested-if и другие перечисленные в `it72cargo.md` случаи. Для стабильных сериализованных capability/config structs и instance-bound filesystem guard оставлены только узкие локальные `allow` с явной причиной; workspace-wide suppression не добавлялся.

### 2. Защита от дублирующей ghost-рекомендации

Финальный safety boundary inline suggestion теперь отклоняет continuation, равный полному текущему draft (включая сравнение после нормализации пробелов). Это закрывает случай polluted history вида:

`uv run start_server --port 8001` → `uv run start_server --port 8001uv run start_server --port 8001`.

История пользователя при этом не переписывается и не удаляется; семантика iteration-71 Next Command и принятие Right Arrow не меняются. Добавлен regression test именно для наблюдавшегося примера.

### 3. macOS native application activation

После открытия первого GPUI window приложение теперь явно вызывает `cx.activate(true)`, как уже делалось в reopen lifecycle. Цель — передать AppKit активное application/menu-bar ownership сразу при `just run`, чтобы macOS не оставляла активной строку меню предыдущего приложения и верхняя системная панель оставалась интерактивной.

Native transparent titlebar, системные traffic lights и `app_id = dev.nexus.NexusTerminal` сохранены; custom frameless/нарисованные traffic lights не вводились.

### 4. Floating down control и live output follow

Для **самого нового блока** floating down action теперь переводит GPUI `ListState` на точный tail sentinel `item_ix == item_count`, тот же контракт, который уже используется для корректного bottom-follow при submit. Поэтому после нажатия кнопки новые строки активной программы должны продолжать автоматически появляться в viewport.

Для старых блоков сохранено прежнее локальное поведение: кнопка раскрывает/показывает footer конкретного блока и не прыгает в общий конец timeline.

### 5. `Interrupt` в pinned command bar

Pinned/inline `Interrupt` использует отдельный компактный action helper с существующими `Palette::danger()` / `Palette::danger_soft()`: мягкий красноватый текст в idle и более явный soft-danger hover. Геометрия и action semantics не менялись.

### 6. Cactus/Needle — Tab priority

Закрыт важный GPUI input-path конфликт: captured `IndentInline` (`Tab`) теперь сначала пытается принять текущий валидный Cactus tip и только при его отсутствии открывает старый file/completion flow.

Инварианты сохранены:

- Cactus tip + Tab → только замена draft;
- никакого auto-submit;
- Tab без tip → прежнее completion поведение;
- Right Arrow → только iteration-71 inline ghost.

### 7. Cactus/Needle — ширина tip

Command-tip overlay больше не закреплён одновременно `left + right`, поэтому не растягивается на всю доступную строку. Он shrink-to-content и имеет `max_w`, вычисляемый от текущего viewport, чтобы длинный tip не выходил за рабочую ширину окна. Timeline geometry/virtualization не затрагивались.

### 8. Cactus/Needle — более мягкая eligibility/retrieval логика

В eligibility добавлены RU/EN признаки ping/SSH/connect/server/address, включая stem-подобные русские подстроки `пропинг` и `подключ`.

Ключевое исправление retriever: цифра/IP/port или media extension больше **не создаёт semantic candidate сама по себе**. Такие признаки только повышают score уже семантически совпавшего recipe. Это устраняет ситуацию, когда любой запрос с IP подмешивал несколько unrelated network tools и маленькая Needle могла выбрать Ping вместо SSH.

Raw natural-language input по-прежнему передаётся в Cactus без очистки dotted address, поэтому `8.8.8.8`/`8.8.8` не режутся до inference.

Добавлены regression scenarios для:

- `пропингуй адрес 8.8.8.8`;
- `пропингуй 8.8.8` через catalog examples;
- `подключись к ssh серверу 1.2.3.4`.

### 9. Cactus/Needle — DevOps SSH recipe

First-party catalog расширен с 25 до **26** recipes новым typed `remote.ssh_connect`:

- natural-language RU/EN SSH examples/keywords;
- typed `hostname` argument;
- deterministic renderer `ssh <host>` для macOS/Linux/PowerShell;
- dependency gate на system `ssh`.

Это не Enhanced Remote и не скрытый SSH side effect: recipe лишь вставляет видимую shell-команду в draft, затем пользователь отдельно нажимает Enter.

### 10. Архитектурные/performance инварианты не переписаны

Сохранены критические предыдущие решения:

- iteration 59: 24-line output chunks, 256-item viewport cache, GPUI `ListState`, direct output renderer;
- iteration 69: ordered/lossless snapshot merge и repaint coalescing;
- iteration 70: exact GPUI tail sentinel semantics;
- iteration 71: history/context Next Command отдельно от Cactus;
- iteration 72: Cactus как bounded local typed function-calling parser, не генератор/исполнитель произвольного shell.

## Изменённые / новые файлы

| Путь | Что изменено и зачем |
|---|---|
| `.llm/project.json` | Iteration 73 metadata, source roles/checksums, candidate path, validation commands и ограничения target-Mac verification. |
| `.llm/decisions.md` | Зафиксированы архитектурные решения iteration 73: duplicate guard, AppKit activation, live-tail semantics, Tab priority, semantic-first Cactus retrieval, SSH recipe. |
| `BUILD_AND_VALIDATION_NOTE.md` | Добавлен iteration-73 validation/acceptance note и точные target commands. |
| `CHANGELOG.md` | Добавлен release entry `0.3.73`. |
| `assets/intent/command-recipes.toml` | Расширены Ping RU/EN phrases; добавлен typed `remote.ssh_connect`; catalog = 26 recipes. |
| `crates/nexus-app/src/main.rs` | Initial `cx.activate(true)` после открытия первого native window. |
| `crates/nexus-domain/src/config.rs` | Clippy fixes: `must_use`, scoped rationale-bearing bool-config lint allowances, clone assignment, safe float tests. |
| `crates/nexus-local-intent/src/catalog.rs` | Catalog regression updated to 26 recipes + SSH tool. |
| `crates/nexus-local-intent/src/eligibility.rs` | Расширены bounded natural-intent signals для ping/SSH/address и тесты dotted IP/SSH requests. |
| `crates/nexus-local-intent/src/retrieve.rs` | Numeric/media hints стали bonus-only after semantic match; добавлены narrow Ping/SSH retrieval regressions. |
| `crates/nexus-mcp/Cargo.toml` | Добавлена missing test-only `nexus-history` dependency. |
| `crates/nexus-policy/src/lib.rs` | Clippy-safe merged match arms/or-patterns без изменения policy semantics. |
| `crates/nexus-project-workspace/src/service.rs` | Исправлены tests под текущий `description: String`. |
| `crates/nexus-skills/src/binary.rs` | `once_cell::Lazy` → std `LazyLock` по Clippy. |
| `crates/nexus-skills/src/catalog.rs` | Clippy: redundant `must_use`/closure cleanup. |
| `crates/nexus-skills/src/development.rs` | Clippy: single-match → `if let`, const placement. |
| `crates/nexus-skills/src/manifest.rs` | Scoped schema bool lint rationale + case-insensitive Lua entrypoint extension check. |
| `crates/nexus-skills/src/package.rs` | `map_or_else` Clippy cleanup. |
| `crates/nexus-skills/src/path_guard.rs` | Authority-bound instance methods documented via scoped lint allowance; Write import placement; collapsed rename condition. |
| `crates/nexus-skills/src/process.rs` | Timeout handling expressed as `if let` per Clippy. |
| `crates/nexus-skills/src/runtime.rs` | Clippy fixes for `must_use`, slice/reference ownership, Lua table access, naming, raw strings, test item placement, branch style. |
| `crates/nexus-skills/src/service.rs` | Reference-based install/runtime preparation, associated `prepare_package`, collapsed conditionals, `map_or_else` cleanup. |
| `crates/nexus-ui/src/pane.rs` | Test-import repair; duplicate ghost guard; newest-block exact-tail follow; Cactus Tab capture priority; content-sized tip; red `Interrupt`. |
| `scripts/check.sh` | Добавлен iteration-73 dependency-free validator перед native Rust gates. |
| `scripts/validate-iteration-72.py` | Historical validator сделан forward-compatible: сохраняет baseline `>=25` recipes и не фиксирует iteration metadata навсегда на 72. |
| `scripts/validate-iteration-73.py` | Новый dependency-free regression/architecture validator iteration 73. |
| `docs/iteration_reports/nexus-terminal-iteration-73-report.md` | Этот отчёт. |

## Архитектурные решения, важные для следующих итераций

1. **History pollution не исправляется destructive cleanup.** Даже если в SQLite/истории когда-либо окажется `draft+draft`, presentation boundary обязан отбрасывать такую continuation. Отдельную migration/cleanup историю добавлять только при доказанной необходимости.
2. **Newest block down = exact global tail-follow; older block down = block-local reveal.** Не объединять эти semantics и не вводить второй scroll model рядом с `ListState`.
3. **Native macOS titlebar/AppKit ownership сохраняется.** Не возвращаться к frameless/custom traffic lights для решения menu-bar activation.
4. **Cactus tip имеет plain-Tab precedence только когда tip уже current+validated.** Completion остаётся fallback; Right Arrow остаётся Next Command.
5. **Retriever должен быть semantic-first.** IP/port/extensions — weak context bonus, но не основание создать recipe candidate.
6. **SSH recipe iteration 73 — shell text only.** Он не является permission to connect и не должен незаметно переиспользоваться как Enhanced Remote action.
7. **Catalog может расти после iteration 72.** Historical validator проверяет baseline, а не точное immutable число recipes.
8. **Candidate не становится `current` без native gates.** Это особенно важно для GPUI/AppKit и Cactus runtime изменений.

## Проверки

Ниже финальный verification matrix для candidate. Нативные команды, отсутствующие на host, классифицируются как **not-run**, а не как passed.

| Команда | Результат | Причина / примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | Dependency-free repository/static contracts. |
| `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-72.py` | **passed** | Исторические dependency-free contracts сохранены. |
| `python3 scripts/validate-iteration-73.py` | **passed** | Новые iteration-73 architecture/regression contracts. |
| `python3 -m compileall -q scripts` | **passed** | Python validation/tooling parses. |
| `bash -n scripts/setup-cactus-needle.sh` | **passed** | Bash syntax. |
| `bash -n scripts/check.sh` | **passed** | Bash syntax. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | **passed** | Bash integration syntax. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not-run** | `zsh: command not found` on host. |
| `cargo fmt --all -- --check` | **not-run** | `cargo: command not found`. |
| `cargo check --workspace --all-targets --all-features` | **not-run** | `cargo: command not found`. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | `cargo: command not found`. |
| `cargo test --workspace --all-features` | **not-run** | `cargo: command not found`. |
| `cargo build -p nexus-app --release` | **not-run** | `cargo: command not found`. |
| `just run` | **not-run** | `just: command not found`; host также не macOS/AppKit target. |

## Как собрать / запустить / проверить вручную

### Полный QA

На подготовленном macOS development host из корня репозитория:

```bash
./scripts/bootstrap-macos.sh
NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh

cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
```

### Запуск

```bash
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' just run
```

Для bundle-like dev launch с `Info.plist`/icon можно отдельно использовать:

```bash
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' just dev
```

### Target-Mac manual acceptance

1. Открыть другое приложение, затем Nexus через `just run`; убедиться, что после появления Nexus системная macOS menu bar относится к Nexus и кликается.
2. Проверить native close/minimize/zoom controls и обычное перемещение/resize окна.
3. Запустить long-running command с добавляющимися логами в newest block; немного уйти от tail, нажать floating down и убедиться, что новые строки снова автоматически follow-ятся.
4. Проверить ту же кнопку на старом block: она должна оставаться block-local и не переносить viewport в newest tail.
5. Проверить pinned command bar: `Interrupt` мягко красный, hover не выбивается из текущей палитры, действие остаётся прежним.
6. Ввести natural-language запрос с доступным Cactus/Needle runtime: `пропингуй адрес 8.8.8.8`; получить Ping tip, нажать Tab — command только вставляется, Enter выполняет отдельно.
7. Повторить с `пропингуй адрес 8.8.8` и `пропингуй 8.8.8`.
8. Ввести `подключись к ssh серверу 1.2.3.4`; при доступном `ssh` candidate должен быть SSH, не Ping.
9. При видимом Cactus tip нажать Tab и подтвердить, что file-completion popup не перехватывает Tab; без tip Tab должен работать как раньше.
10. Проверить длинный tip и узкое окно: tip shrink-to-content, но не выходит за viewport; timeline не прыгает.
11. Воспроизвести polluted history case с `uv run start_server --port 8001`; убедиться, что inline ghost не предлагает повтор полного draft.
12. Запустить Rich/быстрый вывод и повторить performance smoke: не должно быть регрессии iteration-59/69 scrolling/render behavior.

## Известные ограничения

- На текущем packaging host невозможно доказать Rust compile/fmt/Clippy/test success; source fixes из `it72cargo.md` требуют повторного прогона на Rust toolchain из `rust-toolchain.toml`.
- macOS activation/menu-bar и native titlebar interaction можно проверить только на реальном AppKit target.
- Exact-tail follow после floating control требует live GPUI acceptance; dependency-free validator подтверждает state transition path, но не заменяет runtime behavior.
- Tip shrink-to-content/max-width и визуальный `Interrupt` требуют визуального target-Mac pass.
- Реальная Needle quality/confidence/latency для новых Ping/SSH формулировок требует staged model/runtime и target eval; deterministic retriever/catalog regressions проверены статически.
- Cactus tips по-прежнему local-session-only в соответствии с iteration-72 scope; новый `remote.ssh_connect` recipe означает локальный `ssh` shell command, а не Cactus execution внутри Classic/Enhanced remote session.

## Что важно для следующей итерации

1. Первым делом прогнать полный native matrix `fmt/check/clippy/test/build` на target Rust toolchain и исправить **все новые** warnings/errors, если они проявятся после снятия blockers из `it72cargo.md`.
2. На macOS обязательно пройти `just run` acceptance для initial app activation/menu bar; если `cx.activate(true)` недостаточно, исследовать native GPUI/AppKit application lifecycle, не переходя на frameless/custom traffic lights.
3. Отдельно подтвердить newest-block follow на реальном continuous output после click, включая resize/very-large-block scenarios.
4. Собрать небольшой Cactus eval corpus DevOps intents (ping/ssh/docker/git/process/network) и измерить wrong-visible-tip rate, а не расширять heuristics вслепую.
5. Если SSH natural-language intent нужен с `user@host`, `-p`, identity/ProxyJump, расширять recipe typed parameters/renderer постепенно; не отдавать Needle arbitrary argv/shell-string authority.
6. Только после target gates продвигать candidate в `/workspace/projects/nexus-terminal/current`.
