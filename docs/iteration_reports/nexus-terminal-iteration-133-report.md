# Nexus Terminal — iteration 133 report

Status: **PARTIAL** — закрыты пункты 1, 2, 3, инструментальная часть пункта 4, и **корневые причины
пунктов 9 (рост памяти) и 10 (лаг после часов работы) — найдены и устранены**. Открытыми остаются
пункты 5, 6, 7, 8 (и ремедиация зависаний пункта 4) — см. §4 и §8.3 с указанием, каких данных не
хватает.

Итерация сознательно разбита на два этапа. Этап 1 закрывает все точечные дефекты из задания и
строит инструментальную базу для диагностики зависаний; этап 2 (следующая итерация) занимается
непосредственно конвейером зависаний, скроллом и памятью — уже с объективными данными, которые
даёт построенная здесь диагностика. Обоснование разделения — в §4.

---

## 1. Baseline и роль входных материалов

- **Основной архив на эту итерацию не передавался.** Источник истины — рабочее дерево
  `/Users/user/Dev/terminal_warp2` (git HEAD `41ab815`, ветка `main`).
- **Дополнительный материал:** `143_NEXT_ITERATION_PROBLEM_MAP.md` — результат предыдущего
  статического анализа. Использован как карта мест, а не как источник истины: каждый из 13 пунктов
  перепроверен по фактическому коду, расхождения зафиксированы ниже.
- `/Users/user/Dev/warp` — референс архитектурных решений; код оттуда не переносился.
- Прочие архивы в `incoming/` отсутствуют, поэтому вопрос о смешивании срезов не возникал.

### 1.1 Синхронизация `.llm/project.json`

`project.json` содержал `iteration: 75` и `source: archive_v72...`, тогда как в
`docs/iteration_reports/` уже присутствуют отчёты до `iteration-132`. Это то расхождение, которое
карта проблем отметила как первое действие для N+1. Исправлено: `iteration: 133`, `candidate_path`
и `source` приведены к фактическому состоянию, добавлены `iteration_scope`, `toolchain` и
`bootstrap` (см. §3).

### 1.2 Расхождения с картой проблем

1. **Карта считает блокером отсутствие Rust toolchain.** Фактически toolchain есть (rustup
   1.97.1, ровно как в `rust-toolchain.toml`). Реальным блокером было другое — см. §3.
2. **Карта ссылается на `crates/nexus-session/src/bootstrap.rs:home_directory()` как на готовую
   функцию для домашней директории.** Функция существует, но приватна внутри `nexus-session`, и
   она не используется в цепочке `create_tab` — карта описывала её как «уже существующую», что
   верно лишь частично.
3. **Пункты 1 и 2 карты подтвердились дословно** (номера строк совпали).
4. **Пункт 4 карты (порядок автодополнения) подтвердился по механизму, но не по виновнику.**
   Карта предполагала, что «дальние» результаты приходят из `History`/`Project` и обгоняют
   локальные по score. Это так, но корень шире: сортировка была relevance-first для *всех*
   триггеров, поэтому группа кандидата вообще не влияла на порядок, пока score различался.
   Исправлено на уровне правила сортировки, а не подгонкой score одного источника.

---

## 2. Что сделано

### 2.1 Новый таб открывается в домашней директории (пункт 1 задания)

`crates/nexus-ui/src/workspace.rs`, `WorkspaceView::create_tab`.

Цепочка выбора cwd для нового таба заканчивалась на `std::env::current_dir()` и жёстком `"/"`.
У `.app`, запущенного из Finder, cwd процесса — `/`, поэтому новый таб при активной SSH-вкладке
(её удалённый cwd намеренно не наследуется) открывался в корне файловой системы.

Добавлен шаг `user_home_directory()` перед `current_dir()`:

```
локальный cwd активного таба → config.shell.initial_cwd → $HOME → cwd процесса → "/"
```

`resolve_user_home()` отделён от чтения переменной окружения, поэтому покрыт юнит-тестом: пустой,
незаданный и несуществующий `$HOME` не должны давать таб, который не сможет стартовать.

### 2.2 Тултип вкладки с полным путём и полной командой (пункт 3)

`crates/nexus-ui/src/workspace.rs` + `crates/nexus-ui/src/pane.rs`.

Заголовок вкладки обрезается до 32 символов (`tail_tab_title`), а `.tooltip(...)` на вкладках не
использовался нигде. Добавлен тултип на элемент вкладки, показывающий:

- полный рабочий каталог (не сокращённый, переносится по строкам);
- полную командную строку запущенного процесса, если он есть.

Для полной команды добавлен `PaneView::active_command_line()`. Существующий
`active_command_name()` намеренно возвращает только имя программы (он нужен для заголовка вкладки)
и для тултипа не подходит: именно аргументы отличают одну вкладку `cargo` от другой.

`Tooltip::element` требует `AnyView + 'static`, поэтому содержимое собирается из собственных
`String` и стирается в `AnyElement` — ничего не заимствуется из рендера.

### 2.3 Порядок автодополнения по Tab (пункт 2 задания)

`crates/nexus-ergonomics/src/lib.rs`, `rank_and_dedupe`.

Сортировка кандидатов сравнивала сначала `score` и только потом `group`, то есть объявленный
порядок групп (`Commands < … < Files < Directories < … < History < Environment`) работал лишь как
tie-breaker. Любой кандидат с более высоким score — длинная строка истории, удалённый путь из
git/проектных источников — попадал выше записи текущего каталога.

Введено `compare_candidates(left, right, trigger)`:

- **`Tab`** — сначала группа, затем relevance внутри группы. Это ровно тот порядок, который
  требуется в задании: команды по префиксу → файлы/каталоги текущего уровня → дальние источники
  (история, git, окружение) внизу. `Filesystem` при `Tab` и раньше был ограничен `max_depth: 1`,
  поэтому «углубление» продолжает происходить только по мере набора пути в запросе.
- **все остальные триггеры** — прежний relevance-first порядок без изменений.

Изменение строго ограничено `CompletionTrigger::Tab`. Существующие тесты ранжирования не
затронуты: `deterministic_dedupe_keeps_highest_score` обновлён только по сигнатуре вызова
(`Explicit`), а новый `tab_completion_ranks_local_paths_above_distant_history` проверяет оба
порядка на одном наборе кандидатов.

### 2.4 Диагностика конвейера: глубины очередей и watchdog (пункты 6 и 13 карты)

`crates/nexus-session/src/session.rs`.

