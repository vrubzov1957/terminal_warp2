# Nexus Terminal
## Продуктовая карта реализации по пяти техническим заданиям

**Версия:** 1.0  
**Дата:** 29 июля 2026 года  
**Назначение:** руководство для владельца продукта, руководителя разработки и команды. Объясняет простым языком, зачем нужен каждый из пяти этапов, что именно на нём создаётся, какой результат получает пользователь и по каким признакам этап можно принять.

---

# 1. Вся стратегия в одном абзаце

Пять ТЗ описывают последовательное превращение Nexus:

```text
Надёжный нативный терминал
→ удобный умный терминал
→ терминал с полноценным SSH
→ local-first инструмент управления инфраструктурой
→ рабочая среда проектов, локальных процессов и серверов
```

Каждый следующий этап использует предыдущий как фундамент. Следующий слой нельзя считать способом «прикрыть» недоделки предыдущего.

---

# 2. Пять этапов в одной таблице

| Этап | Файл | Что строим | Что меняется для пользователя |
|---|---|---|---|
| 1 | `TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md` | Терминальное ядро, PTY, блоки, нативный ввод, вкладки, TUI-совместимость | Команды и результаты становятся структурированными блоками, но terminal остаётся настоящим и совместимым |
| 2 | `TZ_ADR_Nexus_Terminal_Ergonomics_Addendum_v1.md` | История, `Ctrl+R`, `Ctrl+T`, completion, ghost text, подсветка, Git-контекст | Меньше повторного ввода, быстрее поиск команд, файлов и аргументов |
| 3 | `TZ_ADR_Nexus_Terminal_SSH_Manager_Smart_Transfer_v1.md` | SSH Manager, безопасная аутентификация, SFTP, transfer queue, forwarding | Локальная и удалённая работа объединяются в одном приложении |
| 4 | `TZ_ADR_Nexus_Terminal_Local_First_Infra_as_Files_Multi_Host_v1.md` | Hosts, groups, snippets, runbooks и policies как файлы; multi-host; Remote Edit | Конфигурация принадлежит пользователю, хранится в Git и работает без обязательного облака |
| 5 | `TZ_ADR_Nexus_Terminal_Project_Workspace_Tabs_Environment_Startup_v1.md` | Верхнеуровневые вкладки проектов, отдельные tabs, env, history и startup | Переключение происходит между целыми рабочими контекстами проектов |

---

# 3. Какой продукт должен получиться после всех пяти этапов

Пользователь сможет:

1. Работать в быстром нативном терминале.
2. Видеть команду, вывод, код завершения, длительность и директорию в одном блоке.
3. Использовать Vim, tmux, htop, sudo, REPL и другие обычные terminal-программы.
4. Искать старые команды через нативный `Ctrl+R`.
5. Искать файлы через `Ctrl+T`.
6. Получать completion и ненавязчивые продолжения команд.
7. Подключаться к сохранённым SSH-серверам.
8. Передавать файлы и управлять port forwarding.
9. Хранить hosts, groups, snippets и runbooks в обычной папке под Git.
10. Выполнять одну команду на группе серверов и видеть отдельный результат по каждому.
11. Редактировать remote files локальным редактором без ручного `scp`.
12. Открывать проекты как отдельные workspace-вкладки.
13. Иметь для каждого проекта свои terminal tabs, history, env и startup steps.
14. Использовать продукт без обязательного аккаунта и cloud backend.
15. Хранить секреты в OS Keychain, а не в TOML/Markdown/SQLite.

Итоговая продуктовая формула:

> Нативный local-first терминал с блочным UX, умным вводом, системным SSH, инфраструктурой как файлами и полноценными рабочими контекстами проектов.

---

# 4. Важное различие: два вида Workspace

## 4.1. Infrastructure Workspace

Это папка с описанием инфраструктуры:

- SSH hosts;
- группы серверов;
- auth references;
- forwarding profiles;
- snippets;
- runbooks;
- environments;
- safety policies.

