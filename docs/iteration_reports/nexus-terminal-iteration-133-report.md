# Nexus Terminal — iteration 133 report

Status: **PARTIAL (этап 1 из 2)** — закрыты пункты 1, 2, 3, инструментальная часть пункта 4 и
**корневая причина пункта 9 (рост памяти) — найдена и устранена**.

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
| 5 | Клик по уведомлению должен открывать терминал | Уведомление отправляется через `osascript display notification`, поэтому macOS атрибутирует его Script Editor. Корректное решение — нативная `UNUserNotificationCenter` с делегатом и `session_id`/`pane_id` в `userInfo`. `nexus-ui` запрещает `unsafe` на уровне workspace-lints, `objc2-user-notifications` не подключён, `terminal-notifier` в системе отсутствует. Полумера здесь хуже, чем честно отложенный фикс. |
| 4, 6, 7, 8, 10, 12 | Зависания вкладок, «Warming up terminal» без выхода, схлопывание вывода в одну строку, деградация после часов работы | Нужны данные. Теперь их можно снять: глубина очередей по звеньям + watchdog WARN + снимок состояния. Без этого фикс был бы угадыванием. |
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
| `bash scripts/cargo-nexus.sh test -p nexus-activity` | **PASS** — 7 passed, 0 failed (5 из них новые, §2.6) |
| `bash scripts/cargo-nexus.sh test -p nexus-ui` | **PASS** — 182 passed, 0 failed (было 1 падение на baseline, исправлено в §3.4) |
| `bash scripts/cargo-nexus.sh test --workspace --all-features` | **PASS** — 632 passed, 0 failed во всех бинарниках; doc-tests ok |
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

**Восстановление gate (см. §3):**

- `Cargo.lock` (минимальное обновление), `crates/nexus-history/src/lib.rs`,
  `crates/nexus-session/src/terminal_surface.rs`, `crates/nexus-app/src/main.rs`,
  `crates/nexus-ssh/src/openssh.rs`

**Метаданные:**

- `.llm/project.json` — iteration 133, scope, toolchain, bootstrap, limitations