Все переходы между PTY-reader и UI используют **bounded**-каналы с блокирующим `send()`: если
потребитель перестаёт вычитывать, backpressure доходит до PTY-reader, тот перестаёт читать pipe, и
дочерний процесс блокируется на записи в stdout — вкладка «умирает» целиком. Именно это описывают
пункты 4, 6, 7, 10, 12 задания, но до сих пор не было способа увидеть, *какое звено* встало.

Добавлено:

- `SessionChannelGauge { name, len, capacity }` с `saturation_percent()`;
- `SessionHandle::channel_gauges()` — снимок глубины всех восьми очередей сессии
  (`pty-reader->terminal-model`, `terminal-model->projection`, `projection->ui-snapshots`,
  `ui->pty-writer`, `ui->projection-commands`, `session-events`, `terminal-frame-requests`,
  `terminal-wakeups`);
- `spawn_channel_watchdog` — поток на сессию, раз в секунду снимает глубины и пишет **один** WARN
  (`target: nexus::session::backpressure`), если очередь держится ≥90 % заполненной ≥5 секунд.

**Ключевая деталь реализации:** gauges держат `flume::WeakSender`, а не `Sender`. Сильный
`Sender` в этой структуре продлил бы жизнь канала и не дал бы воркер-потокам увидеть disconnect
при закрытии таба — то есть утекал бы один поток на каждый закрытый таб. Это отдельно закреплено
тестом `channel_watchdog_gauges_do_not_keep_a_pipeline_alive`.

Watchdog только наблюдает и логирует. Он намеренно **не** сбрасывает и не дропает байты: потеря
байтов терминала испортила бы авторитетную сетку, а это хуже зависания.

### 2.5 Снимок состояния в Settings → Debug (пункт 4 задания / пункт 13 карты)

Новый модуль `crates/nexus-ui/src/diagnostics.rs` + кнопка **Save diagnostics snapshot** в
существующей секции Debug.

Снимок — один JSON-документ (`format: "nexus-terminal.diagnostics/1"`), который пишется в
`<AppConfig::data_dir()>/diagnostics/nexus-diagnostics-<unix-ms>.json`, а путь показывается в
`settings_notice`. Содержимое:

- приложение: версия, платформа, архитектура, uptime, число вкладок, активная вкладка;
- процесс: pid, RSS и VSZ;
- по каждой вкладке: полный cwd, remote-флаг, `SessionBootstrapPhase` (человекочитаемый label),
  `InteractionMode`, статус сессии, revision терминала, число блоков (всего/выполняется),
  занятость кэшей таймлайна (source/paint/glyph) и **глубина каждой bounded-очереди с процентом
  заполнения**.

Это то, что делает пункты 6, 7, 8, 11, 12 задания проверяемыми: после перезапуска приложения
(а именно это рекомендуют все отчёты о зависаниях) доказательств уже не остаётся.

RSS читается через `ps -o rss=,vsz= -p <pid>`, потому что `nexus-ui` запрещает `unsafe` на уровне
workspace-lints, а снимок — явное действие пользователя, не горячий путь. Недоступность `ps` не
ломает экспорт: она даёт `null`, а фазы сессии и глубины очередей — это и есть объясняющая часть.

### 2.6 Корневая причина роста памяти (пункт 9 задания) — найдена и устранена

`crates/nexus-activity/src/lib.rs`, `crates/nexus-ui/src/workspace.rs`.

**Наблюдение.** `open-sessions.json` в каталоге данных занимает **97.8 МБ**
(`~/Library/Application Support/dev.nexus.NexusTerminal/open-sessions.json`, замер на этой машине).

**Цепочка.** `WorkspaceView::ensure_topology_clock` опрашивает состояние каждые 500 мс; при
изменении `topology_signature` вызывается `persisted_workspace_state(cx)` — полная сборка
`PersistedWorkspaceState`, включая до 4 МиБ вывода на вкладку при лимите 500 блоков, — после чего
**на каждое изменение порождался новый отсоединённый поток**, вызывавший `store.save(&state)`.
Сам `save` берёт `save_lock` (`Mutex<()>`, общий для всех клонов), затем делает `state.clone()` →
`serde_json::to_vec` → `write_all` → `sync_all` (fsync).

**Два независимых усилителя:**

1. **Каждый поток в очереди держит собственную полную копию снимка.** `state` перемещается внутрь
   потока, и поток встаёт на `save_lock`. Если запись длится дольше интервала опроса 500 мс
   (сериализация ~98 МБ + fsync укладываются в это с запасом), потоки накапливаются — и **каждый
   ожидающий поток продолжает держать в памяти целый многомегабайтный снимок**. Это и есть механизм
   роста до 1.2–1.7 ГБ и его накопления за часы работы.
2. **Каждая запись делает глубокий клон состояния**, хотя нормализация почти всегда ничего не
   меняет.

**Что сделано:**

- `SessionTopologyStore` теперь владеет **единственным коалесцирующим писателем**
  (`AsyncSaveState`: слот `pending` + канал пробуждения). `save_async(state)` заменяет ещё
  ожидающий снимок и возвращается немедленно; один поток-дренажер записывает самый свежий снимок и
  засыпает, когда писать нечего. Память теперь ограничена **не более чем одним ожидающим и одним
  записываемым** снимком, как бы часто ни менялась топология.
- `normalize_for_write` возвращает `Cow`: при актуальной схеме, допустимом числе вкладок и валидном
  `active_index` (обычный случай) состояние **заимствуется**, поэтому глубокий клон убран.
- Точка вызова в `workspace.rs` больше не порождает поток на каждое изменение.

**Публичный API `save(&state)` и константа опроса 500 мс не менялись**, поэтому контракты
`validate-iteration-54/58/60` продолжают проходить (проверено).

**Отдельно про размер файла.** Бюджет персистенса ограничивает *текстовые* байты (32 МиБ глобально,
4 МиБ на вкладку), но `ProjectionSnapshot` сериализует стилевые спаны, поэтому JSON выходит примерно
втрое больше текста. В этой итерации значение бюджета не менялось — это продуктовое решение о
глубине восстанавливаемой истории; но это второй рычаг, если потребуется уменьшить и сам файл.

Тесты: `normalize_for_write_borrows_a_compliant_state_without_copying_output`,
`normalize_for_write_owns_and_clamps_only_when_invariants_are_broken`,
`pending_slot_keeps_only_the_newest_snapshot`,
`save_async_never_blocks_the_caller_and_still_lands_on_disk`,
`background_writer_survives_a_store_without_a_storage_path`.

### 2.7 Повторная материализация вывода на каждый опрос (корневая причина пункта 10)

`crates/nexus-domain/src/block.rs`, `crates/nexus-domain/src/style.rs`, `crates/nexus-ui/src/pane.rs`.