Она отвечает на вопрос:

> С какими серверами и операционными сценариями мы работаем?

## 4.2. Project Workspace

Это конкретный проект:

- корень репозитория;
- `.nexus/workspace.toml`;
- собственные terminal tabs;
- environment;
- startup plan;
- история;
- Git-контекст;
- ссылки на SSH hosts.

Он отвечает на вопрос:

> Над каким проектом я сейчас работаю и какое рабочее окружение мне нужно?

## 4.3. Почему это нельзя объединять

Один Infrastructure Workspace может обслуживать много проектов. Один Project Workspace может ссылаться на несколько серверов из Infrastructure Workspace. Поэтому это отдельные домены и отдельные пользовательские сущности.

---

# 5. Этап 1 — надёжный нативный терминал

## 5.1. Зачем

Это основа всего продукта. Пока она нестабильна, нельзя надёжно добавлять history, overlays, SSH, fleet execution и workspaces.

Главная задача этапа:

> Доказать, что Nexus является хорошим терминалом, а не только красивым интерфейсом.

## 5.2. Пользовательские функции

- нативное поле ввода команды;
- многострочный ввод;
- отдельный блок на команду;
- вывод, exit code, duration и CWD в одном месте;
- copy command/output;
- rerun;
- collapse/expand;
- search внутри блока;
- несколько вкладок;
- прерывание команды;
- обычная работа с интерактивными CLI и TUI.

## 5.3. Архитектурный смысл простыми словами

- Реальные команды исполняет обычный shell.
- Nexus общается с shell через PTY.
- Для каждой pane существует одно настоящее terminal state.
- Блоки — это удобное представление terminal session, а не отдельные маленькие терминалы.
- Ввод до Enter хранится в нативном редакторе.
- Во время Vim/htop/sudo ввод передаётся terminal-программе.
- Если shell integration недоступна, приложение работает как обычный terminal.

## 5.4. Что не входит

- completion;
- расширенная история Nexus;
- SSH Manager;
- SFTP;
- Infra-as-Files;
- Project Workspace Tabs;
- AI;
- cloud sync.

## 5.5. Измеримая приёмка

| Показатель | Цель |
|---|---:|
| Отклик редактора, P95 | ≤ 16,7 мс |
| PTY byte → видимый кадр, P95 | ≤ 33 мс |
| UI stall при 10 000 строк/с | нет stall > 50 мс |
| Холодный запуск до prompt, P95 | ≤ 500 мс |
| CPU в простое | < 1% одного ядра |
| Память в простое | целевой бюджет ≤ 120 МБ |
| Непрерывный stress test | ≥ 8 часов |

Дополнительно:

- нет потери PTY-байтов;
- нет zombie child processes;
- resize и signals работают;
- Vim, tmux, htop, less, sudo и REPL проходят compatibility matrix;
- fallback без shell integration остаётся полноценным terminal;
- блоки корректно завершаются и показывают exit code.

## 5.6. Управленческая демонстрация

1. Запустить Nexus и получить prompt.
2. Выполнить команду и увидеть блок.
3. Показать duration и exit code.
4. Запустить большой вывод без зависания UI.
5. Открыть Vim или htop.
6. Вернуться из TUI без повреждения интерфейса.
7. Скопировать полный вывод прошлого блока.
8. Открыть и закрыть несколько вкладок без утечек.

## 5.7. Результат этапа

Nexus уже можно использовать как нативный block terminal на macOS.

## 5.8. Gate перехода

Этап 2 нельзя начинать как основной production-слой, пока:

- нестабилен native input;
- ломаются TUI;
- бывают PTY deadlocks;
- renderer зависает;
- shell integration регулярно создаёт ложные границы блоков.

---

# 6. Этап 2 — повседневная эргономика

## 6.1. Зачем

Этап 1 делает терминал надёжным. Этап 2 делает его удобным для постоянной работы.

Пользователь должен меньше:

