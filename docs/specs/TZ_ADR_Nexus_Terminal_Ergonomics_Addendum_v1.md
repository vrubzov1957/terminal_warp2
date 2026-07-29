# Дополнение к ТЗ и ADR
## Nexus Terminal — нативная эргономика командной строки, история, completion, fuzzy-навигация и Git-контекст

**Версия документа:** 1.0  
**Статус:** Proposed / Ready for Engineering Review  
**Дата:** 29 июля 2026  
**Базовый документ:** `TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md`, версия 2.0  
**Источник требований к эргономике:** `чатгпт тз плюс 202607.md`  
**Этап применения:** после выполнения и стабилизации базового MVP Nexus Terminal  
**Приоритетная платформа первого релиза дополнения:** macOS  
**Основной стек:** Rust, GPUI, `portable-pty`, `alacritty_terminal`, SQLite/FTS5  
**Аудитория:** Rust-разработчики, системные инженеры, UI-инженеры, QA, Product Manager

---

# 0. Статус и назначение документа

Настоящий документ является обязательным дополнением к базовому ТЗ Nexus Terminal и определяет второй крупный этап развития продукта после стабилизации:

- PTY runtime;
- терминального ядра;
- блочной модели;
- native input editor;
- shell integration OSC 7/133;
- режимов `NativePrompt`, `InlinePassthrough`, `AlternateScreenCapture`;
- базовых вкладок и блоков;
- production renderer и input routing.

Дополнение не заменяет базовое ТЗ. Все инварианты, ограничения и Definition of Done базового документа сохраняются, если настоящим документом явно не установлено иное.

Цель дополнения — перенести в Nexus наиболее полезные эргономические возможности Warp, Oh My Zsh, `zsh-autosuggestions`, `zsh-syntax-highlighting`, `zsh-completions`, `fzf` и `fzf-tab`, не разрушая принятую архитектуру Nexus и не превращая продукт в собственную shell-реализацию.

---

## 0.1. Ключевое архитектурное решение

В исходном дополнительном ТЗ предложена модель:

```text
Shell-owned editor + Native Ergonomics Layer
```

Для Nexus Terminal это решение **не принимается**, поскольку оно противоречит уже утверждённому и реализуемому базовому инварианту:

> До нажатия `Enter` команда существует в нативном GPUI-редакторе и не передаётся в PTY посимвольно.

В Nexus сохраняется модель:

```text
NativeInputEditor
    +
ErgonomicsController
    +
Completion/History/Path/Git services
    +
Shell Integration for execution lifecycle
    +
Optional completion sidecar for shell-specific data
```

Источник истины для редактируемого текста — `NativeInputEditor`, а не ZLE, Readline, PSReadLine или fish line editor.

Shell остаётся источником истины для:

- фактического исполнения;
- aliases;
- shell functions;
- expansion;
- hooks;
- job control;
- exit status;
- CWD;
- prompt lifecycle;
- foreground process state.

Это разделение является центральным ADR настоящего документа.

---

## 0.2. Почему нельзя механически перенести shell-owned editor

Механическое включение shell-owned editor привело бы к следующим конфликтам:

1. Появилось бы два редактора одной команды.
2. Потребовалась бы двусторонняя синхронизация buffer/cursor/selection.
3. Возникли бы race condition между GPUI input и ZLE/Readline.
4. Нативный ghost text стал бы зависеть от terminal-cell projection.
5. Восстановились бы ограничения shell line editor, от которых базовый Nexus сознательно отказался.
6. Режимы Vi/Emacs, пользовательские widgets и plugins стали бы частью критического UI path.
7. Возник бы риск отправки части команды в PTY до подтверждения.
8. Усложнилась бы гарантия корректной блочной границы.
9. Оверлеи `Ctrl+R` и `Ctrl+T` пришлось бы синхронизировать с shell buffer.
10. Ошибка bridge могла бы заблокировать основной ввод.

Поэтому полезные функции из дополнительного проекта переносятся как нативные сервисы и UI-компоненты, а не как новый владелец command buffer.

---

## 0.3. Объём дополнения

В обязательный scope входят:

- локальная SQLite-история;
- native reverse history search по `Ctrl+R`;
- native file/directory picker по `Ctrl+T`;
- native completion picker;
- inline autosuggestions / ghost text;
- syntax highlighting нативного input buffer;
- безопасная проверка и подсветка существующих путей;
- Git context;
- typed completion providers;
- ranking, deduplication и replacement ranges;
- generation/cancellation;
- общий framework нативных overlay;
- расширение вкладок и block metadata;
- конфигурация, темы, privacy, observability;
- performance, stress и compatibility tests.

Не входят в обязательный scope первой версии дополнения:

- AI;
- облачная история;
- JavaScript plugin runtime;
- marketplace completion specs;
- удалённый filesystem browser;
- полная эмуляция ZLE completion widgets;
- автоматическое выполнение suggestion;
- remote shell completion без отдельного bridge;
- собственный shell parser уровня zsh;
- синхронизация истории между устройствами;
- arbitrary preview scripts;
- deep semantic integration внутри `tmux`/`ssh`.

---

# Часть I. Product Requirements

# 1. Цели и ожидаемая ценность

## 1.1. Бизнес-цели

1. Сделать Nexus пригодным для ежедневного использования разработчиками, DevOps/SRE и power users.
2. Снизить количество повторного ручного ввода команд.
3. Ускорить переход между командами, файлами, директориями и Git-контекстами.
4. Сохранить локальный и приватный характер продукта.
5. Создать foundation для будущих workflow и AI-функций без добавления AI в текущий scope.
6. Повысить product differentiation относительно классических эмуляторов терминала.
7. Не увеличивать риск несовместимости PTY/TUI.

## 1.2. Технические цели

- все high-frequency interactions остаются вне PTY;
- UI thread не выполняет SQLite, filesystem или Git I/O;
- stale async results никогда не применяются;
- все provider-ы имеют timeout, cancellation и bounded resources;
- history search остаётся интерактивным на 1 млн записей;
- `Ctrl+T` не блокирует UI на больших деревьях и сетевых mounts;
- ghost text появляется без layout shift и flicker;
- completion применяет replacement range, а не слепой append;
- дополнительные функции отключаются без нарушения shell;
- alt-screen и inline passthrough сохраняют приоритет над app shortcuts.

## 1.3. Product principles

1. **Native editor remains authoritative.**
2. **Terminal compatibility before ergonomics.**
3. **Local-first and private by default.**
4. **No hidden command execution.**
5. **Progressive enhancement.**
6. **Fail-open.**
7. **Typed domain models.**
8. **Generation-bound async work.**
9. **Bounded resources.**
10. **No feature may block the prompt.**

---

# 2. Пользовательский опыт

## 2.1. Общий сценарий

