# nexus-terminal — отчёт по итерации 16

**Статус: PARTIAL**

Итерация выполнена поверх точного кандидата итерации 15 — `nexus-terminal-iteration-15-result.zip` (SHA-256 `b34c33c544233d8072e9376c48c6e86103f297becba243150ef079a5d2a67b72`). Содержимое архива сверено с `/workspace/projects/nexus-terminal/work/iteration-15`; различий не обнаружено.

Дополнительным диагностическим материалом принят `backtrace15.txt` (SHA-256 `90b734c51a9d11c09dbc853d743725c905a2e3cee15ffcb0844c77deceb1ed01`). Кандидат подготовлен в `/workspace/projects/nexus-terminal/work/iteration-16`. В постоянный `current` он не продвинут, поскольку в среде сборки отсутствуют Rust toolchain и macOS AppKit/window server.

## Что сделано

### 1. Устранён краш при выделении текста через несколько блоков

Бектрейс локализовал panic в `render_transcript_line`: при отрисовке строки, не пересекающейся с глобальным диапазоном выделения, локальные offsets вычислялись через безусловное unsigned-вычитание. Использовавшийся условный конструктор вычислял переданный диапазон до проверки условия, поэтому строка до или после выделения могла вызвать arithmetic underflow на UI thread.

Исправление:

- добавлена отдельная проверка пересечения глобального диапазона со строкой до любого вычитания;
- global-to-local offsets вычисляются через `checked_sub`;
- локальные offsets проверяются относительно фактической длины строки;
- границы нормализуются к UTF-8 char boundary;
- slicing выполняется через безопасный `str::get`;
- при устаревшем или внутренне несогласованном диапазоне строка отображается без selection вместо panic;
- добавлены unit-тесты для диапазона полностью перед строкой, полностью после строки и частичного пересечения с обеих сторон.

Непрерывная pane-owned модель выделения, `Ctrl/Cmd+A`, `Ctrl/Cmd+C` и копирование через контекстное меню сохранены.

### 2. Закрыт основной путь появления пустого экрана при старте локальной вкладки

Причиной оставшегося blank interval была политика bootstrap из итерации 15: локальный shell мог кратковременно перейти в `AlternateScreenCapture` во время startup/prompt initialization, а UI считал это достаточным основанием убрать provisional composer и показать ещё пустую terminal surface.

Новая политика:

- до первой принятой пользовательской команды transient `InlinePassthrough` и `AlternateScreenCapture` не заменяют native composer;
- bootstrap завершается немедленно только по подтверждённому `NativePrompt`;
- после grace window автоматически раскрывается только настоящий `ClassicTerminalFallback` для shell без integration;
- alternate-screen startup state не считается готовностью даже после истечения grace period;
- после успешной отправки первой пользовательской команды bootstrap readiness фиксируется, поэтому реальный Vim/htop/tmux/less и иной inline/alternate-screen capture отображается без повторного включения startup gate.

Локальные startup lines по-прежнему не создают временную карточку над composer.

### 3. Исправлено применение цвета вкладки и отображение выбранного значения

Предыдущая реализация рисовала submenu как absolutely positioned child за пределами основного контекстного меню. Визуально submenu мог быть виден, но находиться вне эффективного pointer hitbox родителя, из-за чего нижележащий dismiss layer закрывал меню раньше выполнения color handler.

Исправление:

- color submenu вынесено в отдельный top-level overlay sibling;
- main menu и submenu имеют собственные реальные bounds и occlusion;
- выбор цвета выполняется на `MouseButton::Left` mouse-down с остановкой propagation;
- mutation по-прежнему адресует вкладку через стабильный `TabId`;
- после mutation меню закрывается и workspace получает repaint;
- parent row `Color` показывает текущий swatch;
- при повторном открытии submenu текущий цвет заново читается из `Tab.color` и отмечается tint + checkmark;
- `Standard` снимает custom color и возвращает theme-default background.

Цвет сохраняется в runtime-модели вкладки, включая уже существующие duplicate/reopen paths. Persisted storage между перезапусками приложения в эту итерацию не добавлялся.

### 4. Убраны предупреждения из приложенного запуска

- неиспользуемый параметр `window` в block renderer переименован в `_window`;
- неиспользуемый `path_state_visual` удалён.

## Изменённые и новые файлы

- `crates/nexus-ui/src/pane.rs` → crash-safe transcript line intersection, safe UTF-8 slicing, local bootstrap mode gating, accepted-command readiness latch и regression tests.
- `crates/nexus-ui/src/workspace.rs` → независимый submenu overlay, корректная mouse routing, немедленное применение цвета, current swatch и model-backed selected marker.
- `CHANGELOG.md` → запись `0.3.16`.
- `docs/IMPLEMENTATION_STATUS.md` → актуальный статус selection/bootstrap/tab-color hardening.
- `docs/ITERATION_16_SELECTION_BOOTSTRAP_TAB_COLOR_2026-07-31.md` → incident analysis, решения и manual acceptance matrix.
- `MANIFEST.sha256` → пересчитан для 171 файла репозитория без самого manifest.

## Архитектурные решения, важные для следующих итераций

