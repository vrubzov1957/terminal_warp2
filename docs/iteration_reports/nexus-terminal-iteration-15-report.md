# nexus-terminal — отчёт по итерации 15

**Статус: PARTIAL**

Основным срезом принят `archive_v14.zip` (SHA-256 `0282b0e9309e5ebd86a5777646d4e8fcd54f007a0a3850ca694c7d1f8be83963`, архивный marker `a5bf467b26160a02601e69c276008031d4a05064`). Срез использован как единственный источник кода на итерацию. Его исправления GPUI gradient API и обновлённый `Cargo.lock` сохранены.

Кандидат подготовлен в `/workspace/projects/nexus-terminal/work/iteration-15`. В `/workspace/projects/nexus-terminal/current` он не продвинут: в доступной Linux-среде отсутствуют Rust toolchain и macOS AppKit/window server, поэтому обязательные native gates не пройдены.

## Что сделано

### 1. Точное непрерывное выделение и копирование transcript

- Диапазон выделения теперь хранится как одна UTF-8-safe пара byte offsets по общему transcript команд и вывода, а не как первая и последняя карточка.
- Drag мышью продолжается при переходе в другой блок без отпускания кнопки; в каждом пересечённом блоке подсвечивается точный фрагмент строки.
- Координата указателя преобразуется в строку и terminal column с учётом UTF-8, широких Unicode-символов и табуляции.
- `Ctrl+A`/`Cmd+A` выбирают весь retained transcript, включая нематериализованные старые блоки.
- `Ctrl+C`/`Cmd+C` и `Copy selected text` в контекстном меню используют один clipboard contract и копируют точный диапазон команд/вывода.
- Outside-click слой контекстного меню блока перестал захватывать клики поверх самого меню, поэтому пункты меню выполняются корректно.

### 2. Устранение пустой фазы новой локальной вкладки

- Native composer остаётся отображаемой поверх неопределённого bootstrap-состояния, пока PTY подключается и shell integration классифицирует prompt.
- Временные `ClassicTerminalFallback`/`InlinePassthrough` snapshots локального shell не заменяют composer в пределах шестисекундного grace window.
- Startup lines локального shell больше не материализуются временной карточкой, поэтому служебный terminal output не мигает над composer.
- После grace window выполняется generation-safe запрос свежего snapshot; shell без integration получает рабочий classic fallback, а не бесконечное ожидание.
- Enter во время pending bootstrap не пишет в PTY и сохраняет draft. Подтверждённый alternate screen остаётся авторитетным.

### 3. Заголовки и цветовая модель вкладок

- Видимый title берётся из effective current directory, а не из shell window title или Git branch.
- Длинное имя сохраняет последние 32 символа, выравнивается вправо и скрывает начальную часть под левой gradient mask без дополнительного символа многоточия.
- Контекстное меню хранит стабильный `TabId`, а не изменчивый индекс вкладки.
- Outside-click слой вкладочного меню переведён с глобального capture на обычный hit-tested underlay; клики по цветам теперь доходят до option handler.
- Выбранный цвет немедленно записывается в `Tab.color`, repaint выполняется в том же update, меню закрывается.
- При повторном открытии меню текущий цвет читается из модели и отмечается tint + checkmark. `Standard` снимает custom color.
- Уже существующие duplicate/reopen paths продолжают переносить process-local цвет.

## Изменённые и новые файлы

- `crates/nexus-ui/src/pane.rs` → transcript byte-range selection, pointer-to-text mapping, точный render/copy, bootstrap grace, подавление локальной startup-card, корректный dismiss-layer блока и unit tests.
- `crates/nexus-ui/src/workspace.rs` → directory-only tail title, stable `TabId` для меню, применяемая runtime color model, selected-color marker и исправленная маршрутизация кликов меню.
- `CHANGELOG.md` → запись `0.3.15`.
- `docs/IMPLEMENTATION_STATUS.md` → фактический scope итерации и release boundary.
- `docs/ITERATION_15_TRANSCRIPT_BOOTSTRAP_TAB_COLOR_2026-07-31.md` → архитектурные решения и manual acceptance matrix.
- `MANIFEST.sha256` → пересчитан для 170 файлов репозитория.

## Архитектурные решения