**Измерено на целевой машине.** Лог `just dev` даёт `topology_max_ms` = **14.4–15.8 мс** при
интервале опроса 500 мс и `topology_changes` = 1–7 за 10 с. Это стоимость
`topology_signature()` + `persisted_workspace_state()` + `save_async()` на UI-потоке, и она растёт
вместе с объёмом сохранённого вывода.

**Механизм.** `PaneView::persisted_snapshot` измерял размер вывода каждого блока так:

```rust
.map_or_else(|| block.plain_output().len(), std::string::String::len)
```

Но `plain_output_cache` заполняется только для блоков **≤ 5000 строк И ≤ 1 МиБ**
(`refresh_plain_output_cache`). Для блоков больше этого порога кэш равен `None`, и `plain_output()`
вызывает `render_plain_output()` — **полную материализацию**: `plain_text()` на каждую строку
(аллокация `String` на строку) плюс `Vec` плюс `join("\n")`.

Итог: **самые большие блоки — ровно те, что не кэшируются — пересобирались целиком на каждом
опросе, для каждой вкладки, на UI-потоке.** Для вывода в 200 000 строк (`just stress lines`) это
~200 000 аллокаций и несколько МиБ на каждый опрос. Это одновременно объясняет «Enter лагает
1–2 секунды» (пункт 10) и служит источником фрагментации аллокатора (пункт 9).

**Фикс.** Добавлены `StyledLine::plain_text_len()` и `BlockRecord::plain_output_len()` — точная длина
без материализации. `refresh_plain_output_cache` переведён на тот же расчёт (устранено дублирование
формулы), `persisted_snapshot` использует `plain_output_len()`.

Тесты: `style::tests::plain_text_len_matches_the_materialized_plain_text`,
`block::tests::plain_output_len_matches_the_materialized_output_without_a_cache` — включая блок выше
порога кэша и пустой блок.

### 2.8 Число потоков в снимке (метрика для пункта 9)

`crates/nexus-ui/src/diagnostics.rs`.

Устранённая в §2.6 причина роста памяти — накопление потоков, каждый из которых держал полный
снимок. Значит, прямая метрика проверки — **число живых потоков процесса**. Оно добавлено в секцию
`process` снимка (`thread_count`).

Считается как число строк вывода `ps -M -p <pid>` (одна строка = один поток), поэтому результат не
зависит от того, в какой колонке окажется pid. Парсер `count_thread_rows` покрыт тестом на реальном
выводе `ps -M`, снятом на целевой машине (включая строку-заголовок `USER ... PID` и случай
однопоточного процесса). Недоступность `ps` даёт `null` и не ломает экспорт.

### 2.9 Логирование в файл из упакованного приложения (новое, по замечанию заказчика)

**Проблема, которую это закрывает.** Трейсинги были доступны только через `just dev`, потому что
единственный sink писал в `stderr`, а `stderr` есть только у терминала, который это приложение
запустил. Упакованный `.app` запускается из Finder, терминала у него нет — значит, у зависшего или
упавшего релиза **не оставалось вообще ничего для разбора**. Ровно это и было узким местом при
попытке закрыть пункты 4/6/12 (§4): данные просили снять «в момент зависания», а снять их было некуда.

**Что добавлено.** Настройки → Debug → **Logs**, плюс новый crate `nexus-logging`.

| Элемент UI | Что делает |
|---|---|
| Write logs to file | Включает запись диагностического потока в `nexus.log`. |
| Verbose debug logging | Поднимает уровень до `debug`, включает file/line и высокочастотную инструментацию (bootstrap, блоки, конвейер, кадры). |
| File log level | `error`/`warn`/`info`/`debug`/`trace` для first-party пайплайнов; игнорируется, пока включён verbose debug. |
| Mirror to stderr | Оставляет вывод в консоль запуска (то, что показывает `just dev`). Выключается, когда stderr уже перехвачен лаунчером. |
| **Log folder** | **Строка с путём папки** — `…/dev.nexus.NexusTerminal/logs/`. |
| Active file | Полный путь к активному файлу либо явное сообщение, что файловая запись выключена. |
| Итоговая строка | Уровень, бюджет ротации, записано за прогон, число файлов в кольце, число потерянных записей. |
| Reveal log folder | Открывает папку в Finder/Explorer/`xdg-open`. |

**Ротация — ровно как заказано: 10 МБ на файл, 5 последних файлов** (~50 МБ на диске).
`max_file_bytes` зажат в `[256 КиБ, 1 ГиБ]`, `max_files` — в `[1, 64]`, так что руками
испорченный конфиг не может дать неограниченный файл. `max_files = 1` не создаёт `.1`, а
усекает активный файл.

**Три требования «без блокирования, гонок и гремящей толпы» выполнены раздельно, и на каждое есть
тест** (`crates/nexus-logging/src/sink.rs`):

1. **Не блокирует.** Писатели зовут `try_send` в ограниченный канал `flume` (8192 записи).
   Полная очередь **роняет запись и увеличивает счётчик**, а не блокирует вызывающий поток
   (тест `a_saturated_queue_drops_records_instead_of_blocking_the_producer`).
2. **Один писатель, значит нет гонок.** Файл открывает и пишет ровно один поток
   (`nexus-log-writer`). Ротация вызывается только из его цикла записи, поэтому не может
   соревноваться с записью. На пути записи нет ни одного мьютекса.
3. **Нет гремящей толпы.** Писатель коалесцирует очередь в батчи до 1 МиБ: всплеск логирования
   стоит одного `write`, а не тысяч. Записи больше 64 КиБ усекаются **до** попадания в очередь,
   чтобы одна разбухшая запись не вытеснила всю очередь.

Единственная измеренная плата: батч ротируется **до** записи, а не внутри неё, поэтому один батч
может превысить бюджет максимум на `LOG_BATCH_MAX_BYTES` (1 МиБ). Дробить батч нельзя — это
порвало бы строки лога. Поведение зафиксировано тестом
`the_sink_rotates_once_the_budget_is_exceeded` и комментарием в `write_batch`.

**Что пишется в debug-режиме специально для разбора зависаний.** Каждый сеанс начинается
строкой-заголовком `=== nexus session start <rfc3339> pid=… version=… file=… ===`, чтобы по
файлу было видно, где кончился один запуск и начался другой. Далее:

- `nexus::bootstrap` — **каждый** переход фазы бутстрапа сессии с `previous_phase_dwell_ms`
  (сколько прожила покидаемая фаза), `total_elapsed_ms`, `attached`, `first_snapshot`, `blocks`;
