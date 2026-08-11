# Nexus Terminal — отчёт по итерации 90

## Статус: PARTIAL

Итерация выполнена поверх `archive_v89.zip`, который использован как единственный источник истины кода. `ch_roadmap_1-11.md` использован как продуктовый/архитектурный ориентир, `warp-tab-1.mov` — как UX-референс поведения вкладок. Кандидат находится в `/workspace/projects/nexus-terminal/iteration-90-work`; `/workspace/projects/nexus-terminal/current` не обновлён, потому что в текущей Linux-среде отсутствуют Rust toolchain и macOS/AppKit runtime, а значит обязательные native Rust gates и физический drag вкладки на целевой платформе здесь подтвердить нельзя.

## Что сделано

- Разобран путь drag вкладок по `render_top_bar`, GPUI typed DnD и двум titlebar drag-зонам; сверены отчёты итераций 79–89, особенно незавершённая часть итерации 89.
- Сохранена правильная модель итерации 89: GPUI `on_drag` / `on_drag_move` / `on_drop`, floating preview размером с вкладку, прозрачный source-placeholder и live reflow соседних вкладок. Параллельная ручная state machine не вводилась.
- Исправлено владение жестом и его разделение на macOS transparent titlebar. При наведении на session tab нативное `NSWindow` заранее переводится в non-movable до `mouseDown`; capture-handler topbar повторяет запрет на левом press как защитный слой. Благодаря этому инициирующий drag вкладки не должен одновременно становиться AppKit window drag.
- Для двух намеренно пустых областей titlebar (`window-drag-area` и `workspace-tab-gap`) сохранено обычное перемещение окна: они заранее возвращают native movability на hover перед новым press и подтверждают его на `mouseDown`. Во время активного tab drag `WindowControlArea::Drag` для этих зон не активируется.
- На normal `mouseUp`, `mouseUp` вне strip и `drop` native movability гарантированно восстанавливается, чтобы обычный click/отмена drag не оставляли окно заблокированным.
- Добавлен узкий target-macOS bridge на уже присутствующие в lockfile safe bindings `objc2` / `objc2-app-kit`. Workspace policy `unsafe_code = "forbid"` не ослаблена; raw AppKit pointer/FFI и fork GPUI не добавлялись. На остальных платформах helper — no-op.
- `WindowOptions.is_movable` оставлен `true`: глобальный режим «окно вообще не двигается» не вводился.
- Усилен dependency-free контракт итерации 90: отдельно проверяется pre-press hover ownership, защитный topbar capture, обе blank drag-зоны, restore paths и сохранность typed GPUI DnD.
- Исправлены два QA-расхождения, найденные при полном прогоне старых контрактов из самого v89: `.gitignore` дополнен уже используемыми generated intent/cache путями, а валидатор итерации 86 перестал зависеть от конкретного форматирования семантически эквивалентного `StartRemoteEdit`. Runtime SSH-поведение не менялось.
- Исторический валидатор итерации 89 сделан forward-compatible для последующей итерации 90 без ослабления его tab-DnD требований.

## Изменённые/новые файлы

- `.gitignore` → добавлены generated intent-training/cache/staging пути, чтобы они не считались исходниками и не попадали в пакет результата.
- `.llm/project.json` → источник итерации, номер 90, candidate path, команды проверки и ограничения среды.
- `.llm/decisions.md` → зафиксирован контракт ownership между GPUI tab DnD и macOS native window drag.
- `Cargo.toml` → workspace-зависимости `objc2` и `objc2-app-kit` точных уже зафиксированных версий.
- `Cargo.lock` → локальная зависимость `nexus-ui` синхронизирована с явным использованием уже присутствующих пакетов.
- `crates/nexus-ui/Cargo.toml` → target-macOS зависимости для узкого AppKit bridge.
- `crates/nexus-ui/src/lib.rs` → подключён внутренний `native_window` module.
- `crates/nexus-ui/src/native_window.rs` → новый безопасный platform bridge для переключения `NSWindow` movability текущего event/key window.
- `crates/nexus-ui/src/workspace.rs` → pre-press hover ownership session tabs, topbar capture, blank-zone opt-in и restore lifecycle без изменения reorder-алгоритма.
- `CHANGELOG.md` → запись версии 0.3.90.
- `docs/IMPLEMENTATION_STATUS.md` → состояние и инварианты итерации 90.
- `docs/ITERATION_90_TAB_WINDOW_GESTURE_OWNERSHIP_2026-08-10.md` → инженерный контракт и обязательная ручная матрица macOS.
- `docs/iteration_reports/nexus-terminal-iteration-90-report.md` → данный отчёт.
- `scripts/check.sh` → валидатор 90 включён до native Cargo gates.
- `scripts/validate-iteration-86.py` → устранена ложная зависимость проверки от переноса строки/форматирования существующего SSH service command.
- `scripts/validate-iteration-89.py` → исторический контракт допускает следующий iteration candidate/source без ослабления проверок DnD.
- `scripts/validate-iteration-90.py` → новый dependency-free контракт ownership жеста и сохранности typed GPUI DnD.
- `MANIFEST.sha256` → пересобран для финального source-пакета без generated caches/artifacts.

## Архитектурные решения, важные для следующих итераций

