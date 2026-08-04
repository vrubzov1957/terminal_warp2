# Nexus Terminal — отчёт по итерации 22

## Статус: PARTIAL

Кандидат следующей итерации подготовлен, но не продвинут в `/workspace/projects/nexus-terminal/current/`: в среде по-прежнему отсутствует Rust toolchain, а macOS/GPUI runtime недоступен. Статические, структурные, checksum-, shell- и system-Git проверки пройдены. Компиляция, `rustfmt`, Clippy, Cargo tests и ручная проверка интерфейса на macOS остаются обязательными до статуса SUCCESS.

## Исходная точка и роль материалов

- Новый основной архив в этой итерации не передавался.
- За основу взят сохранённый кандидат `/workspace/projects/nexus-terminal/work/iteration-21-source`, который является прямым результатом предыдущей итерации над `archive_v20.zip` и соответствует состоянию, которое пользователь начал запускать и тестировать.
- `/workspace/projects/nexus-terminal/current/` отсутствует, поскольку кандидат итерации 21 не продвигался без Cargo/macOS проверок.
- Текст наблюдений пользователя — задание итерации 22 и источник приоритетов UX.
- Спецификации Git Review, mascot и AI, сохранённые в репозитории на итерации 21, остаются архитектурной базой; AI autonomy, Git mutation и новые provider integrations в scope этой итерации не добавлялись.

## Что сделано

### 1. Рабочая точка входа Git Review

- Чип `+−` над полем ввода теперь является реальной кнопкой, а не пассивным индикатором.
- В локальном Git-репозитории при включённом Git Review он открывает полноэкранный read-only viewer.
- В отключённом состоянии, SSH-pane или вне Git-репозитория клик показывает точную причину, поэтому действие больше не выглядит сломанным.
- До ответа bounded worker показывается состояние `Opening Git Review…`.
- Сохранены режимы staged, unstaged и all-local, Refresh, file selection, binary/rename/untracked обработка и word-level emphasis из итерации 21.

### 2. Mascot: размещение, состояния и анимационные кадры

- Mascot размещён в общей верхней tab/title bar, а не внутри composer или terminal timeline. Он не перекрывает вывод и не меняет высоту поля ввода.
- Клик по mascot открывает AI/activity panel.
- Кадры перенесены в отдельный продуктовый asset `assets/mascot/nexus-mascot.toml`.
- TOML хранит только визуальные poses и `frame_hold`; бизнес-состояние остаётся типизированной pure projection в `nexus-mascot`.
- Добавлены состояния Idle, Listening, Thinking, Working, Awaiting Approval, Success, Warning, Error и Offline.
- Idle получил отдельную последовательность «дыхания»; остальные состояния имеют собственные действия и эмоции.
- Один workspace-level clock обслуживает mascot. Нет timer на каждую pane и нет animation engine.
- Clock уведомляет UI только при реальной смене кадра или состояния, а не на каждом tick.
- Reduced Motion и отключённая анимация фиксируют статический первый кадр.
- Повреждённый TOML безопасно деградирует к встроенным статическим frames.

### 3. Цвета CWD, Git branch и terminal output

- Добавлен единый theme token `pastel_teal` (`#8FCFC9`).
- Текущая директория над composer отображается пастельно-бирюзовым.
- Название ветки отображается зелёным только при реально обнаруженном Git repository; loading/non-repository/error остаются muted.
- Стандартный ANSI blue и bright blue переназначены на Nexus pastel teal в live terminal palette и completed transcript renderer.
- Поэтому обычные `ls`-файлы сохраняют default foreground, а директории, которые стандартный `ls` выводит ANSI blue, становятся пастельно-бирюзовыми и после завершения блока не меняют цвет.

### 4. Settings как обычная вкладка и рабочая навигация

- Settings tab использует ту же вычисляемую ширину, selected background, border, typography и close affordance, что session tabs.
- Добавлен крестик закрытия Settings, возвращающий к terminal screen.
- Левая панель настроек стала кликабельной.
- Первой добавлена секция General.
- В General реализованы реальные persisted iOS-style toggles:
  - Show Nexus mascot;
  - Animate mascot;
  - Reduced Motion;
  - Git Diff Viewer.
- Дополнительные существующие категории также переключаются мышью.
- В Appearance явно показана выбранная window-close policy вместо фиктивного toggle.

### 5. Корректная идентичность local и SSH tabs

- Local idle tab показывает текущую директорию.
- Во время выполнения команда временно заменяет title на basename/первый executable token.
- SSH tab хранит устойчивый title непосредственно из подключённого `SshTerminalSpec`: saved host label, а при пустом label — `user@host:port`/alias.
- Поэтому title не зависит от соседней вкладки или случайного local CWD даже до завершения асинхронного обновления списка hosts.
- Внешний launcher `ssh` не скрывает identity сервера; при наличии внутреннего распознанного command title показывается команда.
- Решение соответствует распространённой terminal UX-модели: running process/command является краткоживущим title, а CWD или remote identity — стабильным idle title.

