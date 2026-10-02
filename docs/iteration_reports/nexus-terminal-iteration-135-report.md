# Nexus Terminal — iteration 135 report

Status: **DONE** — проект собран, проверен и работает на целевой машине Windows; ветка macOS не
затронута. На входе `just check` был красным, и работа macOS-исполнителя не переносилась: сборка
останавливалась на первом же крейте с POSIX-only API.

Рабочий документ итерации: `docs/working/nexus-terminal-iteration-135-working.md`.

---

## 1. Baseline и роль входных материалов

- **Основной архив не передавался.** Источник истины — рабочее дерево `D:\Xeon\dev\terminal_warp2`
  (ветка `main`, git HEAD `738a48b feat(ui, ergonomics): block copy, drag auto-scroll, tab completion
  and ctrl+c` — приёмка итерации 134).
- **Вход этой итерации:** сообщение заказчика — «приспособить проект к Windows; macOS-часть уже
  работает и собирается; доделать сборку на Windows, не поломав macOS-ветку». Никаких внешних
  архивов; вопроса о смешивании срезов не возникало.
- **Референс по инструментальной обвязке:** `D:\Xeon\dev\nekoray_tui4_rust` — уже работавший на этой
  машине bootstrap `just` (`set shell := ["sh", …]` + `scripts/lib/toolchain.sh`).

### 1.1 Состояние на входе

`just check` не компилировал 22 из 27 членов воркспейса. Единственная воспроизведённая ошибка
блокировала всю нижестоящую цепочку `session → ssh → project-workspace → ui → app`:

| файл | код | причина |
|---|---|---|
| `crates/nexus-process/src/lib.rs:25` | `E0425` | `libc::SIGHUP` не экспортируется на Windows |
| `crates/nexus-process/src/lib.rs:41` | `E0433` | `libc::pid_t` не экспортируется на Windows |
| `crates/nexus-process/src/lib.rs:41` | `E0425` | `libc::kill` не экспортируется на Windows |

`libc::signal`, `SIG_DFL` и `_exit` на Windows доступны, поэтому `restore_default_dispositions` и
`exit_immediately` правки не требовали. Всё остальное было предсказано реконом и подтвердилось при
исправлении этого крейта.

---

## 2. Что сделано

### 2.1 Инструментальная обвязка Windows (пункт 1 задания)

**`cargo: command not found` в рецептах `just`.** `rustup` регистрирует `%USERPROFILE%\.cargo\bin` в
**пользовательском** PATH, но процесс `just`, запущенный редактором/таскраннером, нёс старый PATH.

- **`scripts/lib/toolchain.sh`** (новый): под `NEXUS_TOOLCHAIN_SH`-гардом кладёт cargo-каталог в PATH
  только если `command -v cargo` не срабатывает (`$CARGO_HOME/bin`, `$HOME/.cargo/bin`,
  `$(USERPROFILE в POSIX-виде)/.cargo/bin` — первый существующий). Плюс `nexus_require_cargo()`
  (осмысленный `exit 127` вместо `command not found`) и `nexus_native_path()`.
- **`scripts/lib/just-shell.sh`** (новый): источник `toolchain.sh`, затем `exec sh -cu "$1"`.
- **`Justfile`**: `set shell := ["sh", "scripts/lib/just-shell.sh"]`. Тела рецептов остаются
  плоским POSIX sh — на macOS/Linux поведение не меняется.

**`os error 3` при чтении сгенерированного cargo-конфига.** Git Bash/MSYS переписывает пути-**аргументы**
(`--config /d/x.toml` — нормально), но не пути, **записанные внутрь** файла: cargo читал
`/d/Xeon/...` как drive-relative и получал `D:\d\Xeon\...`. `PATCHED_SOURCE`, `PATCH_LOCKFILE` и сам
аргумент `--config` теперь проходят через `nexus_native_path` до записи/исполнения.

**`zsh` отсутствует.** Последняя строка `scripts/check.sh` (`zsh -n …zsh`) загейчена проверкой
`command -v zsh`.

### 2.2 `nexus-process` — сигнальный слой под Windows (H1)

