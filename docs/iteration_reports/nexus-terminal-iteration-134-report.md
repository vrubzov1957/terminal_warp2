# Nexus Terminal — iteration 134 report

Status: **DONE** — все четыре пункта задания реализованы и проверены на нативном toolchain.
Входом был **частично выполненный, незакоммиченный стейджинг** предыдущего исполнителя (три файла
в индексе), который **не собирался**. Доведено до зелёных gate'ов, дописан недостающий край пункта 3,
обновлён рабочий документ и написаны тесты.

Дополнительно закрыты два остаточных дефекта по замечаниям заказчика — Copy активного блока и
нестабильный авто-скролл вверх при драге (см. §2.5).

Рабочий документ итерации: `docs/working/nexus-terminal-iteration-134-working.md`.

---

## 1. Baseline и роль входных материалов

- **Основной архив не передавался.** Источник истины — рабочее дерево
  `/Users/user/Dev/terminal_warp2` (ветка `main`, git HEAD `bea3638 fix(ui): stabilize timeline
  scroll position and selection hit-testing`).
- **Вход этой итерации:** сообщение заказчика из четырёх пунктов (скопировано дословно по смыслу в
  §1 рабочего документа) **и** незакоммиченная работа предыдущего исполнителя, лежавшая в индексе
  (`crates/nexus-ergonomics/src/lib.rs`, `crates/nexus-ui/src/actions.rs`,
  `crates/nexus-ui/src/pane.rs`, `docs/working/nexus-terminal-iteration-134-working.md`).
- **Роль референсов:** `/Users/user/Dev/warp` (доступен) и `~/.oh-my-zsh` (zsh 5.9) — как источник
  модели поведения для пункта 3 (menu-select в oh-my-zsh). Код оттуда не переносился.
- Прочих архивов в `incoming/` нет; вопроса о смешивании срезов не возникало.

### 1.1 Что именно было «не доделано» на входе

Предыдущий исполнитель оставил правку **в индексе, но в нерабочем состоянии**. Это не «мелкая
недоделка»: дерево вообще не компилировалось. Три конкретных дефекта устранены в этой итерации
(подробно — §3).

| # | Дефект стейджинга | Симптом | Правка |
|---|---|---|---|
| 1 | Дубликат метода `PaneView::timeline_selection_range` в `pane.rs` (точная копия уже существовавшего) | `error[E0592]: duplicate definitions with name timeline_selection_range` — `nexus-ui` не собирался ни как lib, ни как lib test | Удалён лишний экземпляр; сам метод после перехода `copy_block_actions` на `timeline_selection_range_for` стал мёртвым кодом и удалён целиком |
| 2 | 3 × `clippy::doc_markdown` в новых doc-комментариях (`ListState`, `IndentInline`, `AcceptSuggestion` без обратных кавычек) | `clippy … -- -D warnings` падал на `nexus-ui` | Добавлены обратные кавычки |
| 3 | `rustfmt` не применён | `cargo fmt --all -- --check` показывал diff в двух затронутых файлах (порядок импортов в тест-модуле, один перенос `assert!`) | Применён `cargo fmt --all`; изменения затронули только два файла итерации |

Дополнительно найден и закрыт **функциональный пробел пункта 3** (обработка токена `~`), см. §3.3.

---

## 2. Что сделано

### 2.1 Пункт 1 — Copy из контекстного меню блока копирует именно этот блок

`crates/nexus-ui/src/pane.rs`, `PaneView::copy_block_actions` + новая функция
`block_menu_copy_prefers_selection`.

**Причина.** Пункт меню «Copy» безусловно предпочитал выделение транскрипта:
`if !commands_only && self.timeline_selection_range().is_some() { return self.copy_timeline_selection(cx); }`.
Правая кнопка (`prepare_block_context_selection`) намеренно **не сбрасывает** `timeline_selection`
— она управляет только `selected_blocks`. Поэтому «залипшее» выделение от предыдущего драга
перехватывало Copy: копировалось не содержимое блока под курсором, а старое выделение (а если
выделение не пересекалось с блоком — срабатывал ранний `return false` без статуса, то есть
визуально «ничего не произошло»).