- перепечатывать;
- вспоминать;
- искать;
- вручную вводить длинные пути и параметры.

## 6.2. Пользовательские функции

- локальная SQLite-история;
- `Ctrl+R` — нативный fuzzy-поиск истории;
- `Ctrl+T` — поиск файлов и директорий;
- completion;
- ghost suggestions;
- syntax/path highlighting;
- Git repository/branch/status;
- общий нативный overlay framework.

## 6.3. Архитектурный смысл

Native Input Editor остаётся единственным владельцем draft-команды.

Сервисы history, completion, filesystem и Git получают снимок ввода и возвращают результат. Каждый запрос имеет generation и cancellation. Устаревший ответ не может изменить уже обновившийся editor.

Ни один provider не имеет права:

- блокировать prompt;
- сам выполнять команду;
- перехватывать клавиши внутри TUI;
- менять terminal geometry.

## 6.4. Что не входит

- AI;
- cloud history;
- marketplace;
- полноценная эмуляция всех shell completion plugins;
- автоматическое выполнение suggestion;
- глубокая remote completion без SSH-интеграции.

## 6.5. Измеримая приёмка

### History

- поиск остаётся usable на 1 000 000 entries;
- `Ctrl+R` вставляет, но не исполняет команду;
- работает фильтрация по CWD/Git;
- `Esc` возвращает исходный draft;
- corruption SQLite не блокирует terminal;
- действует privacy/redaction policy.

### Completion

- первый полезный быстрый результат ≤ 50 мс P95;
- replacement range корректен;
- поздние batches не сбрасывают selection;
- failure одного provider изолирован;
- 10 000 open/close cycles без утечек;
- completion никогда не выполняет команду.

### Ghost и highlighting

- нет layout shift;
- нет заметного flicker;
- stale suggestion нельзя принять;
- IME/paste/selection не ломаются;
- parser не исполняет shell code;
- длинный ввод остаётся responsive.

### File picker и Git

- большие деревья не замораживают UI;
- `.gitignore` учитывается;
- quoting путей корректен;
- медленные mounts имеют timeout;
- Git не ходит в сеть;
- Git не запускается на каждое нажатие;
- Git failure не мешает работе.

## 6.6. Управленческая демонстрация

1. Получить ghost по началу старой команды.
2. Принять suggestion.
3. Найти команду через `Ctrl+R`.
4. Найти файл через `Ctrl+T`.
5. Открыть completion для Git.
6. Запустить Vim и убедиться, что Nexus не крадёт клавиши.
7. Отключить ergonomics и продолжить работу в базовом terminal.

## 6.7. Результат этапа

Nexus становится пригодным как основной ежедневный локальный terminal.

## 6.8. Оценка

Сумма обязательных этапов E1–E5 в ТЗ даёт ориентир примерно **11–16 недель**, без опционального completion sidecar. Это ориентир, а не договорный календарный срок.

## 6.9. Gate перехода

Перед SSH-этапом должны быть стабильны:

- tab/pane isolation;
- history repository;
- overlays;
- cancellation;
- file picker;
- privacy/redaction;
- отсутствие stale UI mutations.

---

# 7. Этап 3 — SSH Manager и Smart Transfer

## 7.1. Зачем

Nexus объединяет локальную и удалённую работу. Пользователю больше не требуется отдельная связка terminal + ручной ssh/scp + файловый клиент.

## 7.2. Пользовательские функции

- сохранённые hosts;
- folders, tags, favorites, recent;
- Quick Connect;
- импорт aliases из `~/.ssh/config`;
- SSH Agent, identity file, password, OTP, hardware key;
- ProxyJump;
- несколько SSH tabs через одну аутентификацию;
- SFTP file browser;
- upload/download;
- drag-and-drop;
- transfer queue, speed, ETA, cancel, retry;
- local/remote/dynamic forwarding;
- reconnect;
- Classic Remote и Enhanced Remote.

## 7.3. Архитектурный смысл

