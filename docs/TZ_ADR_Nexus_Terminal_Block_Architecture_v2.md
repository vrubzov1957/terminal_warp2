# Техническое задание и Architecture Decision Record
## Nexus Terminal — нативный терминал с семантической блочной архитектурой

**Версия документа:** 2.0  
**Статус:** Proposed / Ready for Engineering Review  
**Дата актуализации:** 29 июля 2026  
**Основной стек:** Rust, GPUI, `portable-pty`, `alacritty_terminal` (`vte` внутри терминального ядра)  
**Приоритетная платформа MVP:** macOS  
**Аудитория:** Rust-разработчики, системные инженеры, UI-инженеры, QA, Product Manager  
**Основание:** переработка черновика `TZ_ADR_Terminal_Block_Architecture.md` с сохранением его продуктовой концепции и уточнением критичных архитектурных решений.

---

## 0. Резюме решения

Nexus Terminal — нативный GPU-ускоренный эмулятор терминала, в котором пользователь взаимодействует не с непрерывным полотном TTY, а с последовательностью семантических блоков:

- команда вводится в нативном редакторе;
- после подтверждения команда передаётся постоянной интерактивной оболочке через PTY;
- команда, её вывод, код завершения, длительность и рабочая директория образуют единый блок;
- интерактивные программы работают без нарушения терминальной совместимости за счёт автоматического перехода в режим прямого захвата ввода;
- полноэкранные TUI используют обычный alternate screen и на время скрывают блочное представление;
- внутри каждой панели существует **одно авторитетное терминальное состояние**, а блоки являются семантической проекцией этого состояния, а не независимыми эмуляторами терминала.

### 0.1. Ключевые изменения относительно исходного черновика

1. **`vte` не используется как единственное терминальное ядро.** Крейт `vte` решает задачу синтаксического разбора управляющих последовательностей, но не предоставляет полноценную модель терминала: primary/alternate screen, scrollback, режимы, повреждённые строки, выделение, гиперссылки и корректный resize/reflow. Для MVP принимается `alacritty_terminal`, который уже содержит `Term`, `Grid`, parser integration, damage tracking и терминальные режимы.

2. **Один `Term` на панель, а не один Grid на блок.** Управляющие последовательности и режимы действуют на всю PTY-сессию и могут сохраняться между командами. Разделение терминального ядра на независимые Grid каждого блока привело бы к несовместимости с реальными CLI/TUI. Блоки строятся поверх непрерывного терминального состояния через семантические метки.

3. **Alt Screen не является единственным интерактивным сценарием.** `sudo`, REPL, `ssh`, `read`, интерактивные установщики и некоторые fuzzy-finder-инструменты могут ожидать ввод без `CSI ? 1049 h`. Поэтому определены три режима ввода: `NativePrompt`, `InlinePassthrough`, `AlternateScreenCapture`.

4. **Запись в PTY не выполняется из UI thread.** `write()` может блокироваться при заполнении буфера или если foreground-процесс не читает stdin. Все операции read/write/resize/close сериализуются через I/O-контур.

5. **Запрещены неограниченные очереди.** Байты PTY должны обрабатываться без потери, но UI-снимки могут коалесцироваться по принципу latest-wins. Это ограничивает память при `yes`, больших логах и быстрых TUI-перерисовках.

6. **Fallback без shell integration — это обычный терминальный режим, а не эвристическая нарезка блоков.** Попытка угадывать prompt по регулярным выражениям ненадёжна и создаёт ложные границы. При отсутствии интеграции продукт остаётся полноценным терминалом, но без гарантированных метаданных блоков.

7. **GPUI изолируется адаптерным слоем и фиксируется на точной ревизии.** GPUI остаётся pre-1.0 и допускает breaking changes. Доменная и терминальная логика не должна зависеть от его API.

8. **Отправка Enter — `CR`, а не `LF`.** Однострочная команда передаётся в line editor оболочки и подтверждается `\r`. Многострочная вставка использует bracketed paste при активном режиме `DECSET 2004`.

9. **Требование «100% паритет с Alacritty/WezTerm» заменено проверяемой матрицей совместимости.** Полный паритет не является достижимым критерием MVP. Приёмка производится по утверждённому набору протоколов и программ.

---

# Часть I. Product Requirements Document

## 1. Product Vision

### 1.1. Проблема

Классический терминал представляет командную сессию как непрерывную матрицу символов. Такая модель хорошо совместима с UNIX-программами, но плохо отражает реальную структуру работы разработчика:

- сложно быстро найти начало и конец нужной команды;
- вывод трудно копировать целиком, особенно после перерисовываемых progress bar;
- код завершения, длительность и CWD визуально не связаны с командой;
- длинная история превращается в неструктурированное полотно;
- встроенные подсказки и дальнейшие AI-функции не имеют надёжной семантической модели данных;
- shell line editor ограничен терминальной сеткой и наследует неоднозначности клавиатурных протоколов.

### 1.2. Ценность продукта

Nexus Terminal сохраняет совместимость с UNIX PTY и существующими shell/TUI, но добавляет UI-уровень над терминальным потоком:

- нативное редактирование команды;
- отдельные блоки команд;
- повторный запуск, копирование, сворачивание и поиск по блоку;
- точные метаданные выполнения;
- безопасное переключение в классический терминальный режим, когда семантическая модель неприменима.

### 1.3. Продуктовые принципы

1. **Terminal compatibility before visual novelty.** Ни одна блочная функция не должна ломать обычное поведение PTY.
2. **One source of terminal truth.** Терминальное ядро не дублируется в UI-моделях.
3. **Native interaction where it adds value.** Редактор команды нативный; TUI остаются терминальными.
4. **Graceful degradation.** Без shell integration приложение остаётся рабочим терминалом.
5. **Local-first.** MVP не требует аккаунта, облака или сети.
6. **Bounded resource usage.** Любой поток данных имеет лимиты и политику backpressure.
7. **Small-team pragmatism.** Сначала переиспользуются зрелые терминальные компоненты; собственный VT-эмулятор не пишется до появления доказанной необходимости.

---

## 2. Цели, не-цели и критерии успеха

### 2.1. Бизнес-цели

- Создать локальный терминал для разработчиков и DevOps-инженеров, отличающийся структурированным UX без Electron/web runtime.
- Получить устойчивую основу для последующего добавления командной палитры, workflow, AI-разбора ошибок и совместного использования блоков.
- Достичь качества, достаточного для ежедневного dogfooding небольшой командой.
- Снизить стоимость разработки за счёт использования готового терминального ядра и ограничения MVP одной основной платформой.

### 2.2. Технические цели MVP

| Область | Цель | Метод измерения |
|---|---:|---|
| Отклик нативного редактора | P95 input-to-paint ≤ 16,7 мс на 60 Гц | signpost + Instruments |
| Вывод PTY | P95 byte-received-to-visible-frame ≤ 33 мс при обычной нагрузке | встроенная telemetry без отправки наружу |
| Frame pacing | отсутствие UI-stall > 50 мс при выводе 10 000 строк/с | Instruments / benchmark fixture |
| Cold start | P95 ≤ 500 мс до готового prompt на референсном Mac | release build, 30 запусков |
| Idle CPU | медиана < 1% одного ядра | Activity Monitor / Instruments |
| Idle memory | целевой бюджет ≤ 120 МБ; stretch ≤ 80 МБ | RSS после 60 секунд простоя |
| Терминальная совместимость | прохождение утверждённой матрицы CLI/TUI | автоматизированные и ручные тесты |
| Надёжность | отсутствие потери байтов PTY и зависаний UI в stress-suite | soak test ≥ 8 часов |

Метрики являются контрактом приёмки только на зафиксированном референсном оборудовании и release-сборке. Для первого этапа рекомендуется Apple Silicon Mac с 16 ГБ RAM и дисплеем 60/120 Гц.

### 2.3. Поддерживаемые платформы

**MVP:**

- macOS — основной и блокирующий релизный таргет;
- Apple Silicon — обязательный;
- Intel macOS — best effort, если не увеличивает срок спринта.

**После MVP:**

- Linux Wayland/X11;
- Windows через ConPTY;
- WSL как отдельный профиль запуска.

Кроссплатформенные интерфейсы закладываются сразу, но платформенные ветви, packaging и полноценная сертификация не входят в MVP.

### 2.4. Целевые пользователи

1. **Разработчик:** часто выполняет сборки, тесты, git-команды, запускает редакторы и REPL.
2. **DevOps/SRE:** работает с длинными логами, SSH, kubectl, docker, terraform, интерактивными CLI.
3. **Power user:** использует zsh/bash, Oh My Zsh, Starship, Powerlevel10k, tmux, Neovim.

### 2.5. Не-цели MVP

- встроенный AI-ассистент;
- совместная работа и cloud sync;
- плагины и публичный SDK;
- удалённый PTY-брокер;
- восстановление живых процессов после краша приложения;
- split panes;
- встроенный SSH-клиент;
- изображения Kitty/iTerm/Sixel;
- shell completion уровня ZLE/readline;
- полноценный terminal multiplexer;
- Windows/Linux release packaging;
- полная эмуляция всех исторических VT-моделей.

---

## 3. Пользовательский опыт

### 3.1. Основная компоновка окна

Визуальное направление опирается на приложенный референс: плотная тёмная рабочая область, компактные вкладки, минимальные разделители и низкая визуальная шумность.