**Правка.** Выделение читается, только если оно реально **покрывает тот блок, на котором открыто
меню** (`selected_timeline_block_ids_for`), и только при успешном копировании. Во всех остальных
случаях — включая неуспех копирования выделения — происходит откат к содержимому блока
(`$ command\n{plain_output}`), без «тихого» `false`. Это ровно зафиксированное до реализации
решение (§6 рабочего документа).

Тест: `pane::tests::block_menu_copy_reads_the_selection_only_when_it_covers_the_context_block` —
выделение внутри первого блока: меню на первом блоке берёт выделение, меню на втором берёт второй
блок; отсутствие выделения и схлопнутое выделение не считаются выделением.

### 2.2 Пункт 2 — авто-скролл при драге выделения к краю

`crates/nexus-ui/src/pane.rs`: `timeline_drag_edge_step`, `track_timeline_drag_pointer`,
`arm_timeline_edge_autoscroll`, `run_timeline_autoscroll_tick`, `scroll_timeline_drag`,
`timeline_row_height`; константа `TIMELINE_AUTOSCROLL_TICK_MS = 16`.

**Причина.** Расширение выделения (`extend_timeline_selection_from_pointer`) только пересчитывало
фокус по позиции указателя и **не прокручивало список вообще** — это была чистая новая
функциональность, а не регрессия.

**Правка.** Пока кнопка зажата, последняя позиция указателя запоминается. Если указатель попадает в
«горячую зону» (40 px от верхней/нижней кромки вьюпорта `ListState`), запускается цикл-задача с
шагом 16 мс: `timeline_list.scroll_by(±step)` → пересчёт выделения по запомненной позиции →
`notify`. Скорость линейно растёт от 1 до 12 строк за тик по мере «продавливания» за кромку
(`timeline_drag_edge_step`). Цикл останавливается сам на любом из условий: отпущена кнопка,
указатель вышел из зоны, достигнут край содержимого (прокрутка не сдвинула offset). Идемпотентность
арминга обеспечивает флаг `timeline_autoscroll_active`, а владение задачей — `timeline_autoscroll_task`
(дроп отменяет цикл).

Геометрия хит-теста обновляется на следующем prepaint, поэтому выделение может отставать от
прокрутки на один кадр — ограниченно и самоисправляюще.

Тест: `pane::tests::timeline_drag_edge_step_tracks_viewport_edges_and_ramps_with_penetration` —
центр вьюпорта не скроллит; верхняя зона даёт отрицательный шаг ≥ 1 строки; глубоко за верхней
кромкой шаг сатурируется на 12 строках; нижняя зона даёт положительный шаг; вьюпорт без геометрии
(`Bounds::default()`) не скроллит.

**Ограничение.** Реализовано для **виртуального** таймлайна (по умолчанию). Legacy-таймлайн под
`NEXUS_LEGACY_TIMELINE` использует `ScrollHandle` и другой хит-тест
(`legacy_timeline_text_offset_at_position`); авто-скролл туда намеренно не добавлен — см. §5.

### 2.3 Пункт 3 — Tab: всплывающий список файлов/каталогов, обход подсказки, спуск в каталог, цикл по меню

Это самый крупный пункт; он затрагивает и UI (`nexus-ui`), и бэкенд подсказок (`nexus-ergonomics`).

**(а) Почему попап не появлялся.** Tab в композере сначала проходил через `accept_intent_tip`:
при включённом `intent_tip` (в пользовательском конфиге `enabled=true`, `accept_key="Tab"`) и
готовой Cactus-подсказке Tab вставлял команду подсказки и **не доходил** до
`open_completion_with_trigger`. Введён единый пайплайн `handle_tab_completion`, в который сведены
все три точки входа (capture-key в `handle_composer_key_down`, экшен `accept_suggestion`,
capture `capture_input_indent_inline`) — раньше они дублировали логику и могли расходиться.