### 6. Поведение красной кнопки окна на macOS

Выбрана нормальная document-style macOS policy:

1. красная traffic-light button закрывает окно;
2. приложение остаётся в Dock;
3. повторная активация Dock icon при отсутствии окон создаёт новое главное окно и активирует приложение.

Реализация выполнена через GPUI application lifecycle (`Application::on_reopen`, `App::windows`, `App::activate`), а не через перехват каждого close event в WorkspaceView. Новое окно создаётся со свежей session graph; скрытого восстановления закрытых PTY нет.

### 7. Текст и цвет placeholder

- `Type a command…` заменён на `Run command.` во всех путях создания native composer.
- Global muted foreground закреплён на нейтральном сером Nexus token, чтобы placeholder совпадал с ghost/autocomplete и context metadata и не наследовал тёплый оттенок.

## Изменённые и новые файлы итерации 22

| Путь | Что и зачем |
|---|---|
| `CHANGELOG.md` | Добавлен релизный раздел 0.3.22 с фактическим scope итерации. |
| `Cargo.lock` | Добавлена зависимость `toml` для `nexus-mascot`. |
| `MANIFEST.sha256` | Пересобран checksum manifest полного итогового repository state. |
| `README.md` | Обновлены Git entry point, mascot assets, Settings и window behavior. |
| `assets/mascot/nexus-mascot.toml` | Reviewable кадры, labels и frame timing для девяти состояний mascot. |
| `config/nexus.example.toml` | Добавлены/уточнены persisted Git Review, mascot и Reduced Motion settings. |
| `crates/nexus-app/src/main.rs` | Вынесено создание main window, добавлен Dock reopen lifecycle и neutral muted theme color. |
| `crates/nexus-domain/src/config.rs` | Typed/default/validated settings для Git Review, mascot и Reduced Motion. |
| `crates/nexus-mascot/Cargo.toml` | Подключён TOML parser для embedded mascot asset. |
| `crates/nexus-mascot/src/lib.rs` | TOML asset loading, validation, fallback frames, frame selection и tests. |
| `crates/nexus-terminal/src/transcript.rs` | Pastel-teal ANSI blue mapping для completed block output и regression test. |
| `crates/nexus-ui/src/pane.rs` | Actionable `+−`, diagnostics, CWD/branch colors, `Run command.`, active command title extraction. |
| `crates/nexus-ui/src/theme.rs` | Новый pastel-teal token и live terminal ANSI blue palette. |
| `crates/nexus-ui/src/workspace.rs` | Shared mascot clock/UI, General settings, normal Settings tab, SSH title snapshot и Dock-policy presentation. |
| `docs/ITERATION_22_GIT_MASCOT_SETTINGS_WINDOW_UX_2026-08-01.md` | Реализованные решения, manual checklist, deferred scope и внешние implementation references. |
| `scripts/static-validate.py` | Iteration-22 contracts для Git entry point, palette, settings, SSH title, mascot TOML/breathing clock и GPUI reopen path. |

## Архитектурные решения, важные для следующих итераций

1. Git changes chip является канонической и всегда actionable точкой входа Git Review; unavailable state объясняется, а не отключается молча.
2. Git Review остаётся read-only и AI-independent. Stage/discard/commit/reset/push не добавлены.
3. Mascot frames являются product assets, а mascot state — pure projection. TOML не получает control logic.
4. Один shared clock управляет mascot; per-pane timers запрещены.
5. Reduced Motion имеет приоритет над декоративной анимацией.
6. Terminal directory color реализован через theme mapping ANSI blue, а не через парсинг текста `ls`.
7. Tab title является presentation state: running executable имеет приоритет, затем stable local CWD/SSH identity.
8. SSH title snapshot хранится в Tab при создании/reconnect и не зависит от поздней загрузки host inventory.
9. На macOS приложение остаётся в Dock после закрытия окна; Dock activation создаёт новое окно. Полное завершение остаётся системным Quit/`Cmd+Q`.
10. Кандидат нельзя продвигать в `current` до Cargo gates и macOS manual acceptance.

## Проверки

