<p align="center">
  <img src="assets/icons/nexus-terminal-256.png" alt="Nexus Terminal" width="96">
</p>

<h1 align="center">Nexus Terminal</h1>

<p align="center">
  <strong>Настоящий shell. Нативный UX. Никакой войны с вашими привычками.</strong><br>
  Local-first терминал на Rust и GPUI для тех, кто любит CLI и не хочет превращать его в веб-приложение с задержкой между мыслью и символом на экране.
</p>

<p align="center">
  macOS first · Rust · GPUI · real PTY · block terminal · native composer · SSH/SFTP · local Cactus · Luau Skills
</p>

<p align="center">
  <img src="assets/screenshot.webp" alt="Nexus Terminal — основное окно" width="920">
</p>

> **Статус:** активная разработка. Основной блокирующий target — macOS 14+ / Apple Silicon. Базовый terminal + native ergonomics уже являются главным daily-driver фокусом; SSH, AI/MCP и Skills развиваются как отдельные слои и не должны ломать терминал, если выключены или недоступны.

---

## 🌵 Что это вообще такое?

**Nexus Terminal** — нативная рабочая среда поверх настоящего UNIX terminal stack.

Он не придумывает собственную shell, не просит забыть ваши aliases, `.zshrc`, Git, `ssh`, `tmux`, `fzf`, Claude Code или Codex CLI. Вместо этого Nexus старается сделать привычный CLI **быстрее, понятнее и удобнее**, оставив владельцем исполнения реальный shell.

Идея простая:

```text
ваши пальцы
    ↓
native composer
    ↓
реальный shell / PTY
    ↓
authoritative terminal state
    ↓
семантические blocks + history + search + Git + SSH + optional intelligence
```

Shell остаётся shell. `Enter` всё ещё означает «выполнить». А если выключить AI, приложение не впадает в экзистенциальный кризис. 🙂

---

## ⚡ Зачем Nexus

### Не заменить CLI — убрать трение вокруг него

Мы считаем, что сильная сторона терминала — **неблокирующий рабочий поток**. Поэтому улучшения должны помогать, а не становиться новым обязательным ритуалом.

- **Не меняем привычный workflow.** Ваши команды, shell-конфиги, aliases, functions и CLI-программы остаются вашими.
- **Не вставляем сеть в critical path.** Terminal input, PTY, history, highlighting и основные локальные сервисы не должны зависеть от облака.
- **Не исполняем «за вас» без спроса.** Suggestions, Cactus, history и completion сначала вставляют/предлагают текст. Выполнение остаётся отдельным действием пользователя.
- **Не создаём второй terminal truth.** Blocks — это семантическая проекция той же PTY-сессии, а не отдельные мини-терминалы внутри карточек.
- **Не делаем shell lookup на каждый символ.** Никаких `which`, `command -v` или subprocess-per-keystroke в hot path подсветки.
- **Не заставляем выбирать между красиво и быстро.** Renderer, input и async-сервисы проектируются вокруг bounded work, cancellation и stale-result protection.

Главная метрика здесь довольно человеческая: **как мало времени проходит между “я хочу сделать X”, нажатием клавиши и реакцией программы**.

---

## ✨ Что уже умеет Nexus

### 🖥️ Настоящий terminal core

- постоянные local shell sessions через PTY;
- authoritative terminal state на базе `alacritty_terminal`;
- совместимость с обычным terminal flow, включая foreground programs и alternate screen;
- semantic command blocks: команда, output, exit code, duration, CWD и lifecycle metadata;
- OSC 7 / OSC 133 / versioned Nexus integration для точных границ block lifecycle;
- bounded queues, scrollback и event-driven rendering вместо бездумной перерисовки всего transcript;
- tabs, восстановление контекста и безопасное создание **новой** session вместо притворного «воскрешения» старого процесса.

### ⌨️ Native composer без захвата shell

Draft до `Enter` принадлежит Nexus editor, исполнение — реальному shell.

- multiline input и AutoGrow;
- `Shift+Enter` для новой строки;
- история текущей session через `↑ / ↓`;
- fuzzy history через `Ctrl+R`;
- file/path picker через `Ctrl+T`;
- completion popup через `Ctrl+Space`;
- ghost suggestions из history/context;
- нативная подсветка команды, subcommand и существующих путей;
- aliases, shell functions, builtins и environment catalog загружаются из **реального пользовательского shell**, а не из приближённого списка;
- Git context рядом с prompt;
- editor остаётся отзывчивым даже пока shell ещё завершает startup: писать draft можно сразу, а PTY submission ждёт подтверждённого prompt.