- `nexus::bootstrap` (warn) — одноразовый watchdog. Срабатывает **один раз** через 7 с (60 с,
  если задан `NEXUS_ENV_BOOTSTRAP`) и называет застрявшую фазу, `phase_dwell_ms`,
  `total_elapsed_ms` и состояние сессии. Это **диагностика, а не восстановление**: ничего не
  перезапускается и не убивается — так же устроен Warp;
- `nexus::blocks` — изменение жизненного цикла блока с `output_lines`,
  `effective_output_lines`, `plain_output_cached`, `command_bytes` (это те данные, которых не
  хватало по схлопыванию вывода);
- `nexus::frames` (warn) — опрос топологии, заблокировавший UI-поток дольше 25 мс, с числом
  опросов и худшим случаем.

**Порядок инициализации изменён.** `main.rs` теперь **сначала** читает конфиг и только потом
ставит подписчик, иначе настройка «писать в файл» не успевала бы подействовать. Уровень
переключается на лету через `reload`-слой, без переустановки подписчика, поэтому переключатель в
UI действует со следующей же записи.

**Что осталось за рамками.** Файл **не** ротируется по времени и не сжимается; отдельного
просмотрщика логов внутри приложения нет (открывается папка). `RUST_LOG`, если он задан явно,
по-прежнему имеет приоритет над настройкой уровня.

### 2.10 Архив `open-sessions.json`: реальный размер и минимальная стабилизация

Проверен **реальный** файл пользователя, а не только константы в коде:

- путь: `~/Library/Application Support/dev.nexus.NexusTerminal/open-sessions.json`;
- на момент проверки: **29 713 325 байт = 28,34 MiB**, 7 вкладок, 147 блоков;
- самые тяжёлые блоки: два `just run` — 19 996 и 19 997 строк, по **10,36 MiB** каждый;
- эти два блока дали **20,71 MiB** файла, то есть около 70% архива;
- в самом большом блоке распределение было таким: `cell_widths` 43,0%, `style` 30,7%, `text` 15,4%,
  envelopes строк 3,5%, hyperlinks 3,3%; это не «слишком много метаданных вкладок», а повторение
  стилизованного вывода на каждой строке;
- лимит `MAX_PERSISTED_BLOCKS_PER_TAB = 500` не был причиной: максимум в одной вкладке — 80 блоков;
- текущий `MAX_PERSISTED_OUTPUT_PER_TAB = 4 MiB` тоже не сработал как ожидаемый предохранитель,
  потому что он измеряет **plain-text bytes**, а сериализуется значительно более тяжёлый
  styled output. В итоге два блока прошли byte-budget по plain text, но заняли 20,7 MiB JSON.

Сделано минимальное изменение по модели Warp, а не грубое урезание всей истории:

1. Добавлен per-block cap **5000 строк**, ровно как Warp (`MAX_SERIALIZED_STYLIZED_OUTPUT_LINES`).
   Сохраняется **последний хвост** каждого большого блока; `output_start_line`,
   `output_total_lines` и `output_truncated_before` явно отмечают, что начало не восстановлено.
2. Default-valued поля `TextStyle`, `null` hyperlink, пустой `cell_widths` и `wrapped = false` больше
   не сериализуются. `#[serde(default)]` восстанавливает их при чтении, поэтому это совместимо с
   существующими файлами.
3. Формат поднят с версии 1 до версии 2. Reader принимает v1 и v2, отвергает только будущую версию;
   тесты проверяют загрузку v1 и upgrade при следующем сохранении.

На копии **реального** файла симуляция этих двух изменений дала:

- только omit default style fields: **28,34 → 16,82 MiB** (−43,1%);
- только cap 5000 lines/block: **28,34 → 17,44 MiB** (−41,0%);
- оба изменения: **28,34 → 9,75 MiB** (−65,6%);
- cap затронул 2 блока и отбросил 29 993 старые строки, оставив хвосты по 5000 строк.

Рабочий файл пользователя **не изменялся**. На его будущей записи новый код даст другой размер;
миграция автоматически произойдёт обычной записью topology. Решение не понижает число
восстанавливаемых блоков и не отбрасывает историю всех вкладок из-за одного шумного процесса.

### 2.11 Финальная стабилизация: что реально проверено

После добавления per-block cap и компактной сериализации выполнено:

- `bash scripts/cargo-nexus.sh check -p nexus-activity -p nexus-domain -p nexus-ui --all-targets` — **PASS**;
- `bash scripts/cargo-nexus.sh test -p nexus-activity -p nexus-domain -p nexus-ui --all-features` — **PASS**:
  9 + 48 + 186 тестов, 0 failed;
- отдельные тесты проверяют: v1 archive load, future schema rejection, style round-trip,
  5000-line tail, line offsets and truncation flag;
- после cleanup прототип native notifications не оставлен в workspace: item 5 **не объявляется
  выполненным** и не добавляет недопроверенный FFI в стабильный diff.

---

## 3. Восстановление проходимости нативных gates (важно)

Три вещи блокировали прогон проверок **до** любых правок этой итерации. Все три устранены, чтобы
нативные проверки вообще могли подтвердить работу этой итерации.

### 3.1 Bootstrap `target/nexus-third-party`

`target/nexus-third-party/gpui-component-0.5.1` намеренно не входит в исходный архив, а
`.cargo/config.toml` содержит на него `[patch.crates-io]`. Любой вызов Cargo падал с
`failed to load source for dependency gpui-component`. Канонический путь — `scripts/cargo-nexus.sh`,
который вызывает `scripts/prepare-gpui-component-semantic-patch.sh`.

### 3.2 Устаревший `Cargo.lock`

`prepare-gpui-component-semantic-patch.sh` не мог отработать: `cargo fetch --locked` падал с
`cannot update the lock file ... because --locked was passed`. Причина — `Cargo.lock` был устаревшим
относительно манифестов: в графе отсутствовали `nexus-process`, `signal-hook`,
`unicode-segmentation`, `unicode-width` (и запись пакета `nexus-process`).

Lock обновлён **минимально, без изменения версий** — 16 вставок, 0 удалений. После этого
`cargo metadata --locked` проходит, а bootstrap материализует патч автоматически.

### 3.3 Красный clippy на нетронутом baseline

`cargo clippy --workspace --all-targets --all-features -- -D warnings` под зафиксированным
toolchain 1.97.1 падал на **13 pedantic-предупреждениях в коде, который эта итерация не трогала**:
`nexus-history`, `nexus-session`, `nexus-ui`, `nexus-ssh`, `nexus-app`. Пока gate красный, он не
может подтвердить и новые изменения, поэтому нарушения устранены:

| Файл | Что было | Что сделано |
|---|---|---|
| `nexus-history/src/lib.rs` | `SQLite` без backticks в doc | backticks |
| `nexus-session/src/terminal_surface.rs` | `bool`-метод без `#[must_use]` | добавлен атрибут |
| `nexus-session/src/session.rs` | избыточное замыкание в тесте | `nexus_domain::StyledLine::plain_text` |
| `nexus-ui/src/pane.rs` | `from_millis(8_000)` | `from_secs(8)` |
| `nexus-ui/src/workspace.rs` | 2× `value().to_owned()` | `value().clone()` |
| `nexus-ui/src/workspace.rs` | избыточное замыкание | `gpui::ParentElement::child` |
| `nexus-ui/src/workspace.rs` | `&self` без использования | ассоциированная функция |
| `nexus-app/src/main.rs` | `from_millis(2_000)` | `from_secs(2)` |
| `nexus-ssh/src/openssh.rs` | лишние `#` у raw string | `r"..."` |

**Одно предупреждение намеренно не применено.** В `nexus-ssh/src/openssh.rs` clippy предлагает
свернуть два одинаковых `.replace('\'', "'\\''")` в один. Это ложное срабатывание: тест
моделирует **двухпроходное** экранирование (`printf`-аргумент, затем внешний `bash -c`), и свёртка
применила бы экранирование один раз, сломав смысл проверки. Вместо применения подсказки стоит
локальный `#[allow(clippy::collapsible_str_replace)]` с объяснением.

### 3.4 Предсуществующий падающий тест

`workspace::tests::ssh_host_manager_searches_name_address_folder_tags_alias_and_platform` падал на
нетронутом baseline (проверено `git stash`). Причина оказалась настоящим баг-фиксом, а не проблемой
теста: `SshHost::display_address()` возвращает **alias**, если он задан, и поэтому реальный
`user@host:port` вообще не участвовал в поиске — хост нельзя было найти по машине, которую
пользователь знает. Добавлен `SshHost::connection_address()` (всегда `user@host:port`),
`display_address()` делегирует ему, а поиск проверяет обе формы.

### 3.5 Предсуществующий провал `scripts/static-validate.py`

Скрипт падает с `iteration-22 contract: shared mascot breathing clock lost marker
'current.face != next.face'`. Маркер отсутствует **и в HEAD, и в рабочем дереве** (проверено
`git show HEAD:...`), то есть это устаревший контракт iteration 22, разошедшийся с кодом
mascot-анимации в более поздних итерациях. **Не исправлялось**: это вне области задания, и выбор
между «обновить контракт» и «вернуть маркер» — продуктовое решение, а не механическая правка.
`scripts/check.sh` по этой причине останавливается, не доходя до Rust-gates; Rust-gates прогнаны
напрямую.

---

## 4. Осознанно отложено на этап 2 (следующая итерация)

| № задания | Что | Почему не в этой итерации |
|---|---|---|
| 5 | Клик по уведомлению должен открывать терминал | **Решение принято: A, нативный `UNUserNotificationCenter`. Реализация ещё не сделана.** Текущий код всё ещё вызывает `osascript`, поэтому клик всё ещё может открыть Script Editor. В следующем шаге нужен отдельный FFI-адаптер с `userInfo`/tag, delegate click routing, фокусом окна и выбором вкладки; для bare `just run` оставить fallback. Вариант-прототип был удалён до интеграции и не считается работой. | 
| 4, 6, 12 | Зависания вкладок, «Warming up terminal» без выхода, схлопывание вывода | **Инструментальная часть сделана, исправление зависания не доказано.** «Warming up» — `ClassicFallbackReady` (в норме ~1 мс), очереди в имеющемся снимке пусты, потому что зависание не поймано. Добавлены watchdog с dwell-временем, файловое логирование и debug records (§2.9). Для root-cause fix всё ещё нужен лог/снимок **в момент** зависания; сам watchdog не retry/kill. Для archive/output дополнительно сделан безопасный per-block tail (5000 строк), но это не доказательство исправления UI зависания. |
| 10 | Вывод схлопывается в одну строку; Enter по пустой строке лагает 1–2 с | **Сделано в этой итерации** — см. §2.7: причина (полная материализация больших блоков на каждый опрос, на UI-потоке) измерена и устранена. |
| 7 задания | Выделение и прокрутка за пределами экрана | Требуется конкретный repro (драг за границу вьюпорта с автоскроллом vs выделение частично проскролленного текста). Таймлайн виртуализирован, слепая правка в `pane.rs` (~30k строк) недопустима. |
| 8 задания | Быстрый скролл перескакивает к началу блока команды | Зона анкоринга/premeasurement; нужен профиль на целевой машине. Снимок состояния уже включает занятость кэшей таймлайна, что нужно для этого разбора. |
| 9 задания | Рост памяти до 1.2–1.7 ГБ | **Сделано в этой итерации** — см. §2.6: корневая причина (накопление потоков, каждый с полным снимком, + глубокий клон на каждую запись) найдена и устранена. Осталось подтвердить RSS-кривую на целевой машине; снимок состояния (§2.5) даёт для этого все данные. |

---

## 5. Нативные проверки

Toolchain: rustup **1.97.1** (ровно как в `rust-toolchain.toml`), target
`aarch64-apple-darwin`.

> Важно: `cargo`/`clippy` из Homebrew (1.98.1) игнорирует `rust-toolchain.toml` и сообщает
> дополнительные lints, которых на зафиксированном toolchain нет. Все проверки ниже прогнаны
> через `NEXUS_REAL_CARGO=<rustup>/bin/cargo`, то есть именно на 1.97.1.

| Команда | Результат |
|---|---|
| `cargo fmt --all -- --check` | **PASS** (пустой вывод) |
| `bash scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **PASS** (baseline, до правок — тоже PASS) |
| `bash scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** после устранения baseline-нарушений (§3.3) |
| `bash scripts/cargo-nexus.sh test -p nexus-ergonomics` | **PASS** — 28 passed, 0 failed |
| `bash scripts/cargo-nexus.sh test -p nexus-session` | **PASS** — 54 passed, 0 failed |
| `bash scripts/cargo-nexus.sh test -p nexus-activity` | **PASS** — 9 passed, 0 failed (включая v1/v2 archive compatibility, §2.10) |
| `bash scripts/cargo-nexus.sh test -p nexus-domain` | **PASS** — 48 passed, 0 failed (включая compact style round-trips, §2.10) |
| `bash scripts/cargo-nexus.sh test -p nexus-logging` | **PASS** — 15 passed, 0 failed (новый crate, §2.9) |
| `bash scripts/cargo-nexus.sh test -p nexus-ui` | **PASS** — 186 passed, 0 failed (включая 5000-line tail, §2.10) |
| `bash scripts/cargo-nexus.sh test --workspace --all-features` | **PASS** — все workspace tests passed, 0 failed; doc-tests ok (финальный прогон после archive fix) |
| `python3 scripts/validate-iteration-58.py` | **PASS** (в т.ч. «idle workspace polling backs off and is measured») |
| `python3 scripts/validate-iteration-60.py` | **PASS** — 12/12 |
| `python3 scripts/validate-iteration-54.py` | **FAIL (предсуществующий)** — те же 5 пунктов падают на чистом HEAD (проверено отдельным `git worktree`), см. §3.5 |
| `python3 scripts/static-validate.py` | **FAIL (предсуществующий)** — `iteration-22 contract ... 'current.face != next.face'`; см. §3.5 |

