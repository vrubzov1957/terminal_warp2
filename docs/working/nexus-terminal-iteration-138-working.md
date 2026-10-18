# Nexus Terminal — Iteration 138 Working Notes

## Статус на момент входа (до новых изменений)

- Lifecycle lane: `terminate()` переведён с вызывающего потока (использует lifecycle_tx). Session unit тесты зелёные (66 passed).
- W20 DLL sideload: добавлено перечисление модулей (GetModuleHandleExW + GetModuleFileNameW) в nexus-process FFI; создан тест `windows_dll_sideload` (ребёнок с декой conpty.dll в temp dir — реальный host DLL должен быть загружен из пути, а не декой). Тест проходит, поведение pre-patch vs post-patch различается.

## Новые проблемы (фидбек пользователя, рамки итерации 138)

1. **Вечное "warming up" в поле ввода** — команды не принимаются вообще.
2. **Два окна при запуске собранного (package-windows)** — чёрное стандартное консольное окно + окно нашей программы.
3. **Нет светофора управления окном (закрыть/свернуть/развернуть)** — поле слева. Нужно: либо слева в стиле macOS, либо платформозависимые отступы и светофоры (слева macOS, справа Windows).

## Выбранные решения (прагматичные, с итеративными замерами)

### 1) Два окна → windows_subsystem

- Гипотеза: релизный бинарь без `windows_subsystem = "windows"` → Windows создаёт консольное окно рядом с GUI.
- Решение: `#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]` в `crates/nexus-app/src/main.rs`. Debug оставляем консолью (логи видны).
- Замер: собрать релиз, запустить, проверить что консольного окна нет (счётчик окон процесса), логи всё ещё пишутся в файл.

### 2) Светофор/управление окном → платформо-зависимая раскладка

- Решение: в titlebar (`crates/nexus-ui/src/pane.rs`) ветвление по `cfg(target_os = "windows")`: на Windows системные кнопки (свернуть/развернуть/закрыть) **справа**, на macOS — как сейчас (слева). Linux не трогаем сверх минимума.
- Замер: визуальный прогон debug-сборки + кликабельность кнопок, проверка что hit-regions и drag-area не сломаны.

### 3) Вечный warming up → диагностика + ранний graceful-fallback

- Гипотеза: на Windows дефолтные шеллы (cmd.exe / PowerShell 5.1 / pwsh) не потребляют ZDOTDIR/`--rcfile` (zsh/bash-механика), OSC 633 маркеры не приходят, warm-up не завершается, UI блокирует ввод.
- План (итеративно):
  a) Телеметрия: фиксировать в bootstrap/integration `shell_family`, `shell_name`, `managed_wrapper`, `integration_verified`, время до первого OSC-маркера и warm-up elapsed (tracing).
  b) Эксперимент: реальный запуск на Windows → по логам подтвердить/опровергнуть гипотезу (что именно виснет: PTY, обёртка, или ожидание OSC633).
  c) Фикс: для Windows-шеллов без POSIX-rc не держать ввод в вечном warming — после короткого бюджета (PTY жив, есть первые байты/idle) досрочно перевести в рабочее состояние с best-effort интеграцией; ввод разблокировать в любом случае. Не убирать существующие фоллбэки и запреты (validate-iteration-25).
- Замер: время до приёма ввода на реальном запуске до/после (лог timestamps), отсутствие регрессий в session-тестах.

## План исследования (до правок)

1. `crates/nexus-app/src/main.rs` — наличие/отсутствие windows_subsystem.
2. `crates/nexus-ui/src/pane.rs` — titlebar: где рисуются светофоры/кнопки, hit-regions.
3. `crates/nexus-session/src/bootstrap.rs`, `integration.rs`, `windows/resolver.rs`, `profile.rs` — как устроен warm-up на Windows-шеллах.
4. `scripts/package-windows.sh` — как собирается релиз (флаги).

## Критерии приёмки

- Собранный package-windows exe открывает **ровно одно** окно.
- Windows: кнопки окна справа (мин/макс/закрыть); macOS — без изменений/регрессий.
- На Windows с cmd/PowerShell: нет вечного "warming up", ввод принимает команды; интеграция деградирует gracefully.
- Существующие session/windows тесты зелёные, fmt/clippy/check чистые.

## Расширенный scope 138