| Команда / проверка | Результат | Причина / вывод |
|---|---|---|
| `git diff --check` | passed | Whitespace errors и conflict markers не обнаружены. |
| `python3 scripts/static-validate.py` | passed | 459 файлов; TOML/plist/local dependencies, Rust delimiter scan, shell syntax, required assets и iteration-21/22 contracts прошли. |
| TOML parse всех `*.toml` | passed | Успешно разобраны 25 файлов, включая mascot asset и workspace manifests. |
| `bash -n scripts/*.sh` | passed | Shell scripts синтаксически валидны. |
| `MANIFEST.sha256` generation/verification | passed | 201 repository file совпадает с SHA-256 manifest. |
| Artifact hygiene scan | passed | Нет `target/build/dist/node_modules`, cache directories, agent logs, `.DS_Store`, symlinks или очевидных private-key/API-key markers вне документации. |
| Result ZIP verification | passed | 202 packaged files; required files present; 201 manifest entries re-hashed from archive; ZIP SHA-256 `ab36f0d9293a5fe13f866fd74efb7236fb98198f8c2ddf8a86f78c250754bd50`. |
| System-Git process smoke | passed | `rev-parse`, all-local, staged, unstaged и NUL-delimited untracked flows; rename, binary marker и addition проверены. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found` (exit 127). |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found` (exit 127). |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found` (exit 127). |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found` (exit 127). |
| macOS GPUI/AppKit runtime | not-run | Текущая среда Linux; Metal/AppKit/Dock lifecycle и реальный layout недоступны. |

Компиляция и runtime success не заявляются.

## Как собрать и запустить

На macOS из корня распакованного repository:

```bash
rustup toolchain install 1.90.0 --profile minimal --component rustfmt --component clippy
rustup override set 1.90.0

cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features

RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Проектный shortcut:

```bash
just run
```

## Как проверить вручную на macOS

1. Открыть repository с staged, unstaged и untracked changes; нажать `+−` и проверить открытие viewer.
2. Выключить Git Diff Viewer в Settings → General; нажать `+−` и проверить точную diagnostic message.
3. Перейти в папку вне Git и повторить проверку unavailable-state.
4. Проверить CWD pastel teal и Git branch green.
5. Выполнить `ls --color=always` или shell-эквивалент; ordinary files должны остаться default foreground, directories — pastel teal в live и completed output.
6. Проверить mascot в title bar: idle breathing, Working во время команды, Success/Error после exit, AI states при открытой панели.
7. Включить Reduced Motion и отключить Animate mascot; poses должны стать static.
8. Отключить Show Nexus mascot; title bar не должен оставлять пустой зарезервированный слот.
9. Открыть Settings, переключить все rows левой панели, изменить toggles, перезапустить приложение и проверить persistence.
10. Закрыть Settings крестиком в tab.
11. Открыть SSH host: tab должен сразу показать label/address, а не local directory соседней tab.
12. Запустить local command и, при наличии semantic remote blocks, remote command; проверить временный title по executable/first token.
13. Закрыть последнее окно красной кнопкой, затем нажать Dock icon; должно появиться новое активное окно.
14. Завершить приложение через `Cmd+Q` и убедиться, что оно исчезает из Dock.
15. Проверить пустой composer: `Run command.` нейтрально-серого цвета.

## Известные ограничения

- Rust source не прошёл native `rustfmt`, type-check, Clippy и unit/integration tests в этой среде.
- GPUI layout, hit testing, focus, Dock reopen и persistence toggles не проверены на macOS.
- Pastel teal применяется ко всему ANSI blue output, а не только к семантически распознанным директориям; terminal byte stream не содержит надёжного file-kind metadata.
- Command title extraction намеренно ограничена первым token/basename и quoted executable path; shell assignments, wrappers (`sudo`, `env`, `command`) и compound syntax не разворачиваются.
- В Classic SSH без remote shell integration внутренние remote commands могут быть недоступны как semantic blocks; stable host label/address остаётся корректным fallback.
- Dock reopen создаёт свежую window/session graph и не восстанавливает закрытые PTY/processes.
- Mascot asset embedded at build time; hot reload и пользовательские mascot packs отсутствуют.
- Git Review остаётся read-only; staging, discard, commit и AI patch apply не входят в итерацию.
- Language-level syntax highlighting внутри diff и true variable-height virtualization остаются deferred.

## Что важно для следующей итерации

1. Первым действием прогнать Rust 1.90.0 Cargo gates и исправить все compile/rustfmt/Clippy/test failures.
2. Провести полный manual acceptance на macOS по checklist выше и приложить screenshots Git Review, mascot states, General Settings и SSH tab title.
3. Проверить real `ls` colors в zsh/bash на BSD `ls`, GNU coreutils и пользовательском `LSCOLORS`/`LS_COLORS`.
4. Проверить Dock activation после закрытия одного и последнего окна, fullscreen и `Cmd+Q`.
5. После успешных gates продвинуть iteration-22 candidate в `/workspace/projects/nexus-terminal/current/`.
6. Не начинать Git mutation или AI side effects, пока read-only Git Review, window lifecycle и settings persistence не подтверждены runtime-тестами.

## Внешние основания UX/GPUI решения

- VS Code Terminal Appearance: default terminal tab title uses detected process name and exposes CWD/shell-command variables for title composition — https://code.visualstudio.com/docs/terminal/appearance
- GPUI 0.2.2 API: application lifecycle and window activation are exposed through `Application::on_reopen`, `App::windows` and `App::activate` — https://docs.rs/gpui/0.2.2/gpui/