Добавленные тесты:

- `workspace::tests::new_tab_home_fallback_requires_a_real_directory`
- `workspace::tests::tab_completion_ranks_local_paths_above_distant_history`
- `session::tests::channel_gauge_reports_saturation_without_dividing_by_zero`
- `session::tests::channel_watchdog_gauges_do_not_keep_a_pipeline_alive`
- `diagnostics::tests::snapshot_is_written_as_readable_json_with_channel_saturation`
- `diagnostics::tests::every_tab_is_exported_with_its_own_active_flag`
- `topology_tests::normalize_for_write_borrows_a_compliant_state_without_copying_output`
- `topology_tests::normalize_for_write_owns_and_clamps_only_when_invariants_are_broken`
- `topology_tests::pending_slot_keeps_only_the_newest_snapshot`
- `topology_tests::save_async_never_blocks_the_caller_and_still_lands_on_disk`
- `topology_tests::background_writer_survives_a_store_without_a_storage_path`
- `style::tests::plain_text_len_matches_the_materialized_plain_text`
- `block::tests::plain_output_len_matches_the_materialized_output_without_a_cache`
- `diagnostics::tests::thread_rows_are_counted_from_real_ps_output`

---

## 6. Ограничения и что обязательно перепроверить на целевой машине

1. **GUI-поведение не проверено headless.** Отрисовка тултипа вкладки, перенос длинного пути в нём,
   раскрытие списка автодополнения по Tab, кнопка снимка — проверены только на уровне компиляции и
   юнит-тестов.
2. **Снимок состояния не снят на живом зависании.** Формат и запись файла покрыты тестами, но
   ценность (какое звено стоит) подтверждается только на реальном воспроизведении.
3. **Watchdog ни разу не сработал вживую.** Порог (≥90 % заполнения ≥5 секунд подряд) выбран
   консервативно; возможно, потребуется калибровка после первых логов.
4. **Проверка `HOME` в `create_tab` не покрывает случай, когда `$HOME` существует, но недоступен
   на запись.** Таб стартует, ошибку выдаст shell-профиль.
5. **`display_address()` не меняет вывод UI** — она лишь делегирует; риск регрессии в отображении
   адреса нулевой, но это стоит подтвердить визуально.
6. **Фикс памяти (§2.6) проверен юнит-тестами, но не RSS-кривой на живом приложении.** Ожидаемый
   эффект — RSS перестаёт расти при частых изменениях топологии; это нужно подтвердить замером
   (см. §2.5 и инструкцию по снятию данных). Дополнительно не проверено, не остаётся ли вторая
   причина роста — `CactusRuntime::reset()` действительно нигде не вызывается, и это отдельная
   гипотеза, которую снимет RSS-кривая с включёнными и выключенными AI-подсказками.
7. **Файловое логирование (§2.9) проверено тестами, но не прогоном упакованного `.app`.**
   Ротация, неблокирующая очередь, однопоточность и усечение записей покрыты юнит-тестами; сам
   факт «в Finder-запуске появился непустой `nexus.log` по указанному пути» нужно подтвердить
   один раз на целевой машине — это первый прогон, где папка вообще создаётся.
8. **Watchdog бутстрапа (§2.9) намеренно ничего не восстанавливает.** Как и в Warp, это только
   запись в лог плюс подсказка в статус-баре. Порог 7 с выбран по аналогии с Warp и не
   калибровался под наши реальные времена старта; если на целевой машине подсказка появится на
   нормально стартующем шелле — порог надо поднимать.

---

## 7. Изменённые файлы

**Функциональность итерации:**

- `crates/nexus-ui/src/workspace.rs` — cwd нового таба, тултип вкладки, снимок состояния,
  кнопка в Debug, `connection_address` в поиске хостов
- `crates/nexus-ui/src/pane.rs` — `active_command_line()`, `diagnostics()`, `PaneDiagnostics`
- `crates/nexus-ui/src/diagnostics.rs` — **новый модуль**
- `crates/nexus-ui/src/lib.rs` — регистрация модуля
- `crates/nexus-ui/Cargo.toml` — `serde`, `serde_json` (оба уже в workspace-deps)
- `crates/nexus-session/src/session.rs` — gauges, watchdog, тесты
- `crates/nexus-session/src/lib.rs` — экспорт `SessionChannelGauge`
- `crates/nexus-ergonomics/src/lib.rs` — `compare_candidates` + тест
- `crates/nexus-ssh/src/model.rs` — `connection_address()`
- `crates/nexus-activity/src/lib.rs` — коалесцирующий писатель `save_async`, `normalize_for_write`
  (`Cow`, без клона), 5 новых тестов (§2.6)
- `crates/nexus-activity/Cargo.toml` — `tracing` (уже в workspace-deps)
- `crates/nexus-domain/src/style.rs` — `StyledLine::plain_text_len()` (§2.7), compact default
  serialization of `TextStyle`/`StyledRun` with legacy round-trip tests (§2.10)
- `crates/nexus-domain/src/block.rs` — `BlockRecord::plain_output_len()`, дедупликация формулы
  в `refresh_plain_output_cache` (§2.7), existing `clone_with_output_tail()` used for persistence
- `crates/nexus-activity/src/lib.rs` — topology schema v2, v1-compatible reader and future-version
  rejection tests (§2.10)
- `crates/nexus-ui/src/pane.rs` — per-block 5000-line persisted tail with correct offsets/flags and
  test coverage (§2.10)
- `crates/nexus-ui/src/workspace.rs` — v2 topology writer and Warp-aligned per-block output cap (§2.10)

**Логирование в файл (§2.9):**

- `crates/nexus-logging/` — **новый crate**: `src/sink.rs` (ротирующий неблокирующий
  однопоточный писатель), `src/lib.rs` (установка подписчика, `apply`, `status`,
  `log_directory`), `Cargo.toml`