1. Shell сообщает `OSC 133;B`.
2. `PaneSession` переходит в `NativePrompt`.
3. Внизу отображается `NativeInputEditor`.
4. Пользователь вводит текст.
5. `ErgonomicsController` получает immutable snapshot.
6. Параллельно запускаются:
   - history suggestion;
   - syntax analysis;
   - path validation;
   - completion prefetch;
   - Git context refresh только при необходимости.
7. UI показывает:
   - syntax colors;
   - path accents;
   - ghost suffix;
   - context chips.
8. `Tab`, `Ctrl+Space`, `Ctrl+R`, `Ctrl+T` обрабатываются нативно.
9. После `Enter` сформированный command text передаётся shell через базовый `SubmitCommand`.
10. Все подсистемы prompt ergonomics прекращают mutation до следующего `OSC 133;B`.

---

## 2.2. Inline autosuggestion

При наличии релевантного предложения продолжение отображается справа от введённого текста:

```text
git check│out feature/payment
         └─ введено
             └─ ghost suffix
```

Требования:

- ghost text визуально слабее введённого текста;
- ghost text не участвует в selection;
- курсор остаётся в реальном buffer;
- отсутствует изменение размеров editor layout;
- suggestion исчезает при несовместимом изменении;
- suggestion не показывается при selection, IME, paste, overlay и password-like state;
- пользователь может принять suggestion целиком или по слову;
- suggestion никогда не исполняется автоматически.

### Default key behavior

| Действие | Клавиша |
|---|---|
| Принять видимое предложение | `Tab` |
| Принять следующее слово | `Alt+Right` |
| Скрыть до следующего изменения | `Esc` |
| Открыть completion независимо от ghost | `Ctrl+Space` |

### Tab resolution

```text
Tab
 ├─ CompletionPicker открыт -> принять selected candidate
 ├─ Ghost suggestion актуален -> принять suggestion
 ├─ Editor содержит path context -> открыть completion
 ├─ Иначе -> запросить completion
 └─ Provider error/timeout -> no-op или configurable insert-tab
```

В отличие от shell-owned модели, fallback к original ZLE `Tab` не применяется, потому что prompt buffer принадлежит Nexus.

---

## 2.3. Completion picker

Completion picker — нативный GPUI popover, привязанный к caret.

Он:

- открывается вниз или вверх в зависимости от свободного места;
- не меняет PTY rows/columns;
- не вызывает PTY resize;
- не создаёт alternate screen;
- не блокирует terminal parser;
- не выполняет shell code;
- показывает streaming batches;
- сохраняет selection по stable candidate ID.

Строка кандидата содержит:

- type icon;
- display text;
- matched ranges;
- optional description;
- source/group;
- optional metadata.

Группы:

```text
Commands
Aliases and Functions
Subcommands
Options
Arguments
Files
Directories
Git Branches and Tags
History
Environment
```

Управление:

- `Up/Down` — выбор;
- `Tab` или `Enter` — применить;
- `Shift+Tab` — предыдущий;
- `Esc` — закрыть;
- printable input — обновить запрос;
- mouse release — применить;
- completion никогда не выполняет команду.

---

## 2.4. Reverse history search — `Ctrl+R`

`Ctrl+R` открывает native overlay поиска по выполненным командам.

Это не поиск по scrollback и не shell history widget.

Показываются:

- команда;
- совпавшие позиции;
- CWD;
- Git root/branch;
- exit status;
- timestamp;
- duration;
- repetition count;
- source session/profile.

Управление:

- `Ctrl+R` — следующий более старый результат;
- `Up/Down` — навигация;
- `Enter`/`Tab` — вставить в editor;
- `Esc` — восстановить исходный draft;
- `Shift+Delete` — удалить запись после confirmation;
- `Ctrl+F` — фильтр current directory;
- `Ctrl+G` — фильтр current repository.

Принятие записи не выполняет команду.

---

## 2.5. File picker — `Ctrl+T`

`Ctrl+T` открывает fuzzy picker файлов и каталогов.

Search root выбирается в порядке:

1. explicit path prefix current token;
2. token directory;
3. current pane CWD;
4. profile CWD;
5. disabled state с объяснением.

Пример:

```text
cat ./src/ut│
```

Сканируется `./src`, а не весь repository.

Picker поддерживает:

- progressive scan;
- `.gitignore`;
- hidden toggle;
- file/directory filter;
- multi-select;
- shell-aware quoting;
- token replacement;
- scan progress;
- truncated state;
- cancellation.

Выбранные пути вставляются в native editor и не передаются в PTY до `Enter`.

---

## 2.6. Syntax highlighting

Native editor подсвечивает:

- command;
- alias/function;
- option;
- argument;
- string;
- escape;
- variable;
- operator;
- pipe;
- redirection;
- command substitution;
- comment;
- glob;
- parse error;
- existing path;
- Git ref.

Для первого релиза используется conservative parser/lexer. Подсветка не должна утверждать полную семантическую эквивалентность zsh/bash.

Правила:

- incomplete syntax не считается ошибкой автоматически;
- unknown command не красится как критическая ошибка до достаточной confidence;
- parser не выполняет expansion;
- parser не вызывает shell;
- parser не делает network I/O;
- path validation вынесена отдельно.

---

## 2.7. Existing-path highlighting

Путь может иметь состояния:

```rust
enum PathValidationState {
    ExistingFile,
    ExistingDirectory,
    ExistingExecutable,
    ExistingSymlink,
    BrokenSymlink,
    PermissionDenied,
    NotFound,
    TimedOut,
    Unknown,
}
```

`NotFound` по умолчанию нейтрален, поскольку пользователь может создавать новый файл.

Проверка запускается только для вероятных path token:

- `/...`;
- `./...`;
- `../...`;
- `~/...`;
- token с separator;
- argument известного path-parameter;
- file completion context.

Запрещено выполнять:

- command substitution;
- process substitution;
- glob;
- arithmetic expansion;
- `eval`;
- sourcing.

---

## 2.8. Git context

В prompt zone показывается compact context:

```text
[ ~/project ] [ main ] [ +2 ~1 ?3 ]
```

Поля:

- CWD;
- repository root;
- branch или detached HEAD;
- staged;
- modified;
- untracked;
- optional ahead/behind;
- merge/rebase/cherry-pick state;
- stale indicator.

Context:

- является overlay/chip;
- не уменьшает PTY rows;
- скрывается в `AlternateScreenCapture`;
- не обновляется на каждый keystroke;
- отключается пользователем;
- не запускает network operations.

---

## 2.9. Вкладки

Дополнение расширяет tab UX.

Каждая вкладка может показывать:

- display title;
- CWD basename;
- Git branch;
- running indicator;
- failure marker последнего блока;
- unread output marker;
- pinned state;
- draft indicator.

Обязательные действия:

- новая вкладка рядом с последней вкладкой;
- reorder;
- duplicate profile;
- reopen recently closed tab без восстановления live process;
- switch по keyboard;
- independent draft;
- independent overlay state;
- independent history context.