Окно содержит:

1. **Title/Tab Bar**
   - системные window controls macOS;
   - список вкладок;
   - кнопка новой вкладки непосредственно после последней вкладки;
   - индикатор activity/exit state;
   - меню профиля и настроек.

2. **Block Timeline**
   - вертикальный виртуализированный список;
   - команда и метаданные в заголовке блока;
   - терминальный вывод;
   - действия блока появляются по hover/focus, а не занимают постоянное место.

3. **Composer / Native Input Editor**
   - закреплён у нижнего края только в режиме `NativePrompt`;
   - показывает CWD, git branch при наличии, статус предыдущей команды;
   - поддерживает многострочный ввод;
   - не перекрывает вывод и не блокирует навигацию мышью.

4. **Capture Surface**
   - используется для inline-интерактивного и полноэкранного терминального режима;
   - визуально показывает, что клавиатура передаётся foreground-программе.

### 3.2. Создание сессии

1. Пользователь открывает вкладку.
2. Создаётся `PaneSession` и PTY с рассчитанными `rows/cols`.
3. Запускается login/interactive shell выбранного профиля.
4. Терминальное ядро обрабатывает startup output.
5. После `OSC 133;B` сессия переходит в `NativePrompt`.
6. Если shell integration не активна за заданный таймаут, сессия переходит в `ClassicTerminalFallback` и показывает ненавязчивое предложение включить интеграцию.

### 3.3. Нативный ввод команды

#### 3.3.1. Базовое поведение

- Символы редактируются только в GPUI-редакторе.
- До подтверждения команды PTY не получает пользовательские символы.
- `Enter` выполняет команду.
- `Shift+Enter` вставляет перевод строки.
- `Cmd+Enter` может быть назначен на принудительное выполнение многострочного текста.
- `Esc` закрывает completion/preview, но не очищает текст.
- `Ctrl+C` при пустом редакторе очищает текущий draft и визуально создаёт cancelled state без отправки сигнала shell.
- `Ctrl+C` при выполняющейся команде отправляется в PTY как `0x03`.

#### 3.3.2. Отправка команды в shell

Команда должна проходить через line editor реальной оболочки, чтобы сохранялись:

- aliases и shell functions;
- `preexec`/`DEBUG trap`;
- history hooks;
- shell-specific expansion;
- job control.

Алгоритм отправки:

1. Нормализовать окончания строк к `\n`.
2. Запретить NUL (`0x00`).
3. Создать `BlockRecord` со статусом `Submitted`.
4. Если команда многострочная и shell включил bracketed paste (`DECSET 2004`):
   - отправить `ESC [ 200 ~`;
   - отправить UTF-8 текст;
   - отправить `ESC [ 201 ~`;
   - отправить `CR` (`0x0D`).
5. Для однострочной команды отправить UTF-8 текст и `CR`.
6. Скрыть native editor и перевести фокус в активный блок.
7. Дождаться `OSC 133;C`, после чего статус становится `Running`.

Если `OSC 133;C` не получен, но shell начал исполнять команду, действует защитный таймаут и диагностический статус `RunningUnconfirmed`.

#### 3.3.3. Многострочные команды

MVP не должен пытаться полностью воспроизвести shell parser. Правила:

- `Shift+Enter` всегда добавляет строку;
- обычный `Enter` выполняет весь буфер;
- предупреждение показывается только для очевидно незакрытых кавычек/скобок, но не блокирует выполнение;
- heredoc, compound commands и shell functions передаются как bracketed paste;
- максимальный размер одной команды по умолчанию — 1 МБ, с явной ошибкой при превышении.

### 3.4. Жизненный цикл блока

```text
Draft
  └─ Enter → Submitted
       ├─ OSC 133;C → Running
       │    ├─ Primary screen → InlineOutput / InlinePassthrough
       │    ├─ DECSET 1049 → AlternateScreenCapture
       │    └─ OSC 133;D;<status> → Completed
       ├─ timeout/no marker → RunningUnconfirmed
       └─ shell rejected input → Cancelled/FailedToSubmit

Completed
  ├─ collapse/expand
  ├─ copy command
  ├─ copy output
  ├─ rerun
  ├─ search in block
  └─ remove from visible history without mutating shell history
```

### 3.5. Содержимое блока

`BlockRecord` содержит:

- `block_id`;
- `session_id` и `pane_id`;
- текст команды;
- источник команды: typed/history/rerun/paste/API;
- CWD на момент отправки;
- CWD после завершения, если изменился;
- временные метки submitted/started/finished;
- wall-clock duration;
- exit code или причина завершения;
- тип взаимодействия: non-interactive/inline-interactive/alternate-screen;
- ссылки на диапазоны терминального scrollback;
- immutable output snapshot после завершения;
- флаги truncation, desync, interrupted;
- диагностические события, не показываемые по умолчанию.

### 3.6. Отрисовка выполняющегося блока

- Заголовок команды остаётся видимым при прокрутке внутри длинного блока.
- Вывод обновляется не чаще частоты дисплея.
- При быстром output промежуточные UI-снимки пропускаются, но терминальное состояние обрабатывает все байты.
- Если пользователь находится внизу, viewport следует за выводом.
- Если пользователь прокрутил вверх, автоскролл отключается и появляется индикатор новых строк.
- Progress bar и строки с `CR`, `CSI A`, `CSI K` перерисовываются in-place.
- После завершения блок может быть преобразован в компактное read-only представление.

### 3.7. Режимы взаимодействия

#### 3.7.1. `NativePrompt`

Состояние shell готово принимать новую команду (`OSC 133;B`).

- виден нативный редактор;
- клавиатурный текст не отправляется в PTY;
- terminal grid продолжает принимать фоновые async-события prompt/theme;
- пользователь может копировать и искать прошлые блоки.

#### 3.7.2. `InlinePassthrough`

Активная команда выполняется в primary screen и может запросить ввод.

Примеры:

- `sudo` и password prompt;
- `python`, `node`, `irb`;
- `read` в shell script;
- интерактивный installer;
- `ssh` без локального alt screen;
- foreground-процесс, ожидающий stdin.

Поведение:

- нативный редактор скрыт;
- печатные и специальные клавиши кодируются терминальным input encoder и отправляются в PTY;
- вывод остаётся внутри текущего блока;
- курсор терминального ядра видим;
- `Cmd+C` остаётся системным Copy, `Ctrl+C` отправляется процессу;
- Escape/стрелки/F-клавиши учитывают application cursor/keypad modes;
- пользователь может вручную переключить capture при ошибочной эвристике.

Фактически после `OSC 133;C` клавиатура всегда принадлежит foreground-команде до `OSC 133;D`. Различие между inline и alternate screen влияет на компоновку, а не на право чтения stdin.

#### 3.7.3. `AlternateScreenCapture`

Триггеры:

- `DECSET ?1049` — основной;
- также поддерживаются совместимые варианты `?47` и `?1047`, если терминальное ядро сообщает соответствующий режим.

Поведение:

- блочная лента визуально отходит на второй план;
- alternate-screen surface занимает всю доступную панель;
- включается terminal mouse reporting;
- resize немедленно синхронизируется с PTY;
- native editor скрыт;
- приложение не пытается сегментировать кадры TUI на блоки;
- при `DECRST ?1049/?1047/?47` возвращается предыдущий scroll position;
- блок сохраняет только метаданные TUI-сессии и, опционально, финальный primary-screen output.

#### 3.7.4. `ClassicTerminalFallback`

Используется, когда shell integration отсутствует или отключена.

- терминал работает как обычный эмулятор;
- все клавиши направляются в PTY;
- не создаются гарантированные semantic blocks;
- могут отображаться визуальные marks, если сторонний shell уже эмитит OSC 133;
- пользователь может включить интеграцию без перезапуска приложения, но требуется новая PTY-сессия.

### 3.8. Поведение SSH, tmux и вложенных shell

Для MVP:

- `ssh`, `tmux`, `screen`, `docker exec -it`, `kubectl exec -it` рассматриваются как одна длительная интерактивная команда внешней shell-сессии;
- внутри неё Nexus работает как классический терминал;
- удалённые/вложенные OSC 133 не должны безусловно изменять lifecycle внешнего блока;
- выход из вложенной среды завершает исходный блок через локальный shell hook;
- глубокая семантическая интеграция с remote shell и tmux — post-MVP.

### 3.9. Действия блока

Обязательные для MVP:

- Copy command;
- Copy visible output;
- Copy full textual output;
- Rerun command;
- Collapse/expand;
- Search within block;
- Jump to previous/next block;
- показать exit code и duration;
- показать CWD;
- прервать running block;
- очистить визуальную историю без выполнения `clear` в shell.

Post-MVP:

- export as Markdown/JSON;
- share link;
- annotate;
- pin;
- AI explain/fix;
- rerun in new pane/CWD/container.

### 3.10. Copy, selection и paste

- Выделение не должно изменять терминальный viewport.
- Double-click выбирает semantic word по terminal rules.
- Triple-click выбирает visual line.
- Drag между блоками поддерживается после стабилизации single-block selection.
- Copy удаляет padding terminal cells и корректно соединяет wrapped lines.
- По умолчанию soft-wrap не превращается в `\n`.
- OSC 8 hyperlink копируется как текст; URL доступен отдельным действием.
- OSC 52 clipboard write запрещён по умолчанию или требует policy-разрешения.
- Многострочный paste в `InlinePassthrough` использует bracketed paste, если foreground app включил режим.