### 🎨 Semantic highlighting без цирка на hot path

Nexus различает, например:

- 🟢 существующую команду / alias / live prefix;
- 🔴 подтверждённо отсутствующую команду;
- 🩵 subcommand;
- 🌿 существующий filesystem path;
- обычные args/options оставляет нейтральными.

Dynamic/unknown состояния не должны краситься в ошибку просто потому, что Nexus чего-то ещё не знает.

### 🌵 Cactus — командный ассистент, а не автопилот

Cactus сфокусирован на одном сценарии: **помочь получить CLI-команду, не вырывая пользователя из composer**.

- локальный Cactus/Needle path для поддерживаемых запросов;
- bounded semantic recipes и локальная проверка результата;
- tip появляется рядом с полем ввода и **не выполняется автоматически**;
- изменение draft мгновенно делает старый ответ stale;
- automatic tips остаются локальными;
- опциональный online fallback вызывается только явно (`Ctrl+Y`) и только если пользователь сам настроил provider profile;
- Private mode и runtime guards ограничивают контекст, где подсказки вообще допустимы.

То есть Cactus — это «подскажи команду», а не «держи root и удиви меня».

### 🔎 History, Search и Omnibox

- SQLite/WAL/FTS5 history с bounded retention и privacy controls;
- отдельные draft'ы Shell и Workspace Search;
- `Cmd+P` — Quick Open;
- `Cmd+Shift+F` — поиск по workspace;
- live `ripgrep`/`ignore` path без обязательной готовности отдельного индекса;
- результаты открывают файл/директорию через единый Open Target flow;
- search text никогда не должен случайно улететь в PTY как shell command.

### 🌿 Git Review

Встроенный read-only review локальных изменений:

- staged / unstaged / combined changes;
- untracked files, renames и binary cards;
- bounded parsing больших diff;
- virtualized rendering;
- word-level highlighting;
- открытие файла/строки через общий target adapter.

Git Review не делает `commit`, `push` или history rewrite за спиной пользователя.

### 🔐 SSH и remote workflows

Nexus не реализует собственную SSH-криптографию — и это намеренно.

Используется **system OpenSSH** и уже есть foundation для:

- saved hosts и import references из `~/.ssh/config`;
- ControlMaster broker;
- host-key / askpass flow;
- SSH tabs через тот же terminal pipeline;
- SFTP browser и file transfer;
- Remote Edit;
- local / remote / dynamic forwarding backend;
- Infrastructure Workspace с переносимыми host/config файлами и локальными credential references.

Полный Termius-класс UX всё ещё развивается; Classic SSH должен оставаться рабочим даже без enhanced semantics.

### 📁 Project Workspaces

Проект — это не просто случайный текущий `cwd`.

- `.nexus/workspace.toml`;
- stable workspace identity;
- отдельные tabs/drafts/history context;
- deterministic startup environment;
- trust boundary для startup/config;
- восстановление topology без ложного восстановления старых PID/PTY;
- local и SSH sessions в одном project context.

### 🤖 AI Ask / Analyze — опциональный слой

В репозитории есть native Rust foundation для AI Ask/Analyze:

- OpenAI, Anthropic и OpenAI-compatible provider profiles;
- streaming + cancellation;
- bounded/redacted context;
- локальное хранение credentials через platform keyring;
- без hidden shell и без silent file writes.

Это **не замена Claude Code CLI или Codex CLI**. Nexus скорее хочет быть хорошей terminal/workbench поверхностью, в которой такие инструменты удобно запускать и наблюдать.

### 🧩 Nexus Skills на Luau

Для небольших повторяемых workflows есть локальный runtime Mini-App/Skills:

- `skill.toml` + Lua/Luau entrypoint;
- SHA-256 validation;
- fresh bounded VM на action;
- capability-oriented Host API;
- декларативные permissions;
- локальная установка и dev workflow;
- без unrestricted ambient filesystem/process access.

Цель — дать простой кроссплатформенный scripting layer без необходимости превращать core терминала в browser plugin host.

### 🔌 MCP — по тем же границам доступа

Read-only MCP foundation использует Context Gateway и permission model приложения, а не прямой доступ к SQLite/PTY/UI internals. MCP по умолчанию отключён и не является условием нормальной работы terminal core.