Не допускается global singleton состояния input/completion для всех вкладок.

---

## 2.10. Работа с TUI и interactive commands

Все enhanced-функции разрешены только в `NativePrompt`.

При переходе в:

- `InlinePassthrough`;
- `AlternateScreenCapture`;
- `ClassicTerminalFallback`;
- `Disconnected`;

происходит:

1. закрытие overlay;
2. cancellation providers;
3. скрытие ghost;
4. блокировка editor mutation;
5. передача key routing базовому terminal input encoder.

`Ctrl+R` и `Ctrl+T` не перехватываются внутри Vim, tmux, fzf, htop, less, SSH session и REPL.

---

# 3. Функциональные требования

## 3.1. Native editor ergonomics

| ID | Требование | Приоритет |
|---|---|---|
| FR-ERG-001 | Editor публикует immutable buffer snapshot | Must |
| FR-ERG-002 | Каждый snapshot имеет generation | Must |
| FR-ERG-003 | Ghost text не изменяет buffer | Must |
| FR-ERG-004 | `Tab` принимает актуальный ghost | Must |
| FR-ERG-005 | Partial accept | Should |
| FR-ERG-006 | Suggestion suppression для IME/paste/selection | Must |
| FR-ERG-007 | Large-buffer limit | Must |
| FR-ERG-008 | Draft и suggestion изолированы по pane | Must |
| FR-ERG-009 | Stale response не применяется | Must |
| FR-ERG-010 | Editor продолжает работать при падении provider | Must |

## 3.2. History

| ID | Требование | Приоритет |
|---|---|---|
| FR-HIST-001 | SQLite command history | Must |
| FR-HIST-002 | FTS5 index | Must |
| FR-HIST-003 | WAL mode | Must |
| FR-HIST-004 | `Ctrl+R` overlay | Must |
| FR-HIST-005 | Fuzzy incremental search | Must |
| FR-HIST-006 | Insert without execution | Must |
| FR-HIST-007 | CWD/Git filters | Must |
| FR-HIST-008 | Deduplication/repeated count | Must |
| FR-HIST-009 | Secret redaction before write | Must |
| FR-HIST-010 | Incognito/pause/clear | Must |
| FR-HIST-011 | DB corruption recovery | Must |
| FR-HIST-012 | Output persistence | Out of scope данного дополнения |

## 3.3. Completion

| ID | Требование | Приоритет |
|---|---|---|
| FR-COMP-001 | Typed candidate model | Must |
| FR-COMP-002 | Replacement range | Must |
| FR-COMP-003 | Multiple providers | Must |
| FR-COMP-004 | Merge/dedupe/ranking | Must |
| FR-COMP-005 | Native picker | Must |
| FR-COMP-006 | Streaming batches | Must |
| FR-COMP-007 | Stable selection | Must |
| FR-COMP-008 | Candidate descriptions | Should |
| FR-COMP-009 | Static specs | Should |
| FR-COMP-010 | Shell-specific sidecar provider | Should/Post-MVP gate |
| FR-COMP-011 | JavaScript specs | Out of scope |

## 3.4. File/path intelligence

| ID | Требование | Приоритет |
|---|---|---|
| FR-PATH-001 | `Ctrl+T` picker | Must |
| FR-PATH-002 | Progressive scan | Must |
| FR-PATH-003 | `.gitignore` support | Must |
| FR-PATH-004 | Shell-aware quoting | Must |
| FR-PATH-005 | Token replacement | Must |
| FR-PATH-006 | Multi-select | Should |
| FR-PATH-007 | Existing-path highlighting | Must |
| FR-PATH-008 | Safe expansion only | Must |
| FR-PATH-009 | Network mount timeout | Must |
| FR-PATH-010 | Remote path guard | Must |

## 3.5. Git

| ID | Требование | Приоритет |
|---|---|---|
| FR-GIT-001 | Repository root detection | Must |
| FR-GIT-002 | Branch/detached state | Must |
| FR-GIT-003 | Dirty counters | Must |
| FR-GIT-004 | Background timeout/caching | Must |
| FR-GIT-005 | No fetch/pull | Must |
| FR-GIT-006 | Git ref completion | Should |
| FR-GIT-007 | Optional alias pack | Post-MVP |
| FR-GIT-008 | Credential prompts disabled | Must |

## 3.6. Overlays

| ID | Требование | Приоритет |
|---|---|---|
| FR-OVR-001 | Shared overlay framework | Must |
| FR-OVR-002 | Independent focus scope | Must |
| FR-OVR-003 | PTY не получает overlay keys | Must |
| FR-OVR-004 | Esc restores original draft | Must |
| FR-OVR-005 | Overlay не меняет terminal geometry | Must |
| FR-OVR-006 | Virtualization | Must |
| FR-OVR-007 | Accessibility roles | Must |
| FR-OVR-008 | Reduced motion | Should |

---

# Часть II. System Architecture

# 4. Интеграция с базовой архитектурой Nexus

## 4.1. Существующие компоненты

Дополнение предполагает наличие:

```text
PaneSession
Pane Runtime
TerminalCore
BlockProjection
SemanticMarkerStateMachine
NativeInputEditor
PaneViewModel
Workspace/Tab model
ShellIntegration
```

Новые подсистемы не получают mutable-доступ к `Term`.

---

## 4.2. Расширенная схема

```mermaid
flowchart LR
    UI[GPUI UI Thread]
    EDIT[NativeInputEditor]
    ERGO[ErgonomicsController]
    COMP[CompletionBroker]
    HIST[HistoryService]
    PATH[PathIntelligence]
    GIT[GitContextService]
    PICK[Picker UI]
    VM[PaneViewModel]
    RT[Pane Runtime]
    CORE[Terminal Core]
    PTY[PTY]
    SHELL[Shell]

    UI --> EDIT
    EDIT -->|EditorSnapshot| ERGO
    ERGO --> COMP
    ERGO --> HIST
    ERGO --> PATH
    ERGO --> GIT
    COMP --> ERGO
    HIST --> ERGO
    PATH --> ERGO
    GIT --> ERGO
    ERGO --> PICK
    ERGO --> VM
    VM --> UI
    EDIT -->|SubmitCommand| RT
    RT --> PTY
    PTY --> SHELL
    SHELL --> PTY
    PTY --> CORE
    CORE --> VM
```

---

## 4.3. Ownership

| Состояние | Владелец |
|---|---|
| Draft text/cursor/selection/undo | `NativeInputEditor` |
| Ghost candidate | `ErgonomicsController` |
| Completion request/result | `CompletionBroker` |
| Overlay state | `PickerController` per pane |
| Persistent history | `HistoryRepository` |
| Hot history cache | `HistoryService` |
| Path cache | `PathIntelligence` |
| Git cache | `GitContextService` |
| Shell execution | `Pane Runtime` |
| Terminal screen | `TerminalCore` |
| Block metadata | `BlockProjection` |