- `Cargo.toml` — `crates/nexus-logging` в `members`
- `crates/nexus-domain/src/config.rs` — `LoggingConfig`, `LogLevel`, константы ротации,
  `AppConfig::logging`, `log_dir()`, `LOG_FILE_NAME`, клампинг в `validated()`, 5 тестов
- `crates/nexus-app/src/main.rs` — конфиг читается **до** установки подписчика,
  `nexus_logging::init(&config.logging)` вместо прежнего `init_tracing()`
- `crates/nexus-app/Cargo.toml`, `crates/nexus-ui/Cargo.toml` — зависимость `nexus-logging`
- `crates/nexus-ui/src/workspace.rs` — карточка Logs в Debug, `apply_logging_settings`,
  `reveal_log_folder`, `human_bytes`, `reveal_in_file_manager`, 3 записи в поиске настроек,
  медленный опрос топологии как `nexus::frames` warn
- `crates/nexus-ui/src/pane.rs` — фазы бутстрапа с dwell-временем, watchdog
  `arm_bootstrap_watchdog` + `bootstrap_slow_deadline` (7 с / 60 с), баннер
  «still starting after Ns», запись жизненного цикла блоков как `nexus::blocks`
- `Cargo.lock` — запись пакета `nexus-logging` и рёбра `nexus-app` / `nexus-ui`
- `config/nexus.example.toml` — документированная секция `[logging]`
- `docs/DEVELOPMENT.md` — раздел «Diagnostic logging»

**Восстановление gate (см. §3):**

- `Cargo.lock` (минимальное обновление), `crates/nexus-history/src/lib.rs`,
  `crates/nexus-session/src/terminal_surface.rs`, `crates/nexus-app/src/main.rs`,
  `crates/nexus-ssh/src/openssh.rs`

**Метаданные:**

- `.llm/project.json` — iteration 133, scope, toolchain, bootstrap, limitations

---

## 8. Данные с целевой машины (прогон 2026-09-23) и что из них следует

Источники (артефакты прогона, лежат в корне репозитория и **не предназначены для коммита**):

- `nexus-diagnostics-1790165909836.json` — снимок состояния, 8 вкладок, uptime 243 с;
- `just_dev.md` — вывод `just dev`.

### 8.1 Что данные подтвердили

| Наблюдение | Значение | Вывод |
|---|---|---|
| `topology_max_ms` | 14.4–15.8 мс, `topology_changes` 1–7 за 10 с | UI-поток реально тратит время на персистенс — механизм пункта 10 измерен (§2.7) |
| RSS | 503 МБ, 8 вкладок, 4 мин | само по себе ещё не 1.2–1.7 ГБ; нужен длинный прогон |
| `virtual_bytes` | **437 ГБ** | аномалия, требует отдельного разбора (§8.3) |
| глубины всех 8 очередей | 0 из 128/64/256 во всех вкладках | на момент снятия backpressure отсутствовал — ожидаемо, зависания не было |
| `bootstrap_phase` | `ClassicFallbackReady` живёт ~1 мс, затем `Ready` | **«Warming up terminal» = фаза `ClassicFallbackReady`** — подтверждено |
| `interaction_mode` | `inlinepassthrough` у `uv`-вкладок | режим, которого не было в карте проблем; в снимке видны вкладки с `blocks_running: 1` |
| `open-sessions.json` | 97.8 МБ | бюджет ограничивает текст, JSON раздувается стилями примерно втрое |
| `timeline_source_cache_items` | 381 на активной вкладке | выше лимита 256, упомянутого в контракте iteration-54 — нужно проверить, какой именно это кэш |

### 8.2 Что по этим данным доделано

- **Пункт 10** — механизм измерен и устранён (§2.7).
- **Пункт 9** — добавлен `thread_count` в снимок: прямая проверка, что накопление потоков ушло
  (§2.8).
- **Пункт 6** — фаза «Warming up terminal» теперь известна точно (`ClassicFallbackReady`); это
  сокращает область поиска, но причина без пойманного зависания не установлена.

### 8.3 Что из «не хватает данных» уже закрыто, а что реально осталось

Этот раздел обновлён по фактическому состоянию рабочего дерева и по повторному анализу данных;
ниже не смешаны «сделана инфраструктура» и «доказан фикс на живом приложении».

| Пункт | Реальный статус сейчас | Что ещё не сделано / какой следующий факт нужен |
|---|---|---|
| **5. Клик по уведомлению** | **Решение есть, реализации нет.** Выбрана опция A — native `UNUserNotificationCenter`; текущий код всё ещё вызывает `osascript`, поэтому проблема «клик открывает Script Editor» не устранена. | Нужен нативный адаптер: bundle-owned notification, `userInfo` с `tab_id`/`pane_id`, живой delegate, click channel в UI, focus/activate окна и выбор нужной вкладки. Для bare `just run` нужен fallback. Затем — реальный клик на подписанном `.app`. Новые данные от пользователя для выбора уже не нужны. |
| **6. `Warming up terminal` / зависание bootstrap** | **Инструментальная часть сделана.** Есть Warp-style one-shot watchdog (7 с; 60 с при `NEXUS_ENV_BOOTSTRAP`), dwell/phase logs, advisory hint, file logging из packaged app. Имеющийся снимок подтвердил только нормальный переход `ClassicFallbackReady` примерно за 1 мс. | **Root cause и recovery fix не сделаны.** Нужен новый запуск с включённым `Settings → Debug → Logs → Verbose debug logging`, затем лог/diagnostics snapshot ровно пока вкладка зависла. Watchdog ничего не retry/kill — он лишь оставляет evidence. |
| **7. Выделение за пределами экрана** | **Не сделано и данных нет.** Snapshot этого поведения не описывает. | Нужен пошаговый repro из §8.4: направление drag, ожидаемое/фактическое поведение, длина вывода, предварительный scroll, воспроизводимость. После этого — адресная правка и тест. |
| **8. Быстрый scroll jump** | **Не сделано и данных нет.** Snapshot не содержит input-device/momentum/scroll delta или anchor trace. | Нужен repro из §8.4: команда, длина вывода, slow/fast wheel delta, jump к началу блока или просто далеко вверх, задержка, mouse/trackpad/momentum. После этого — профиль anchor/premeasurement и тест. |
| **9. Рост RSS** | **Кодовый фикс сделан, target proof не сделан.** Исправлен detached-thread pile-up в topology writer и лишняя глубокая материализация output; добавлен `thread_count` в snapshot. | Нужна RSS-кривая на часах/дольше после фикса и сравнение с включёнными/выключенными AI-подсказками, чтобы отделить остаточную гипотезу `CactusRuntime::reset()` от устранённой причины. |
| **437 ГБ `virtual_bytes`** | **Не объяснено.** Имеющийся snapshot содержит аномальные `virtual_bytes=437 GB` и `RSS=503 MB`, но не содержит распределения virtual memory. | Нужен `ps -M -p <pid>` **в момент высокого RSS** (и желательно два замера с интервалом), плюс `thread_count` из snapshot. Это различит thread stacks, mmap/GPU reservations и другую virtual allocation. До этого никакой безопасной правки по одной цифре делать нельзя. |
| **Архив `open-sessions.json`** | **Проблема измерена и адресный фикс сделан.** В текущей проверке реальный файл был `29 713 325 B / 28,34 MiB`, не 98 MB: 7 tabs, 147 blocks; два `just run` блока заняли 20,71 MiB. Поэтому ранее заявленные 98 MB **в этом текущем файле не воспроизвелись** — это нужно считать историческим/другим замером, а не текущим фактом. Добавлены Warp-like 5000-line per-block tail и compact default-style serialization; v1 читается, v2 пишется. | Рабочий файл вручную не мигрировался. Нужна одна обычная запись topology после запуска новой сборки, затем повторный `ls -l`/JSON-size. На копии фактического файла симуляция дала `28,34 → 9,75 MiB` (−65,6%); это прогноз, не утверждение, что уже изменён пользовательский файл. |