---

## 🧭 Что Nexus **не** пытается заменить

| Уже есть хороший инструмент | Что делает Nexus |
|---|---|
| `zsh` / `bash` | даёт native composer, blocks, history и semantic UX вокруг настоящего shell |
| Oh My Zsh / shell plugins | переносит часть ergonomics в быстрый native слой, не запрещая сами плагины |
| `ssh` / `scp` / SFTP | использует системный OpenSSH и добавляет удобный local-first UI/workspace |
| Claude Code / Codex CLI | даёт производительный terminal renderer, tabs, project context и удобный launch surface |
| `fzf` / `ripgrep` | использует похожую keyboard-first идеологию для history/path/search UX |
| полноценная IDE | не пытается внезапно стать редактором на 17 миллионов строк кода |

Если коротко: **Nexus хочет расширять хороший CLI-опыт, а не объявлять его устаревшим.**

---

## ⌨️ Основные клавиши

| Действие | Клавиши |
|---|---|
| Отправить команду | `Enter` |
| Новая строка в composer | `Shift+Enter` |
| Session history | `↑` / `↓` |
| Fuzzy history | `Ctrl+R` |
| File/path picker | `Ctrl+T` |
| Completion | `Ctrl+Space` |
| Принять ghost suggestion | `→` в конце draft |
| Принять Cactus tip | `Tab` |
| Явно запросить online fallback Cactus | `Ctrl+Y` |
| Quick Open | `Cmd+P` |
| Workspace Search | `Cmd+Shift+F` |
| Reopen closed context как новую session | `Cmd+Shift+T` |

Контекстные клавиши подчиняются текущему interaction mode: в `tmux`, `vim`, TUI/alternate screen и foreground programs terminal ownership важнее красивого overlay.

### Настройка клавиш и `init.lua`

**Настройки → Keyboard shortcuts** показывают сгруппированную таблицу действий: нажмите клавишу справа, чтобы записать новое сочетание. Записанные клавиши сохраняются в `config.toml`, применяются сразу и переопределяют `init.lua`; сброс возвращает сочетание из `init.lua` или встроенный дефолт.

Для переносимых dotfiles есть опциональный Lua-слой (как в Rex/WezTerm): `init.lua` рядом с `config.toml` может вызывать `nexus.bind("ctrl+b>n", "next-tab")` и `nexus.unbind("cmd-k")`. Слой выключен в обычной сборке; включите его через `--features lua-config`. Подробности, API, безопасность и ограничения — в [`docs/CONFIG_LUA.md`](docs/CONFIG_LUA.md).

---

## 🧱 Стек

| Слой | Технология |
|---|---|
| Язык | **Rust 1.99.1**, edition 2024 |
| UI | **GPUI `gpui-pre 0.3.9`** |
| UI components | `gpui-component 0.7.3` на `gpui-base 0.7.3` + репозиторный semantic-input patch |
| Terminal state | `alacritty_terminal 0.25.1` |
| PTY | `portable-pty` |
| Async/runtime | Tokio + bounded channels/workers |
| History/storage | SQLite / WAL / FTS5 (`rusqlite`) |
| Search | `ripgrep`/`ignore`-style local search paths |
| SSH | system OpenSSH + ControlMaster + SFTP workflows |
| Skills | Luau через `mlua` |
| Local command intelligence | Cactus + Needle + собственный bounded semantic router |
| Secrets | OS keyring / credential references |

Workspace разбит на отдельные crates: terminal/session/domain/UI/history/ergonomics/SSH/search/Git/AI/MCP/Skills и другие сервисы не смешаны в один гигантский `main.rs`.

Подробнее: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

---

## 🚀 Быстрый старт на macOS

### Требования

- macOS 14+;
- Apple Silicon — основной blocking target;
- Xcode Command Line Tools;
- `rustup`;
- `cmake` и `pkg-config` (bootstrap установит через Homebrew, если Homebrew доступен);
- Python 3 + Pillow (bootstrap регенерирует repository icons);
- `just` — удобно, но не обязательно.

Если Xcode CLI tools ещё нет:

```bash
xcode-select --install
```

### 1. Подготовить окружение

```bash
./scripts/bootstrap-macos.sh
```

Bootstrap закрепляет Rust `1.99.1`, готовит точный локальный patch `gpui-base 0.7.3` (движок ввода, на котором стоит `gpui-component 0.7.3`) и проверяет Cargo resolution.