---

# 5. Рекомендуемая структура workspace

Чтобы не раздробить проект на избыточное количество crates, для первой реализации рекомендуется следующая структура:

```text
crates/
├── nexus-app/
├── nexus-domain/
├── nexus-session/
├── nexus-terminal/
├── nexus-ui/
├── nexus-ergonomics/
│   ├── controller/
│   ├── editor/
│   ├── completion/
│   ├── suggestion/
│   ├── actions/
│   └── state/
├── nexus-history/
│   ├── model/
│   ├── repository/
│   ├── sqlite/
│   ├── cache/
│   ├── rank/
│   └── redaction/
├── nexus-intelligence/
│   ├── filesystem/
│   ├── path/
│   ├── syntax/
│   ├── git/
│   └── shell_catalog/
├── nexus-picker/
│   ├── model/
│   ├── list/
│   ├── filter/
│   ├── accessibility/
│   └── view/
└── nexus-testkit/
```

При росте проекта `completion` и `git` могут быть вынесены в отдельные crates после появления независимых release boundaries.

---

# 6. Session Ergonomics Controller

```rust
struct ErgonomicsController {
    session_id: SessionId,
    mode: ErgonomicsMode,
    editor_generation: u64,
    editor_snapshot: EditorSnapshot,
    suggestion: SuggestionState,
    completion: CompletionState,
    overlay: OverlayState,
    syntax: SyntaxState,
    paths: PathDecorationState,
    git_context: GitContextState,
    cancellation: CancellationRegistry,
}
```

## 6.1. Инварианты

1. Один controller на pane.
2. Controller не владеет `Term`.
3. Controller не выполняет blocking I/O.
4. Каждый async request содержит:
   - session ID;
   - editor generation;
   - request ID;
   - deadline;
   - cancellation token.
5. Response применяется только при полном совпадении контекста.
6. При выходе из `NativePrompt` все mutable prompt actions отменяются.
7. Overlay state не разделяется между вкладками.

---

# 7. Editor snapshot

```rust
struct EditorSnapshot {
    session_id: SessionId,
    generation: u64,
    text: Arc<str>,
    cursor_byte: usize,
    selection: Option<ByteRange>,
    cwd: Option<Arc<Path>>,
    shell_family: ShellFamily,
    prompt_confidence: PromptConfidence,
    interaction_mode: InteractionMode,
    ime_active: bool,
    paste_active: bool,
}
```

`cursor_byte` используется для parser/provider API, но GPUI editor обязан хранить grapheme-aware position и выполнять безопасное преобразование.

---

# 8. State machine

```text
Disabled
Disconnected
TerminalFallback
PromptIdle
Editing
CompletionOpen
HistoryOpen
FilePickerOpen
Submitting
Running
InlinePassthrough
AlternateScreen
```

Допустимые enhanced actions:

| State | Ghost | Completion | Ctrl+R | Ctrl+T | Path highlight |
|---|---:|---:|---:|---:|---:|
| PromptIdle | yes | yes | yes | yes | yes |
| Editing | yes | yes | yes | yes | yes |
| CompletionOpen | hidden | active | no | no | optional |
| HistoryOpen | hidden | no | active | no | no |
| FilePickerOpen | hidden | no | no | active | no |
| Submitting | no | no | no | no | no |
| Running | no | no | no | no | no |
| InlinePassthrough | no | no | no | no | no |
| AlternateScreen | no | no | no | no | no |
| TerminalFallback | no | no | no | no | no |

---

# 9. Completion architecture

## 9.1. Декомпозиция

```text
CompletionRequest
    ↓
CompletionBroker
    ├── HistoryProvider
    ├── FilesystemProvider
    ├── ExecutableProvider
    ├── EnvironmentProvider
    ├── GitProvider
    ├── StaticSpecProvider
    └── OptionalShellSidecarProvider
    ↓
Merge
    ↓
Dedupe
    ↓
Rank
    ↓
CompletionPicker
    ↓
CompletionApplier
```

## 9.2. Модель запроса

```rust
struct CompletionRequest {
    request_id: RequestId,
    generation: u64,
    session_id: SessionId,
    shell_family: ShellFamily,
    buffer: Arc<str>,
    cursor_byte: usize,
    token_context: TokenContext,
    cwd: Arc<Path>,
    trigger: CompletionTrigger,
    deadline: Instant,
}
```

## 9.3. Модель кандидата

```rust
struct CompletionCandidate {
    candidate_id: CandidateId,
    replacement: ByteRange,
    insert_text: Arc<str>,
    display_text: Arc<str>,
    description: Option<Arc<str>>,
    kind: CompletionKind,
    group: CompletionGroup,
    source: CompletionSource,
    match_positions: SmallVec<[u32; 16]>,
    provider_score: f32,
    append_space: bool,
    append_separator: bool,
    path_metadata: Option<PathCandidateMetadata>,
}
```

## 9.4. Provider priorities

| Provider | First result target | Hard deadline |
|---|---:|---:|
| Hot history | 5 ms | 15 ms |
| PATH executables/cache | 10 ms | 30 ms |
| CWD filesystem shallow | 15 ms | 40 ms |
| Environment | 10 ms | 30 ms |
| Cached Git refs | 10 ms | 40 ms |
| Static specs | 15 ms | 50 ms |
| Optional shell sidecar | 50 ms | 200 ms |
| Recursive filesystem | progressive | 1500 ms |

## 9.5. Dedupe

Key:

```text
replacement range
+ normalized insert text
+ quoting semantics
```

При конфликте приоритет:

1. exact shell-specific candidate;
2. static command spec;
3. filesystem;
4. history;
5. generic fallback.

## 9.6. Ranking

Рекомендуемая формула:

```text
provider_score
+ exact_prefix
+ token_prefix
+ fuzzy_match
+ cwd_boost
+ repo_boost
+ recency
+ frequency
+ executable_boost
- stale_penalty
- failed_history_penalty
```

Ranking должен быть deterministic для одинакового input.

---

# 10. Shell-specific completion sidecar

## 10.1. Статус

Shell sidecar является `Should`, а не блокирующей частью первого enhanced release.

Причина: активная shell-сессия не владеет input buffer, поэтому её ZLE/Readline completion нельзя безопасно использовать как primary source без возврата к dual-editor architecture.

## 10.2. Допустимая модель

Отдельный long-lived helper process:

```text
Nexus
  -> completion sidecar process
      -> zsh/bash/fish in controlled environment
      -> completion query
      -> typed candidate batch
```

Требования:

- sidecar не является active PTY shell;
- не изменяет пользовательские dotfiles;
- source user config только при opt-in;
- safe mode по умолчанию;
- output size cap;
- timeout;
- circuit breaker;
- no credentials/network;
- side effects документируются;
- provider отключается при нестабильности.

## 10.3. Безопасный первый релиз

В первом релизе completion должен быть полезным без sidecar:

- history;
- PATH commands;
- filesystem;
- environment variables;
- Git refs;
- curated static specs;
- known aliases/functions, экспортированные shell integration на prompt boundary.

## 10.4. Shell catalog

Shell integration может безопасно передавать на prompt boundary компактный catalog:

- aliases names;
- function names;
- builtin names;
- shell options;
- exported environment variable names.

Catalog не содержит bodies функций, secrets или raw environment values.

---

# 11. Inline suggestion architecture

## 11.1. Sources

Приоритет:

1. current-session history;
2. current-CWD history;
3. current-repository history;
4. global history;
5. unambiguous completion;
6. filesystem continuation;
7. match-previous-command context.

## 11.2. Conditions

Suggestion показывается только если:

- `NativePrompt`;
- prompt подтверждён OSC 133;
- no selection;
- no overlay;
- no IME;
- no paste burst;
- buffer ≤ 8192 bytes;
- suggestion ≤ 32768 bytes;
- replacement compatible;
- candidate contains no controls;
- generation current.

## 11.3. Cancellation

Увеличивают generation:

- text change;
- cursor move;
- selection;
- CWD change;
- active tab change;
- shell restart;
- mode change;
- settings change affecting providers.

## 11.4. No-flicker

- history cache отвечает первым;
- UI update не чаще одного frame;
- empty result не меняет layout;
- opacity не анимируется;
- старый ghost допускается до 30 ms только при prefix compatibility;
- stale response уничтожается до UI notify.

---

# 12. History architecture

## 12.1. Модель

```rust
struct HistoryEntry {
    id: HistoryEntryId,
    command: String,
    normalized_command: String,
    shell_family: ShellFamily,
    profile_id: Option<ProfileId>,
    session_id: Option<SessionId>,
    block_id: Option<BlockId>,
    cwd: Option<PathBuf>,
    git_root: Option<PathBuf>,
    git_branch: Option<String>,
    started_at: SystemTime,
    duration_ms: Option<u64>,
    exit_code: Option<i32>,
    signal: Option<i32>,
    repeated_count: u32,
    first_seen_at: SystemTime,
    last_seen_at: SystemTime,
    privacy_class: HistoryPrivacyClass,
}
```

History record создаётся после фактической отправки команды. Exit metadata обновляется после `OSC 133;D`.

## 12.2. SQLite

Обязательные параметры:

- bundled SQLite;
- FTS5;
- WAL;
- foreign keys;
- short write transactions;
- one writer;
- read pool;
- schema migrations;
- explicit checkpoint;
- integrity check;
- database size cap;
- user-only permissions.

## 12.3. Schema

```sql
CREATE TABLE history_entry (
    id                INTEGER PRIMARY KEY,
    command           TEXT NOT NULL,
    normalized        TEXT NOT NULL,
    shell_family      TEXT NOT NULL,
    profile_id        TEXT,
    session_id        TEXT,
    block_id          TEXT,
    cwd               TEXT,
    git_root          TEXT,
    git_branch        TEXT,
    started_at_ms     INTEGER NOT NULL,
    duration_ms       INTEGER,
    exit_code         INTEGER,
    signal            INTEGER,
    repeated_count    INTEGER NOT NULL DEFAULT 1,
    first_seen_at_ms  INTEGER NOT NULL,
    last_seen_at_ms   INTEGER NOT NULL,
    privacy_class     INTEGER NOT NULL DEFAULT 0
);

CREATE VIRTUAL TABLE history_fts USING fts5(
    command,
    normalized,
    content='history_entry',
    content_rowid='id',
    tokenize='unicode61'
);
```

Triggers или repository logic обязаны синхронизировать FTS.

## 12.4. Hot cache

- 20 000–50 000 normalized entries;
- capped 32 MiB;
- startup загружает recent entries;
- full DB не блокирует first prompt;
- cache строится background.

## 12.5. Privacy

Не сохранять:

- leading-space command при `ignore_space`;
- password-like input;
- command по secret pattern;
- empty command;
- draft, не отправленный в PTY;
- clipboard;
- incognito session;
- history-paused session;
- command с NUL/control policy violation.

Redaction выполняется до SQLite.

Default patterns включают:

- `--password`;
- `--token`;
- `--api-key`;
- `Authorization:`;
- `Bearer`;
- private key markers;
- obvious cloud credentials.

Ложные срабатывания допускают user allowlist.

## 12.6. Corruption recovery

1. Остановить writer.
2. Закрыть connections.
3. Переместить DB/WAL/SHM в quarantine.
4. Создать новую DB.
5. Показать non-blocking notice.
6. Не удалять corrupt files автоматически.
7. Terminal startup продолжается.

---

# 13. File picker and path intelligence

## 13.1. Scanner

Использовать `ignore::WalkBuilder`.

Начальная политика:

- shallow result first;
- recursive scan cancellable;
- `.gitignore` on;
- hidden off;
- symlink dirs not followed;
- max candidates 100 000;
- max depth 25;
- visible rows 500;
- metadata lazy.

## 13.2. Worker isolation

- global filesystem workers: 4;
- per session: 2;
- bounded queue;
- duplicate requests coalesced;
- slow mount timeout;
- circuit breaker;
- stale batches discarded.

## 13.3. Quoting

```rust
trait ShellQuoter {
    fn quote_path(
        &self,
        path: &OsStr,
        context: QuoteContext,
    ) -> Result<String, QuoteError>;

    fn join_multiple(
        &self,
        paths: &[QuotedPath],
        context: QuoteContext,
    ) -> Result<String, QuoteError>;
}
```

Tier-1:

- zsh/bash POSIX quoting;
- macOS paths;
- spaces;
- quotes;
- `$`, `!`, backticks;
- wildcard chars;
- Unicode;
- newline policy;
- trailing separator.

PowerShell/fish/Windows quoting добавляется вместе с соответствующей platform support, а не имитируется POSIX logic.

## 13.4. Remote context

Если активная команда — `ssh`, `tmux`, remote REPL или interactive session:

- native input скрыт;
- picker недоступен;
- local paths не вставляются в remote context.

Remote filesystem требует отдельного security/architecture document.

---

# 14. Syntax analysis

## 14.1. Pipeline

```text
BufferSnapshot
  -> Tokenizer
  -> Conservative Shell Lexer
  -> Command Position Resolver
  -> Static Validation
  -> Path Candidate Extraction
  -> Layer Composition
  -> GPUI Text Decorations
```

## 14.2. Sources

Порядок:

1. Nexus native conservative parser;
2. static command specs;
3. shell catalog;
4. path validation;
5. optional sidecar diagnostics.

Нативная подсветка не зависит от ZLE plugins.

## 14.3. Layers

```rust
enum HighlightLayer {
    BaseSyntax,
    CommandValidation,
    ExistingPath,
    SearchMatch,
    Selection,
    ImePreedit,
    Diagnostic,
}
```

Priority:

```text
IME/selection
> explicit diagnostic
> search match
> existing path
> command validation
> base syntax
> default
```

---

# 15. Git Context Service

## 15.1. Implementation

Для первого релиза используется installed `git` CLI, не `libgit2`.

Причины:

- соответствует пользовательской Git installation;
- меньше различий config/worktree/submodule;
- не требуется поддерживать ещё одну Git implementation;
- проще диагностировать;
- дешевле по scope.

## 15.2. Invocation rules

- `Command` + argv, без shell;
- sanitized environment;
- `GIT_OPTIONAL_LOCKS=0`;
- credential prompts disabled;
- timeout;
- output cap;
- no fetch/pull;
- no user hooks where avoidable;
- no per-keystroke run.

## 15.3. Triggers

- CWD changed;
- command finished;
- tab focused after debounce;
- filesystem watcher event best effort;
- manual refresh.

## 15.4. Cache

| Данные | TTL |
|---|---:|
| repo root | 2 s negative / 10 s positive |
| branch | 1 s |
| status | 750 ms |
| ahead/behind | 5 s |
| operation state | 1 s |

После timeout:

- last known value remains stale;
- circuit breaker;
- retry после CWD change/manual refresh.

---

# 16. Native overlay framework

## 16.1. Общая модель

History, completion и file picker используют общий infrastructure layer:

```rust
trait PickerDataSource;
trait PickerRanking;
trait PickerRenderer;
trait PickerActionHandler;
```

Domain models остаются раздельными.

## 16.2. Requirements

- focus scope;
- keyboard capture;
- original draft snapshot;
- cancellation;
- virtualized rows;
- visible range + overscan;
- no PTY resize;
- no blocking layout;
- accessibility;
- reduced motion;
- deterministic restore;
- no apply on focus loss;
- no command execution.

## 16.3. Materialization

- max materialized rows: 500;
- max visible default: 12–16;
- descriptions lazy;
- filtering > 2000 items background;
- stable candidate IDs;
- selection never jumps due to late batch unless selected candidate disappeared.

---

# 17. Concurrency and backpressure

## 17.1. Pools

Рекомендуемые bulkheads:

| Pool | Threads | Queue |
|---|---:|---:|
| SQLite writer | 1 | bounded |
| SQLite reads | 2 | bounded |
| Filesystem | 4 global | bounded |
| Git | 2 global | bounded |
| Completion CPU/ranking | 2–4 | bounded |
| Shell sidecar | 1 per active profile max | bounded |

Не использовать общий unlimited async executor для всех blocking operations.

## 17.2. Generation token

Обязателен для:

- suggestion;
- completion;
- history query;
- file scan;
- path stat;
- Git context;
- syntax parse;
- shell catalog.

## 17.3. Latest-wins

UI-facing decoration/suggestion snapshots используют capacity 1/latest-wins.

History rows и completion batches могут быть progressive, но stale generation уничтожается.

---

# Часть III. ADR

# ADR-E001. Сохранение native editor как единственного владельца command buffer

**Статус:** Accepted.

### Решение

`NativeInputEditor` остаётся source of truth. Shell-owned editor model не переносится.

### Последствия

- ghost и overlays реализуются проще и надёжнее;
- нет dual-buffer synchronization;
- shell-native completion требует sidecar или импорт catalog;
- plugins Oh My Zsh продолжают влиять на execution environment, но не рисуют основной input UI.

---

# ADR-E002. Нативный Ergonomics Layer поверх базового PaneSession

**Статус:** Accepted.

`ErgonomicsController` является per-pane entity/handle и работает только в `NativePrompt`.

---

# ADR-E003. SQLite/WAL/FTS5 для истории

**Статус:** Accepted.

История становится обязательной локальной подсистемой enhanced release.

---

# ADR-E004. Общий native overlay framework

**Статус:** Accepted.

Completion, history и file picker переиспользуют infrastructure, но сохраняют typed domain models.

---

# ADR-E005. Completion Broker и provider architecture

**Статус:** Accepted.

Generation, ranking, UI и application completion разделены.

---

# ADR-E006. Shell-native completion не является блокирующим dependency

**Статус:** Accepted.

Первый enhanced release должен быть полезным без исполнения completion внутри active shell. Sidecar допускается после spike и security review.

---

# ADR-E007. Git CLI вместо Git library

**Статус:** Accepted for first release.

Пересмотр при доказанном performance bottleneck.

---

# ADR-E008. Generation/cancellation для всех async features

**Статус:** Accepted.

Response без актуального generation считается недействительным.

---

# ADR-E009. Filesystem scanner с progressive batches

**Статус:** Accepted.

Использовать `ignore::WalkBuilder`, bounded workers и circuit breaker.

---

# ADR-E010. Conservative native syntax parser

**Статус:** Accepted.

Полная shell grammar не является целью. Parser не исполняет shell code.

---

# ADR-E011. Plugin compatibility через coexistence, а не widget wrapping

**Статус:** Accepted.

Nexus не переписывает ZLE widgets. Oh My Zsh aliases/functions сохраняются через реальную shell execution. UI plugins не являются source of truth native editor.

---

# ADR-E012. Output persistence остаётся выключенной

**Статус:** Accepted.

SQLite хранит command metadata, но не полный output blocks по умолчанию.

---

# Часть IV. Нефункциональные требования

# 18. Performance budgets

## 18.1. Input

| Метрика | Цель |
|---|---:|
| Editor snapshot processing | ≤ 1 ms p95 |
| Hot ghost result | ≤ 12 ms p95 |
| Path highlight local | ≤ 35 ms p95 |
| Completion first useful batch | ≤ 50 ms p95 |
| Overlay open | ≤ 16 ms p95 |
| History query hot | ≤ 12 ms p95 |
| UI stall due to ergonomics | отсутствует > 50 ms |

## 18.2. History

- 100k entries responsive;
- 1M entries first page ≤ 75 ms p95;
- DB write не блокирует frame;
- startup не ждёт FTS scan;
- DB size default cap 256 MiB.

## 18.3. Memory

| Подсистема | Budget |
|---|---:|
| History hot cache | 32 MiB |
| Active completion | 16 MiB |
| File scan | 32 MiB |
| Path cache | 8 MiB |
| Git cache | 4 MiB |
| Ergonomics per pane | 2 MiB target |

## 18.4. CPU

- idle ergonomics < 0.5% одного core;
- no busy polling;
- no Git per keystroke;
- watchers event-driven;
- SQLite checkpoint background.

---

# 19. Security and privacy

## 19.1. General

- command/output считаются sensitive;
- no network providers;
- no telemetry raw command;
- no arbitrary preview;
- no shell eval;
- candidate plain text;
- control chars rejected/escaped;
- local DB user-only;
- diagnostics redact paths and commands.

## 19.2. Completion

- descriptions не интерпретируют ANSI;
- candidate не исполняется;
- URL не загружается;
- static specs trusted and versioned;
- shell sidecar opt-in при source user config.