- Криптографию и SSH protocol реализует системный OpenSSH.
- Nexus управляет процессами и нативным UI.
- Отдельный master connection обслуживает несколько terminal/SFTP/forwarding channels.
- Interactive terminal проходит через PTY.
- Filesystem operations проходят через SFTP и не попадают в terminal parser.
- Remote listing не парсит текст `ls`.
- Passwords хранятся только в OS Keychain.
- `known_hosts` остаётся главным источником доверия.
- Background operations не могут скрытно ждать password/OTP.

## 7.4. Что не входит

- собственный SSH stack;
- cloud/team vault;
- mobile app;
- RDP/VNC;
- Mosh;
- transparent recovery живого remote process;
- хранение secrets в SQLite;
- отключение host-key verification.

## 7.5. Измеримая приёмка

### Connections

- первая аутентификация создаёт reusable master;
- вторая tab не запрашивает password/OTP;
- SFTP использует ту же authenticated connection;
- закрытие одной tab не закрывает остальные;
- stale socket безопасно восстанавливается;
- sleep/wake отражается корректно.

### Security

- неизвестный key показывает SHA-256 fingerprint;
- changed key блокирует connection;
- `StrictHostKeyChecking=no` запрещён;
- OTP не хранится;
- password сохраняется только в Keychain;
- agent forwarding и X11 forwarding по умолчанию выключены;
- secrets отсутствуют в SQLite/logs.

### SFTP и transfers

- нет парсинга `ls`;
- directory на 10 000 entries остаётся responsive;
- strange/non-UTF-8 filenames имеют определённую policy;
- large-file stress проходит;
- cancel/retry работают;
- network loss и disk full дают корректные состояния;
- partial file не выдаётся за completed;
- drag-and-drop имеет file-dialog fallback.

### Forwarding и remote terminal

- local/dynamic/remote forwarding работают;
- public bind вызывает warning;
- port conflict виден;
- loss master распространяется на forwards;
- 24-hour soak;
- Vim/tmux/htop/less/fzf, resize и signals проходят matrix.

## 7.6. Управленческая демонстрация

1. Импортировать SSH alias.
2. Подтвердить fingerprint.
3. Открыть две remote tabs после одной аутентификации.
4. Открыть file browser.
5. Перетащить файл из Finder.
6. Прервать и повторить transfer.
7. Запустить port forwarding.
8. Отключить сеть и увидеть disconnected state.
9. Переподключиться.
10. Открыть remote tmux/Vim.

## 7.7. Результат этапа

Nexus становится полноценным desktop SSH-клиентом и объединяет local/remote terminal workflow.

## 7.8. Оценка

Для двух senior Rust-разработчиков:

- минимальный SSH Manager: **6–8 недель**;
- production SSH Manager 1.0: **10–14 недель**;
- Enhanced Remote: ещё **2–3 недели**;
- Windows parity оценивается отдельно.

## 7.9. Gate перехода

Перед Infra-as-Files должны быть стабильны:

- connection broker;
- host identity;
- host-key trust;
- Keychain;
- SFTP;
- transfer recovery;
- background auth;
- typed SSH references.

---

# 8. Этап 4 — Infra-as-Files и multi-host

## 8.1. Зачем

Этап 3 делает Nexus функционально похожим на современный SSH-клиент.

Этап 4 создаёт собственное позиционирование:

> Инфраструктурные конфигурации принадлежат пользователю и живут в обычных файлах, а не в обязательном аккаунте приложения.

## 8.2. Пользовательские функции

- Infrastructure Workspace как обычная папка;
- hosts, groups, auth references, forwarding profiles;
- snippets;
- runbooks;
- environments и safety policies;
- file watcher;
- UI и внешний editor работают с одними файлами;
- Git-friendly diffs;
- local device bindings;
- migration из прежних SQLite hosts;
- multi-host execution;
- serial/parallel/rolling/canary strategies;
- per-host result blocks;
- retry failed only;
- Remote Edit через локальный editor.