Оригинальное (W13/W15/W16/W20/W22/W23/W25, terminate lane, Windows CI, UI diagnostics) + (a) windows_subsystem, (b) платформо-зависимые кнопки окна, (c) фикс вечного warming-up + телеметрия.

## Результаты исследования (до правок — подтверждено по коду)

### 1) Два окна — ПРИЧИНА ПОДТВЕРЖДЕНА

- `crates/nexus-app/src/main.rs` не содержит `windows_subsystem` (grep: 0 совпадений).
- `scripts/package-windows.sh:71` собирает `cargo-nexus.sh build --locked -p nexus-app --release`
  → подсистема console → Windows рисует консольное окно + GUI-окно.
- Комментарий в `nexus-process::install_console_termination_handler` уже предполагает GUI-процесс
  ("A GUI process launched without a console still reports success…") — фикс совместим.

### 2) Светофоры — ПРИЧИНА ПОДТВЕРЖДЕНА

- `main.rs` `TitlebarOptions { appears_transparent: true, … }` → в GPUI Windows
  (`platform/windows/window.rs:380-383`) `hide_title_bar = appears_transparent` → системный
  titlebar не рисуется → системных кнопок свернуть/развернуть/закрыть НЕТ вообще.
- Наш UI не рисует ни одной кнопки: во всём репо `WindowControlArea` используется только
  `::Drag` (workspace.rs:7121, 7593). Кнопок Close/Min/Max нет нигде.
- GPUI полностью реализует обработку: элемент с `.window_control_area(WindowControlArea::Min/Max/Close)`
  попадает в `window_control_hitboxes` → WM_NCHITTEST возвращает HTMINBUTTON/HTMAXBUTTON/HTCLOSE
  (`events.rs:874-877`) → на mouse-up GPUI сам вызывает ShowWindowAsync/PostMessage(WM_CLOSE)
  (`events.rs` handle_nc_mouse_up_msg). Callback `on_hit_test_window_control` регистрирует сам GPUI
  (`window.rs:1133`) — приложение ничего дополнительно подключать не должно.
- Нюанс: hit-test возвращает None при `!is_movable || is_fullscreen` — наш `is_movable: true`, ок.
- Решение: на Windows рисуем три кнопки в topbar **справа** (cfg(target_os="windows")),
  на macOS — ничего не меняем (AppKit рисует светофоры слева нативно).

### 3) Вечное warming up — ПРИЧИНА ПОДТВЕРЖДЕНА (цепочка доказана по коду)

1. Windows-шелл (PowerShell/cmd) → `integration=ClassicOnly` (`windows/resolver.rs:82`),
   OSC 633 маркеры никогда не придут.
2. Через `integration_timeout` (profile.rs:237, config.integration_timeout_ms) projection engine
   делает `integration_timeout()`: `status=Ready`, `interaction_mode=ClassicTerminalFallback`,
   diagnostic "Shell integration handshake timed out; continuing in classic terminal mode"
   (`nexus-terminal/src/projection.rs:123-137`). — Сессия готова и работоспособна.
3. UI: `bootstrap_phase_for_snapshot` (pane.rs:27117): Ready+ClassicTerminalFallback →
   `ClassicFallbackReady` → label = "Warming up terminal" (pane.rs:4346) — НАВСЕГДА.
4. `composer_draft_editable()` (pane.rs:6884): требует `(phase==Ready && session)` или
   `phase.is_pending()`; `ClassicFallbackReady.is_pending()==false` (тест pane.rs:29198) →
   **композер не редактируется никогда** → ввод команд невозможен.
5. Кнопка "Open terminal" (pane.rs:17254) → `force_classic=true` → `render_forced_classic_capture`
   ("keyboard input is sent directly to the PTY"), НО:
   - `foreground_input_active_for` (pane.rs:27147) ВОЗВРАЩАЕТ FALSE для ClassicTerminalFallback
     (явное исключение, добавлено в итерации 128);
   - `render_capture` (pane.rs:13085) вешает `capture_key_down`/`track_focus` только
     `when(foreground_input_active)` → в классическом режиме НЕТ обработчика клавиш;
   - биндингов для key_context "NexusTerminalCapture" не существует (grep: 1 совпадение — сама строка);
   - композер в классическом режиме не рендерится (только внутри render_timeline).
   → **клавиши в классическом режиме никуда не попадают** — обещание пустое.
6. Ctrl+C: биндинг `ctrl-c → InterruptRunningCommand (NexusBusyPrompt)` съедает keystroke до
   byte-encoding; `interrupt_running_command` при `!running` делает debug-лог и return — в классике
    в PTY не отправляется (нужен fallback).