### 3.11. Ошибочные состояния

UI обязан различать:

- shell executable not found;
- PTY open/spawn failure;
- PTY EOF;
- shell exit;
- shell integration unavailable;
- integration desynchronized;
- output truncated by configured cap;
- invalid UTF-8 stream — замена U+FFFD без потери parser state;
- renderer/font failure;
- child did not terminate;
- session closed while foreground job active.

---

## 4. Функциональные требования

### 4.1. Управление окнами, вкладками и сессиями

| ID | Требование | Приоритет |
|---|---|---|
| FR-WIN-001 | Приложение создаёт окно с одной вкладкой и одной PTY-сессией | Must |
| FR-WIN-002 | Пользователь создаёт и закрывает вкладки | Must |
| FR-WIN-003 | Каждая вкладка имеет независимый shell/PTY/scrollback | Must |
| FR-WIN-004 | При закрытии вкладки с foreground job показывается подтверждение | Must |
| FR-WIN-005 | Вкладка отображает CWD или заданный title | Should |
| FR-WIN-006 | Split panes | Post-MVP |

### 4.2. Native Input Editor

| ID | Требование | Приоритет |
|---|---|---|
| FR-IN-001 | UTF-8, grapheme-aware cursor movement | Must |
| FR-IN-002 | Selection, undo/redo, clipboard | Must |
| FR-IN-003 | Многострочный ввод | Must |
| FR-IN-004 | История команд текущей сессии | Must |
| FR-IN-005 | Глобальная локальная история | Should |
| FR-IN-006 | Базовая shell syntax highlighting | Should |
| FR-IN-007 | Filesystem completion | Post-MVP |
| FR-IN-008 | Shell-native completion/ZLE bridge | Post-MVP |
| FR-IN-009 | Draft сохраняется при переключении вкладок | Must |
| FR-IN-010 | IME на macOS | Must |

### 4.3. Терминальная эмуляция

| ID | Требование | Приоритет |
|---|---|---|
| FR-TERM-001 | Primary и alternate screen buffers | Must |
| FR-TERM-002 | VT100/VT220/xterm subset, предоставляемый выбранным core | Must |
| FR-TERM-003 | 16/256/truecolor | Must |
| FR-TERM-004 | SGR bold/italic/underline/strike/inverse/dim | Must |
| FR-TERM-005 | Wide chars, combining marks, emoji fallback | Must |
| FR-TERM-006 | Scroll regions, insert/delete line/cell | Must |
| FR-TERM-007 | Bracketed paste mode 2004 | Must |
| FR-TERM-008 | Focus reporting 1004 | Should |
| FR-TERM-009 | Mouse reporting 1000/1002/1003/1006 | Must для TUI |
| FR-TERM-010 | Application cursor/keypad modes | Must |
| FR-TERM-011 | OSC 0/1/2 title | Must |
| FR-TERM-012 | OSC 8 hyperlinks | Should |
| FR-TERM-013 | OSC 52 policy-gated clipboard | Should |
| FR-TERM-014 | Synchronized output mode 2026 | Should |
| FR-TERM-015 | Kitty keyboard protocol | Post-MVP, если core не покрывает стабильно |
| FR-TERM-016 | Sixel/Kitty/iTerm images | Out of scope |

### 4.4. Блоки

| ID | Требование | Приоритет |
|---|---|---|
| FR-BLK-001 | Блок создаётся при submit команды | Must |
| FR-BLK-002 | Граница output определяется shell integration | Must |
| FR-BLK-003 | Exit code и duration | Must |
| FR-BLK-004 | CWD at start/end | Must |
| FR-BLK-005 | Collapse/expand | Must |
| FR-BLK-006 | Copy command/output | Must |
| FR-BLK-007 | Rerun | Must |
| FR-BLK-008 | Search in block | Must |
| FR-BLK-009 | Virtualized off-screen rendering | Must |
| FR-BLK-010 | Metadata persistence between launches | Should |
| FR-BLK-011 | Full terminal replay | Post-MVP |

### 4.5. Shell Integration

| ID | Требование | Приоритет |
|---|---|---|
| FR-SH-001 | zsh integration | Must |
| FR-SH-002 | bash integration | Must |
| FR-SH-003 | OSC 133 A/B/C/D | Must |
| FR-SH-004 | OSC 7 CWD | Must |
| FR-SH-005 | Idempotent install/uninstall | Must |
| FR-SH-006 | Явное согласие на изменение rc | Must |
| FR-SH-007 | Не ломать сторонние hooks и prompt frameworks | Must |
| FR-SH-008 | Диагностика версии integration | Must |
| FR-SH-009 | fish integration | Post-MVP/Should после zsh+bash |
| FR-SH-010 | Remote/nested semantic integration | Post-MVP |

---

## 5. Нефункциональные требования

### 5.1. Производительность

- UI thread не выполняет блокирующий I/O.
- Обработка PTY не зависит от частоты рендера.
- Перерисовка инициируется damage-событиями, а не polling loop.
- Максимум один pending UI snapshot на pane; более новые заменяют старые.
- Не более одного `notify` на frame interval для непрерывного output, кроме input/cursor-critical событий.
- Невидимые блоки не shape-ятся и не paint-ятся.
- Текстовые layout/glyph runs кэшируются по generation/style/font.
- Большой completed block хранится в компактной структуре, не как GPUI tree из тысяч элементов.

### 5.2. Надёжность

- Panic в worker thread превращается в `PaneCrashed` с диагностикой, а не аварийно закрывает всё приложение, где это технически возможно.
- Все child processes должны быть reaped.
- Close session должен иметь конечный timeout.
- Любое чтение PTY обрабатывается до EOF без пропуска байтов.
- Все каналы имеют известную ёмкость и метрики заполнения.
- Shell integration updates выполняются атомарно.

### 5.3. Безопасность

- Terminal output считается недоверенным.
- Ограничивается максимальная длина OSC/DCS/APC payload.
- OSC 52 отключён или policy-gated; payload имеет size cap.
- Hyperlink activation разрешает только утверждённые URL schemes и требует явного клика.
- Отображаемый output никогда не интерпретируется как shell-команда.
- Локальная история хранится с user-only permissions.
- Не сохранять output по умолчанию до принятия отдельной privacy policy.
- Shell integration script имеет checksum/version и загружается только из локального trusted path.

### 5.4. Поддерживаемость

- `#![deny(unsafe_op_in_unsafe_fn)]` для workspace.
- `unsafe` допускается только в platform adapter и требует комментария инвариантов.
- Clippy warnings — deny в CI с утверждённым allowlist.
- Форматирование — `cargo fmt --check`.
- Архитектурные границы проверяются workspace dependencies.
- GPUI API не используется в `domain`, `terminal-core`, `session-runtime`.

### 5.5. Наблюдаемость

Локальные structured logs:

- session lifecycle;
- PTY read/write/resize errors;
- shell integration markers и invalid transitions;
- parser/renderer generation;
- dropped/coalesced UI snapshots;
- channel saturation;
- frame time;
- child exit status.

Логи не содержат полный command/output по умолчанию. Для debug capture пользователь включает отдельный режим с предупреждением.

---

# Часть II. System Architecture

## 6. Архитектурный обзор

### 6.1. Главная модель

```mermaid
flowchart LR
    UI[GPUI UI Thread] -->|PaneCommand| RT[Pane Runtime]
    RT -->|write/resize/close| PTY[portable-pty Master]
    PTY -->|raw bytes| RD[Blocking Reader]
    RD --> CORE[Terminal Core Worker]
    CORE --> TERM[alacritty_terminal::Term]
    CORE --> SEM[Semantic Marker State Machine]
    TERM --> SNAP[Render Snapshot / Damage]
    SEM --> BLOCK[Block Projection]
    SNAP --> UI
    BLOCK --> UI
    PTY --> CHILD[Interactive Shell / Foreground Process]
    CHILD --> PTY
```

### 6.2. Слои

1. **Platform Layer**
   - macOS application/window integration;
   - clipboard, notifications, menu, file paths;
   - platform-specific process helpers.

2. **PTY Session Runtime**
   - создание PTY;
   - spawn shell;
   - read/write/resize/close;
   - child lifecycle;
   - bounded channels.

3. **Terminal Core Adapter**
   - адаптация `alacritty_terminal::Term`;
   - terminal modes;
   - parser feed;
   - damage extraction;
   - terminal query replies;
   - immutable render snapshots.

4. **Semantic Protocol Layer**
   - OSC 133/7;
   - lifecycle state machine;
   - CWD/title/hyperlinks;
   - desync detection.

5. **Block Projection Layer**
   - связывает semantic markers с terminal lines/generations;
   - формирует `BlockRecord`;
   - snapshot completed output;
   - truncation/compaction.

6. **Application Domain**
   - workspace/tab/pane/block IDs;
   - settings;
   - history;
   - commands/actions.

7. **GPUI Presentation**
   - tab bar;
   - block list;
   - terminal canvas;
   - native editor;
   - focus/input routing.

### 6.3. Рекомендуемая структура Cargo workspace