## 8.3. Архитектурный смысл

- Файлы — source of truth.
- SQLite — только rebuildable index и runtime store.
- Один entity хранится в одном файле.
- Структурированные объекты используют TOML.
- Snippets/runbooks используют Markdown с TOML front matter.
- Secrets представлены logical references.
- UI saves atomic и не уничтожают comments.
- External edits проходят тот же validation pipeline.
- Active connection использует immutable config snapshot.
- Untrusted workspace не может выполнять snippets/runbooks.
- Multi-host использует frozen target plan и bounded concurrency.
- Remote Edit использует SFTP и conflict detection.

## 8.4. Что не входит

- собственный cloud sync;
- team billing/RBAC;
- secret sharing через Git;
- automatic Git pull/push/commit;
- Ansible/Terraform replacement;
- interactive multi-host shell;
- broadcast keystrokes;
- mobile app;
- полная workflow language;
- automatic trust cloned repository.

## 8.5. Измеримая приёмка

### Files/index

- 10 000 entities загружаются в целевом бюджете;
- search 100 000 indexed entities ≤ 16 мс P95;
- incremental one-file reload ≤ 50 мс P95;
- SQLite index можно удалить и rebuild;
- atomic save;
- comments и unknown fields сохраняются;
- merge conflict блокирует исполнение affected entity.

### Security/trust

- нет plaintext secrets;
- untrusted workspace не исполняет automation;
- raw unsafe SSH options блокируются;
- symlink/path escape блокируется;
- secret scanner работает;
- trust остаётся local.

### Multi-host

- plan может содержать 100 targets;
- контрольная нагрузка — 20 active hosts без UI stall;
- concurrency bounded;
- target list immutable после confirmation;
- production confirmation;
- no hidden auth;
- retry failed only;
- cancellation честно показывает ограничения остановки remote process.

### Remote Edit и hardening

- secure temp permissions;
- remote change вызывает conflict;
- editor atomic-save совместим;
- crash cleanup;
- 24-hour soak;
- no source corruption;
- stable schema declaration;
- security review.

## 8.6. Управленческая демонстрация

1. Открыть Git-папку infrastructure.
2. Изменить host через Zed/Vim.
3. Увидеть reload в Nexus.
4. Создать host через UI и показать небольшой Git diff.
5. Привязать local Keychain credential.
6. Запустить snippet на staging group.
7. Получить отдельный result block по каждому host.
8. Повторить только failures.
9. Открыть remote config через Remote Edit.
10. Продемонстрировать conflict protection.

## 8.7. Результат этапа

Nexus получает сильное local-first отличие от cloud-centric SSH-клиентов.

## 8.8. Оценка

Для двух senior Rust-разработчиков:

- Workspace core + migration: **6–8 недель**;
- snippets + multi-host: **5–6 недель**;
- Remote Edit + runbooks + hardening: **4–5 недель**;
- полный объём: **15–19 недель**.

## 8.9. Gate перехода

Перед Project Workspace Tabs должны быть готовы:

- stable workspace schemas;
- trust service;
- qualified host IDs;
- device bindings;
- watcher;
- immutable snapshots;
- secret separation;
- безопасное разрешение SSH references.

---

# 9. Этап 5 — Project Workspace Tabs

## 9.1. Зачем

Пятый этап организует работу не вокруг отдельных terminal tabs, а вокруг проектов.

Пользователь перестаёт каждый раз вручную:

- открывать каталог;
- создавать нужные tabs;
- выставлять env;
- активировать virtualenv;
- запускать dev server;
- открывать staging SSH;
- искать историю именно этого проекта.

## 9.2. Пользовательские функции

### Два уровня навигации

```text
Workspace Strip:
Global | Backend API | Frontend | Infrastructure Repo

Session Tabs внутри Backend API:
Shell | Tests | Dev Server | Staging SSH
```

### Для каждого проекта отдельно