### 2. Запустить

Самый удобный путь:

```bash
just run
```

Без `just`:

```bash
./scripts/run-dev.sh
```

`run-dev.sh` также пытается подготовить локальный Cactus/Needle runtime. Если он недоступен, terminal продолжает запускаться без command tips.

### 3. Запуск как dev `.app`

```bash
just dev
```

Это собирает временный macOS bundle под `target/dev/` и запускает его с нормальной app/Dock интеграцией.

---

## 🛠️ Полезные команды разработчика

```bash
# Что вообще доступно
just --list

# Статическая проверка репозитория
just static

# Полный QA pipeline: static contracts + native Rust gates
just qa

# Канонический native Rust gate set
just native-rust

# Проверить, что Cargo действительно использует Nexus-patched gpui-base
just verify-gpui-patch

# Release build
just release

# Собрать macOS .app/.zip
just package-macos

# Собрать портативную Windows-сборку (.exe + daemon + CLI + Linux helper)
just package-windows

# Собрать портативную Linux-сборку (.tar.gz + desktop entry + helper)
just package-linux

# Собрать только статический Linux-хелпер для remote install
just linux-helper
```

Прямые canonical Rust gates:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
```

Почему wrapper? Потому что Nexus использует точный подготовленный source patch `gpui-base` (input renderer contract), а крейт `gpui` берётся не из реестра, а из пакета `gpui-pre`: `cargo-nexus.sh` не даёт dependency graph незаметно откатиться на registry-копию без нужного контракта.

---

## 🔬 Диагностика input / semantic highlighting

Обычный change-driven trace:

```bash
just run-semantic-trace
```

Подробный Cactus/AI trace:

```bash
just run-ai-trace
```

> ⚠️ Семантические доказательства публикуются один раз на изменение (`nexus::composer_semantics=debug`), а не на каждый paint: с iteration 142 рендерер живёт в `gpui-base`, у которого нет зависимости от логирования, поэтому покадрового paint-trace режима больше нет. Для responsiveness используйте обычный запуск или `run-semantic-trace`.

---

## 🔒 Local-first и приватность

Для Nexus это не наклейка на лендинге, а архитектурное ограничение:

- базовый terminal не требует аккаунта;
- PTY/input/history/highlighting не требуют облака;
- automatic Cactus tips не должны сами инициировать online fallback;
- network AI — opt-in и использует явно выбранный provider/profile;
- search и workspace configs локальны;
- secrets не должны попадать в переносимые TOML/Markdown configs;
- MCP/AI/Skills используют typed boundaries и permission gates;
- failure optional subsystem не должен превращать terminal в кирпич.

---

## 🗺️ Куда проект движется

Большая цель Nexus выглядит так:

```text
reliable native terminal
        ↓
shell ergonomics без plugin-chaos в hot path
        ↓
secure SSH / SFTP / remote workflows
        ↓
project + infrastructure workspaces
        ↓
search / Git / typed local context
        ↓
controlled AI / MCP
        ↓
trusted inspectable Luau automation
```

Приоритет неизменный: **сначала daily-driver terminal и latency/compatibility, потом украшательства и платформенные слои**.

Текущий технический статус: [`docs/IMPLEMENTATION_STATUS.md`](docs/IMPLEMENTATION_STATUS.md)  
Архитектура: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)  
Разработка: [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md)  
Совместимость: [`docs/COMPATIBILITY.md`](docs/COMPATIBILITY.md)

---

## 🤝 Разработка и вклад

Проект пока быстро меняется, поэтому перед большой правкой лучше сначала посмотреть архитектурные boundaries и существующие iteration notes.

- не блокируйте UI thread I/O;
- не пишите напрямую в PTY из GPUI callbacks;
- не добавляйте shell/subprocess lookup на каждый keypress;
- async prompt services должны иметь generation/cancellation/stale-result protection;
- optional feature должна уметь сломаться отдельно от terminal core.

Подробности: [`CONTRIBUTING.md`](CONTRIBUTING.md) и [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md).

---

## 📜 Лицензия

Apache License 2.0 — см. [`LICENSE`](LICENSE).

---

<p align="center">
  <strong>Nexus Terminal</strong><br>
  Не новый способ забыть CLI.<br>
  Новый способ меньше отвлекаться от него. 🌵
</p>