```text
nexus-terminal/
├── Cargo.toml
├── crates/
│   ├── nexus-app/              # entry point, composition root
│   ├── nexus-domain/           # IDs, records, commands, settings
│   ├── nexus-session/          # PTY runtime, shell lifecycle
│   ├── nexus-terminal/         # alacritty adapter, protocol, snapshots
│   ├── nexus-ui/               # GPUI entities/elements/views
│   └── nexus-testkit/          # fixture shells, golden snapshots, stress tools
├── assets/
│   ├── shell-integration/
│   ├── themes/
│   └── fonts/                  # только лицензированные assets; не обязательны
├── tests/
│   ├── fixtures/
│   ├── vt/
│   └── e2e/
└── docs/
    ├── adr/
    ├── protocols/
    └── benchmarks/
```

Не рекомендуется дробить workspace на десятки микрокрейтов до появления реальной необходимости. Шесть границ достаточно для команды 2–4 человека.

---

## 7. Процессная и потоковая модель

### 7.1. Процессы MVP

MVP работает в одном application process:

- GPUI main/UI thread;
- per-pane runtime threads;
- shell и дочерние программы как отдельные OS processes под PTY.

Отдельный daemon/session broker откладывается. Это означает, что живые shell-процессы не переживают падение или перезапуск GUI.

### 7.2. Потоки одной панели

Прагматичная схема для `portable-pty`:

1. **PTY Reader Thread**
   - единственная задача — блокирующий `read()`;
   - помещает raw chunks в bounded queue;
   - не парсит и не вызывает UI.

2. **Pane Core Worker**
   - владеет `TerminalCore`, semantic state machine и block projection;
   - получает raw chunks и control commands;
   - применяет все байты последовательно;
   - генерирует latest render snapshot и domain events.

3. **PTY Writer Path**
   - отдельная bounded command queue;
   - запись выполняется worker-ом или отдельным writer thread, если write может задерживать parser/control handling;
   - для MVP предпочтителен отдельный writer thread при доказанной блокировке в stress test.

4. **Child Waiter**
   - ждёт завершения shell;
   - отправляет `ChildExited`;
   - может быть отдельным короткоживущим thread.

Для небольшого числа вкладок thread-per-pane приемлем и проще evented I/O. При появлении десятков панелей архитектура может перейти на kqueue/mio без изменения UI/domain contracts.

### 7.3. UI thread

UI thread:

- обрабатывает keyboard/mouse/IME;
- изменяет GPUI `Entity`;
- строит scene и paint commands;
- отправляет `PaneCommand`;
- принимает immutable snapshots/events;
- никогда не владеет PTY handle и не блокируется на mutex терминального ядра.

### 7.4. Каналы и backpressure

| Канал | Данные | Политика |
|---|---|---|
| Reader → Core | raw PTY chunks | bounded, bytes не теряются; reader блокируется при заполнении |
| UI → Runtime | write/resize/signal/close | bounded, команды сериализованы |
| Core → UI events | block lifecycle/errors | bounded, критичные события не теряются |
| Core → UI snapshot | terminal render snapshot | capacity 1/latest-wins |
| Runtime → logs | telemetry | bounded/drop non-critical |

Запрещается `UnboundedSender` для непрерывного terminal output.

### 7.5. Размер чанков и batching

Начальные значения, подлежащие benchmark:

- read buffer: 32–64 КБ;
- raw queue budget: 2–8 МБ на pane;
- render cadence: максимум один snapshot на 8–16 мс;
- немедленный snapshot для cursor/focus/input echo при малом output;
- max coalescing delay: 33 мс;
- synchronized output mode может удерживать repaint до `DECRST 2026`, но имеет watchdog 100 мс, чтобы сломанная программа не заморозила UI.

---

## 8. Управление состоянием и синхронизация с GPUI

### 8.1. Доменное состояние

```rust
struct WorkspaceState {
    tabs: Vec<TabId>,
    active_tab: TabId,
}

struct TabState {
    pane: PaneId,
    title: String,
    draft: InputDraft,
}

struct PaneViewState {
    session_status: SessionStatus,
    interaction_mode: InteractionMode,
    blocks: BlockTimeline,
    terminal_snapshot: Arc<RenderSnapshot>,
    viewport: ViewportState,
}
```

Это иллюстративные типы; точные API определяются реализацией.

### 8.2. GPUI Entities

Использовать актуальную модель GPUI `Entity<T>`/`Context<T>` и `cx.notify()`.

Рекомендуемые entities:

- `WorkspaceView`;
- `TabViewModel`;
- `PaneViewModel`;
- `InputEditor`;
- `SettingsStore`.

`TerminalCore` не является GPUI Entity и не читается напрямую во время paint.

### 8.3. Snapshot contract

`RenderSnapshot` должен быть immutable и versioned:

```rust
struct RenderSnapshot {
    generation: u64,
    dimensions: TerminalDimensions,
    display_offset: usize,
    rows: Arc<[RenderRow]>,
    cursor: RenderCursor,
    modes: TerminalModes,
    damage: DamageSet,
    title: Option<Arc<str>>,
}
```

Требования:

- snapshot не содержит ссылок с lifetime на `Term`;
- UI может безопасно хранить прошлый snapshot до замены;
- `generation` монотонен;
- damage относится к конкретной generation;
- full snapshot допустим на первом этапе, затем оптимизируется row sharing/copy-on-write.

### 8.4. Обновление UI

1. Core публикует snapshot/event.
2. GPUI async task получает сообщение.
3. `PaneViewModel` заменяет `Arc<RenderSnapshot>`.
4. Применяет `BlockEvent` к timeline.
5. Вызывает один `cx.notify()`.
6. Paint читает только immutable данные.

### 8.5. Почему не `Arc<Mutex<Term>>` в UI

Такой подход отклоняется, поскольку:

- paint может ждать parser thread;
- parser может ждать UI callback;
- mutex contention ухудшает frame pacing;
- сложно гарантировать непротиворечивый snapshot;
- повышается риск deadlock при resize/clipboard/title events.

---

## 9. Терминальное ядро

### 9.1. Принятое решение

Использовать `alacritty_terminal` как terminal state engine, сохраняя `portable-pty` для PTY lifecycle и GPUI для рендера.

`vte` остаётся частью стека как parser, но не является единственным уровнем эмуляции.

### 9.2. Почему не собственный `vte::Perform` + Grid в MVP

Самостоятельная реализация потребовала бы корректно реализовать:

- primary/alternate buffers;
- origin/margin modes;
- scroll regions;
- insert/delete operations;
- tabs и charset;
- save/restore cursor и attributes;
- wide/combining cells;
- line wrap flags и reflow;
- selection/search;
- mouse/focus/bracketed paste modes;
- terminal replies;
- OSC 8/52/title/palette;
- damage tracking;
- десятки xterm edge cases.

Это многомесячный отдельный проект и главный источник скрытых несовместимостей. Он не создаёт продуктовую дифференциацию Nexus.

### 9.3. Почему не `gpui-terminal` как единственная зависимость

На момент подготовки документа доступен молодой `gpui-terminal` 0.1.x, построенный поверх `alacritty_terminal`. Он полезен как:

- reference implementation;
- быстрый technical spike;
- источник input/render adapter patterns.

Но не принимается как безусловная production foundation до аудита, поскольку ранняя версия может иметь незавершённые selection/scrollback/mouse сценарии и жёстко связывает terminal core с GPUI. Nexus требуется собственная block projection и изоляция UI framework.

### 9.4. Авторитетное состояние на панель

На каждую PTY-сессию существует один `Term`:

- парсер не сбрасывается между командами;
- SGR/modes/tab stops сохраняются согласно терминальной семантике;
- alt screen является частью этого же `Term`;
- semantic markers записывают logical anchors в scrollback/generation;
- completed block извлекает проекцию нужного диапазона.

### 9.5. Block Projection вместо независимых Grid

```text
PTY byte stream
    ↓
Authoritative Term/Grid
    ├── Primary screen + scrollback
    ├── Alternate screen
    ├── modes/cursor/colors
    └── semantic anchors
           ├── Block 41 output start
           ├── Block 41 output end
           ├── Block 42 output start
           └── ...
```

Преимущества:

- progress bars работают естественно;
- `clear`, cursor addressing и scroll regions не ломаются искусственной границей блока;
- TUI не требуют другого parser;
- terminal query/reply сохраняет единый state;
- resize/reflow выполняется один раз.

### 9.6. Семантика `clear`

Команда `clear` очищает терминальный экран согласно VT, но продуктовая история не обязана удаляться.

Решение:

- core применяет `CSI 2J/3J` корректно;
- block projection создаёт новый visual epoch;
- прошлые blocks остаются в timeline, если пользователь не выбрал Clear History;
- текущая terminal surface соответствует ожидаемому shell поведению;
- визуальная история и эмуляция терминала не смешиваются.

### 9.7. Damage tracking

Использовать damage API terminal core:

- row-level dirty ranges для MVP;
- full damage при resize/font/theme changes;
- UI re-shape только изменённых строк;
- completed blocks больше не получают damage, кроме смены темы, если цвета хранятся семантически.

### 9.8. Terminal replies

Некоторые программы запрашивают состояние терминала. Core/runtime должен уметь отправлять ответы через writer queue:

- Device Status Report;
- cursor position report;
- primary device attributes;
- color queries, если поддерживаются;
- keyboard protocol negotiation, если включено;
- pixel/cell size, если протокол поддержан.

Ответы parser event handler никогда не пишут напрямую из core callback в PTY под тем же lock; они превращаются в `PaneCommand::WriteReply`.