- root;
- session tabs;
- active tab;
- drafts;
- history namespace;
- environment;
- shell profile;
- startup plan;
- restore policy;
- Git context;
- SSH references.

### Unified Session Launcher

Один поиск показывает:

- Project Workspaces;
- Infrastructure Workspaces;
- SSH hosts;
- recent sessions;
- local shell profiles;
- Quick Connect.

### Startup

После первого подтверждённого prompt выполняются видимые startup steps.

Каждый шаг имеет:

- block;
- output;
- exit code;
- duration;
- timeout;
- cancel/retry;
- failure policy.

Long-running commands выносятся в Task Session Templates.

## 9.3. Архитектурный смысл

- Project Workspace — top-level runtime context.
- Session Tab — конкретный process внутри него.
- Переключение workspace не перезапускает process.
- Environment immutable после spawn.
- Config changes применяются только к новым/restarted sessions.
- History остаётся в SQLite и получает stable `project_workspace_id`.
- Startup выполняется через обычный SubmitCommand/block lifecycle.
- Нет hidden `eval`.
- Нет synthetic key typing.
- Startup ждёт verified prompt.
- Crash restore не запускает executable steps автоматически.
- direnv/mise/asdf обнаруживаются, но Nexus не делает allow/install.

## 9.4. Что не входит

- live env switching;
- automatic deactivation;
- замена direnv/mise/asdf;
- full-disk scan;
- automatic `direnv allow`;
- plaintext secrets;
- восстановление живых процессов после crash;
- automatic restart dev servers;
- cloud workspace sync;
- IDE file explorer.

## 9.5. Измеримая приёмка

### Navigation

- launcher open ≤ 16 мс P95;
- search 10 000 registry items ≤ 16 мс P95;
- switch open workspace ≤ 16 мс P95;
- active tab restore за один frame;
- нет process restart при switch;
- draft не теряется.

### Config/environment

- config parse ≤ 10 мс P95;
- resolve 500 env vars ≤ 5 мс P95;
- deterministic merge;
- placeholder cycle detection;
- unset и secret binding;
- PATH warnings;
- old session остаётся на old snapshot;
- new session получает new generation.

### Startup

- только после verified prompt;
- visible block lifecycle;
- timeout/cancel/failure policy;
- switch не повторяет startup;
- crash restore не auto-runs;
- startup исключён из normal history;
- без shell integration startup pending/manual.

### History и adapters

- `Ctrl+R` по умолчанию scoped на project;
- можно расширить scope до global/host/repo;
- project move не теряет history благодаря stable ID;
- SSH session хранит project ID + host ID;
- direnv/mise/asdf обнаруживаются;
- no automatic allow/install.

### Reliability

- 24-hour soak;
- no duplicate startup;
- no draft loss;
- no secret leak;
- no terminal regression;
- config deletion не убивает running session;
- duplicate workspace ID требует решения.

## 9.6. Управленческая демонстрация

1. Открыть Backend API Workspace.
2. Увидеть Workspace Strip и Session Tabs.
3. Выполнить bootstrap.
4. Открыть Tests, Dev Server и Staging SSH.
5. Оставить draft.
6. Переключиться на Frontend.
7. Вернуться и восстановить draft/active tab.
8. Найти backend-команду через workspace-scoped `Ctrl+R`.
9. Изменить env config и увидеть stale-session marker.
10. Restart session и применить новый env.
11. Имитировать crash.
12. Убедиться, что restore не запускает startup автоматически.

## 9.7. Результат этапа

Nexus становится полноценной local-first рабочей средой для локальных проектов, процессов и серверов.

## 9.8. Оценка

Для двух senior Rust-разработчиков:

- core Project Workspace: **8–10 недель**;
- templates/adapters/hardening: ещё **4–6 недель**;
- полный объём: **12–16 недель**.

---

# 10. Что можно заявлять после каждого этапа