Итого на Windows вкладка: "Warming up terminal" + мёртвый композер + мёртвый "Open terminal" =
"команды никакие не принимает" — ровно жалоба пользователя. На macOS это почти не встречается
(интеграция всегда приходит через managed wrapper), поэтому баг «западал».

### Выбранный фикс (условный, не тайминговый — не нарушает validate-iteration-25)

- **D1**: `composer_draft_editable()` — разрешить редактирование также при
  `phase==ClassicFallbackReady` (это СЕТОЛЛЁННОЕ состояние, не warm-up: handshake уже завершён
  таймаутом; effective_mode там уже NativePrompt). Первый ввод из поля — сразу работает.
- **D2**: `foreground_input_active_for` — снять исключение для `ClassicTerminalFallback`
  (ветка LocalShell; Ssh-Classic всё равно отсекается первым гейтом `native_foreground_supported`):
  → render_capture вешает track_focus + busy key handler + контекст NexusForegroundProcess
  (биндинги cmd+v, tab работают), focus re-assert держит фокус → печать в PTY как в обычном
  терминале, включая вид "Open terminal" и состояние после первой команды.
- **D3**: `interrupt_running_command` — в классическом режиме при `!running` писать `\x03`
  в PTY (Ctrl+C работает как в терминале).
- Проверка гипотезы на реальном запуске: логи итерации 137 уже подтверждают фазу
  `ClassicFallbackReady status=Ready attached=true` на Windows — входные данные для фикса есть.

## Ход экспериментов

1. **138.B (два окна) — ВЕРИФИЦИРОВАНО**: PE-subsystem упакованного `dist/Nexus Terminal/
   nexus-terminal.exe` = 2 (GUI) после добавления `windows_subsystem` (был 3/CUI — консольное
   окно). Живой запуск упакованного: `visible_windows=1` (EnumWindows по pid), graceful stop OK.
2. **138.C (кнопки окна)**: реализованы (cfg(windows), `WindowControlArea::{Min,Max,Close}`,
   справа, красный hover у close), `just check`/`clippy` чистые. Визуально на живом релизе
   пока не подтверждено (нужен глаз/скрин).
3. **138.D (ввод)**: D1 composer @ClassicFallbackReady + D4 submit-гейт + D2 keyboard ownership
   классики + D3 ctrl+c → ETX. Юнит-тесты новые (2), `just test` 685/685, static проходит.
4. Gates: fmt-check ✓, check ✓, clippy -D warnings ✓, test 685 ✓, static ✓ (после починки
   предсуществующего устаревшего маркера `current.face != next.face` → `== next.face` + инверсия).
   validate-52: 4 FAIL — все предсуществующие на HEAD (проверено через git stash), один маркер
   плейсхолдера обновлён под новый текст.
5. E2E debug-запуск (логи + SendKeys) — НЕ ЗАВЕРШЁН: Start-Process упал (путь/exe name), дочищается.

## Раунд 2 (фидбек после живого теста пользователем)

Жалобы:
1. Текст в input при вводе — ЧЁРНЫЙ (на тёмном фоне не виден).
2. После первой команды (`ls`) панель ушла в режим без блоков (term1.png в корне), а в плейсхолдере
   input — "Starting shell…" вместо рабочего состояния.
3. Нет иконки приложения в панели задач Windows — стандартная «голая» иконка.

Гипотезы:
1. Композер рендерится чёрным: цвет текста берётся из gpui_component Theme (светлая тема по
   умолчанию?), который не приведён к тёмной палитре Nexus; до 138.D черновик в этом состоянии
   не редактировался, поэтому дефект не был виден.
2. После submit: `user_command_submitted=true` → `effective_mode()` = snapshot.interaction_mode
   (InlinePassthrough при запуске → classic при завершении без OSC633) → timeline/capture
   переключается; фаза становится pending (WaitingForPrompt из-за InlinePassthrough) →
   плейсхолдер `session_starting` = "Starting shell…" навсегда. Нужно: после завершения команды
   возвращать NativePrompt/Ready для классических сессий (блоки живут без OSC633 — submit-путь
   уже создаёт блоки), либо не показывать "Starting shell…" когда команда уже выполнялась.
