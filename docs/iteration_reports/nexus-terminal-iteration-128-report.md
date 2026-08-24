# Nexus Terminal — Отчет об итерации 128

## Статус

**DONE (код) + ручная приемка на живом приложении за пользователем**

Все четыре нативные проверки проходят на рабочем дереве: `fmt`, `check`, `clippy -D warnings`,
`test --workspace` — **554 passed / 0 failed** (до итерации падали 9 тестов в трех крейтах и
clippy был технически невозможен на `nexus-ui`). Исправлены обе целевые ошибки итерации
(рассинхрон размера фуллскрин-TUI при ресайзе; дрейф символьных позиций у правого края),
а также найдена и устранена блокировка клавиатурного ввода для фуллскрин vim-подобных
программ, вскрытая честным трекингом alternate-screen режима.

## Входные данные / источник истины

- Задача итерации: Bug 1 — фуллскрин vim/TUI не получает корректный размер окна при ресайзе;
  Bug 2 — дрейф позиций символов в концах строк при моноширинном шрифте. Ограничение: без
  роста CPU (референс Warp ниже в 1.5–2 раза).
- Референс: снапшот исходников `.warp` в `_agent/`, `docs/iteration_reports`, `neko-bug.png`.
- Базовый коммит: `6907fde`; промежуточный страховочный коммит пользователя: `4327ca0`.
- Правила: без заглушек, приоритет системного промпта > задачи > архива; непроверенное
  не выдавать за успешное.

## Выполнено

### 1. Bug 1 — синхронизация геометрии фуллскрин-TUI

- Capture-surface использует измеритель реальной ячейки (`snapped_terminal_cell_width_px`),
  а не независимо округленную UI-ширину: PTY-колонки = физические колонки поверхности.
- Per-cell glyph-atlas сцена: каждый глиф несет целочисленный grid-origin
  (`cell.column`), отрисовка ставит глиф в `origin.x + cell_width × column`
  (pane.rs:~19588) вместо накопления shaped-advance.
- Cursor overlay рисуется поверх capture-сцены по состоянию DECTCEM: проекция стала
  авторитетом видимости курсора (`?25h/?25l`), т.к. alacritty_terminal DECTCEM не моделирует.
- `frame_for_viewport`/`max_live_lines` ограничены `clamp(1, 1_000)`.

### 2. Bug 2 — дрейф правого края / хвостовых пробелов

Трим хвостовых «пустых» ячеек перенесен с уровня run на уровень ЯЧЕЙКИ до построения run'ов
(`terminal_surface.rs::styled_line_from_grid`): пустое = `HIDDEN` либо `' '` без zerowidth;
закрашенное = не-дефолтный `TextStyle` либо hyperlink. Фоновые/inverse-заливки статус-баров
TUI больше не схлопывают строку, а обычные хвосты не порождают фантомные колонки.

### 3. Корректность damage/extent в терминальной поверхности

- bitflags 2.x: `contains(WIDE_CHAR_SPACER | LEADING_WIDE_CHAR_SPACER)` требовал ОБА бита —
  спейсеры wide-char пропускались неверно. Заменено на `intersects(...)`.
- `BlockAnchor` ведет `min_absolute_line` и `max_absolute_line`; damaged-строки питают обе
  стороны → активный экстент растет вверх (скролл vim) и вниз.
- Ликвидировано «отравление» full-damage: `reset_damage()` на создании Term, после resize,
  на границах жизненного цикла блока (`begin_block`/`reanchor_block_at_cursor`) — эхо/промпт
  фаза больше не растягивает экстент предыдущего блока.

### 4. Клавиатура для фуллскрин-TUI (найдено в ходе приемки)

Симптом пользователя: vim визуально жив, но клавиши не доходят, включая Ctrl+C.

Корень: `foreground_input_active_for_mode` явно возвращал `false` для
`InteractionMode::AlternateScreenCapture`, а это единственный гейт перед
`handle_busy_composer_key_down` → PTY. Ранее дефект маскировался багом проекции: после
первого же `\x1b[2J` режим деградировал до `InlinePassthrough`. Починка проекции (п. 5)
сделала режим честным — и дыра вскрылась.

Исправлено по модели Warp (TUI владеет stdin целиком до выхода):

- `foreground_input_active_for(...)` (чистая функция + делегирование метода):
  `AlternateScreenCapture` теперь foreground-input-active; `ClassicTerminalFallback`
  и SSH-Classic остаются UI-owned; expanded inline capture сохраняет прежнее поведение.