## 19.3. Git

- no shell;
- no credentials;
- no fetch;
- output cap;
- timeout;
- remote URLs не логируются.

## 19.4. History

- redaction before persistence;
- pause/incognito;
- clear by scope;
- export only explicit;
- DB encryption — отдельный ADR, не скрытое обещание.

---

# 20. Reliability

## 20.1. Инварианты

1. PTY bytes не зависят от completion.
2. Provider не может заблокировать editor.
3. Stale result не применяется.
4. Overlay Esc восстанавливает draft.
5. DB failure не ломает shell.
6. Git failure не ломает prompt.
7. Filesystem timeout не ломает input.
8. TUI keys не перехватываются.
9. No unbounded queue.
10. Panic worker превращается в degraded feature state.

## 20.2. Degradation

| Сбой | Поведение |
|---|---|
| SQLite unavailable | in-memory session history |
| FTS unavailable | prefix/fuzzy hot cache |
| Git timeout | stale context |
| Filesystem timeout | shallow results/truncated |
| Completion provider crash | provider disabled |
| Syntax parser error | plain input |
| Shell catalog unavailable | built-in providers |
| Sidecar crash | provider circuit-breaker |

---

# 21. Observability

Локальные metrics:

- suggestion latency by provider;
- stale suggestion count;
- completion first batch;
- provider timeout;
- overlay open/frame time;
- history query;
- DB write/checkpoint;
- file scan candidates/duration/errors;
- path stat timeout;
- Git duration/timeout;
- cache hit ratio;
- cancellation count;
- degraded mode transitions.

Логи не содержат:

- raw command;
- buffer;
- full paths;
- environment values;
- history result text;
- Git remote URL.

---

# Часть V. План реализации после базового MVP

# 22. Gate 0 — подтверждение готовности базового Nexus

Дополнение не начинается, пока не выполнены:

- native editor стабилен;
- blocks lifecycle стабилен;
- zsh/bash shell integration работает;
- `NativePrompt`/passthrough/alt-screen протестированы;
- GPUI input/IME готов;
- per-pane state изолирован;
- renderer выдерживает stress;
- no P0/P1 terminal defects.

---

# 23. Этап E1 — Ergonomics foundation и SQLite history (2–3 недели)

### Задачи

- `nexus-ergonomics`;
- editor snapshots/generation;
- state machine;
- SQLite schema/migrations/WAL;
- redaction;
- hot cache;
- history recording from block lifecycle;
- `Ctrl+R` overlay;
- picker framework baseline.

### Exit criteria

- history не блокирует prompt;
- 1M benchmark;
- Esc restores draft;
- accept does not execute;
- corruption recovery;
- privacy tests.

---

# 24. Этап E2 — File picker и path intelligence (2–3 недели)

### Задачи

- token context;
- filesystem provider;
- shallow + progressive recursion;
- `Ctrl+T`;
- POSIX shell quoting;
- replacement range;
- path validation/cache;
- GPUI path decorations;
- network mount circuit breaker.

### Exit criteria

- 100k/1M tree responsive;
- no UI freeze;
- correct quoting;
- stale scan discarded;
- remote context guarded;
- path highlighting does not execute expansions.

---

# 25. Этап E3 — Completion broker и picker (3–4 недели)

### Задачи

- typed candidates;
- history/executable/filesystem/environment/Git providers;
- static specs;
- merge/dedupe/rank;
- streaming batches;
- stable selection;
- `Ctrl+Space`;
- Tab routing;
- descriptions/grouping;
- shell catalog import.

### Exit criteria

- first useful result ≤ 50 ms p95;
- replacement correct;
- late batches do not jump selection;
- no command execution;
- 10 000 open/close cycles;
- provider failure isolated.

---

# 26. Этап E4 — Inline suggestions и native highlighting (2–3 недели)

### Задачи

- suggestion strategies;
- ghost rendering;
- Tab accept;
- partial accept;
- no-flicker;
- paste/IME suppression;
- conservative syntax lexer;
- layer composition;
- large buffer limits.

### Exit criteria

- stale never accepted;
- ghost has no layout shift;
- IME regression-free;
- large paste responsive;
- syntax parser never executes code;
- theme contrast accepted.

---

# 27. Этап E5 — Git context, tabs and hardening (2–3 недели)

### Задачи

- Git CLI service/cache;
- context chips;
- tab metadata;
- branch completion;
- stale states;
- settings;
- accessibility;
- performance profiling;
- soak;
- docs;
- security review.

### Exit criteria

- large repositories responsive;
- no credential prompt;
- no Git per keystroke;
- 24-hour soak;
- tab isolation;
- all compatibility tests pass.

---

# 28. Optional E6 — Shell completion sidecar spike

Не является блокером enhanced release.

### Задачи

- zsh sidecar;
- safe mode;
- optional user config source;
- completion framing;
- timeout/circuit breaker;
- side-effect audit;
- comparison with static providers.

### Go/no-go

Sidecar включается только если:

- materially improves completion;
- startup overhead acceptable;
- no unsafe config side effects;
- failure fully isolated;
- source semantics documented;
- security review passed.

---

# Часть VI. Testing

# 29. Unit tests

- ranking;
- dedupe;
- replacement ranges;
- generation;
- cancellation;
- editor state machine;
- history redaction;
- FTS query builder;
- SQLite migration;
- shell quoting;
- path candidate detection;
- safe expansion;
- Git parser;
- overlay restore;
- cache TTL;
- circuit breaker.

---

# 30. Integration tests

## 30.1. Shell and prompt

- zsh default;
- zsh + Oh My Zsh;
- zsh + aliases/functions;
- Starship;
- Powerlevel10k;
- bash;
- shell restart;
- missing OSC;
- desync recovery.

## 30.2. Editor

- UTF-8;
- emoji;
- combining marks;
- multiline;
- heredoc draft;
- undo/redo;
- selection;
- IME;
- huge paste;
- tab switch;
- window focus.

## 30.3. History

- 1M entries;
- duplicate bursts;
- corrupt WAL;
- disk full;
- read-only DB;
- migration;
- incognito;
- pause;
- secret patterns;
- concurrent tabs;
- crash during write.

## 30.4. Filesystem

- 100k/1M entries;
- symlink cycles;
- permission denied;
- broken symlink;
- network delay;
- case-insensitive FS;
- macOS Unicode normalization;
- non-UTF-8 policy;
- removable drive disappears.

## 30.5. Completion races

- typing faster than providers;
- close overlay before batch;
- tab switch;
- CWD change;
- shell exit;
- provider timeout;
- stale Git refs;
- settings reload.

## 30.6. TUI regression

- Vim/Neovim;
- tmux;
- less;
- fzf;
- htop/btop;
- lazygit;
- Midnight Commander;
- SSH;
- Python/Node REPL;
- sudo password prompt.