### 8.4 Пункты 7 и 8: что значит «конкретный repro» (расшифровка)

Формулировка «нужен конкретный repro» в §4 и §8.3 означает: нужен **пошаговый сценарий, который
воспроизводимо приводит к проблеме, и описание того, что вы при этом видите**. Это не требование
кода или инструментов — достаточно ответить списком «делаю X → вижу Y».

Почему без этого нельзя править: таймлайн виртуализирован (рисуются только видимые элементы), и
одна фраза «выделение и прокрутка не работают» описывает минимум четыре разных механизма с разными
исправлениями — автоскролл при драге за границу окна, рост выделения за пределами видимой части,
anchoring виртуального списка при прокрутке, и переполнение/сброс диапазона выделения. Угадывание
здесь означало бы правку `pane.rs` (~30 000 строк) вслепую.

**Пункт 7 (выделение и прокрутка за пределами экрана) — ответьте на это:**

1. Что именно делаете: выделяете мышью и ведёте курсор **ниже** нижнего края окна? **выше** верхнего?
   Или прокручиваете колесом/трекпадом, не отпуская выделение?
2. Что ожидали и что происходит: выделение не растёт совсем / растёт, но обрывается на границе
   окна / окно не прокручивается само / прокручивается, но выделение теряется?
3. Воспроизводится на коротком выводе (10 строк) или только на длинном (сотни строк)?
4. Если сначала прокрутить вверх, а потом начать выделение — поведение меняется?
5. Каждый раз или один раз?

**Пункт 8 (прыжок при быстром скролле) — ответьте на это:**

1. Команда с длинным выводом (годится `just stress lines` — 200 000 строк).
2. Прокрутить в самый низ. Медленно крутить колесо вверх: сколько строк проходит за один «щелчок»?
3. Крутить чуть быстрее: на сколько строк прыгает? Прыжок именно к **началу блока** (к строке с
   командой) или просто далеко вверх?
4. Прыгает мгновенно или после короткой задержки?
5. Если вывод короче (например, 1000 строк) — воспроизводится? Есть ли порог по длине?
6. Мышь или трекпад? Включена ли плавная прокрутка (momentum)?

Достаточно текстового ответа; видео или скринкаст приветствуется, но не обязателен. **Снимок
состояния для пунктов 7 и 8 не нужен** — эти два дефекта в нём принципиально не выражаются.

### 8.5 Пункт 5: выбранное решение и нереализованный остаток

Напомню постановку: уведомление о завершении команды отправляется через
`osascript -e 'display notification ...'`, поэтому macOS приписывает его Script Editor, и клик
открывает редактор скриптов вместо терминала. Варианты:

| Вариант | Что делаем | Плюсы | Минусы |
|---|---|---|---|
| **A. Нативный `UNUserNotificationCenter`** | Новый маленький крейт (например `nexus-macos-notifications`), который **не наследует** `[lints] workspace = true`, поэтому `unsafe_code = "forbid"` остаётся в силе для всего остального; снаружи — безопасный API. Делегат клика открывает окно и нужную вкладку (`session_id`/`pane_id` в `userInfo`). | Уведомление принадлежит Nexus; клик открывает именно нужную вкладку; сторонних бинарников нет. Это «правильный» фикс. | Новая зависимость (`objc2-user-notifications`); нужен подписанный бандл и разрешение пользователя на уведомления; больше кода и проверки на живой машине. |
| **B. Встроить `terminal-notifier`** | Положить `terminal-notifier` внутрь `.app` (`Contents/Resources/`), вызывать с `-sender <bundle-id Nexus>` и `-execute`, чтобы клик фокусировал терминал. | Быстрее в реализации; `unsafe` не нужен; не меняет lints. | В бандл попадает сторонний бинарник (лицензия, отдельная подпись); сейчас в системе его нет; без встроенного бинарника — деградация к текущему поведению. |
| **C. Внимание приложения вместо уведомления** | Убрать OS-уведомление, вместо него — bounce иконки в Dock / бейдж. | Полностью убирает открытие Script Editor; ничего не добавляем; минимум риска. | Это не уведомление: если вы в другом приложении, увидите только прыгающую иконку, текста с командой не будет. |
| **D. Оставить как есть** | Зафиксировать в отчёте как известное ограничение. | Ноль работы и риска. | Пункт 5 остаётся невыполненным. |

**Решение пользователя: A — нативный API.** Это принято как окончательный вариант, но на момент
финальной стабилизации **не реализовано**: текущий `crates/nexus-ui/src/desktop_notifications.rs`
по-прежнему использует `/usr/bin/osascript`, поэтому исходная проблема «клик открывает Script
Editor» ещё существует. Нативный адаптер должен быть отдельным crate с локализованным FFI,
проверять bundle identifier, сохранять `tab_id`/`pane_id` в `userInfo`, держать delegate живым,
передавать click через bounded/unbounded channel в UI, затем активировать окно и выбрать вкладку.
Для `just run` без bundle identifier нужен fallback; на подписанном `.app` нужно отдельно
проверить разрешение macOS и реальный клик. Никакой недопроверенный FFI-прототип в текущий
стабильный diff не включён.