1. Выделение принадлежит `PaneView` и адресует один логический transcript. Независимые native selections дочерних блоков не координируются.
2. `gpui-terminal`/`alacritty_terminal` остаются единственным авторитетным live terminal state. Transcript строится только из `BlockRecord` presentation data.
3. Bootstrap gating не подделывает shell markers: он временно удерживает composer до verified prompt или bounded fallback.
4. Локальный startup output не отображается отдельной timeline-card; удалённые/иные pane kinds сохраняют существующую политику.
5. Меню вкладки адресует сущность через `TabId`; индекс вычисляется только в момент действия. Это защищает цвет/закрытие от перемещения списка.
6. Цвет вкладки остаётся runtime metadata. Persisted workspace/session schema не расширялась без отдельного решения.
7. Кандидат не заменяет `current` до Cargo и live macOS acceptance.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 171 файл; TOML/plist, local dependencies, required assets, Rust delimiter/source sanity, Bash syntax и executable bits прошли |
| `python3 -m compileall -q scripts` | passed | Python scripts компилируются; `__pycache__` удалён |
| `bash -n assets/shell-integration/nexus-bash-integration.bash scripts/*.sh` | passed | Bash syntax ошибок не обнаружено |
| Source contract checks (10 условий) | passed | selection, clipboard, bootstrap, startup suppression, stable tab identity, color mutation/indicator и 32-char tail присутствуют |
| `git diff --check` относительно `archive_v14.zip` | passed | whitespace errors не обнаружены |
| `sha256sum -c MANIFEST.sha256` | passed | проверены 170 файлов |
| `unzip -t nexus-terminal-iteration-15-result.zip` | passed | compressed data без ошибок |
| `cargo fmt --all -- --check` | failed | `cargo: command not found`, exit 127 |
| `cargo check --workspace --all-targets` | failed | `cargo: command not found`, exit 127 |
| `cargo clippy --workspace --all-targets -- -D warnings` | failed | `cargo: command not found`, exit 127 |
| `cargo test --workspace --all-features` | failed | `cargo: command not found`, exit 127 |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | failed | `zsh: command not found`, exit 127 |
| `shellcheck assets/shell-integration/nexus-zsh-integration.zsh assets/shell-integration/nexus-bash-integration.bash scripts/*.sh` | failed | `shellcheck: command not found`, exit 127 |
| Живой запуск GPUI/AppKit | not-run | среда Linux без macOS window server |
| PTY/TUI compatibility и Instruments | not-run | требуется release build на macOS |

## Как собрать и запустить

На macOS из корня распакованного репозитория:

```bash
xcode-select --install
rustup toolchain install 1.90.0 --profile minimal --component rustfmt,clippy
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-features
python3 scripts/static-validate.py
just dev
```

Полный репозиторный QA-проход после установки `zsh` и `shellcheck`:

```bash
./scripts/check.sh
shellcheck assets/shell-integration/nexus-zsh-integration.zsh \
  assets/shell-integration/nexus-bash-integration.bash scripts/*.sh
```

## Как проверить вручную

1. Выполнить несколько команд с ASCII, кириллицей, wide CJK-символами и табами. Начать выделение внутри строки первого блока и, не отпуская кнопку, протянуть через следующие блоки. Сравнить подсветку с clipboard.
2. Повторить для collapsed и virtualized блоков. Проверить `Ctrl+A/Ctrl+C`, `Cmd+A/Cmd+C` при фокусе timeline и composer, затем `Copy selected text` через правое меню.
3. Многократно открыть локальные вкладки. Composer должен оставаться видимым без промежуточного пустого pane и без transient startup-card.
4. Отключить shell integration. После bounded grace classic terminal должен стать usable и показать реальный prompt.
5. Открыть восемь и более вкладок в узком окне. Проверить adaptive width, horizontal wheel/trackpad scroll, directory-only title, правый tail и левый fade.
6. Правой кнопкой открыть меню вкладки, hover `Color`, выбрать каждый цвет. После каждого выбора проверить immediate repaint, закрытие меню, checkmark/tint при повторном открытии и возврат через `Standard`.
7. Проверить цвет после duplicate и close/reopen внутри процесса.
8. Выполнить compatibility smoke: Vim/Neovim, less, htop/btop, sudo, Python/Node REPL, SSH, tmux, resize, `Ctrl+C`, вход/выход alternate screen.

## Известные ограничения

- Rust-код не отформатирован и не скомпилирован в этой среде; type/API и Clippy ошибки исключить нельзя.
- Pointer hit testing использует cell-based geometry презентационного transcript. Нужна live-проверка с поддерживаемыми monospace fonts, Retina scale и изменённым line-height.
- Автопрокрутка timeline у верхнего/нижнего края во время длинного drag пока не реализована.
- Точная transcript-span selection применяется к обычным завершённым блокам. Running/styled blocks и alternate-screen приложения сохраняют terminal-core selection semantics.
- Цвет вкладки не переживает перезапуск приложения; он сохраняется только в runtime-модели и existing duplicate/reopen paths.
- Shell без integration переключается в classic fallback после шестисекундного grace window; точное ощущение перехода требует live macOS проверки.
- Полный SSH Manager, Infra-as-Files и Project Workspace stages этой итерацией не заявляются.

## Что важно для следующей итерации

1. Первым действием выполнить `fmt/check/clippy/test` на Rust 1.90.0 и устранить все ошибки без добавления новых функций.
2. Записать live screen capture lifecycle новой вкладки и подтвердить отсутствие blank interval на нескольких shell/prompt конфигурациях.
3. Проверить exact selection alignment на нескольких monospace fonts и wide/combining Unicode; при расхождении перейти с approximate cell width на shaped-text hit testing.
4. Проверить menu hit-testing и color repaint на normal, fullscreen, Retina и после tab reorder.
5. Добавить viewport-edge autoscroll только после подтверждения базового cross-block mapping.
6. Решить отдельным ADR, должна ли tab color входить в persisted session/workspace state.
7. Продвигать candidate в `current` только после native gates.

## Артефакт

- `nexus-terminal-iteration-15-result.zip`
- SHA-256: `b34c33c544233d8072e9376c48c6e86103f297becba243150ef079a5d2a67b72`