Во всех этих режимах enhanced shortcuts не перехватываются.

---

# 31. Fuzzing

Fuzz targets:

- history query parser;
- redaction;
- completion candidate normalization;
- shell quoting;
- path tokenizer;
- safe expansion;
- Git output parser;
- overlay action sequence;
- generation transition;
- optional sidecar frames.

---

# 32. Performance tests

1. Ghost history lookup.
2. Completion merge 100/1k/100k candidates.
3. Fuzzy filter 100k candidates.
4. History 1M entries.
5. File tree 1M entries.
6. Path stat slow mount.
7. Git status large monorepo.
8. 10k overlay cycles.
9. 10k prompt cycles.
10. 100 tabs with inactive controllers.
11. IME + ghost.
12. Rapid typing 200 events/s.

---

# Часть VII. Configuration

# 33. Настройки

```toml
[ergonomics]
enabled = true
mode = "native"
prompt_context = true

[ergonomics.autosuggestions]
enabled = true
accept_key = "Tab"
partial_accept_key = "Alt+Right"
sources = ["session_history", "cwd_history", "repo_history", "global_history", "completion"]
max_buffer_bytes = 8192
max_suggestion_bytes = 32768
opacity = 0.45
ignore_patterns = []

[ergonomics.completion]
enabled = true
explicit_key = "Ctrl+Space"
show_descriptions = true
group_results = true
late_batches = true
max_visible_rows = 14
ranking = "balanced"
shell_sidecar = false

[ergonomics.history]
enabled = true
key = "Ctrl+R"
record = true
ignore_space = true
deduplicate = true
max_entries = 1000000
max_database_mib = 256
redact_secrets = true
store_cwd = true
store_git_context = true

[ergonomics.file_picker]
enabled = true
key = "Ctrl+T"
respect_gitignore = true
show_hidden = false
follow_symlinks = false
max_candidates = 100000
max_depth = 25

[ergonomics.path_highlighting]
enabled = true
safe_env_expansion = true
network_mount_timeout_ms = 250
missing_path_style = "neutral"

[ergonomics.git]
enabled = true
show_context_chip = true
show_dirty_counts = true
show_ahead_behind = false
timeout_ms = 300
```

Validation:

- invalid keybinding reports error;
- unsafe limits clamp/reject;
- settings reload does not corrupt overlay;
- disable history stops writes immediately;
- disable ergonomics leaves base terminal functional.

---

# 34. Theme tokens

```toml
[ergonomics_colors]
ghost_text = "#7f8790"
completion_match = "#8bd5ca"
completion_selected_bg = "#334155"
completion_description = "#94a3b8"
path_file = "#8bd5ca"
path_directory = "#7dc4e4"
path_executable = "#a6da95"
path_broken = "#ed8796"
history_success = "#a6da95"
history_failure = "#ed8796"
git_clean = "#a6da95"
git_dirty = "#eed49f"
context_chip_bg = "#263445"
context_chip_fg = "#b8c0cc"
```

Требования:

- high contrast;
- color not sole signal;
- no hard-coded UI colors;
- ghost weaker than real input;
- reduced motion;
- user overrides;
- ANSI palette не используется напрямую как UI palette.

---

# Часть VIII. Acceptance Criteria

# 35. Inline autosuggestions

- ghost отображается без layout shift;
- `Tab` принимает;
- partial accept работает;
- stale candidate не применяется;
- no flicker;
- IME/paste/selection suppression;
- provider timeout не блокирует input;
- no AI/network.

# 36. `Ctrl+R`

- native overlay;
- incremental fuzzy search;
- insert without execution;
- Esc restore;
- CWD/repo filters;
- 1M history usable;
- privacy/redaction;
- corruption recovery.

# 37. `Ctrl+T`

- native picker;
- shallow first batch;
- progressive recursion;
- `.gitignore`;
- correct quoting;
- token replacement;
- slow FS no freeze;
- remote/local confusion prevented.

# 38. Completion

- typed candidates;
- stable groups;
- correct replacement;
- streaming batches;
- selection stable;
- Enter/Tab insert only;
- no external fzf dependency;
- useful without shell sidecar.

# 39. Highlighting

- native syntax highlighting;
- existing paths accented;
- missing path neutral;
- no execution;
- Unicode/wrap correct;
- low-confidence validation not shown as fact.

# 40. Git

- root/branch/status shown;
- background refresh;
- no credentials;
- no network;
- no per-keystroke execution;
- timeout/circuit breaker;
- stale state visible.

# 41. Reliability

- fail-open to base terminal;
- 24-hour soak;
- 10k prompt cycles;
- 10k overlay cycles;
- no deadlocks;
- bounded queues;
- no lost PTY bytes;
- no TUI shortcut regression;
- per-tab state isolation.

---

# 42. Definition of Done

Каждая feature должна иметь:

1. typed domain model;
2. state machine;
3. cancellation;
4. timeout;
5. bounded resources;
6. redacted logs;
7. unit tests;
8. integration tests;
9. performance benchmark;
10. accessibility;
11. settings;
12. theme tokens;
13. documentation;
14. fail-open behavior;
15. security review;
16. license review;
17. no terminal-core regression;
18. no PTY write from UI thread;
19. no mutable `Term` access;
20. no stale response application.

---

# 43. Явно исключённый scope

- AI command generation;
- natural-language-to-shell;
- cloud sync;
- command telemetry;
- plugin marketplace;
- JavaScript completion runtime;
- arbitrary shell previews;
- auto execution;
- remote filesystem browser;
- deep SSH/tmux semantic blocks;
- full ZLE/Readline reimplementation;
- shell-owned command buffer;
- persistent dotfile modification for ergonomics;
- full shell grammar parity;
- Git fetch/pull from context service;
- output persistence by default.

---

# 44. Итоговое решение

После выполнения базового ТЗ Nexus Terminal развивается не путём возврата к shell-owned line editor, а путём усиления уже существующего native editor.

Итоговая архитектура:

1. `NativeInputEditor` остаётся единственным владельцем draft.
2. `ErgonomicsController` координирует prompt-only функции.
3. SQLite/FTS5 хранит локальную историю.
4. `Ctrl+R` и `Ctrl+T` реализуются нативными GPUI overlays.
5. Completion строится через typed provider broker.
6. Ghost text использует history/completion strategies.
7. Path intelligence безопасно проверяет только вероятные пути.
8. Git context работает через bounded Git CLI service.
9. Shell integration продолжает отвечать за lifecycle, CWD, exit code и execution.
10. Optional shell sidecar не является блокером и требует отдельного spike.
11. Все async подсистемы используют generation/cancellation.
12. При любом сбое продукт возвращается к стабильному базовому терминалу.

Такой вариант сохраняет архитектурную целостность Nexus, даёт практическую ценность Warp и Oh My Zsh и не создаёт второго конкурирующего ядра редактирования команды.

---

**Конец документа.**