- Reorder вкладок остаётся одной typed GPUI DnD-моделью. Не возвращать `pressed_button`, polling мыши, параллельный reorder state или ручное перемещение preview без отдельного доказанного дефекта GPUI.
- На macOS titlebar должен иметь явное ownership: session tab — UI-owned до начала press; только выделенные пустые области — window-owned для нового gesture. Нельзя рассчитывать только на изменение `WindowControlArea::Drag` после старта drag.
- Platform-specific AppKit доступ изолирован в одном небольшом модуле и использует safe bindings. Не ослаблять `unsafe_code = "forbid"` ради titlebar UX.
- `WindowOptions.is_movable` остаётся глобально `true`; текущий фикс локален к titlebar interaction. Если понадобится другой platform strategy, сначала нужна отдельная target-Mac проверка всех способов перемещения/resize/fullscreen.
- Placeholder/reflow и геометрия drag preview из итерации 89 считаются правильной UX-базой относительно предоставленного Warp-референса; последующие изменения должны быть точечными и подтверждаться живым сравнением.
- Generated `.intent-data`/training staging не входят в source result archive и не являются source of truth.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Статическая проверка репозитория прошла. |
| `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-90.py` | passed | Полный dependency-free regression-контур итераций 58–90 прошёл после финальных изменений. |
| `python3 tools/intent-training/evaluate_router.py` | passed | Общая accuracy 0.8849, top-3 0.9928; языковые/мультиязычные пороги пройдены. |
| `python3 tools/intent-training/evaluate_action_router.py` | passed | 76 строк; top-1 0.8947, top-3 1.0, critical actions 16/16. |
| `python3 tools/intent-training/evaluate_tip_gate.py` | passed | 46 строк; accuracy 0.8696, visible precision 1.0. |
| `python3 tools/intent-training/evaluate_tip_policy.py` | passed | 16 auto cases, 4 must-auto, failures 0. |
| `python3 tools/intent-training/validate_model_bundle.py` | passed | Bundle 1.095 MiB при лимите 4 MiB. |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python-источники компилируются; созданные `__pycache__` удалены перед упаковкой. |
| `bash -n scripts/setup-cactus-needle.sh scripts/prepare-cactus-needle.sh scripts/run-dev.sh scripts/dev-macos.sh scripts/package-macos.sh assets/shell-integration/nexus-bash-integration.bash` | passed | Bash syntax check прошёл. |
| JSON/TOML parse repository configs | passed | JSON 11/11, TOML 40/40. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found` в packaging host. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found` в packaging host. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found` в packaging host. |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found` в packaging host. |
| `cargo build -p nexus-app --release` | not-run | `cargo: command not found` в packaging host. |
| `just run` | not-run | `just: command not found` в packaging host. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh: command not found` в packaging host. |
| Живой macOS GPUI/AppKit drag test | not-run | Текущая среда Linux; AppKit и целевое окно GPUI недоступны. |

Компиляция намеренно не считается доказанной статическими валидаторами. Из-за отсутствия native Rust/macOS gates статус не повышен до `SUCCESS`, а `current` не продвинут.

## Как собрать / запустить / проверить вручную

На целевом Mac из корня распакованного результата:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
just run
```

Для расширенной диагностики tab drag:

```bash
RUST_LOG=nexus::tab_drag=debug just run
```

Ручная проверка:

1. Открыть не менее трёх terminal tabs и зафиксировать позицию окна на экране.
2. Обычным click выбрать каждую вкладку: окно не должно сдвигаться.
3. Перетащить первую вкладку в середину, среднюю в конец, последнюю в начало. Должны двигаться только preview/placeholder и соседние вкладки; origin окна не меняется.
4. Начать drag вкладки и провести курсор через свободный `workspace-tab-gap`: начатый tab gesture не должен превращаться в window drag.
5. Отпустить drag над strip, над пустой частью header и за пределами strip; после каждого случая окно снова должно нормально переноситься.
6. Новым жестом перетащить окно за левую пустую область `window-drag-area`, затем за `workspace-tab-gap`: двигается всё окно, вкладки не reorder-ятся.
7. Проверить click/drag по `+`, Settings, fullscreen, side-panel/notification controls; эти действия не должны неожиданно переносить окно.
8. Повторить основные шаги после входа/выхода из fullscreen.
9. После ручной проверки ещё раз выполнить весь `scripts/check.sh` в окружении с Rust/just/zsh.

## Известные ограничения

- Итерация не скомпилирована и не прошла clippy/test на текущем packaging host: Rust toolchain отсутствует.
- Главный пользовательский критерий этой итерации — физическое разделение tab drag и NSWindow drag — требует запуска именно на macOS; в Linux-среде его нельзя воспроизвести достоверно.
- Поэтому `/workspace/projects/nexus-terminal/current` не обновлён. Кандидат должен быть продвинут только после успешных native gates и ручной macOS матрицы.
- Существующий transitive future-compat debt (`block` / `proc-macro-error2`) из предыдущих target-Mac отчётов этой итерацией не устраняется: он не относится к tab/window gesture и не является основанием для незапрошенного GPUI upgrade.
- Cactus/Needle runtime/model artifacts по-прежнему внешние/сгенерированные и не входят в source archive согласно прежнему контракту проекта.

## Что важно для следующей итерации

- Первым действием на target Mac выполнить Cargo gates и ручную матрицу drag из этого отчёта. Только после успешного результата продвигать candidate в `current`.
- Если окно всё ещё начинает двигаться при drag session tab, не менять reorder-алгоритм. Собирать точную AppKit/GPUI event trace (`nexus::tab_drag=debug`) и локализовать timing/ownership на platform boundary.
- Если regression появится только в blank titlebar movement, корректировать pre-arming blank zones отдельно от session-tab DnD.
- Не переходить к глобальному `is_movable = false`, fork GPUI или raw AppKit FFI без отдельного target-Mac доказательства необходимости и проверки fullscreen/resize/native controls.
- Сохранять UX-инвариант Warp/Chrome: source-placeholder освобождает старый слот, соседи reflow, preview имеет размер вкладки, а окно не участвует в tab gesture.