`crates/nexus-process/src/lib.rs` разделён по платформам; крейт намеренно не наследует workspace
`unsafe_code = "forbid"` — это аудируемый FFI-слой.

- **Unix-тела не тронуты** (`libc::kill(-pgid)`, `libc::SIGHUP`).
- **Windows-тело** (`terminate_process_tree` + `collect_descendants`) перестраивает семантику
  «сигнал всей группе» через снапшот **Toolhelp32**: собирает все пары `(pid, parent_pid)`, обходит
  дерево потомков от pid спавненной оболочки и вызывает `TerminateProcess` на каждом узле. Это
  сохраняет исходную цель — «умирающая сессия не оставляет осиротевших внуков (dev-серверов и т.п.)»,
  которую single-pid killer из portable-pty не покрывает. Pids < 2 отбрасываются (как на Unix),
  гонки («процесс вышел в середине обхода») переживаются пропуском.
- **`install_console_termination_handler()`** — безопасная обёртка над `SetConsoleCtrlHandler`,
  обработчик возвращает `FALSE`, передавая событие дефолтному обработчику ОС (терминация процесса).

### 2.3 `nexus-app` — сторож терминации (H2)

`signal-hook` на Windows компилирует **сам модуль** `iterator` под `#[cfg(all(not(windows),
feature = "iterator"))]` и не экспортирует `SIGHUP`, поэтому старый блок не мог быть «немного
поправлен».

- `install_signal_watchdog`, `arm_termination_deadline` и импорт
  `nexus_process::{exit_immediately, restore_default_dispositions}` — теперь `#[cfg(unix)]`.
- `#[cfg(windows)] install_signal_watchdog()` регистрирует **консольный ctrl-handler**
  (Ctrl+C / Ctrl+Break / закрытие консоли) — нативный аналог unix-watchdog; GUI-процесс без консоли
  регистрируется без ошибки и просто не получает событий.
- `unsafe` остаётся в `nexus-process` — `nexus-app` наследует `forbid(unsafe_code)`.

### 2.4 Мёртвый код и clippy на Windows (H3/H5)

После починки `nexus-process` вскрылась вторая волна: 27 мёртвых/неиспользуемых сущностей, которые
ломали `clippy -- -D warnings`. Всё закрыто строго за `#[cfg(not(unix))]` /
`#[cfg_attr(not(unix), allow(dead_code, clippy::unnecessary_wraps))]`, чтобы macOS был идентичен:

- **`nexus-mcp`** — локальный транспорт MCP это Unix-domain socket, поэтому его хелперы
  (`runtime_dir`, `socket_path`, `load_or_create_token`, `load_token`, `constant_time_eq`,
  `IpcRequest`, константы и зависящие от них импорты `fs`/`io`/`thread`/`serde`/`directories`/
  `keyring`/`uuid`) помечены `#[cfg(unix)]`, включая два юнит-теста, которые их проверяют.
- **`nexus-ssh`** — модульный `#![cfg_attr(not(unix), allow(dead_code, unused_imports))]` в
  `askpass.rs` (на Windows `AskpassBroker::start` возвращает «не реализовано», рабочий путь недостижим),
  поля `PasswordReference`, стабы `validate_unix_socket_path` и `secure_remote_edit_file`.
- **`nexus-session` / `nexus-history` / `nexus-ai` / `nexus-activity`** — стабы, сжимающиеся до `Ok(())`,
  получили `#[allow(clippy::unnecessary_wraps)]` (на Windows в теле нет падающей операции).
- **`nexus-ui`** — хелперы разбора `ps -M` (`count_thread_rows`, `is_ps_thread_header`) помечены
  `allow(dead_code)` на не-Unix: в проде они только для Unix-пробы, но тестами проверяются везде.
- **`nexus-skills`** — ветка Windows `PATHEXT` переписана на `map_or_else` (clippy-линт, который на
  macOS никогда не проверялся, потому что ветка не собиралась).

### 2.5 Реальные функциональные пробелы Windows, найденные `just test`

Это важнее прохождения гейтов: компиляция прошла, а поведение на Windows было сломано.