- `interrupt_running_command`: guard разрешает прерывание в alt-screen даже при отсутствии
  семантического running-блока; `session.interrupt()` пишет сырой `0x03` в PTY.
- Focus handoff уже существующий: смена владельца ввода в snapshot-apply вызывает
  `prepare_running_command_surface` + `route_focus` → `foreground_input_focus`.
- Кодировка клавиш не тронута: `gpui_terminal::input::keystroke_to_bytes` +
  модификаторные CSI-последовательности; Cmd+C/Cmd+V остаются application-owned.
- Упрочнение по модели Warp: пока программа владеет вводом, некодируемая клавиша
  поглощается (`stop_propagation`), а не протекает в композер.
- Диагностика (постоянная, INFO, `nexus_ui::pane`): `terminal interaction mode changed`,
  `terminal keyboard ownership changed {active}`, `streaming keystrokes to foreground
  program` (однократно за интервал владения), `ctrl+c interrupt requested for foreground
  program`; пер-клавишные трассы — DEBUG в `nexus::pane_input`. Эти строки различают все
  классы отказа: проекция не переключила режим → гейт не пустил → фокус/диспетч → PTY.

### 5. Проекция: сохранение AlternateScreenCapture

`ensure_unconfirmed_running_for_output` (print/execute/csi-dispatch) и watchdog
`mark_running_unconfirmed` сбрасывали режим в `InlinePassthrough` безусловно — обычный вывод
TUI (включая `2J`) сразу демотировал только что установленный `?1049h` capture. Введен
`set_inline_mode_unless_alternate_capture()`: alt-capture переживает переход unconfirmed-running,
выход через `?1049l` по-прежнему пересобирает режим из состояния блока. Тесты:
`alternate_screen_capture_survives_the_submit_watchdog` (+ ранее падавший
`alternate_screen_erase_does_not_clear_semantic_history` теперь зелен).

### 6. Ремонт давно сломанных контрактов тестов (итерации 119–124)

- `nexus-ui`: восстановлены импорты/конструкторы тестов, рефакторинг `LiveSurfaceOutput`
  вместо tuple-return, ~250 pedantic-предупреждений закрыты по прецедентам репозитория
  (механические фиксы + точечные `#[allow]` с обоснованиями).
- `SessionBootstrapPhase::WaitingForPrompt.label()` → `"Waiting for prompt"`
  (фаза наступает при уже живом PTY, возможно под TUI).
- Слияние decoration-спанов: underline/strikethrough пушатся per-cell и чередуются, из-за чего
  tail-only merge давал 14 спанов вместо 2. Добавлен `TerminalDecorationOpenRuns` — открытый
  span на kind (экономия квадов на GPU согласуется с целью по CPU).
- Контракт capture-сцены уточнен: пустые ячейки дефолтного стиля не создают глиф (краска идет
  через background/decoration spans), закрашенные несут точную модельную колонку.
- `nexus-skills/path_guard`: macOS-канонизация `/tmp → /private/var` в assert.
- `nexus-update`: hash-mismatch тест подменял payload другой длины и упирался в size-check
  (контракт соседнего теста); подмена сохраняет длину → доходит до хеш-стадии.
- `.cargo/config.toml`: возвращена коммитная секция `[patch.crates-io]` с root-relative путем
  (Cargo резолвит пути конфига от invocation CWD) — прямые cargo/clippy вызовы снова видят
  патченный gpui-component 0.5.1.

### 7. Цвет отсутствующих команд — решение владельца

Старый падавший тест закреплял нейтральный цвет для `CommandValidityState::Missing`; в ходе
итерации реализация была приведена к нему (нейтральный), но по явному указанию владельца
красная подсветка возвращена как была: production `semantic_input_highlights` →
`Palette::semantic_command_invalid()`, зеркало `composer_validation_color` → `danger()`;
тест переименован в `command_validation_colors_known_green_and_missing_red` и закрепляет
текущее поведение. Палитра `SEMANTIC_COMMAND_INVALID` сохранена.

## Измененные файлы