**Приоритет:** токен, который является путём/каталогом, **всегда** обыгрывает подсказку Cactus —
`tab_token_targets_path_or_directory` (содержит `/`, начинается с `.` или `~`, либо имя каталога в
локальном cwd, подтверждённое одним `stat`). Набранный `./`, `src/` или имя каталога — это явный
запрос файлового меню, и видимая подсказка не должна его перехватывать. Для обычного текста
поведение Tab исторически прежнее (принимает подсказку).

**(б) Алгоритм выбора (Warp / oh-my-zsh menu-select).**
- один уцелевший кандидат при Tab → принимается автоматически, без меню из одной строки
  (`apply_completion_batch`, `accept_single_tab_completion`);
- принятый **каталог** → автоматический повторный запрос уже внутри каталога, то есть меню
  показывает его содержимое; глубина спуска ограничена `MAX_TAB_COMPLETION_DESCEND_DEPTH = 8`
  (защита от циклов по symlink-ссылкам);
- Tab в открытом меню Completion/Files — **цикл** вперёд (`cycle_or_accept_overlay` →
  `picker_next`), Enter — принять; в History/Commands/Skills Tab остаётся «принять», как было;
- Esc — откат драфта (существующее поведение). Подсказка в футере меню обновлена на
  «Tab/↑↓ cycle · Enter inserts · Esc restores draft».

**(в) Бэкенд подсказок** (`crates/nexus-ergonomics/src/lib.rs`). Исправлены две функции, из-за
которых Tab на уже набранном каталоге давал **пустое** меню:
- `path_search_root` — спуск внутрь каталога только когда токен оканчивается разделителем
  (`src/`) или является чистым каталогом (``, `.`, `..`, `~`). Раньше `Path::file_name("src/")`
  давал `"src"`, и содержимое каталога фильтровалось по имени `src` → пусто;
- `file_name_prefix` — теперь берётся всё, что после последнего разделителя; чистые каталоги
  (`.`, `..`, `~`) не дают префикса.

**(г) Закрытый пробел: токен `~`.** Новый код объявил `~` «чистым каталогом» в
`path_search_root`, но два соседних места оставались несогласованными, и Tab на голом `~` давал
пустой список:
- `path_search_root` раскрывал `~` как `home.join("~")` = `<home>/~` (несуществующий путь) —
  теперь голый `~` раскрывается в сам домашний каталог, а `~/rest` — в `home/rest`;
- `file_name_prefix("~")` возвращал префикс `"~"` — теперь `""`;
- `typed_directory_prefix("~")` возвращал `""` (вставка теряла `~/`) — теперь возвращает `~/`,
  так что принятый потомок вставляется как `~/child`.

Тесты: `tests::tab_completion_lists_entries_for_dot_slash_and_bare_directory_tokens` (tempdir:
`./` перечисляет записи, каталоги с `/`; голое имя каталога дополняется до самого каталога;
`alpha-dir/` открывает содержимое) и новый
`tests::directory_reference_tokens_normalize_their_typed_prefix` (префиксы `file_name_prefix` /
`typed_directory_prefix` и раскрытие `~` / `~/`).

### 2.4 Пункт 4 — cmd/ctrl+c: снять выделение → очистить ввод

`crates/nexus-ui/src/actions.rs` (биндинги) и `crates/nexus-ui/src/pane.rs`
(`prompt_copy_or_clear`, `clear_prompt_selection`, `capture_input_copy`, `handle_timeline_key_down`).

**Причины нестабильности (все три):**
1. `cmd-c` вообще **не был привязан** к очистке — на macOS он проваливался в `InputState::Copy`
   (глубина 1, контекст `Input`), который ничего не очищает;