### 9.9. Unicode и модель ячеек

- Терминальная сетка остаётся cell-based.
- Ширина определяется terminal core/Unicode width policy, а не произвольным результатом GPUI shaping.
- Combining marks прикрепляются к lead cell.
- Wide character занимает две cells и имеет spacer flag.
- Ambiguous-width policy конфигурируема post-MVP; для MVP — совместимая с Alacritty/default locale.
- Grapheme cursor нативного редактора и terminal cell cursor — разные модели и не должны использовать общий индекс.

### 9.10. Шрифты и shaping

- Пользователь выбирает monospace font.
- Fallback chain обязана поддерживать missing glyphs.
- Лигатуры по умолчанию отключены в terminal surface, поскольку могут нарушать строгое позиционирование cells.
- Лигатуры допускаются post-MVP только если shaped advance точно равен сумме cell widths.
- Background paint выполняется до glyph paint.
- Decoration paint: underline/strike/cursor — отдельными примитивами.
- Glyph/layout cache key включает font, size, scale factor, text, style, cell width policy.

### 9.11. Рендеринг GPUI

Рекомендуется custom terminal element/canvas, а не GPUI-элемент на каждую cell.

Paint pipeline:

1. Определить visible rows.
2. Сгруппировать background spans.
3. Сгруппировать glyph runs с одинаковыми style/font.
4. Shape только изменённые runs.
5. Нарисовать backgrounds.
6. Нарисовать glyphs.
7. Нарисовать decorations.
8. Нарисовать selection.
9. Нарисовать cursor.

Для block list используется двухуровневая виртуализация:

- блоки вне viewport не materialize-ятся;
- внутри большого блока shape-ятся только visible rows + overscan.

---

## 10. PTY и управление процессами

### 10.1. Создание PTY

`portable-pty` используется для:

- `native_pty_system()`;
- `openpty(PtySize)`;
- `SlavePty::spawn_command`;
- `MasterPty::try_clone_reader`;
- `MasterPty::take_writer`;
- `MasterPty::resize`;
- ожидания и завершения child.

### 10.2. Профиль shell

`ShellProfile`:

```rust
struct ShellProfile {
    executable: PathBuf,
    args: Vec<OsString>,
    env: BTreeMap<OsString, OsString>,
    working_directory: PathBuf,
    login: bool,
    shell_kind: ShellKind,
}
```

Определение default shell на UNIX выполняется через user account database (`getpwuid`), а `$SHELL` используется как override/hint. Путь проверяется на существование и executable permission.

### 10.3. Environment

MVP устанавливает:

```text
TERM=xterm-256color
COLORTERM=truecolor
TERM_PROGRAM=NexusTerminal
TERM_PROGRAM_VERSION=<semver>
NEXUS_TERMINAL=1
NEXUS_SHELL_INTEGRATION_VERSION=<version>
```

Не следует объявлять custom `TERM=nexus-terminal`, пока:

- не создан terminfo entry;
- не реализован installer `tic`;
- не определено поведение SSH на удалённых системах без entry;
- матрица capabilities не стабилизирована.

### 10.4. Read path

- Reader выполняет непрерывный blocking read.
- `Ok(0)` означает EOF.
- `Interrupted` повторяется.
- Остальные ошибки превращаются в `PtyReadFailed`.
- Bytes не декодируются в reader thread.
- Parser получает точную последовательность chunk-by-chunk.

### 10.5. Write path

Типы записей:

- submitted command;
- raw keyboard input;
- mouse reports;
- terminal replies;
- bracketed paste;
- focus reports.

Каждая запись имеет sequence number. Writer гарантирует FIFO. Частичные writes повторяются до завершения или ошибки.

### 10.6. Сигналы и control characters

В обычном случае Nexus отправляет control bytes, а line discipline PTY доставляет сигналы foreground process group:

- `Ctrl+C` → `0x03`;
- `Ctrl+Z` → `0x1A`;
- `Ctrl+\` → `0x1C`;
- Enter → `0x0D`;
- Backspace зависит от negotiated terminal behavior, обычно `0x7F`.

Прямой `kill()` используется только для lifecycle management при закрытии сессии, а не для обычных terminal shortcuts.

### 10.7. Resize

1. GPUI вычисляет pixel viewport.
2. Font metrics дают cell width/height.
3. Рассчитываются `cols/rows`, минимум terminal core.
4. Resize debounce 8–16 мс во время live drag.
5. Последний size всегда доставляется.
6. `MasterPty::resize` вызывается в runtime thread.
7. `Term::resize` применяется в том же порядке generation.
8. Pixel dimensions заполняются, если доступны.

### 10.8. Закрытие сессии

Политика:

1. Если shell idle — отправить graceful exit/close master.
2. Если foreground job — запросить подтверждение.
3. После подтверждения: закрыть writer/master, инициировать SIGHUP/terminate по доступному API.
4. Wait timeout, например 2 секунды.
5. Затем force kill.
6. Обязательно вызвать wait/reap.
7. UI показывает конечный status.

Точный signal sequence определяется platform adapter и тестируется на macOS.

---

## 11. Shell Integration

### 11.1. Назначение

Терминал не может надёжно отличить prompt, user input и command output только по байтам. Shell integration является кооперативным протоколом между shell и terminal UI.

### 11.2. Обязательные OSC

#### OSC 133 — semantic prompt

| Последовательность | Значение | Действие Nexus |
|---|---|---|
| `OSC 133;A ST` | Prompt start | начать prompt zone; закрыть незавершённый previous turn защитным правилом |
| `OSC 133;B ST` | Prompt end / input start | перейти в `NativePrompt`; активировать composer |
| `OSC 133;C ST` | Command output start / pre-exec | подтвердить `Running`, зафиксировать output anchor |
| `OSC 133;D;<exit> ST` | Command finished | завершить block, сохранить exit code и output end anchor |
| `OSC 133;D ST` | abort/cancel без статуса | завершить как cancelled/unknown |

`ST` принимается как `ESC \` и, для совместимости, BEL.

#### OSC 7 — current working directory

```text
OSC 7 ; file://<hostname>/<percent-encoded-path> ST
```

Требования:

- parse как URL, не конкатенировать строки вручную;
- percent-decode path;
- hostname использовать для определения local/remote context;
- отклонять недопустимые schemes;
- хранить CWD с generation/marker, поскольку CWD может измениться несколько раз внутри блока.

### 11.3. Дополнительные OSC

| OSC | Назначение | MVP policy |
|---|---|---|
| 0/1/2 | icon/window title | поддержать |
| 8 | explicit hyperlinks | поддержать после базового renderer |
| 52 | clipboard | gated/disabled по умолчанию |
| 4/10/11/12 | palette/default colors | обрабатывать согласно core capability |
| 1337 | iTerm user vars/extensions | parse только утверждённый subset; не source of truth |

### 11.4. State machine protocol validation

Нельзя безусловно принимать любые OSC 133, поскольку их может вывести foreground-программа.

Минимальная проверка:

- разрешённые переходы задаются таблицей;
- marker вне ожидаемого порядка логируется;
- `D` не создаёт блок без `Submitted/Running`, кроме сторонней интеграции fallback;
- nested-session markers во время активного outer command не должны разрушать timeline;
- при конфликте terminal correctness важнее block metadata: переход в degraded session block.

Post-MVP рекомендуется versioned Nexus marker с session identifier для надёжного различения локальной и вложенной интеграции. Он не должен заменять стандартный OSC 133, а служит дополнительным source-of-truth.

### 11.5. Установка shell integration

#### Принцип

MVP не должен незаметно изменять shell config. Используется явный opt-in и одна idempotent source-секция.

Пример zsh:

```zsh
# >>> Nexus Terminal Shell Integration >>>
if [[ "$TERM_PROGRAM" == "NexusTerminal" ]] && \
   [[ -r "$HOME/.local/share/nexus-terminal/shell/zsh-integration.zsh" ]]; then
  source "$HOME/.local/share/nexus-terminal/shell/zsh-integration.zsh"
