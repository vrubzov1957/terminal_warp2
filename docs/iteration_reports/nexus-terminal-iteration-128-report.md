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

### 8. Приемочный круг: презентация завершенных блоков, ресайз, нотификации

После живой приемки (задачи #7/#8) владелец зафиксировал три дефекта; все устранены по
модели Warp, сверенной по снапшоту исходников `.warp` (`crates/warp_tui/src/alt_screen_view.rs`,
`app/src/terminal/model/terminal_model.rs`: alt-screen — отдельная сетка, блоки пишут в свою
output-сетку, на `command_finished` Warp делает force `exit_alt_screen(true)` и никогда не
копирует TUI-буфер в транскрипт).

8.1. Замерший vim-интерфейс в завершенном блоке. Промежуточное решение (подмораживание
финального TUI-кадра как `AlternateScreenTail`) отклонено владельцем — убрано полностью.
Итоговый контракт `frame_for_completed_block`: завершенный блок содержит только primary-вывод
(до входа в alt + после выхода), crash-path (программа умерла, не выпустив экран) отдает
только пережитый carry-over и честно помечает вывод bounded вместо предъявления мертвого
интерфейса. Тесты: `completed_alternate_screen_block_keeps_only_primary_output_like_warp`,
`crashed_alternate_screen_freeze_drops_the_unreachable_tui_surface`.

8.2. Корень «желтых плашек» для TUI-блоков: advance() сворачивал alt-координаты (history=0)
в primary-якорь → `min_absolute_line` утаскивался к 0, freeze читал мусорный диапазон после
`?1049l`. Введен `BlockAnchor.alt_entry_absolute` (граница входа в TUI в primary-координатах,
фиксируется до swap), min/max обновляются только вне alt-screen.
Тест: `alternate_screen_damage_does_not_corrupt_the_block_anchor`.

8.3. Схлопывание блока лог-программы при ресайзе («81 older lines were dropped…»).
Корень: bump `geometry_epoch` инвалидировал якоря → `resolve_anchor_line` отдавал
консервативную потерю, блок сжимался до строки курсора. Решение по модели Warp (у них
контент блока живет в своей модели): `resize()` теперь (а) до reflow фиксирует еще
разрешимый диапазон блока в `ReflowCarryover`, (б) после reflow переякоривает активный блок
на курсор. Carry-over превюшится к каждому кадру блока до freeze/очистки жизненным циклом;
строки на курсоре сознательно не захватываются (in-flight строка переживает reflow под
переякоренным курсором). Тесты: `resize_preserves_streamed_output_of_running_block`,
`resize_between_log_phases_still_freezes_full_pre_tui_output`,
`resize_without_active_block_stays_loss_free_for_the_next_lifecycle`.

8.4. Футеры. Удалены уведомления «Live rendering attached after N earlier lines…» и чип
«Interactive alternate-screen session completed» (виртуальный и обычный футеры); поле
`TimelineVirtualBlock.live_gap_before` и `LiveSurfaceOutput.truncated_before` удалены как
мертвые. Оставшиеся retention-плашки переведены из `Palette::warning()` в muted — потеря
ретенции больше не выглядит ошибкой.

8.5. Нотификация завершения (#8). `desktop_completion_notification(+blocks: &[BlockRecord])`
собирает тело как Warp: команда — статус — компактный хвост последней непустой строки вывода
(`make run — finished with exit code 2: make: *** [run] Error 1`); фрагменты ограничены
120 символами (`compact_notification_preview`, схлопывание whitespace, '…'); без записи —
прежние фразы статуса. Файрится только при неактивном окне на переходе Running→терминал.
Тесты: `completion_notification_previews_command_and_last_output_line_like_warp`,
`completion_notification_without_output_keeps_the_status_phrase_only`,
`notification_preview_collapses_whitespace_and_is_bounded`,
`desktop_completion_notification_reports_nonzero_exit_without_record`.

8.6. Демонтаж временной диагностики клавиатуры: безусловный INFO
«foreground key handler invoked» удален (контракт подтвержден живой приемкой);
env-гейтнутый наблюдатель `NEXUS_KEY_TRACE=1` (workspace.rs) сохранен.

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
./scripts/cargo-nexus.sh test  --workspace --all-features                      → TOTAL passed=562 failed=0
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

Приемочный круг п. 8 — протокол repro для владельца:

1. `vim file`, поредактировать, `:wq` → блок vim НЕ содержит замершего интерфейса:
   только команда (и pre-TUI вывод, если был). Аналогично htop/less.
2. Программа, печатающая лог (например `ping` или цикл echo), при работающем процессе
   изменить размер окна в обе стороны → блок НЕ схлопывается, плашек «N older lines were
   dropped» / «Live rendering attached…» нет, все строки на месте и после завершения.
3. `make run` (падающий) при неактивном окне приложения → системная нотификация вида
   «make run — finished with exit code N: make: *** [run] Error 1»; успешная команда —
   «<команда> — completed successfully: <последняя строка>».
4. Ретенционные плашки (если вообще воспроизвести >100k строк) — приглушенного цвета,
   не желтые.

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