- `.cargo/config.toml` — [patch.crates-io]/[resolver]
- `crates/nexus-session/src/terminal_surface.rs` — intersects, cell-level trim, damage-extents
- `crates/nexus-session/src/{lib,session,profile}.rs` — сопутствующие правки/тесты
- `crates/nexus-terminal/src/projection.rs` — alt-capture preservation, DECTCEM, clamp, тесты
- `crates/nexus-terminal/src/synchronized_output.rs` — clippy-полировка
- `crates/nexus-ui/src/pane.rs` — ввод TUI, decoration-merge, label, LiveSurfaceOutput, тесты
- `crates/nexus-ui/src/{workspace,actions,native_window,semantic_output,theme}.rs` — pedantic
- `crates/nexus-domain/src/session.rs`, `crates/nexus-history/src/lib.rs` — полировка
- `crates/nexus-ssh/src/{model,openssh}.rs` — полировка
- `crates/nexus-app/src/main.rs` — allow(main wraps) + into_iter
- `crates/nexus-ergonomics/src/lib.rs` — полировка
- `crates/nexus-update/src/lib.rs` — must_use cleanup, hash-mismatch тест
- `crates/nexus-skills/src/path_guard.rs` — macOS canonicalization
- Удален диагностический `crates/nexus-session/src/debug_cells_test.rs`

## Архитектурные решения

1. Авторитетный `alacritty_terminal::Term` владеет PTY-состоянием; проекция наблюдает тот же
   поток байтов и владеет только метаданными/режимами (DECTCEM — у проекции).
2. Границы блоков = границы накопления damage: reset на create/resize/begin/reanchor.
3. Позиция глифа = явная целочисленная колонка сетки, никогда shaped-advance (антидрейф).
4. Пустая ячейка без краски не рендерится; краска пробелов живет в bg/decoration спанах.
5. Alternate-screen программа = владелец stdin наравне с running-command (Warp-модель).
6. Коммитная `[patch.crates-io]` резолвится от invocation CWD — канонические входные точки
   запускаются из корня репозитория; обертка дополнительно передает абсолютный конфиг.

## Проверки (нативные, дословно)

```text
./scripts/cargo-nexus.sh fmt --all -- --check                                  → OK (FMT_OK)
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features        → Finished, 0 errors
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
                                                                               → Finished, 0 warnings
./scripts/cargo-nexus.sh test  --workspace --all-features                      → TOTAL passed=554 failed=0
```

До итерации: clippy на `nexus-ui` падал (13×E0599, потерянный patch-path), тесты — 9 FAIL
(4×terminal_surface, 4×pane, 1×projection) + 1×nexus-update; все атрибутированы A/B против
HEAD как докоммитные и починены в этой итерации.

## Ручная проверка (выполнить после пересборки!)

Клавиатурный фикс требует **пересборки и перезапуска приложения**
(`just run` или эквивалент). Протокол repro для проблемы ввода в vim:

1. Запустить приложение свежей сборкой; открыть фуллскрин vim; нажать несколько клавиш
   (буквы/стрелки), затем Ctrl+C, затем выйти корректно.
2. В логах запуска ожидаем цепочку ровно в этом порядке:
   - `terminal interaction mode changed ... next: AlternateScreenCapture` — проекция
     увидела `?1049h` и UI узнал о режиме;
   - `terminal keyboard ownership changed active=true` — гейт пустил;
   - `streaming keystrokes to foreground program` — клавиши реально кодируются и пишутся;
   - на Ctrl+C: `ctrl+c interrupt requested for foreground program`.
3. Если первая строка показывает НЕ AlternateScreenCapture (например,
   ClassicTerminalFallback) — проблема выше по потоку: прислать новый run.txt целиком.
4. Остальное: ресайз окна поверх vim/htop → полный размер; правый край без дрейфа;
   скролл vim вверх + целость истории; CPU-сравнение под нагрузкой TUI; красная
   подсветка отсутствующих команд в композере.

## Известные ограничения

- Мышь для TUI (mouse_reporting → vim visual-select) не форвардится — отдельная задача.
- Kitty keyboard protocol / modifyOtherKeys не парсим на входе; базовые CSI-1;{mod} покрывают
  основной сценарий.
- `warp_running_layout_active` теперь истинен и под alt-screen (футер running-command);
  визуально проверить на приемке.

## Заметки для следующей итерации

- Форвардинг мыши в alternate-screen (`?1000/?1002/?1006` уже трекаются в проекции).
- Рассмотреть kitty-протокол для программ, которые его запрашивают.
- Прогнать исторические валидаторы итераций 91–99 после стабилизации приемки.