fi
# <<< Nexus Terminal Shell Integration <<<
```

Пример bash аналогичен.

#### Требования к installer

- определить effective `ZDOTDIR` для zsh;
- учитывать отсутствующий rc-файл;
- сохранить encoding, line endings и permissions;
- найти существующий marker block и обновить его без дублирования;
- записать временный файл в той же директории;
- `fsync` и atomic rename;
- создать backup только при фактическом изменении;
- предоставить uninstall;
- не изменять rc при parse/permission error;
- показывать точный diff до подтверждения.

### 11.6. Почему не автоматический `ZDOTDIR` wrapper в MVP

Временный `ZDOTDIR` позволяет инжектить zsh integration без правки `.zshrc`, но имеет значительные compatibility edge cases:

- framework может интерпретировать `ZDOTDIR` как домашнюю директорию конфигурации;
- меняется default history path;
- пользовательский `ZDOTDIR` может быть переопределён в `.zshenv`;
- порядок global/user startup files становится хрупким.

Такой механизм допускается как отдельный эксперимент после MVP. Для первой версии прозрачная согласованная source-секция проще диагностируется и откатывается.

### 11.7. Zsh integration

#### Hooks

- `add-zsh-hook precmd`;
- `add-zsh-hook preexec`;
- `add-zle-hook-widget line-init` для точного события готовности line editor;
- `add-zsh-hook chpwd` или OSC 7 в precmd.

#### Последовательность

1. `precmd` первым действием сохраняет `$?` предыдущей команды.
2. Если команда была активна — эмитит `OSC 133;D;<status>`.
3. Эмитит `OSC 133;A`.
4. Эмитит `OSC 7`.
5. Shell/theme рисует prompt.
6. `zle-line-init` эмитит `OSC 133;B`.
7. Nexus отправляет command text и `CR`.
8. `preexec` эмитит `OSC 133;C`.

#### Ограничения

- hooks добавляются после user config, чтобы не перезаписывать theme hooks;
- integration не заменяет `precmd_functions` и `preexec_functions`;
- повторное source no-op;
- escape sequences оборачиваются как zero-width, если попадают в prompt;
- stdout hooks не должны выполнять внешние команды на каждом prompt без необходимости.

### 11.8. Bash integration

Bash сложнее, поскольку:

- `PROMPT_COMMAND` может быть строкой или массивом;
- `DEBUG` trap выполняется перед множеством simple commands, включая внутренние integration operations;
- нужно сохранить существующий trap;
- nested subshell и command substitution требуют guard.

#### Схема

- wrapper-функция добавляется в `PROMPT_COMMAND` без уничтожения пользовательского значения;
- prompt hook:
  - сохраняет `$?` первым действием;
  - эмитит D/A/OSC7;
  - устанавливает state `at_prompt`;
- `PS1` получает zero-width marker B в конце либо используется проверенный readline/prompt механизм;
- DEBUG trap при первом user command после prompt эмитит C и сбрасывает guard;
- integration internal functions исключаются из DEBUG logic;
- существующий DEBUG trap chain сохраняется, насколько позволяет Bash.

Bash integration должна основываться на отдельном тестовом наборе prompt configurations, включая Starship и сложный `PROMPT_COMMAND`.

### 11.9. Версионирование integration

Shell script сообщает:

- integration version;
- shell kind/version;
- capability flags.

Если standard OSC не предоставляет подходящего поля, версия передаётся через безопасный дополнительный user-var/private marker, который не отображается и игнорируется другими терминалами.

Runtime показывает состояния:

- Installed and current;
- Installed but outdated;
- Loaded from third-party integration;
- Not installed;
- Failed to load.

### 11.10. Desynchronization recovery

Триггеры:

- невозможный порядок markers;
- command submitted, но C отсутствует;
- C есть, D отсутствует после возврата явного prompt;
- nested remote markers;
- shell script unloaded.

Реакция:

1. Не останавливать PTY.
2. Пометить текущий block `metadata_unreliable`.
3. Переключить pane в interactive/degraded mode.
4. Предложить `Resynchronize at next prompt`.
5. Следующий валидный A/B может восстановить `NativePrompt`.
6. Не завершать долгую команду только по inactivity timeout.

Watchdog не должен считать отсутствие output признаком завершения: программа может законно ждать сеть, lock или stdin часами.

---

## 12. Input Routing и клавиатурные протоколы

### 12.1. Routing order

1. Global app shortcuts.
2. Window/tab shortcuts.
3. Native editor shortcuts, если `NativePrompt`.
4. Block navigation shortcuts, если terminal capture не активен.
5. Terminal input encoder.
6. PTY writer queue.

### 12.2. Shortcut conflicts

- `Cmd+C`: Copy в UI, если есть selection; иначе не отправлять ETX.
- `Ctrl+C`: ETX в running/capture mode; clear draft в native mode.
- `Cmd+V`: paste через активный editor/capture policy.
- `Ctrl+V`: передаётся приложению согласно terminal semantics.
- `Cmd+K`: product action Clear Visual History; не обязательно shell `clear`.
- Terminal apps не должны перехватывать macOS system shortcuts без явной настройки.

### 12.3. Legacy input encoding

Обязательна поддержка:

- printable UTF-8;
- arrows;
- Home/End/PageUp/PageDown;
- Insert/Delete;
- F1–F12;
- Shift/Alt/Ctrl combinations в xterm-compatible формате;
- application cursor mode;
- application keypad mode;
- bracketed paste;
- mouse reports SGR 1006.

### 12.4. Kitty keyboard protocol

Поддержка полезна для устранения неоднозначностей `Ctrl+I`/Tab, Esc/Alt и release/repeat events, но увеличивает матрицу тестов. Решение для MVP:

- не объявлять поддержку до прохождения conformance tests;
- если `alacritty_terminal` и input encoder предоставляют стабильный negotiated mode, включить behind feature flag;
- otherwise перенести в post-MVP.

---

## 13. Block storage и scrollback

### 13.1. Live representation

Пока команда выполняется:

- authoritative rows находятся в `Term`;
- BlockRecord хранит anchors/generation;
- UI использует current snapshot.

### 13.2. Completed representation

После завершения:

- извлечь logical lines между output anchors;
- сохранить styled runs и wrap metadata;
- удалить transient parser references;
- deduplicate/interner для style/color/hyperlink;
- текстовый plain representation строить лениво;
- большие blocks хранить chunked.

### 13.3. Limits

Начальная политика:

- общий scrollback pane: 100 000 logical lines по умолчанию;
- max retained live cells имеет memory budget;
- при превышении старые rows удаляются согласованно с block anchors;
- block получает `truncated_before`;
- UI явно показывает truncation;
- никогда не завершать process и не терять текущий parser state из-за UI limit.

### 13.4. Persistence MVP

Рекомендуемый компромисс:

- сохранять command metadata/history локально в SQLite;
- output persistence выключен по умолчанию;
- при включении хранить plain text или compressed styled chunks с лимитом;
- не пытаться сериализовать внутренние структуры `alacritty_terminal`;
- schema versioning обязательно.

Если сроки жёсткие, persistence output исключается из MVP, а command history хранится plain append-only/SQLite.

---

## 14. Рендеринг блочной ленты

### 14.1. Visual hierarchy

Блок не должен выглядеть как тяжёлая карточка с постоянной рамкой. Рекомендуется:

- тонкий separator;
- command line с повышенным contrast;
- status marker слева;
- metadata справа/под командой;
- output на основном terminal background;
- controls по hover;
- error code — цветовой и текстовый, не только цветовой сигнал.

### 14.2. Block header

Показывает:

- prompt context/CWD;
- command;
- running spinner или exit status;
- duration;
- collapse state;
- interactive/TUI badge при необходимости.

### 14.3. Completed TUI block

После выхода из alternate screen:

- не сохранять все промежуточные кадры;
- показать command, duration, exit code;
- при наличии primary-screen финального текста показать его;
- опционально показать «Interactive session completed»;
- не подменять это screenshot, если он не был явно записан.

### 14.4. Scrolling

- одна вертикальная scroll coordinate для block timeline;
- alternate screen имеет собственный terminal viewport;
- при входе в alt screen сохранить timeline offset;
- при выходе восстановить его;
- PageUp/PageDown в capture mode отправляются TUI, если modifier не обозначает app navigation.

---

## 15. Конфигурация

### 15.1. Формат

TOML или JSON с typed schema. Для Rust и ручного редактирования предпочтителен TOML.

### 15.2. Основные настройки MVP

- shell executable/args/login;
- initial CWD;
- font family/size/line height;
- theme/palette;
- cursor style/blink;
- scrollback limit;
- shell integration enablement;
- command history persistence;
- OSC 52 policy;
- keybindings;
- block density/metadata visibility.

### 15.3. Reload

- theme/font/keybindings применяются без перезапуска;
- shell profile — только к новым сессиям;
- scrollback reduction может сразу обрезать history после подтверждения;
- invalid config не уничтожает последнюю рабочую конфигурацию.

---

# Часть III. Architecture Decision Records

## ADR-001. GPUI как UI framework

**Статус:** Accepted with constraints.

### Контекст

Нужен нативный GPU-ускоренный UI, качественная работа с текстом, низкая latency и возможность custom rendering.

### Решение

Использовать GPUI и `gpui_platform`.

### Ограничения

- GPUI pre-1.0;
- pin exact released version или git revision;
- обновление только отдельным PR с migration checklist;
- GPUI types не выходят за `nexus-ui`/composition root;
- visual regression и startup test обязательны после update.

### Альтернативы

- wgpu + собственный window/text stack — слишком дорого;
- egui — проще, но менее подходит для сложного редактора и retained text UX;
- Electron/Tauri web UI — противоречит product constraints;
- iced/slint — требуют отдельной оценки text/terminal rendering.

### Последствия

Высокая скорость UI-разработки при принятом риске API churn.

---

## ADR-002. `alacritty_terminal` вместо собственного terminal state на `vte`

**Статус:** Accepted.

### Контекст

`vte` предоставляет parser state machine, но полный terminal emulator требует значительно большего объёма логики.

### Решение

Использовать `alacritty_terminal::Term` и связанные Grid/mode/damage типы. `vte` остаётся транзитивным parser component.

### Альтернативы

1. Собственный `vte::Perform` + Grid — rejected для MVP.
2. `wezterm-term` — зрелый, но более тесно связан с экосистемой WezTerm и может вносить больший dependency surface.
3. `gpui-terminal` — использовать как reference/spike, а не как архитектурную границу.

### Последствия

- быстрее достигается TUI compatibility;
- нужно адаптироваться к API `alacritty_terminal`;
- возможно pin/fork при несовместимых upstream changes;
- block semantics реализуются отдельно.

---

## ADR-003. Один авторитетный Terminal Core на pane

**Статус:** Accepted.

### Решение

Не создавать parser/grid на каждый block. Один `Term` обрабатывает всю PTY-сессию; Block Projection хранит semantic anchors и snapshots.

### Причина

VT modes и cursor operations не ограничены границами команд. Независимые Grid ломают compatibility и делают resize/reflow неоднозначным.

### Последствия

- корректная терминальная семантика;
- block extraction требует отдельного слоя;
- `clear` и truncation требуют product-specific policy.

---

## ADR-004. Single process + per-pane worker threads

**Статус:** Accepted for MVP.

### Решение

GUI и runtime находятся в одном процессе. Blocking PTY I/O вынесен в threads.

### Альтернативы

- отдельный session daemon — лучше crash isolation/persistence, но увеличивает IPC, packaging и lifecycle complexity;
- единый async reactor — труднее с blocking abstractions `portable-pty` и не даёт значимой выгоды при малом числе panes.

### Последствия

Простая реализация; live sessions не переживают GUI crash.

---

## ADR-005. Hybrid native/terminal input

**Статус:** Accepted.

### Решение

- shell prompt → native editor;
- running command primary screen → inline passthrough;
- alternate screen → fullscreen capture;
- no integration → classic terminal fallback.

### Последствия

Поддерживаются и блочный UX, и interactive CLI. Focus routing становится частью критической state machine и требует e2e tests.

---

## ADR-006. OSC 133 + OSC 7 как публичный shell protocol

**Статус:** Accepted.

### Решение

Использовать общепринятые semantic prompt markers и CWD URL.

### Дополнение

Versioned Nexus marker/session ID допускается post-MVP для nested-shell robustness, но не заменяет стандартные OSC.

### Последствия

Интеграция совместима с внешними prompt tools; стандарт не является security boundary и требует validation.

---

## ADR-007. Явная source-интеграция в rc для MVP

**Статус:** Accepted.

### Решение

С согласия пользователя installer добавляет ограниченную marker-секцию, source-ящую versioned script.

### Альтернативы

- `ZDOTDIR`/temporary rc injection — deferred из-за compatibility risk;
- полная ручная установка — остаётся доступной, но не основной UX;
- shell wrapper/nested shell — rejected из-за job control и startup semantics.

### Последствия

Прозрачность и простой rollback; требуется осторожное редактирование пользовательских файлов.

---

## ADR-008. Bounded queues и latest-wins snapshots

**Статус:** Accepted.

### Решение

Parser получает все bytes, но UI не обязан увидеть каждый промежуточный кадр. Render snapshots коалесцируются.

### Последствия

Предсказуемая память и smooth UI. Нельзя использовать UI snapshot stream для записи полного terminal replay.

---

## ADR-009. `TERM=xterm-256color` в MVP

**Статус:** Accepted temporarily.

### Решение

Не выпускать custom terminfo до стабилизации capabilities.

### Последствия

Высокая совместимость, но нельзя заявлять capabilities, которых нет в xterm profile. Custom terminfo — отдельный milestone.

---

## ADR-010. macOS-first и отсутствие split panes в MVP

**Статус:** Accepted.

### Решение

MVP оптимизируется под одну pane на tab и macOS. Domain IDs допускают будущие splits.

### Последствия

Снижается scope и риск. Linux/Windows и multipane добавляются после terminal core stabilization.

---

# Часть IV. План реализации MVP

## 16. Команда и предпосылки оценки

Оценка рассчитана для:

- 2 опытных Rust-разработчиков full-time;
- 1 product/UI designer part-time;
- QA/manual testing part-time;
- готового macOS signing/packaging pipeline вне критического пути либо отдельного инженера.

Ориентир: 12–16 недель до dogfood MVP. Это не fixed-price commitment; срок зависит от GPUI integration и terminal compatibility findings.

---

## 17. Этап 0 — Architecture Spike и baseline (1–2 недели)

### Задачи

- создать Cargo workspace;
- зафиксировать GPUI revision;
- открыть GPUI window и custom canvas;
- поднять `portable-pty` shell;
- подключить `alacritty_terminal`;
- отрисовать primary grid;
- реализовать write/resize;
- проверить `vim`, `htop`, `less` в обычном terminal view;
- измерить startup/RSS/frame baseline;
- провести аудит `gpui-terminal` как reference.

### Результат

Технический прототип обычного терминала без blocks.

### Exit criteria

- shell стабильно запускается;
- ввод/вывод работают;
- resize не ломает TUI;
- нет I/O на UI thread;
- принято окончательное API terminal adapter.

---

## 18. Этап 1 — Production terminal core и renderer (2–3 недели)

### Задачи

- primary/alternate screen;
- terminal modes/input encoder;
- mouse/focus/bracketed paste;
- Unicode/wide cell rendering;
- selection/copy baseline;
- damage snapshots;
- bounded channels/backpressure;
- child lifecycle;
- stress fixtures;
- OSC title и basic hyperlinks.

### Exit criteria

- утверждённая TUI matrix работает в classic mode;
- `yes` не замораживает UI;
- rapid resize не приводит к panic/deadlock;
- child exit/restart обрабатываются;
- render snapshot API стабилен.

---

## 19. Этап 2 — Native editor и Block Projection (2–3 недели)

### Задачи

- native multiline input;
- submit через line editor shell;
- `BlockRecord` lifecycle;
- semantic anchors;
- live/completed block rendering;
- collapse/copy/rerun;
- virtualized timeline;
- visual styling по референсу;
- current CWD header.

На этом этапе boundaries могут использовать test shell integration fixture до готовности production scripts.

### Exit criteria

- команды исполняются через native editor;
- каждый тестовый command создаёт корректный block;
- progress bars не создают дубликаты строк;
- `clear` не удаляет product history;
- 50 000 строк не создают 50 000 GPUI nodes.

---

## 20. Этап 3 — Shell Integration и interaction modes (2–3 недели)

### Задачи

- production zsh script;
- bash script;
- installer/uninstaller;
- OSC 133/7 parser state machine;
- `NativePrompt`/`InlinePassthrough`/`AlternateScreenCapture`;
- desync recovery;
- nested session degradation;
- Starship/Oh My Zsh/Powerlevel10k tests;
- password/REPL/ssh/tmux scenarios.

### Exit criteria

- exit code/duration/CWD точны;
- `sudo`, Python REPL и SSH получают ввод;
- vim/htop/tmux работают в fullscreen capture;
- integration install полностью обратим;
- отсутствие integration не блокирует terminal use.

---

## 21. Этап 4 — Стабилизация и dogfood release (3–4 недели)

### Задачи

- поиск по block/timeline;
- command history;
- settings/theme/font;
- accessibility baseline;
- performance profiling;
- crash/error UX;
- soak/stress/conformance tests;
- debug bundle без command content по умолчанию;
- CI, release build, signing/notarization при наличии scope;
- внутренний dogfooding.

### Exit criteria

- команда использует Nexus как основной терминал 7 дней;
- нет P0/P1 defects;
- performance budgets соблюдаются или формально пересмотрены;
- известные ограничения документированы;
- rollback shell integration проверен.

---

# Часть V. Тестирование и приёмка

## 22. Unit tests

### Terminal protocol

- OSC terminators BEL/ST;
- split sequence across read chunks;
- oversized OSC rejection;
- malformed parameters;
- OSC 133 transition table;
- OSC 7 URL parsing;
- nested marker cases.

### Block model

- normal success/failure;
- cancellation;
- missing C/D;
- duplicate markers;
- CWD changes;
- truncation anchors;
- clear epochs.

### Input

- CR submission;
- bracketed multi-line paste;
- partial write;
- UTF-8/IME;
- modifier mapping.

---

## 23. Golden terminal tests

Fixture отправляет byte streams, затем сравниваются:

- grid cells;
- flags/styles;
- cursor;
- modes;
- scrollback;
- rendered snapshot;
- block projection.

Golden tests должны включать последовательности, разбитые по любым границам chunks.

---

## 24. Compatibility matrix

### Обязательные программы MVP

| Категория | Программы/сценарии |
|---|---|
| Shell | zsh, bash |
| Prompt | default, Oh My Zsh, Starship, Powerlevel10k |
| Editors | vim, neovim |
| Pagers/monitoring | less, htop или btop, top |
| Multiplexer | tmux как session block |
| Build output | cargo build/test, npm/pnpm install, make |
| Progress | curl, git clone/fetch, docker build |
| REPL | python, node |
| Privilege | sudo password prompt |
| Remote | ssh interactive session |
| Fuzzy/UI | fzf |
| Signals | Ctrl+C, Ctrl+Z, shell job control |

### Критерий

Для каждого сценария фиксируются:

- rendering correctness;
- keyboard correctness;
- resize correctness;
- entry/exit from alt screen;
- block lifecycle;
- no crash/hang;
- known visual deviations.

---

## 25. Stress tests

- `yes` с остановкой через Ctrl+C;
- `cat /dev/urandom | base64` с ограниченным временем;
- 1 000 000 коротких строк fixture;
- быстрый resize 1000 раз;
- open/close 100 sessions;
- kill shell externally;
- child ignores termination;
- output while UI tab is hidden;
- sleep/wake macOS;
- scale factor/display switch;
- malformed escape fuzzer corpus.

---

## 26. Performance benchmarks

1. Parser throughput без UI.
2. Snapshot creation throughput.
3. Paint 24×80, 60×200, 100k scrollback.
4. Live 10k lines/s.
5. TUI 60 FPS update fixture.
6. Block virtualization 10 000 blocks.
7. Native editor 100k-char draft — не обязательный пользовательский сценарий, но useful guard.
8. Startup breakdown: app, window, PTY, shell, first prompt.

Каждый benchmark сохраняет baseline в CI, но performance gate включается только на стабильном macOS runner или локальном release benchmark host.

---

# Часть VI. Риски

## 27. Реестр ключевых рисков

| ID | Риск | Вероятность | Влияние | Митигирование |
|---|---|---:|---:|---|
| R-01 | GPUI breaking changes | Высокая | Среднее | pin revision, adapter layer, controlled upgrades |
| R-02 | Terminal core API churn | Средняя | Высокое | adapter crate, lockfile, optional fork |
| R-03 | Shell integration conflicts | Высокая | Высокое | idempotent hooks, matrix tests, fallback mode |
| R-04 | Nested shell markers corrupt blocks | Средняя | Высокое | validation, degrade to session block, future session marker |
| R-05 | Large output memory growth | Высокая | Высокое | bounds, virtualization, compaction, truncation |
| R-06 | UI frame drops during output | Средняя | Высокое | latest-wins snapshots, damage, caches |
| R-07 | Unicode/font inconsistencies | Высокая | Среднее | cell model, fallback tests, ligatures off |
| R-08 | PTY lifecycle leaks/zombies | Средняя | Высокое | waiter, close state machine, soak tests |
| R-09 | Writer blocks UI/core | Средняя | Высокое | dedicated queue/thread, no UI writes |
| R-10 | macOS IME/accessibility complexity | Средняя | Среднее | early spike, GPUI APIs, manual test plan |

### 27.1. ANSI/VT и блоки

Главная защита — не изменять семантику терминального ядра ради blocks. Блоки строятся как projection. Любой output, который невозможно корректно представить как статический block, остаётся terminal surface/session block.

### 27.2. PTY deadlock и backpressure

- read всегда активен;
- renderer не блокирует parser;
- writer отделён от UI;
- bounded queues;
- saturation metrics;
- stress test с foreground process, не читающим stdin.

### 27.3. Shell integration

Нельзя завершать block по inactivity. Надёжные признаки — markers и shell lifecycle. При потере markers продукт деградирует, но не подделывает metadata.

### 27.4. Производительность block list

Нельзя создавать retained UI subtree на строку/cell. Terminal surface рисуется одним custom element; completed output chunked и virtualized.

### 27.5. Зависимость от upstream

Для GPUI и terminal core необходим dependency update policy:

- monthly review;
- security updates отдельно;
- upgrade branch;
- conformance suite до merge;
- возможность временного fork только с owner и exit plan.

---

# Часть VII. Definition of Done

## 28. MVP считается готовым, когда

1. На macOS запускаются zsh и bash профили.
2. Native editor выполняет однострочные и многострочные команды.
3. Shell integration точно создаёт blocks с exit code, duration и CWD.
4. `sudo`, REPL и SSH работают через inline passthrough.
5. vim/neovim/htop/less/tmux работают через terminal capture без потери клавиш и resize.
6. Большой output не блокирует UI и не создаёт неограниченную очередь.
7. Blocks можно сворачивать, копировать, искать и повторно запускать.
8. Без shell integration терминал остаётся полностью используемым в classic mode.
9. Installer shell integration идемпотентен и обратим.
10. Stress/compatibility test plan пройден.
11. Нет открытых P0/P1 дефектов.
12. Документированы ограничения и политика данных.

---

# Приложение A. Основные типы событий

```rust
enum PaneCommand {
    SubmitCommand { block_id: BlockId, text: Arc<str> },
    WriteInput(Bytes),
    Paste(Bytes),
    Resize(TerminalDimensions),
    SetFocus(bool),
    Interrupt,
    Close(ClosePolicy),
}