| После этапа | Корректное позиционирование |
|---|---|
| 1 | Нативный block terminal для macOS |
| 2 | Нативный терминал с умным вводом, историей и быстрым поиском |
| 3 | Нативный terminal + безопасный SSH-клиент и transfer manager |
| 4 | Local-first terminal, где инфраструктура хранится как пользовательские файлы |
| 5 | Local-first рабочая среда проектов, серверов и operational workflows |

---

# 11. Единая карта зависимостей

```text
Terminal Core
    ↓
Native Input + Blocks + Shell Lifecycle
    ↓
History + Completion + Pickers + Git
    ↓
SSH Broker + SFTP + Transfers + Forwarding
    ↓
Infra-as-Files + Trust + Multi-Host
    ↓
Project Contexts + Env + Startup + Session Layouts
```

| Функция | От чего зависит |
|---|---|
| History | надёжный command/block lifecycle |
| Completion | стабильный NativeInputEditor |
| SSH tabs | PaneSession и TUI fallback |
| SFTP UI | overlay/file picker framework |
| Multi-host | SSH background channels и blocks |
| Remote Edit | structured SFTP |
| Project history | history service + stable workspace ID |
| Project SSH tab | Infrastructure Workspace qualified host ID |
| Startup | verified prompt + standard SubmitCommand |
| Workspace restore | tab/session isolation + trust |

---

# 12. Общие правила управления roadmap

## 12.1. Не принимать этап по списку готовых кнопок

Этап закрывается только когда приняты четыре качества:

1. Функциональность.
2. Надёжность.
3. Безопасность.
4. Производительность.

## 12.2. Каждый этап должен пройти dogfooding

Минимум:

- этап 1 — ежедневные local commands;
- этап 2 — основной terminal команды разработки;
- этап 3 — реальные staging/VPS и transfers;
- этап 4 — реальный infrastructure Git repository;
- этап 5 — несколько реальных проектов с разными env и sessions.

## 12.3. Не добавлять следующий слой для маскировки проблем

- completion не исправляет медленный input;
- SSH UI не исправляет PTY leaks;
- file watcher не исправляет плохую identity model;
- restore не должен имитировать process continuity;
- startup automation не должна обходить trust.

## 12.4. macOS — первый блокирующий release target

Linux и Windows не должны автоматически расширять scope первого цикла. Архитектурные границы закладываются, но полноценная platform parity оценивается отдельно.

---

# 13. Релизные ворота

## Gate A — Terminal Foundation Ready

- PTY стабильна;
- TUI проходят matrix;
- нет UI deadlocks;
- input/output latency в бюджете;
- block lifecycle надёжен;
- fallback работает.

## Gate B — Daily Ergonomics Ready

- history и overlays стабильны;
- stale results не применяются;
- `Ctrl+R`/`Ctrl+T` не ломают TUI;
- privacy работает;
- provider failure не блокирует prompt.

## Gate C — Secure Remote Ready

- host-key flow;
- Keychain;
- one-auth-many-channels;
- SFTP;
- transfer recovery;
- no hidden prompts;
- forwarding hardening.

## Gate D — File-Native Infrastructure Ready

- stable schemas;
- file watcher;
- trust;
- qualified IDs;
- immutable snapshots;
- secrets separated;
- no source corruption.

## Gate E — Integrated Product Ready

- Project Workspace contexts;
- isolated history;
- deterministic env;
- visible startup;
- local/remote session templates;
- crash-safe restore;
- regression suite всех предыдущих gates.

---

# 14. Оценки из ТЗ

| Этап | Ориентир |
|---|---:|
| 1. Базовый terminal | требует отдельной декомпозиции базовых стадий |
| 2. Ergonomics | около 11–16 недель |
| 3. SSH Manager 1.0 | 10–14 недель |
| 3. Enhanced Remote | дополнительно 2–3 недели |
| 4. Infra-as-Files | 15–19 недель |
| 5. Project Workspaces | 12–16 недель |

Эти оценки нельзя механически складывать и выдавать как календарный срок:

- отдельные работы могут идти параллельно;
- часть функций уже может быть реализована;
- каждый документ содержит Must, Should и post-MVP;
- результаты spikes меняют объём;
- platform work оценивается отдельно.

Перед каждым этапом нужна новая декомпозиция фактической кодовой базы.

---

# 15. Предлагаемые продуктовые показатели после релизов

Это не Definition of Done, а показатели проверки ценности.

## После этапа 1

- crash-free sessions;
- доля пользователей с 20+ commands/day;
- block action usage;
- fallback frequency;
- session duration.

## После этапа 2

- history insertion rate;
- ghost acceptance rate;
- completion usage;
- `Ctrl+T` usage;
- provider timeout rate.

## После этапа 3

- saved hosts per user;
- master reuse rate;
- transfers per user;
- reconnect success;
- forwarding usage.

## После этапа 4

- workspaces inside Git repos;
- external edits;
- snippets/runbooks usage;
- multi-host run size;
- failed-only retry usage;
- Remote Edit usage.

## После этапа 5

- project workspaces per user;
- switches per day;
- startup success rate;
- workspace history usage;
- session templates per project;
- crash restore decisions.

Не собирать:

- команды;
- hostnames;
- file contents;
- repository URLs;
- секреты;
- полные пути без отдельного consent.

---

# 16. Краткий словарь

| Термин | Простое значение |
|---|---|
| PTY | Системный канал общения terminal с shell |
| Terminal Core | Экран, курсор, цвета, управляющие последовательности |
| Native Input | Графическое поле ввода команды |
| Block | Команда вместе с выводом и результатом |
| OSC 133 | Метки shell: prompt, запуск и завершение команды |
| OSC 7 | Метка текущей директории |
| Alternate Screen | Полноэкранный режим Vim/htop/tmux |
| Overlay | Нативное окно поиска/выбора |
| Generation | Номер версии запроса, защищающий от устаревшего ответа |
| OpenSSH Master | Одно SSH-соединение для нескольких каналов |
| SFTP | Структурированный протокол remote files |
| Infrastructure Workspace | Папка с hosts/groups/snippets/runbooks |
| Project Workspace | Проект с собственными tabs/env/history |
| Immutable Snapshot | Зафиксированная версия config для операции |
| Trust | Локальное разрешение выполнять команды из папки |
| Bootstrap | Начальные команды нового project session |
| Session Template | Описание вкладки shell/task/SSH |
| Multi-Host | Одна команда с отдельным результатом на каждом host |

---

# 17. Финальная управленческая формулировка

## Этап 1

Мы строим terminal, которому можно доверять.

## Этап 2

Мы делаем его быстрее и удобнее классических terminal-приложений в ежедневной работе.

## Этап 3

Мы объединяем local и remote workflow.

## Этап 4

Мы отдаём пользователю владение инфраструктурными данными и добавляем безопасные fleet-операции.

## Этап 5

Мы организуем работу вокруг проектов, их окружений, процессов, истории и серверов.

---

# 18. Итог

Пять ТЗ описывают одну последовательную продуктовую стратегию:

```text
Терминал
→ Умный терминал
→ SSH-клиент
→ Local-first инфраструктурный инструмент
→ Рабочая среда проектов и серверов
```

Такой порядок позволяет небольшой сильной команде сначала получить надёжное ядро, затем повседневную ценность, после этого remote capabilities, далее стратегическое отличие от cloud-centric SSH-клиентов и только затем полноценную организацию всей рабочей среды.

---

# 19. Исходные документы

1. `TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md`
2. `TZ_ADR_Nexus_Terminal_Ergonomics_Addendum_v1.md`
3. `TZ_ADR_Nexus_Terminal_SSH_Manager_Smart_Transfer_v1.md`
4. `TZ_ADR_Nexus_Terminal_Local_First_Infra_as_Files_Multi_Host_v1.md`
5. `TZ_ADR_Nexus_Terminal_Project_Workspace_Tabs_Environment_Startup_v1.md`

---

**Конец документа.**