2. гонка глубин: `NexusTimelineSelection && Input` (глубина 2) и `NexusPrompt && Input`
   (глубина 2) претендовали на одну и ту же комбинацию при выделении мышью → срабатывало то одно,
   то другое;
3. `clear_prompt_input` выходил досрочно через `copy_preferred_content` на «залипших»
   `selected_blocks`/`timeline_selection` — копировал и **не** очищал ни ввод, ни выделение.

**Правка — единый контракт** `prompt_copy_or_clear`:
1. открытый оверлей — закрывается первым;
2. любое видимое выделение (текст композера / текст таймлайна / выбранные блоки) — сначала
   копируется (сохраняем прежний контракт буфера обмена), затем **сбрасывается**; статус
   подсказывает, что второе нажатие очистит драфт;
3. при отсутствии выделения — очищается сам драфт.

Биндинги: `cmd-c` добавлен в `NexusPrompt`, `NexusPrompt && Input`, `NexusOverlay`,
`NexusOverlay && Input`; конфликтующие `cmd-c`/`ctrl-c` копии из `NexusTimelineSelection && Input`
удалены. Вне композера (фокус на таймлайне/блоке) старое поведение копирования сохранено
(`NexusTimelineSelection` глубины 1 + `handle_timeline_key_down`), и оно тоже теперь сбрасывает
выделение после копирования — чтобы нажатие не «залипало».

---

### 2.5 Доработка по замечаниям заказчика (follow-up)

После приёмки заказчик сообщил два остаточных дефекта; оба разобраны и устранены.

**(а) Copy активного блока всё ещё копировал только команду, без вывода.**

Корневая причина — **источник данных**. Вывод **запущенного** блока живёт в живом терминальном
surface (`terminal_surface_frame`), а не в `BlockRecord::output`: последнее поле
(`crates/nexus-terminal/src/projection.rs`, `freeze_completed_output`) становится неизменяемым
**только когда семантический жизненный цикл завершает блок**. Рендерер это учитывает
(`refresh_virtual_block_output` берёт `live_surface_output(block)` для `block.is_running()`), а
`copy_block_actions` читал `block.plain_output()` напрямую — то есть для активного блока (в т.ч.
`RunningUnconfirmed`, если shell-интеграция не прислала маркер завершения) вывод пуст, и
копировалось `$ command`.

Исправление: добавлен `PaneView::effective_block_output` — тот же выбор источника, что у
рендерера (live surface для запущенного блока, иначе `plain_output()`), и `copy_block_actions`
использует его. Теперь Copy согласован с выделением по транскрипту, которое уже читало live-вывод
через виртуальную модель.

**(б) Авто-скролл вверх при драге: «то не идёт, то рывками» (вниз — нормально).**

Корневая причина — **арифметика `ListState::scroll_by` относительно хвостового сентинела**. Таймлайн
использует `ListAlignment::Bottom` с tail-follow (`logical_scroll_top == None`). В этом режиме
`logical_scroll_top()` возвращает **end-сентинел** `{item_count, 0}`, пиксельная позиция которого —
**низ контента**, а не верх вьюпорта. `scroll_by` считает относительно неё, поэтому шаг вверх
применялся к неверному началу отсчёта (ошибка ровно на высоту вьюпорта): список либо возвращался к
хвосту (layout сбрасывал `logical_scroll_top` в `None`, т.к. контента ниже не хватало заполнить
экран) — «не идёт», — либо прыгал — «рывками». Вниз это незаметно: `scroll_by(+step)` и так
упирается в хвост.

Исправление: перед шагом вверх из сентинела список **распинивается** — `timeline_drag_scroll_anchor`
строит явный `ListOffset { first_visible, offset_in_item }` по геометрии предыдущего кадра
(`last_visible_range().start` + `painted_bounds_for_item`, `viewport.origin.y - item_top`), и
`scroll_to(anchor)` записывает ровно тот вид, который уже отрисован (визуально no-op). После этого
`scroll_by` ведёт себя как для явно прокрученного списка — плавно и пропорционально шагу. Добавлено
корректное определение верхней границы контента (`drag_scroll_reached_top`), чтобы цикл
останавливался на первой строке, а не тикал впустую.