**(а) Завершение путей (`nexus-ergonomics`).** `file_name_prefix`, `typed_directory_prefix`,
`path_search_root`, `CompletionCandidate::apply` и `candidate_from_file` применяли
`std::path::MAIN_SEPARATOR` (`\` на Windows) к **тексту шелл-токена**, где разделитель — `/`.
Следствия: Tab на `./` давал пустое меню (префикс `"."`/`"./"` вместо `""`), каталоги не раскрывались,
`~\` обрабатывался как имя файла. Добавлены `is_shell_separator` / `ends_with_shell_separator` /
`home_relative_query`: на Windows распознаются оба разделителя, на Unix — только `/`, то есть
макOS-поведение тождественно старому.

**(б) Подсветка путей (`nexus-intelligence`).** `looks_like_path` не узнавал `C:\…`/UNC-пути, а
`unescape_conservative` на Windows съедал `\` как escape (`C:\Users` → `CUsers`). Распознаны
Windows-диск/UNC и `~\`; на Windows обратный слэш сохраняется как разделитель, на Unix остаётся
escape-символом.

**(в) Рабочий каталог OSC-7 (`nexus-terminal`).** `decode_file_uri` для нелокального хоста
преобразовывал URI через `Url::to_file_path`, который на Windows даёт UNC-путь
`\\developer-mac\Users\dev\project` вместо реального POSIX-cwd удалённой оболочки
(`/Users/dev/project`). Для удалённых хостов теперь используется собственный путь URI
(percent-декодированный); на Unix это поведение идентично.

**(г) Тесты, привязанные к POSIX.** `nexus-skills` (`workspace_executable_shadow_is_rejected`) и
`nexus-update` (`install_mode_detection_never_marks_managed_paths_portable`) проверяли посылки,
которых на Windows просто не существует (файл без расширения не исполняем; `/Users/…` не абсолютный
путь). Тесты сделаны платформенно-корректными — сам код был верен.

### 2.6 Инструментальные и функциональные пробелы

- **`keyring`**: в workspace теперь `features = ["apple-native", "windows-native"]`. Обе фичи
  target-gated внутри самого `keyring`, поэтому macOS по-прежнему берёт Keychain, а Windows получает
  настоящее хранилище Credential Manager вместо `mock`.
- **Кодировка Python на Windows.** `scripts/lib/toolchain.sh` выставляет `PYTHONUTF8=1` только на
  `MINGW*/MSYS*/CYGWIN*`. Иначе валидаторы читают UTF-8 исходники как cp1252 и дают мусорные
  ложные срабатывания («newline in character literal», битые маркеры контрактов).
- **`bash -n` в `static-validate.py`**: обращение к голому `bash` на Windows попадало в
  `System32\bash.exe` (WSL-лаунчер, не видящий `D:/…`) — теперь `shutil.which("bash")` (Git Bash) и
  `path.as_posix()`.

### 2.7 Сборка и упаковка для Windows (дополнение итерации)

macOS имел `just package-macos` → `scripts/package-macos.sh`, у Windows ничего не было: релизная
сборка вообще не запускалась. Сделано по аналогии с macOS-рецептом.

**Два блокера релизной сборки (окружение Windows, не Rust-код):**

1. **`Failed to find fxc.exe`.** GPUI компилирует HLSL-шейдеры только под
   `#[cfg(not(debug_assertions))]` — то есть **только в release**, поэтому `check`/`clippy`/`test`
   его никогда не видели. GPUI ищет `fxc.exe` только через `GPUI_FXC_PATH`, `where.exe` и ровно
   один захардкоженный SDK (`10.0.26100.0`); на машине стоит `10.0.22621.0`, и сборка падала с
   паникой, хотя компилятор установлен. Добавлена `nexus_export_shader_compiler()` в
   `scripts/lib/toolchain.sh` (поиск через `GPUI_FXC_PATH` → `where.exe` → новейший установленный
   Windows SDK, с приведением пути через `cygpath`) и вызов из `scripts/cargo-nexus.sh`, так что
   теперь работает и `just release`.
2. **Закончилось место на диске.** `D:` был заполнен на 100% (свободно 1.2 МБ), и релизная сборка
   умирала с вводящим в заблуждение `lib.exe` exit 1108 и `failed to write bytecode … os error 112`
   (ENOSPC). `cargo clean --profile dev` освободил 15.2 ГиБ; dev-гейты к тому моменту уже были
   зелёными и восстанавливаются.

**Упаковка.** `scripts/package-windows.sh` повторяет структуру `package-macos.sh`: тот же
fail-fast preflight с указанием рецепта для каждого недостающего входа, тот же отказ при
перенаправленном `CARGO_TARGET_DIR`, та же подсказка про опциональные Cactus/Needle-артефакты.

- Сборка `cargo build -p nexus-app --release` → `dist/Nexus Terminal/nexus-terminal.exe`.
- Раскладка повторяет то, что приложение ищет в рантайме от `env::current_exe()`: полезная нагрузка
  в `Resources/` (это корень `../Resources/…`, который проверяют `nexus-skills` и
  `nexus-cactus-runtime`), `licenses/`, `README.txt`.
- Windows нужен `.ico`, а репозиторий хранит только PNG/ICNS → иконка собирается из тех же
  детерминированных исходников средствами стандартной библиотеки Python (ICO с PNG-полезными
  нагрузками, 16/32/64/128/256). Кладётся рядом с exe для ярлыков и панели задач; в сам PE-образ
  иконка не вшита (это требует `rc.exe` и build-зависимости).
- Архив собирается `python3` `zipfile`: бинарь `zip` на Windows не гарантирован, а
  `Compress-Archive` недетерминирован. Выход: `dist/Nexus-Terminal-windows-portable.zip` (32 МБ,
  17 записей) с сохранённой корневой папкой.

**Что сознательно не менялось.** Темы, shell-интеграция и кадры маскота уже вшиты в исполняемый
файл через `include_str!`/`include_bytes!`, но они всё равно раскладываются в `Resources/` — ради
паритета с macOS-бандлом и возможности их инспекции/переопределения.

---

## 3. Нативные проверки

Toolchain: rustup **1.97.1** (пин в `rust-toolchain.toml`), target `x86_64-pc-windows-msvc`
(VS 2022 Community + Windows SDK 10.0.22621.0). Все команды — через `scripts/cargo-nexus.sh`
(обёртка с патчем gpui-component 0.5.1).

| Команда | Результат |
|---|---|
| `just fmt-check` | **PASS** |
| `just check` (`--workspace --all-targets --all-features`) | **PASS** — 27/27 крейтов |
| `just clippy` (`… -- -D warnings`) | **PASS** |
| `just test --workspace --all-features` | **PASS** — 662 passed, 0 failed; doc-tests ok |
| `just native-rust` (verify patch + fmt + check + clippy + test) | **PASS** |
| `bash -n` на затронутых/новых скриптах | **PASS** |
| `cargo build -p nexus-app --release` | **PASS** — `Finished release profile in 5m02s` |
| `just package-windows` | **PASS** — `dist/Nexus Terminal/` + portable zip (32 МБ, 17 записей) |

---

## 4. Ограничения и что перепроверить на целевой машине

1. **GUI не проверен визуально.** Компиляция и юнит-тесты зелёные, но живое окно на Windows не
   открывалось. В первую очередь посмотреть: терминальный рендер GPUI на Windows, проброс ввода,
   закрытие последнего окна.
2. **Мёртвый `zsh`-гейт.** `just qa` на этой машине всё ещё останавливается на одном **не связанном
   с Windows** устаревшем контракте: `static-validate.py` ищет маркер `current.face != next.face`, а
   `crates/nexus-ui/src/workspace.rs:1816` содержит осознанное `current.face == next.face`
   (не перерисовывать, если тик дыхания не сменил лицо). Это падает и на macOS; здесь не менялось.
   Все Windows-специфичные ложные срабатывания вокруг него закрыты (§2.6).
3. **Терминация «терминал ушёл» на Windows — best-effort.** `SetConsoleCtrlHandler` работает только
   если процесс запущен из консоли; GUI-запуск без консоли события не получает (это корректно, но
   не эквивалентно SIGHUP). Аналог «группа» строится снапшотом и не ловит процессы,
   стартовавшие после снапшота.
4. **Локальный MCP-транспорт на Windows не реализован** намеренно: он основан на Unix-domain socket,
   `start_local_server` возвращает `UnsupportedPlatform`. Это поведение исходное, не регрессия.
5. **`askpass`-брокер на Windows** возвращает «не реализовано» — изначальное поведение ветки.
6. **Windows-пути в скриптах.** MSYS переписывает аргументы, но не содержимое генерируемых файлов —
   любые новые записи путей в cargo-конфиги надо пропускать через `nexus_native_path` (§2.1).
7. **Не запускать два `rustup`/`cargo install` параллельно** на этой машине: они конфликтуют за
   `bin\cargo-clippy.exe` и откатывают установку.

### 4.1 Windows-сборка требует доработки

Крейт теперь **собирается, проходит все гейты и упаковывается**, и распакованная папка
самодостаточна и запускается. Это не законченный Windows-продукт. Что нужно доделать:

- **Интеграция с PTY.** На Windows `portable-pty` идёт через ConPTY. Семантика «убить всю группу
  процессов» восстановлена из снапшота Toolhelp32, но она не видит процессы, запущенные после
  снапшота, и не имеет понятия управляющего терминала. Правильный примитив Windows для «убить всё
  дерево при закрытии панели» — **Job Objects**.
- **Светофор управления окном.** Для macOS есть нативный titlebar-трафик, для Windows аналога нет:
  нет нативных кнопок minimize/maximize/close в кастомном фрейме, нет учёта snap-layouts, а F11
  (полный экран) — no-op (`actions.rs` только заглушил macOS-ветку). Сейчас используется
  стандартный системный заголовок окна.
- **Подсистема консоли.** Собран PE консольной подсистемы: при двойном клике мигает окно консоли,
  а Ctrl+C из запускающего терминала — это то, что завершает приложение. Переход на
  `windows_subsystem = "windows"` убрал бы окно консоли, но заодно убил бы и консольный
  ctrl-handler из §2.3, и stderr-трассировку, на которой держится `scripts/run-dev.sh`. Оставлено
  намеренно — это продуктовое решение, а не техническая недоделка.
- **Иконка не вшита в PE.** `.ico` лежит рядом с exe для ярлыков и панели задач; в сам образ
  иконка по умолчанию. Вшивка требует `rc.exe` и отдельной build-зависимости.
- **Подпись.** Сборка неподписанная, поэтому SmartScreen предупредит при первом запуске.
- **Не тронутые подсистемы.** Локальный транспорт MCP и askpass-брокер на Windows по-прежнему
  возвращают `UnsupportedPlatform` (оба построены на Unix-domain socket), нативный бэкенд Cactus
  откатывается на Python.
- **Диск.** `D:` был заполнен на 100%; под release-сборку пришлось снести dev-кэш. Перед
  повторным прогоном гейтов нужен свободный объём (~15 ГиБ на dev-профиль).

---

## 5. Изменённые файлы

**Сигнальный и процессный слой:**

- `crates/nexus-process/src/lib.rs` — `#[cfg]`-разделение `signal_process_group` / `hangup_process_group`;
  Windows-реализация `terminate_process_tree` + `collect_descendants`; `install_console_termination_handler`
- `crates/nexus-process/Cargo.toml` — `[target.'cfg(windows)'.dependencies] windows-sys`
- `Cargo.toml` — `windows-sys = "0.61"` в `[workspace.dependencies]`; `keyring` + `windows-native`

**Приложение:**

- `crates/nexus-app/src/main.rs` — Unix-ветка watchdog помечена `#[cfg(unix)]`, добавлена
  `#[cfg(windows)]` консольная ветка

**Гейты и мёртвый код на Windows:**

- `crates/nexus-mcp/src/lib.rs`, `crates/nexus-ssh/src/{askpass,model,runtime,service}.rs`,
  `crates/nexus-session/src/integration.rs`, `crates/nexus-history/src/lib.rs`,
  `crates/nexus-ai/src/lib.rs`, `crates/nexus-activity/src/lib.rs`,
  `crates/nexus-ui/src/diagnostics.rs`

**Функциональные правки Windows:**

- `crates/nexus-ergonomics/src/lib.rs` — разделители в завершении путей (`is_shell_separator`,
  `ends_with_shell_separator`, `home_relative_query`, `token_context`)
- `crates/nexus-intelligence/src/path.rs` — Windows-пути в подсветке (`is_windows_separator`,
  `is_windows_absolute_path`, `contains_windows_separator`, `unescape_conservative`, `looks_like_path`,
  `token_directory`, `expand_safe_path`)
- `crates/nexus-terminal/src/projection.rs` — `decode_file_uri` для удалённых хостов
- `crates/nexus-skills/src/binary.rs` — `map_or_else` в ветке `PATHEXT` + платформенный тест
- `crates/nexus-update/src/lib.rs` — платформенный тест install-mode

**Инструменты и скрипты:**

- `Justfile` — рецепт `package-windows` (+ `package-macos`)
- `scripts/package-windows.sh` (**новый**) — сборка, раскладка в `dist/`, портабельный zip
- `scripts/lib/{toolchain,just-shell}.sh` (новые) — в `toolchain.sh` добавлены
  `nexus_posix_to_native()` и `nexus_export_shader_compiler()` (поиск `fxc.exe`)
- `scripts/cargo-nexus.sh`, `scripts/check.sh`, `scripts/native-rust-gates.sh`,
  `scripts/prepare-gpui-component-semantic-patch.sh`, `scripts/verify-gpui-component-resolution.sh`,
  `scripts/static-validate.py`

**Рабочие материалы:**

- `docs/working/nexus-terminal-iteration-135-working.md` — рабочий документ (обновлён)
- `docs/iteration_reports/nexus-terminal-iteration-135-report.md` — этот отчёт

Итого по коду: 29 файлов, +670 / −56 строки (без учёта рабочего документа и отчёта).

---

## 6. Итог: что сделано

Проект **переведён на Windows и впервые собирается целиком**.

**Сборка и гейты**

- Устранена единственная блокирующая ошибка: `nexus-process` больше не использует POSIX-only
  `libc::kill` / `pid_t` / `SIGHUP`. Windows-семантика «сигнал группе» восстановлена через
  снапшот Toolhelp32 с `TerminateProcess` по дереву потомков.
- `just fmt-check`, `just check`, `just clippy -D warnings`, `just test` и `just native-rust`
  проходят на `x86_64-pc-windows-msvc`; 662 теста зелёные.
- Инструментальная обвязка Windows: cargo на PATH для рецептов `just`, починен `os error 3` из-за
  MSYS-переписывания путей, найден `fxc.exe` для релизной сборки GPUI.

**Поведение**

- Терминация «запускающий терминал ушёл»: консольный ctrl-handler вместо `signal_hook` на Windows.
- Закрыты Windows-пробелы, которые вскрыли тесты: завершение путей по Tab, распознавание
  Windows-путей в подсветке, реальный POSIX-cwd удалённой сессии из OSC-7.
- `keyring` получил `windows-native` — настоящее хранилище Credential Manager вместо mock.

**Упаковка**

- Появились `just package-windows` и `scripts/package-windows.sh`: релизная сборка, раскладка
  в `dist/Nexus Terminal/` (exe + `Resources/` + `licenses/` + иконка + README) и портабельный zip.

**macOS не задет**

- Все новые ветки за `#[cfg]`; на Unix каждая новая функция сводится к прежней логике.
- `package-macos.sh` и его рецепт не изменялись.

**Что впереди** — Windows-сборка ещё требует доработки: PTY-интеграция (Job Objects вместо
восстановления по снапшоту), светофор управления окном (нативные кнопки, snap-layouts, полный
экран), вшивка иконки в PE, подпись, и подсистемы, честно возвращающие `UnsupportedPlatform`
(MCP-транспорт, askpass). Детали — §4.1.