3. Иконка: exe без встроенного ресурса иконки + GPUI окно без class icon → Windows рисует
   дефолт. Лечится встраиванием иконки в exe (ресурс) и/или установкой window icon при создании.

## Ход экспериментов (раунд 2)

Резюме раунда 2 + раунда 3 (живые прогоны на Windows, debug-сборка):

1. Два окна / subsystem — закрыто (см. раунд 1): PE subsystem = 2, `visible_windows=1`.
2. Кнопки окна — нарисованы (скриншот раунда 3: три контрола справа, hover есть); клики руками не
   проверялись.
3. Ввод — закрыто через PowerShell integration (ADR 0030): в логах `next=Ready interaction_mode=NativePrompt`
   через 264–717 мс после старта; композер принимает команды.
4. Иконка — встроена в PE (build.rs, resource ID 1). В панели задач отображается.

## Раунд 3 (эта итерация): single instance + блоки с выводом

### 3.1 Launch channel v2 + два дефекта, найденные тестами

- `open\n<path>\n` / `activate\n`: второй запуск только форвардит и выходит. E2E `target/e2e-launch.sh`:
  B (каталог) → `opened a tab … forwarded` = 1, C (без аргументов) → `brought the running Nexus window
  forward` = 1, оба `exit=0 duration=0s`, A жив.
- Дефект 1: 5 с латентности на сообщение (сервер ждал disconnect/таймаут) → терминатор `\n` +
  `message_is_complete()`. Было `finished in 5.00s`, стало `0.00s`.
- Дефект 2: гонка «клиент подключился до `ConnectNamedPipe`» → Windows отдаёт `ERROR_INVALID_HANDLE` (6),
  но данные уже в буфере. Теперь connect-ошибка приводит к попытке чтения; ошибка возвращается только
  на пустом буфере. Тест `a_forwarded_activate_reaches_the_listener` был красным 100 % времени, теперь
  зелёный 5/5 прогонов.

### 3.2 Главное: блок на Windows не показывал вывод команды

Диагноз (дамп байтового потока в semantic-воркере):

```
batch: D;0 + A + OSC7 + B              <-- маркеры пришли первыми
batch: line-1..line-5 + "PS C:\...>"   <-- screen-diff с выводом и следующим промптом
```

Причина — ConPTY (screen-scraping): маркеры отдаются раньше строк, которые они описывают. `freeze_surface_output()`
вызывался синхронно с `D` и читал сетку без вывода. Флейк 4 из 6: anchor иногда вставал на строку эха (блок получал
эхо), иногда на пустую строку (блок пустой).

Фикс:

- `markers_precede_screen_rows(pane_kind)` = `cfg!(windows) && LocalShell` — на POSIX не меняется ничего.
- `DeferredCompletion { block_id, quiet_deadline: +40 мс, hard_deadline: +500 мс }`; anchor блока не
  освобождается (`reconcile_surface_block(..., keep_anchored)`), extent растёт вместе со строками; фиксация —
  когда пришёл не-bytes месседж или истёк тихий бюджет; каждый bytes-батч продлевает тишину (до жёсткого потолка).
- `frame_for_completed_block(..., prompt_under_cursor: bool)`: при отложенной фиксации строка под курсором
  (свежий промпт) исключается. Старая эвристика `prompt_cells == cursor column` сохранена для coalesced `D+A+PS1`.

Проверки:

- `windows_powershell_block_carries_the_command_output` (real powershell, 5 строк) — 6/6 зелёных
  (до фикса 4/6 красных);
- `prompt_under_cursor_excludes_the_prompt_row_a_late_screen_diff_carried` (surface unit) — зелёный;
- скриншот `target/live-terminal.png`: `Write-Output hello-block` → `hello-block`, `Get-Location` → `Path ---- …`.

### 3.3 Гейты

`just fmt-check` ✓, `just clippy` (‑D warnings) ✓, `just test` 58 бинарей / 0 failed ✓, `just static` ✓.

### 3.4 Что осталось (детали — в отчёте итерации, §5)

Реестровая интеграция Explorer; отсутствие способа открыть второе окно; эхо команды иногда попадает в тело
блока; вывод без завершающего `\n` на Windows; клики по кнопкам окна; W13/W15/W16/W17/W18/W21/W22/W23/W24/W25
не прогонялись. В `%LOCALAPPDATA%\nexus\NexusTerminal\data\` остался `open-sessions.json.livebak` от живого
прогона — вернуть на место (в этой итерации файл восстановлен).