Вынесены чистые функции `drag_scroll_offset_in_first_visible_item` и `drag_scroll_reached_top`
(тест `pane::tests::drag_scroll_anchor_and_top_edge_match_the_painted_geometry`); сама пиксельная
арифметика требует измеренных высот (окна), поэтому проверяется на целевой машине.

---

## 3. Нативные проверки

Toolchain: rustup **1.97.1** (`rust-toolchain.toml`), target `aarch64-apple-darwin`. Все gate'ы
прогнаны через `NEXUS_REAL_CARGO=$HOME/.rustup/toolchains/1.97.1-…/bin/cargo`
(Homebrew cargo 1.98.x игнорирует `rust-toolchain.toml` и сообщает лишние lints — см. note в
`.llm/project.json`). Дополнительно всё прогонялось и на 1.98.1: результат тот же.

| Команда | Результат |
|---|---|
| `cargo fmt --all -- --check` | **PASS** (пустой вывод) |
| `cargo-nexus.sh check --workspace --all-targets --all-features` | **PASS** |
| `cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** |
| `cargo-nexus.sh test -p nexus-ergonomics` | **PASS** — 30 passed, 0 failed |
| `cargo-nexus.sh test --workspace --all-features` | **PASS** — 672 passed, 0 failed; doc-tests ok |
| `cargo-nexus.sh build -p nexus-app --release` | **PASS** — `Finished release profile in 4m22s` |

Gate'ы на нетронутом baseline уже были зелёными (наследие итерации 133, §3 того отчёта), поэтому
любое падение здесь относилось бы именно к правкам 134 — так и случилось с дубликатом метода,
doc_markdown и fmt (§1.1).

Добавленные тесты:

- `pane::tests::block_menu_copy_reads_the_selection_only_when_it_covers_the_context_block`
- `pane::tests::timeline_drag_edge_step_tracks_viewport_edges_and_ramps_with_penetration`
- `pane::tests::drag_scroll_anchor_and_top_edge_match_the_painted_geometry` (follow-up §2.5б)
- `tests::tab_completion_lists_entries_for_dot_slash_and_bare_directory_tokens` (nexus-ergonomics)
- `tests::directory_reference_tokens_normalize_their_typed_prefix` (nexus-ergonomics, новый в этой итерации)

---

## 4. Ограничения и что перепроверить на целевой машине

1. **GUI не проверен headless.** Появление попапа по Tab, цикл по меню, авто-спуск в каталог,
   авто-скролл при драге у кромки, поведение cmd/ctrl+c — проверены компиляцией и юнит-тестами,
   но не визуальным прогоном на живом окне. Это главный оставшийся риск.
2. **Авто-скролл только для виртуального таймлайна.** Legacy-путь (`NEXUS_LEGACY_TIMELINE`,
   включается переменной окружения) авто-скролл не получил: он использует `ScrollHandle` и
   отдельный хит-тест. Включать его без явной необходимости не рекомендуется.
3. **Авто-спуск в каталог ограничен глубиной 8** и срабатывает только при одном уцелевшем
   кандидате и пустом фильтре в попапе. Каталог-цикл через symlink безопасен (упрётся в лимит),
   но пользователь получит меню на 8 уровней вглубь — при необходимости лимит поднять/опустить.
4. **`apply_completion_batch` шлёт запрос с `deadline = 250 ms`** — на очень больших каталогах
   fs-батч может не уложиться; в этом случае (как и раньше) происходит откат к Files-попапу.
   Наблюдать на реальном большом каталоге.
5. **`~user` (домашний каталог другого пользователя) не поддерживается** — как и до итерации;
   поддержаны `~`, `~/…`. Это осознанно вне области задания.
6. **Клипборд-контракт пункта 4 сохранён**: первое cmd/ctrl+c с выделением **кладёт выделение в
   буфер** и снимает его, второе — очищает драфт. Это зафиксированное решение; если заказчик ждёт
   «первое нажатие всегда очищает», поведение придётся менять (сейчас не теряется возможность
   скопировать выделение с клавиатуры).
7. **Copy активного блока (§2.5а) читает live-surface только для запущенного блока** — ровно так
   же, как рендерер. Если блок помечен завершённым, но вывод ещё не «заморожен» в
   `BlockRecord::output` (узкое окно между маркером завершения и проекцией), Copy в этот кадр
   может отдать команду без вывода. Проверить на живом окне: правый клик по только что
   завершённой команде.
8. **Авто-скролл вверх (§2.5б) требует геометрии предыдущего кадра** (`last_visible_range` +
   `painted_bounds_for_item`). Если кадр ещё ни разу не отрисован (список только что появился),
   распинивание сентинела не сработает и шаг вверх пропустится до первого paint — на практике
   драг начинается после отрисовки, поэтому риск теоретический. Пиксельную арифметику
   (`scroll_by` от явного `ListOffset`) юнит-тестом без окна не проверить: `ListState` измеряет
   высоты только при prepaint — подтвердить на целевой машине.

---

## 5. Изменённые файлы

**Функциональность итерации:**

- `crates/nexus-ui/src/pane.rs` — пункты 1, 2, 4 и UI-часть пункта 3:
  `copy_block_actions` + `block_menu_copy_prefers_selection`; авто-скролл
  (`timeline_drag_edge_step`, `track_timeline_drag_pointer`, `arm_timeline_edge_autoscroll`,
  `run_timeline_autoscroll_tick`, `scroll_timeline_drag`, `timeline_row_height`,
  `TIMELINE_AUTOSCROLL_TICK_MS`); Tab-пайплайн (`handle_tab_completion`,
  `tab_token_targets_path_or_directory`, `apply_completion_batch`, `accept_single_tab_completion`,
  `reopen_tab_completion_inside_directory`, `cycle_or_accept_overlay`, `cycle_picker`,
  `TabCompletionIntent`, `MAX_TAB_COMPLETION_DESCEND_DEPTH`); cmd/ctrl+c (`prompt_copy_or_clear`,
  `clear_prompt_selection`, `capture_input_copy`, `handle_timeline_key_down`); удалён мёртвый
  `timeline_selection_range`; 3 новых теста
- `crates/nexus-ui/src/pane.rs` (**follow-up §2.5**) — `effective_block_output` (Copy активного блока
  читает live-вывод); распинивание хвостового сентинела перед шагом вверх
  (`timeline_drag_scroll_anchor`, `drag_scroll_offset_in_first_visible_item`, `drag_scroll_reached_top`)
- `crates/nexus-ui/src/actions.rs` — экшен `PickerCycle`; биндинги `cmd-c` в prompt/overlay
  контекстах; `tab → PickerCycle` вместо `PickerAccept` в overlay; удалены конфликтующие
  `cmd-c`/`ctrl-c` из `NexusTimelineSelection && Input`
- `crates/nexus-ergonomics/src/lib.rs` — `path_search_root` (спуск только по разделителю/чистому
  каталогу; корректное раскрытие `~`), `file_name_prefix`, `typed_directory_prefix`; 2 новых теста

**Рабочие материалы:**

- `docs/working/nexus-terminal-iteration-134-working.md` — создан предыдущим исполнителем,
  обновлён здесь (таблица статуса, раздел «Finishing pass»)
- `docs/iteration_reports/nexus-terminal-iteration-134-report.md` — этот отчёт

Итого по коду: 3 файла, +824 / −93 строк (без учёта рабочего документа и отчёта).