enum RuntimeEvent {
    SnapshotReady(Arc<RenderSnapshot>),
    Semantic(SemanticEvent),
    Block(BlockEvent),
    TitleChanged(Arc<str>),
    Bell,
    ChildExited(ExitReason),
    Error(RuntimeError),
}

enum SemanticEvent {
    PromptStart,
    PromptEnd,
    CommandOutputStart,
    CommandFinished { exit_code: Option<i32> },
    WorkingDirectoryChanged(Url),
}

enum InteractionMode {
    NativePrompt,
    InlinePassthrough,
    AlternateScreenCapture,
    ClassicTerminalFallback,
    Disconnected,
}
```

Код иллюстративный и не является требованием к exact naming.

---

# Приложение B. Матрица протоколов MVP

| Протокол/режим | Статус |
|---|---|
| UTF-8 | Must |
| VT100/VT220 base через core | Must |
| xterm SGR/256/truecolor | Must |
| Primary/alternate screen | Must |
| DECSET 1049/1047/47 | Must |
| Bracketed paste 2004 | Must |
| Focus 1004 | Should |
| Mouse 1000/1002/1003 + SGR 1006 | Must для TUI |
| OSC 0/1/2 | Must |
| OSC 7 | Must |
| OSC 8 | Should |
| OSC 52 | Gated |
| OSC 133 | Must |
| Synchronized output 2026 | Should |
| Kitty keyboard | Feature flag/Post-MVP |
| Sixel/Kitty graphics | Out of scope |

---

# Приложение C. Рекомендуемые зависимости

| Крейт | Назначение | Политика |
|---|---|---|
| `gpui`, `gpui_platform` | UI/window/text/GPU | pin exact version/revision |
| `portable-pty` | cross-platform PTY | accepted |
| `alacritty_terminal` | terminal state/grid/modes/parser integration | accepted через adapter |
| `bytes` | immutable byte chunks | accepted |
| `flume` или `crossbeam-channel` | bounded sync channels | выбрать один |
| `parking_lot` | локальные locks вне UI hot path | optional |
| `url` | OSC 7/8 parsing | accepted |
| `percent-encoding` | URL path handling | если не покрыто `url` |
| `serde`, `toml` | settings | accepted |
| `rusqlite` | history metadata | optional MVP |
| `tracing` | structured logs | accepted |
| `thiserror`, `anyhow` | typed/library + app errors | accepted |
| `uuid`/`ulid` | stable IDs | accepted |

Не добавлять Tokio только ради timer/channel, если GPUI executor и обычные threads покрывают задачу. Два runtime увеличивают lifecycle complexity. Решение о Tokio принимается отдельным ADR при появлении сетевых/async требований.

---

# Приложение D. CI и quality gates

Минимальный CI:

- `cargo fmt --check`;
- `cargo clippy --workspace --all-targets`;
- unit/golden tests;
- macOS build;
- dependency/license audit;
- shell script lint (`shellcheck`, где применимо);
- integration script tests в zsh/bash;
- artifact smoke launch на macOS runner, если доступен GUI environment;
- manual release workflow для signing/notarization.

Рекомендуемые дополнительные проверки:

- `cargo deny`;
- fuzz target для escape parser/semantic pre-parser;
- Miri для отдельных pure-state modules;
- sanitizer/nightly job по расписанию, не блокирующий каждый PR.

---

# Приложение E. Проверенные технические основания

1. [GPUI README: framework остаётся pre-1.0, использует hybrid immediate/retained model и платформенный слой](https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md)
2. [portable-pty: cross-platform PTY API, reader/writer/master/resize lifecycle](https://docs.rs/portable-pty/latest/portable_pty/)
3. [alacritty_terminal: Term, Grid, RenderableContent, modes, damage и event loop](https://docs.rs/alacritty_terminal/latest/alacritty_terminal/)
4. [OSC 133 FinalTerm/iTerm semantic prompt sequences](https://iterm2.com/documentation-escape-codes.html)
5. [WezTerm shell integration: OSC 7, OSC 133 и user vars](https://wezterm.org/shell-integration.html)
6. [VS Code terminal shell integration и автоматическая/ручная injection model](https://code.visualstudio.com/docs/terminal/shell-integration)
7. [xterm control sequences, alternate screen и bracketed paste](https://invisible-island.net/xterm/ctlseqs/ctlseqs.html)
8. [Kitty keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/)
9. [Zsh hook functions и ZLE hook widgets](https://zsh.sourceforge.io/Doc/Release/User-Contributions.html)
10. [Bash manual: DEBUG trap и interactive shell hooks](https://www.gnu.org/software/bash/manual/)

---

# Приложение F. Открытые вопросы перед началом реализации

Решить на engineering kickoff:

1. Какой exact GPUI release/revision фиксируется?
2. Используется ли published `alacritty_terminal` или pinned git revision?
3. Нужна ли SQLite history в MVP или только in-memory + shell history?
4. Поддерживается ли Intel macOS как blocking target?
5. Включать ли OSC 8 в Sprint 1 или Sprint 4?
6. Какой максимальный scrollback budget по умолчанию?
7. Нужен ли custom title bar с первого релиза или допустим системный title bar в раннем dogfood?
8. Требуется ли notarized distributable в MVP или достаточно developer build?
9. Какая политика OSC 52 по умолчанию: deny или ask?
10. Нужна ли fish integration до публичного beta?

---

**Конец документа.**