1. Selection остаётся одним глобальным UTF-8 transcript range в `PaneView`; каждая строка обязана сначала вычислить безопасное пересечение, а затем переводить offsets в локальные.
2. Presentation renderer не должен panic из-за stale selection state. Несогласованный диапазон деградирует до unselected rendering.
3. До принятия первой команды local bootstrap не доверяет transient inline/alternate-screen mode как признаку готовности prompt.
4. После принятия команды terminal interaction mode становится авторитетным и bootstrap gate больше не может скрыть running application.
5. Floating submenu, выходящее за bounds родительского меню, должно быть отдельным root overlay, иначе визуальная и pointer geometry могут расходиться.
6. Tab color остаётся runtime metadata. Persistence требует отдельного решения о session/workspace schema и identity после рестарта.
7. Кандидат не заменяет `current` до Cargo gates и живой macOS проверки.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `sha256sum nexus-terminal-iteration-15-result.zip backtrace15.txt` | passed | baseline и incident input зафиксированы |
| `unzip -t nexus-terminal-iteration-15-result.zip` | passed | baseline archive читается |
| `diff -qr <распакованный iteration-15> work/iteration-15` | passed | persistent candidate идентичен выданному архиву |
| `python3 scripts/static-validate.py` | passed | 172 файла; TOML/plist, local dependencies, required assets, Rust delimiter/source sanity, Bash syntax и executable bits прошли |
| `python3 -m compileall -q scripts` | passed | Python scripts компилируются; generated caches удалены |
| `bash -n assets/shell-integration/nexus-bash-integration.bash scripts/*.sh` | passed | Bash syntax ошибок не обнаружено |
| Source contract checks, 9 условий | passed | checked selection intersection, safe slicing, bootstrap gate/latch, root submenu, mouse-down mutation и selected-color reread подтверждены |
| `git diff --no-index --check work/iteration-15 work/iteration-16` | passed | whitespace errors в изменениях не обнаружено |
| `sha256sum -c MANIFEST.sha256` | passed | проверен 171 репозиторный файл |
| `unzip -t nexus-terminal-iteration-16-result.zip` | passed | итоговый ZIP не повреждён |
| `diff -qr <распакованный result.zip> work/iteration-16` | passed | архив содержит точное полное состояние кандидата |
| `cargo fmt --all -- --check` | failed | `cargo: command not found` |
| `cargo check --workspace --all-targets` | failed | `cargo: command not found` |
| `cargo clippy --workspace --all-targets -- -D warnings` | failed | `cargo: command not found` |
| `cargo test --workspace --all-features` | failed | `cargo: command not found` |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | failed | `zsh: command not found` |
| `shellcheck ...` | failed | `shellcheck: command not found` |
| Живой запуск GPUI/AppKit | not-run | Linux-среда без macOS window server |
| PTY/TUI compatibility и Instruments | not-run | требуется native release build на macOS |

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

1. Выполнить минимум три команды с несколькими строками output. Начать выделение в середине первого блока и протянуть через второй и третий. Повторить в обратном направлении. Приложение не должно завершаться.
2. Проверить selection, которое начинается/заканчивается так, что большая часть materialized строк находится полностью до или после диапазона. Это воспроизводило underflow из `backtrace15.txt`.
3. Сравнить подсветку с результатом `Cmd+C`, `Ctrl+C`, `Cmd+A → Cmd+C` и `Copy selected text` в контекстном меню.
4. Открыть локальную вкладку 20–30 раз на zsh и bash, отдельно с Oh My Zsh/Starship/Powerlevel10k. Native composer не должен исчезать в пустой pane между первым кадром и prompt.
5. Отключить shell integration. После bounded grace должен появиться usable classic terminal; transient alternate screen не должен давать пустой экран.
6. Сразу после prompt выполнить `vim`, `htop`/`btop`, `less`, `tmux`, Python/Node REPL. Реальные capture modes должны появляться и принимать клавиши.
7. Правой кнопкой открыть меню каждой вкладки, hover и click по `Color`, выбрать все варианты. Цвет должен применяться сразу. После повторного открытия должны отображаться current swatch и checkmark.
8. Проверить `Standard`, duplicate, close/reopen и несколько вкладок с разными цветами.

## Известные ограничения

- Rust-код не был отформатирован и скомпилирован в этой среде; возможные type/API/Clippy ошибки исключаются только нативными Cargo gates.
- Полное устранение blank interval требует живой проверки фактической последовательности GPUI snapshots на macOS. Исправлен конкретный architectural path, соответствующий наблюдению и текущей state machine.
- Shell startup, который намеренно запускает интерактивную TUI до первого prompt, останется за provisional composer; пользователь может вручную открыть direct terminal кнопкой `Terminal`.
- Cross-block drag не имеет viewport-edge autoscroll.
- Pointer-to-text mapping остаётся cell-based и требует проверки на Retina, wide/combining glyphs и разных monospace fonts.
- Tab colors не переживают перезапуск приложения.
- Полный SSH Manager, Infra-as-Files и Project Workspace stages не заявляются завершёнными.

## Что важно для следующей итерации

1. Первым действием выполнить Cargo fmt/check/Clippy/tests на Rust 1.90.0 или совместимом закреплённом toolchain и устранить ошибки без расширения scope.
2. Повторить исходный selection crash scenario с `RUST_BACKTRACE=1`; отдельно проверить reverse drag и virtualized blocks.
3. Записать timestamped snapshot/mode trace одной проблемной вкладки, если blank frame всё ещё появится, чтобы определить второй источник без дальнейших UI-эвристик.
4. Проверить root submenu hit-testing на Retina, fullscreen, узком окне и при открытии у правого края.
5. Persisted tab color добавлять только после отдельного решения: identity key, storage location, restore semantics и migration.
6. Продвигать candidate в `/workspace/projects/nexus-terminal/current` только после всех native gates.

## Артефакт

- `nexus-terminal-iteration-16-result.zip`
- SHA-256: `825f2006951be4b3073cdc902aef3650d3b5eaf3e8a5ac336a8810d195b7726e`
