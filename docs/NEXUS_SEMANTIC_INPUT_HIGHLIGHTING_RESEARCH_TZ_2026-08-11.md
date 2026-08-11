# Nexus Terminal — исследование и ТЗ на динамическую семантическую подсветку composer

**Тип документа:** Research / Architecture / Implementation Specification  
**Проект:** `nexus-terminal`  
**База анализа Nexus:** результат итерации 90 (`nexus-terminal-iteration-90-result.zip`)  
**Референс:** предоставленный исходный код Warp (`warp_v1_big.zip`)  
**Дата:** 11 августа 2026  
**Статус:** **REPORT ONLY — код Nexus в рамках этого исследования не изменялся**

---

## 1. Цель

Нужно заменить текущую преимущественно синтаксическую подсветку командной строки Nexus на **динамическую семантическую подсветку**, которая учитывает реальное окружение shell, известные команды, subcommands и фактическое существование путей.

Главный acceptance-пример:

```text
uv run summaries /Users/user/Desktop/subtitles/ --modes default#mistral#medium#1,socratic#5-mistral-medium
```

Ожидаемая окраска Nexus:

| Фрагмент | Семантика | Цвет |
|---|---|---|
| `uv` | существующая команда / бинарник | зелёный |
| `run` | известный subcommand для `uv` | бирюзовый |
| `summaries` | обычный positional argument | обычный foreground, белый/сероватый |
| `/Users/user/Desktop/subtitles/` | путь существует полностью | бледно-зелёный |
| `/Users/user/Desktop/subtitle` | путь не существует | обычный foreground |
| `--modes` и значение | обычный текст в рамках текущего требования | обычный foreground |

Дополнительное обязательное правило для **первого command token каждого shell command segment**:

- точное имя существующей команды → зелёный;
- неполный prefix, если в текущем command catalog существует хотя бы одна команда с таким prefix → зелёный;
- prefix/имя, которому не соответствует ни одна доступная команда → красный;
- если достоверность определить нельзя (catalog ещё грузится, Classic Remote без каталога, dynamic shell expression) → **neutral**, а не ложный красный.

Пример:

```text
u     # green, если в catalog есть uv/uname/unzip/...
uv    # green, exact
ds    # red, если ни одна доступная команда не начинается с ds
```

---

# 2. Executive summary

## 2.1. Главный вывод

Проблему нельзя надёжно решить дальнейшим расширением текущих Tree-sitter highlight queries.

Текущий Nexus использует `gpui-component::InputState` как полноценный editor и получает foreground-подсветку через Tree-sitter Bash grammar. Для semantic path coloring в итерациях 51–52 был построен workaround: после async path validation Nexus динамически добавляет в Bash query **exact literal captures** для подтверждённых существующих путей и назначает им `@string.special`.

Этот workaround приемлем для редких, полностью подтверждённых path tokens, но является неправильным фундаментом для semantic command highlighting, потому что:

1. Tree-sitter знает синтаксическую форму, но не знает PATH, builtins, aliases, functions или command signatures.
2. Состояние `prefix exists / prefix missing` изменяется практически на каждом нажатии клавиши.
3. Чтобы выразить это через текущий exact-query workaround, пришлось бы постоянно менять/register highlighter language/query.
4. Более общий wildcard-query уже ломал окраску в прошлом: он захватывал enclosing Bash nodes и перекрашивал лишний текст; это было специально исправлено в iteration 52.
5. `gpui-component 0.5.1` не имеет нормального публичного API для произвольных пользовательских style ranges внутри multiline `Input`; upstream issue #1989 прямо описывает этот пробел для terminal-like use case.
6. Поэтому прежние разработчики фактически пытались решить **semantic rendering problem через syntax grammar**, а это архитектурно недостаточный слой.

Правильная архитектура:

```text
editor text
   │
   ├─ shell lexical/command segmentation
   │
   ├─ synchronous semantic resolver
   │      ├─ command exact/prefix/missing
   │      └─ known subcommand
   │
   ├─ async path validator
   │
   └─ generation-safe merge
          │
          ▼
SemanticDecorationSnapshot
          │
          ▼
custom style ranges in the SAME InputState renderer
```

`InputState` должен остаться единственным владельцем:

- draft;
- cursor;
- selection;
- IME/composition;
- undo/redo;
- multiline;
- soft-wrap;
- paste;
- keyboard handling.

Нельзя делать второй зеркальный текстовый слой поверх Input.

---

# 3. Какие материалы были исследованы

## 3.1. Nexus

Анализировался source snapshot из результата iteration 90.

Ключевые места:

- `Cargo.toml`
- `crates/nexus-ui/src/pane.rs`
- `crates/nexus-app/src/main.rs`
- `crates/nexus-ergonomics/src/lib.rs`
- `crates/nexus-intelligence/src/syntax.rs`
- `crates/nexus-intelligence/src/path.rs`
- `docs/iteration_reports/nexus-terminal-iteration-51-report.md`
- `docs/iteration_reports/nexus-terminal-iteration-52-report.md`
- смежные tests/validators

Зафиксированный UI stack:

```text
Rust
GPUI 0.2.2
gpui-component 0.5.1
Tree-sitter languages
```

## 3.2. Warp

Исследован предоставленный `warp_v1_big.zip`.

Основные файлы:

- `app/src/terminal/input/decorations.rs`
- `app/src/terminal/input/decorations_tests.rs`
- `crates/warp_completer/src/util.rs`
- `crates/warp_completer/src/completer/describe.rs`
- `crates/warp_completer/src/completer/describe_tests.rs`
- `crates/warp_completer/src/completer/suggest/mod.rs`

Важно: workspace Warp в предоставленном архиве объявляет `AGPL-3.0-only`. Для Nexus следует использовать результаты исследования как **архитектурный ориентир**, а не копировать реализацию Warp дословно.

---

# 4. Как динамическая подсветка устроена в Warp

## 4.1. Это не обычная Bash syntax highlighting

Ключевой принцип Warp:

> токен получает цвет не потому, что parser назвал его `word` или `command_name`, а потому, что completion/signature engine смог **семантически описать именно этот токен**.

В `app/src/terminal/input/decorations.rs` метод `run_input_background_jobs` запускает background computation для текущего текста.

Схема:

```text
current editor buffer
      │
      ▼
parse_current_commands_and_tokens(...)
      │
      ▼
parsed shell commands
      │
      ▼
describe each token through completion context
      │
      ▼
ParsedTokensSnapshot
      │
      ▼
apply_decorations()
      │
      ├─ semantic foreground
      └─ invalid-command underline
```

### Source anchors

`app/src/terminal/input/decorations.rs`:

- строки ~155–232 — orchestration background job;
- ~204–206 — abort предыдущей decoration task;
- ~213–214 — async `parse_current_commands_and_tokens(...)`;
- ~262–286 — snapshot check и применение decorations;
- ~267–272 — stale result запрещено применять;
- ~347–379 — style ranges группируются по semantic `SuggestionTypeName`.

---

## 4.2. Stale async result не имеет права красить новый текст

Warp хранит snapshot текста, для которого вычислялась семантика.

Перед применением:

```text
current_buffer == parsed_snapshot.buffer_text
```

Если пользователь уже набрал другое — результат игнорируется.

Это обязательный паттерн для Nexus.

Без него типичный race выглядит так:

```text
t0: typed "/Users/.../subtit"
t1: async validation started
t2: typed "/Users/.../subtitles/"
t3: result for old token returns
t4: old style overwrites new token
```

Внешне это проявляется как:

- flicker;
- цвет «отстаёт» на символ;
- пропавшая подсветка;
- старый красный/зелёный цвет на новом тексте.

Nexus уже использует generation/cancellation в других ergonomics subsystems; здесь нужно применять тот же invariant.

---

## 4.3. Warp переиспользует completion engine

`crates/warp_completer/src/util.rs`:

- `parse_current_commands_and_tokens(...)` сначала парсит commands;
- затем `get_token_descriptions(...)`;
- каждый token передаётся в `describe_given_token(...)`.

Особенно важно:

```text
syntax decoration engine
        │
        └── uses the SAME semantic completion/signature knowledge
```

То есть Warp не содержит две независимые таблицы:

```text
one table for completion
another table for colors
```

Это правильно.

Для Nexus также нельзя создавать отдельный hardcoded `HashMap<command, subcommands>` только для цветов. Источник subcommands должен быть тем же, который обслуживает native completion.

---

## 4.4. Как Warp определяет семантику токена

`crates/warp_completer/src/completer/describe.rs`:

1. Для позиции токена получает completion suggestions.
2. Сравнивает введённый token с suggestion.
3. При exact match возвращает semantic description.
4. `SuggestionType` определяет роль.

Классы:

```text
Command
Variable
Argument
Subcommand
Option
```

`crates/warp_completer/src/completer/suggest/mod.rs` переводит их в цвета:

```text
Command    -> Green
Subcommand -> Blue
Variable   -> Magenta
Argument   -> Cyan
Option     -> Yellow
```

Именно поэтому Warp может отличить:

```text
git status foo
│   │      └─ argument
│   └──────── subcommand
└──────────── command
```

Обычный Bash parser сам по себе этого знания не даёт.

---

## 4.5. Warp отдельно работает с `--flag=value`

В `get_token_descriptions(...)` Warp раскладывает:

```text
--flag=value
```

на semantic subranges:

```text
--flag
value
```

и описывает их отдельно.

Для текущего Nexus acceptance это не требуется: пользователь явно хочет `--modes ...` оставить обычным foreground.

Но архитектура `SemanticSpan { byte_range, kind }` должна позволять sub-token ranges, чтобы потом не пришлось ломать API.

---

## 4.6. Invalid command в присланном Warp source

Здесь есть важное отличие от требуемого Nexus UX.

Warp:

- если у первого token нет semantic description;
- и это допустимый candidate для проверки;
- то применяет **red error underline**.

`app/src/terminal/input/decorations.rs`, строки ~305–339.

Тест:

```text
echo   -> green foreground
echoo  -> default foreground + red underline
```

Это подтверждено `app/src/terminal/input/decorations_tests.rs`.

Требование Nexus иное:

```text
missing first-token prefix -> red foreground
```

Это нужно реализовать сознательно как Nexus-specific behavior.

---

## 4.7. Prefix команды в присланном Warp source

Ещё одно важное отличие.

В `describe_given_token(...)` обычная semantic description возвращается при **exact match**.

Prefix match специально допускается только для:

```text
SuggestionType::Option(MatchRequirement::UniquePrefixOnly, ...)
```

То есть из предоставленного source нельзя сделать вывод, что:

```text
"gi" -> green because "git" exists
```

на уровне syntax decoration.

Следовательно правило Nexus:

```text
any executable prefix -> green
no executable prefix -> red
```

— это **наше отдельное продуктово заданное поведение**, которое должно быть добавлено поверх архитектурной идеи Warp.

---

# 5. Что сейчас делает Nexus

## 5.1. Composer остаётся gpui-component InputState

`crates/nexus-ui/src/pane.rs`, `enhance_composer(...)`:

```text
InputState
  .code_editor(shell_language)
  .line_number(false)
  .searchable(false)
  .soft_wrap(true)
```

Это правильный фундамент.

Необходимо сохранить его как single owner input state.

---

## 5.2. Базовая окраска сейчас — Tree-sitter Bash

В iteration 52 явно зафиксировано:

> когда semantic path tokens отсутствуют, composer использует встроенный Bash GPUI highlighter.

Поэтому текущая визуальная картина:

```text
первый token — один синтаксический цвет
остальной текст — другие generic Bash colors
```

не означает, что Nexus реально знает, существует бинарник или нет.

Это просто syntactic classification.

---

## 5.3. Existing path сейчас добавляется через dynamic Tree-sitter query

Текущий flow:

```text
path_decorations
   │
   ▼
semantic_shell_path_tokens(...)
   │
   ▼
semantic_shell_highlight_query(...)
   │
   ▼
clone/register pane-specific Bash language config
   │
   ▼
InputState::set_highlighter(...)
```

`semantic_shell_highlight_query(...)` создаёт exact predicates для:

```text
word
raw_string
string
```

с capture:

```text
@string.special
```

Палитра `string.special` — приглушённо-зелёная.

Это объясняет, почему **существующий exact path** уже можно красить отдельно.

---

## 5.4. Почему iteration 52 запретила wildcard

В старом варианте был wildcard capture:

```text
((_) ...)
```

Он мог совпадать не только с leaf token, но и с enclosing Bash syntax node.

Результат:

- перекраска больших кусков;
- иногда всей команды;
- нестабильность при сложных expressions.

Iteration 52 специально оставила только exact leaf captures:

```text
word
raw_string
string
```

Это важный исторический сигнал:

> Tree-sitter query injection уже показал, что плохо подходит как универсальный dynamic semantic styling API.

---

# 6. В Nexus уже есть почти вся semantic data, но она не соединена с renderer

Это ключевой позитивный вывод: не нужно писать всё с нуля.

## 6.1. Command catalog уже существует

`crates/nexus-ergonomics/src/lib.rs` содержит:

```rust
CommandValidityState
```

с состояниями:

```text
KnownExecutable
KnownBuiltin
KnownAlias
KnownFunction
ExistingExecutablePath
Missing
NotExecutablePath
PermissionDenied
Dynamic
Unknown
```

`CompletionBroker::command_decorations_for_environment(...)` уже:

- знает aliases;
- знает functions;
- знает builtins;
- использует PATH cache;
- понимает remote/catalog-loading ambiguity;
- не запускает subprocess на каждый keypress.

Но сейчас executable проверяется только **exact binary_search**.

Следовательно для требуемой UX-семантики нужен новый результат:

```text
Exact
Prefix
Missing
Unknown
Dynamic
```

без сканирования filesystem на каждый символ.

---

## 6.2. Command positions уже парсятся

`crates/nexus-intelligence/src/syntax.rs` содержит:

```rust
command_tokens(buffer)
```

Он уже учитывает:

- позиции команд;
- shell separators;
- wrappers;
- dynamic command forms.

Это надо расширить/переиспользовать.

Не следует писать третий tokenizer специально для подсветки.

---

## 6.3. Static command specs уже существуют

В `nexus-ergonomics` есть:

```rust
StaticCommandSpec {
    command,
    options,
    subcommands,
}
```

Встроены specs как минимум для:

- git;
- cargo;
- docker;
- и других популярных CLI.

Это правильный источник знания:

```text
git status
    └─ status is subcommand
```

Однако в просмотренном default corpus `uv` отсутствует.

Следовательно current Nexus не может корректно вывести:

```text
uv run
   └─ known subcommand
```

только из существующих static specs.

Для acceptance потребуется либо:

1. добавить `uv` spec;
2. либо уже в этой же архитектуре подключить более масштабируемый versioned completion corpus.

Для первой итерации лучше **не расширять scope до полного Fig-compatible ecosystem**. Достаточно сделать semantic API универсальным, а corpus расширять независимо.

---

## 6.4. Path validation уже существует

`crates/nexus-intelligence/src/path.rs` имеет:

```rust
PathValidationState
```

включая:

```text
ExistingFile
ExistingDirectory
ExistingExecutable
ExistingSymlink
BrokenSymlink
NotFound
TimedOut
Unknown
```

Это уже подходящая truth source для:

```text
existing exact path -> pale green
anything unresolved/missing -> normal
```

Новый filesystem walker не нужен.

---

# 7. Почему предыдущие реализации не дали нужный результат

## 7.1. Перепутаны syntax и semantics

Tree-sitter отвечает:

```text
что это за синтаксический узел?
```

Нужная подсветка отвечает:

```text
есть ли команда с таким prefix в текущем environment?
является ли второй token subcommand именно этой команды?
существует ли этот path сейчас?
```

Это разные задачи.

---

## 7.2. Semantic command validity уже вычислялась, но renderer не умеет наносить arbitrary ranges

В Nexus есть `CommandDecoration`.

Но production editor foreground остаётся привязан к Tree-sitter capture classes.

То есть data layer и rendering layer не соединены.

---

## 7.3. Ограничение gpui-component 0.5.1

Nexus pinned на:

```text
gpui 0.2.2
gpui-component 0.5.1
```

Официальный upstream issue `longbridge/gpui-component #1989`, открытый 4 февраля 2026, описывает именно terminal-like сценарий:

- нужен multiline text selection;
- нужны разные colors для пользовательских ranges;
- существующий multiline Input не предоставляет нормальный custom-highlight API.

Это почти точное описание ограничения Nexus.

Поэтому разработчики были вынуждены использовать Tree-sitter query как обходной rendering channel.

---

## 7.4. Почему нельзя просто продолжить exact Tree-sitter query hack

Для path validation набор exact tokens меняется сравнительно редко.

Для first-command prefix:

```text
u
uv
uvx
uv
u
```

semantic state меняется каждую редакцию.

Чтобы выражать command foreground через literal captures, пришлось бы:

1. генерировать новый query;
2. создавать/register новый language config или менять highlighter state;
3. инициировать reparse/repaint;
4. делать это на практически каждый keypress.

Это лишняя churn и плохая граница ответственности.

Даже если на маленьком input это «работает», архитектура будет хрупкой:

- flicker;
- ordering races с async path update;
- трудный merge нескольких semantic sources;
- риск повторить wildcard-overpaint;
- плохо тестируемый precedence.

---

## 7.5. Второй overlay editor тоже нельзя использовать

Наиболее очевидный workaround:

```text
actual invisible Input
+
colored text overlay
```

неприемлем.

Он почти неизбежно расходится с Input по:

- glyph shaping;
- cursor metrics;
- selection;
- IME marked text;
- composition underline;
- soft wrap;
- Unicode grapheme width;
- horizontal offsets;
- multiline height;
- mouse hit-testing.

Особенно опасно для terminal composer, где правильность ввода важнее цвета.

---

# 8. Целевая архитектура Nexus

## 8.1. Новый доменный результат

Нужен тип уровня semantic presentation model.

Предлагаемая концепция:

```rust
enum InputSemanticKind {
    CommandExact,
    CommandPrefix,
    CommandMissing,
    Subcommand,
    ExistingPath,
}
```

Дополнительно внутренние состояния resolver:

```text
Unknown
Dynamic
Loading
```

не обязаны порождать colored span.

```rust
struct InputSemanticSpan {
    range: Range<usize>, // UTF-8 byte range
    kind: InputSemanticKind,
}

struct SemanticDecorationSnapshot {
    generation: u64,
    text_fingerprint: ...,
    spans: Vec<InputSemanticSpan>,
}
```

Названия типов окончательно выбрать при реализации; важен контракт.

---

## 8.2. Palette contract

Не связывать semantic role с Tree-sitter capture name.

Нужны явные theme tokens, например:

```text
composer.semantic.command_valid
composer.semantic.command_invalid
composer.semantic.subcommand
composer.semantic.path_existing
composer.foreground
composer.ghost
```

Рекомендуемые semantics:

| Kind | Цвет |
|---|---|
| `CommandExact` | green |
| `CommandPrefix` | тот же green |
| `CommandMissing` | red |
| `Subcommand` | turquoise |
| `ExistingPath` | muted/pale green |
| ordinary argument | default foreground |
| option/value | default foreground |
| unresolved | default foreground |

Точный hex должен идти через theme/palette, не быть разбросан по pane logic.

---

# 9. Semantic resolver

## 9.1. Этап A — parse command segments

Для input:

```bash
FOO=1 uv run x && git status | sudo cargo test
```

нужно выделить independent command heads.

Требуется переиспользовать существующий `command_tokens(...)`.

Команда после каждого:

```text
|
||
&
&&
;
newline
```

должна снова получать правило first command token.

---

## 9.2. Wrappers

Нельзя считать:

```bash
sudo uv run
```

так:

```text
sudo = command
uv = ordinary argument
```

Existing `command_tokens` уже имеет понятие wrappers.

Нужно сохранить/расширить эту модель для:

```text
sudo
env
command
builtin
nohup
time
```

Пример:

```text
sudo uv run
│    │  └─ subcommand
│    └──── actual command
└───────── wrapper command
```

UX decision:

- wrapper itself может быть valid command green;
- underlying `uv` тоже должен распознаваться как command role;
- `run` — subcommand `uv`.

---

## 9.3. Command exact/prefix lookup

Нельзя делать filesystem lookup на каждый key.

PATH catalog уже отсортирован.

Для exact:

```rust
binary_search(token)
```

Для prefix:

```text
lower_bound(prefix)
candidate starts_with(prefix)
```

Complexity:

```text
O(log N)
```

для lookup + короткая проверка candidate.

В authoritative command namespace стоит учитывать:

- executables;
- builtins;
- aliases;
- shell functions.

### Policy

Если token:

```text
contains '/'
starts with '~'
```

это уже command path, а не plain PATH command name.

Такой token должен идти через executable path validation и не получать false-red из command catalog.

---

## 9.4. Когда красить красным

Красный foreground разрешён только если Nexus обладает достаточной уверенностью.

**Red:**

```text
local catalog READY
plain static command token
no exact match
no prefix match
not alias/function/builtin prefix
not dynamic
```

**Не red:**

```text
catalog loading
Classic Remote catalog unavailable
dynamic: $CMD
command substitution
complex unresolved shell construct
timeout
```

Для unknown состояние должно быть neutral.

Это предотвращает плохой UX:

```text
каждый remote command красный только потому, что Nexus его не знает
```

---

# 10. Subcommand resolver

## 10.1. Источник истины

Использовать существующий completion/static-spec layer.

Правило:

```text
if actual command resolved
and command has known spec
and next semantic token matches known subcommand
=> Subcommand
```

Для acceptance:

```text
uv run summaries
│  │   └─ ordinary
│  └───── subcommand
└──────── command
```

---

## 10.2. Prefix subcommand

Рекомендуется сразу поддержать:

```text
uv r
```

как turquoise **только если `r` является prefix хотя бы одного known subcommand**.

Если ambiguity есть:

```text
git s
```

и matches:

```text
status
switch
show (если corpus содержит)
```

визуально всё равно можно считать token semantic subcommand-prefix и красить turquoise.

Это подсветка роли, а не автоматическое принятие completion.

---

## 10.3. Нельзя красить «второе слово всегда turquoise»

Это главный anti-pattern.

Так будет неверно:

```bash
echo hello
     └──── positional argument

cp source target
   └───── path/argument

python script.py
       └────── script argument
```

Бирюзовым должен быть не «token #2», а **token, распознанный signature/completion engine как subcommand**.

---

# 11. Path resolver

## 11.1. Сохраняем текущий validation service

Existing path semantics уже качественно разделены.

Путь получает pale green только при:

```text
ExistingFile
ExistingDirectory
ExistingExecutable
ExistingSymlink
```

Для:

```text
NotFound
BrokenSymlink
TimedOut
PermissionDenied
Unknown
```

в рамках текущего visual contract — default foreground.

`PermissionDenied` при необходимости позже можно показывать отдельной diagnostic surface, но не смешивать с foreground scope этой задачи.

---

## 11.2. Exact existence

Требование пользователя:

```text
/Users/user/Desktop/subtitles/
```

green только если **полностью введённая token value существует**.

Prefix filesystem completion сам по себе не означает pale green.

То есть:

```text
existing: /Users/user/Desktop/subtitles/
typed:    /Users/user/Desktop/subtitle
```

второй token остаётся neutral.

---

## 11.3. Async lifecycle

Path checking остаётся async и cancellable.

Каждый result обязан нести:

```text
editor generation
token byte range
normalized input identity
cwd/environment context
```

При mismatch — discard.

---

# 12. Как рисовать semantic ranges

## 12.1. Preferred solution

Нужен **маленький, контролируемый extension seam в gpui-component Input**, который позволяет передать arbitrary foreground style ranges, не заменяя editor.

Концептуальный API:

```rust
input_state.set_custom_highlights(snapshot.spans, cx)
```

или:

```rust
input_state.set_semantic_styles(...)
```

Точный API определяется после локального патча pinned `gpui-component 0.5.1`.

Главные требования:

- Input по-прежнему владеет Rope/text;
- ranges хранятся рядом с text layout state;
- semantic styles участвуют в том же shaping/layout;
- изменение style ranges не меняет текст;
- selection/IME/caret остаются native Input behavior;
- public seam минимален;
- patch изолирован и покрыт tests.

---

## 12.2. Как внести patch без архитектурного разлома

Предпочтительный вариант:

```text
third_party/gpui-component/
```

или workspace patch source, pinned к точной версии `0.5.1`.

В корневом Cargo:

```toml
[patch.crates-io]
gpui-component = { path = "third_party/..." }
```

Но только если в реальной iteration подтверждено, что upstream 0.5.1 нельзя расширить другим существующим public API.

Почему локальный минимальный patch предпочтительнее:

- не добавляет новый UI framework;
- не переписывает composer;
- не создаёт overlay mirror;
- сохраняет все уже отлаженные InputState contracts;
- изменение локализовано именно в отсутствующем rendering seam;
- позже можно убрать patch, если upstream примет equivalent API.

---

## 12.3. Что патч НЕ должен делать

Не надо:

- форкать весь GPUI/Zed;
- менять Rope;
- менять input event model;
- менять IME;
- менять selection model;
- менять completion provider;
- тащить новый text editor;
- подключать webview;
- рендерить отдельный RichText поверх Input.

---

# 13. Precedence styles

Нужна формально заданная таблица precedence.

Рекомендуемый порядок:

```text
1. selection / caret / IME composition mechanics
2. diagnostics underline/background
3. semantic foreground
4. base Tree-sitter syntax foreground
5. default foreground
```

Semantic foreground должен выигрывать у Bash syntax foreground **только на собственном byte range**.

---

## 13.1. Что оставить Tree-sitter

Tree-sitter полезен для структурных элементов:

- shell operators;
- quotes;
- command substitutions;
- variables;
- punctuation.

Но для acceptance iteration рекомендуется не позволять generic Bash coloring перекрашивать:

- ordinary positional args;
- `--modes`;
- обычные values,

если product UX требует их нейтральными.

Иначе после semantic implementation пользователь всё ещё увидит «цветастую Bash тему», а не requested Warp-like command semantics.

---

# 14. Ghost suggestions и почему они не должны сломаться

## 14.1. Текущее устройство Nexus удачное

В `pane.rs` `inline_ghost` строится отдельно от `Input::new(&self.composer)`.

То есть структура примерно:

```text
composer container
├─ absolute faint ghost suffix
└─ real InputState
```

Ghost **не записан в Input buffer**.

Это очень хорошо для semantic highlighting.

Новый semantic resolver должен получать:

```text
actual editor text only
```

и никогда:

```text
actual text + ghost suffix
```

---

## 14.2. Invariant

Semantic repaint не имеет права:

- изменять suggestion generation;
- менять suffix;
- принимать suggestion;
- перемещать cursor;
- вызывать editor text event;
- реконструировать `InputState`.

Только style state.

---

## 14.3. Regression tests для ghost

Обязательные:

1. Набрать prefix с ghost.
2. Semantic command color обновляется.
3. Ghost остаётся faint.
4. `Right` принимает suffix как раньше.
5. `Tab` precedence не меняется.
6. После принятия новый реальный текст получает semantic analysis уже как buffer content.
7. Stale semantic result до принятия не применяется после принятия.

---

# 15. Next-command history ghost

Next-command/history autosuggestion использует тот же resolved suggestion rendering surface, а не реальные editor characters.

Поэтому контракт тот же:

```text
semantic engine sees only committed draft
history prediction stays presentation-only
```

Нельзя использовать visual text tree как source semantic parser input.

Source truth:

```text
InputState buffer snapshot
```

---

# 16. Cactus tip над input

Сейчас `command_tip` / `cactus_tip` вычисляется отдельно от actual Input.

Важное текущее правило:

```text
command_tip shown only when inline ghost is absent
```

Новая подсветка не должна участвовать в этом decision tree.

То есть запрещено:

```text
semantic state changed
=> rebuild composer view state
=> inadvertently clear current_intent_tip
```

Semantic decoration — leaf presentation state.

Не interaction state.

---

# 17. Completion popup

Completion popup и semantic coloring должны использовать общий knowledge source, но разные state machines.

```text
Completion:
cursor-sensitive
ranked suggestions
interactive popup

Semantic highlighting:
whole-buffer spans
non-interactive
must never change draft
```

Общий источник:

- command catalog;
- command signatures;
- path data.

Но не надо делать:

```text
open completion popup for every token to discover its color
```

Nexus должен иметь direct semantic query API поверх тех же immutable/cached data.

---

# 18. Предлагаемое API между слоями

## 18.1. nexus-intelligence

Ответственность:

- lexical ranges;
- command segmentation;
- static/dynamic classification;
- shell-aware positions.

Не должен знать theme colors.

Возможная модель:

```text
ShellSemanticToken {
    range,
    lexical_role,
    command_segment_id,
    command_role,
}
```

---

## 18.2. nexus-ergonomics

Ответственность:

- environment-aware command resolution;
- prefix status;
- completion/signature semantics;
- subcommand classification.

Пример API:

```text
resolve_semantic_command_spans(
    editor_snapshot,
    environment_digest,
) -> Vec<SemanticCommandDecoration>
```

Это должно работать in-memory.

---

## 18.3. path service

Остаётся async source path truth.

Не переносить filesystem logic в UI.

---

## 18.4. nexus-ui

Ответственность:

- generation coordination;
- merge semantic results;
- theme mapping;
- передать style ranges в `InputState`.

Не должен:

- сканировать PATH;
- читать filesystem синхронно;
- знать список `git status`, `uv run`, etc.

---

# 19. Data flow на каждом input change

Рекомендуемый pipeline:

```text
InputEvent::Change
      │
      ▼
generation += 1
snapshot = EditorSnapshot{text,cursor,cwd,env,...}
      │
      ├────────────────────────────────────┐
      │                                    │
      ▼                                    ▼
sync command semantics                async path validation
~O(tokens log catalog)                cancellable/bounded
      │                                    │
      ▼                                    ▼
base semantic spans                PathDecorationResult(gen)
      │                                    │
      └──────────────┬─────────────────────┘
                     ▼
          merge only if generation current
                     │
                     ▼
         SemanticDecorationSnapshot
                     │
                     ▼
        InputState custom style ranges
                     │
                     ▼
                 repaint only
```

---

# 20. Sync/async разделение

## Synchronous fast path

Можно делать прямо при editor change:

- lexical parsing небольшого command line;
- exact/prefix lookup в уже загруженном sorted command catalog;
- builtin/alias/function lookup;
- static subcommand lookup.

Нельзя:

- `which`;
- `type`;
- `command -v`;
- `find`;
- filesystem directory scan;
- external completion script;
- process spawn.

---

## Async path

Только то, что реально требует filesystem/remote I/O.

Использовать существующие:

- debounce;
- cancellation;
- timeout;
- generation IDs;
- stale protection.

---

# 21. Remote semantics

## Classic Remote

Если remote command catalog отсутствует:

```text
first command -> neutral
```

а не red.

Path semantics:

- не проверять remote path локальным filesystem;
- если remote path service unavailable — neutral.

## Enhanced Remote / catalog available

Можно применять ту же модель по environment-specific catalog.

Кэш обязательно key:

```text
session/environment identity
```

Нельзя использовать local PATH для remote command validity.

---

# 22. Explicit command paths

Примеры:

```bash
./tool
/usr/local/bin/tool
~/bin/tool
```

Это command position, но semantic truth — filesystem executable validation.

Рекомендуемая окраска:

- exact path exists + executable → command green;
- exists but not executable → red или diagnostic-specific state после отдельного UX решения;
- path missing → red, если validation definitive;
- pending/timeout → neutral.

Для первой реализации можно оставить existing `Unknown` до path resolver и затем overlay final command state.

---

# 23. Aliases, functions, builtins

Хотя пользователь формулирует правило как «есть бинарник», terminal UX не должен показывать valid shell construct красным.

Например:

```bash
cd
aliasname
my_zsh_function
```

Если shell catalog их знает:

```text
exact -> green
prefix -> green
```

Это соответствует пользовательской идее «команда доступна в текущем shell», а не буквально «есть ELF/Mach-O файл».

---

# 24. Dynamic constructs

Neutral, без false error:

```bash
$CMD foo
"${TOOL}" run
$(get_command) x
`command_builder`
```

Nexus не должен пытаться доказать их invalidity.

Existing `CommandTokenState::Dynamic` уже является хорошей базой.

---

# 25. Unicode и byte ranges

Все semantic spans должны быть UTF-8 byte ranges, согласованные с Rope/Input internals.

Обязательные cases:

```text
команда аргумент
echo "/Users/user/Работа/file"
emoji in argument
combining characters
```

Нельзя вычислять range по `chars().count()` и потом применять как byte offset.

Warp отдельно имеет regression test на multibyte input; Nexus должен иметь аналог.

---

# 26. Multiline

Composer уже multiline/soft-wrap.

Semantic parser должен одинаково работать:

```bash
uv run \
  summaries \
  /path
```

и:

```bash
git status
cargo test
```

При newline новый command segment получает first-command rule.

Visual soft wrap **не является** shell newline и не должен создавать новый segment.

---

# 27. Acceptance matrix

## 27.1. Основной example

```bash
uv run summaries /Users/user/Desktop/subtitles/ --modes default#mistral#medium#1,socratic#5-mistral-medium
```

Expected:

```text
uv                          green
run                         turquoise
summaries                   default
/Users/.../subtitles/       pale green if exact existing
--modes                     default
value                       default
```

---

## 27.2. Command prefix

При catalog:

```text
uv
uname
unzip
git
cargo
```

Cases:

```text
u      green
uv     green
uvz    red
g      green
git    green
gitx   red
ds     red if no command starts with ds
```

---

## 27.3. Subcommand

```text
git status       -> git green, status turquoise
git sta          -> git green, sta turquoise if known prefix policy enabled
echo hello       -> echo green, hello default
cargo test       -> cargo green, test turquoise
```

---

## 27.4. Operators

```bash
git status && cargo test
```

Expected:

```text
git       green
status    turquoise
&&        base shell punctuation
cargo     green
test      turquoise
```

```bash
ds foo | uv run
```

Expected:

```text
ds        red if definitive missing
foo       default
|         shell punctuation
uv        green
run       turquoise
```

---

## 27.5. Path

Given only:

```text
/Users/user/Desktop/subtitles/
```

exists.

```text
/Users/user/Desktop/subtitles/   pale green
/Users/user/Desktop/subtitle     default
/Users/user/Desktop/subtitles/x  default unless x exists
```

---

# 28. Regression matrix: UI functionality that must not change

## Input mechanics

- typing;
- delete/backspace;
- word navigation;
- Home/End;
- multiline;
- soft wrap;
- mouse cursor placement;
- drag selection;
- select all;
- copy/paste;
- undo/redo;
- IME;
- dead keys;
- Unicode;
- password/secret behavior if any shared component path exists.

## Autosuggestion

- faint ghost remains faint;
- no ghost flicker from semantic refresh;
- Right acceptance;
- Tab precedence;
- history next-command suggestion;
- stale generation rejection.

## Cactus

- tip visibility logic unchanged;
- tip text unchanged;
- tip positioning unchanged;
- semantic result does not trigger/restart inference;
- no additional Cactus requests.

## Completion

- popup opening;
- selection;
- insertion ranges;
- cancellation;
- stale result behavior;
- keyboard precedence.

---

# 29. Performance acceptance

## Hard architectural constraints

- **0 subprocesses per keypress** for semantic coloring.
- **0 filesystem directory scans per keypress** for command validity.
- No Tree-sitter language registration churn for command-prefix color.
- No reconstruction of `InputState` on style change.
- No synchronous remote I/O.
- Path tasks cancellable.
- Bounded semantic span count.

## Suggested target

На reference Mac:

```text
P95 synchronous semantic resolution < 2 ms
```

для обычной interactive command line.

Главный release criterion:

```text
no visible frame hitch / input latency regression
```

Цифру нужно измерить в Instruments; compile success не считается performance proof.

---

# 30. Test strategy

## 30.1. Unit — command prefix index

- exact.
- one prefix match.
- many prefix matches.
- no prefix.
- case sensitivity according to shell/platform policy.
- aliases/functions/builtins.
- environment-specific cache.

## 30.2. Unit — command segmentation

- first command.
- pipeline.
- `&&`.
- semicolon.
- newline.
- assignments.
- wrappers.
- quoted/static.
- dynamic.

## 30.3. Unit — subcommands

- exact.
- prefix.
- unknown command.
- known command unknown subcommand.
- ordinary second positional argument.

## 30.4. Unit — paths

- exact file.
- exact directory.
- exact symlink.
- not found.
- timeout.
- relative against CWD.
- quoted path.
- spaces.
- tilde/env rules matching existing path service policy.

## 30.5. Unit — stale results

Scenario:

```text
generation 10 validates path A
generation 11 edits token to B
result generation 10 returns
```

Expected:

```text
no style mutation
```

## 30.6. Integration — style merge

Verify simultaneous:

```text
command + subcommand + existing path
```

without one source clearing another.

## 30.7. Integration — editor invariants

- selection across differently colored spans;
- IME composition over colored token;
- undo after semantic updates;
- multiline wrap;
- rapid paste/delete;
- Unicode.

## 30.8. Integration — ghost/cactus

Explicit visual/state tests:

```text
semantic updates do not enter Input buffer
ghost suffix remains separate
cactus tip state remains separate
```

---

# 31. Рекомендуемый план будущей реализации

Это **не выполненная итерация**, а рекомендуемое разбиение.

## Phase 0 — Rendering seam

Цель:

> научить текущий `gpui-component InputState` принимать arbitrary semantic foreground ranges, не меняя text behavior.

На этом этапе semantic resolver можно тестировать фиктивными spans.

Exit gate:

- два ranges разного цвета в одном multiline Input;
- selection/IME/undo/soft-wrap не сломаны;
- no overlay editor;
- no text mutation.

---

## Phase 1 — Command semantic engine

Добавить:

- exact/prefix/missing;
- alias/function/builtin;
- static/dynamic/unknown;
- subcommand role from existing specs.

Path пока можно оставить на текущей реализации или подключить после renderer proof.

Exit gate:

```text
uv / prefix / missing + git/cargo subcommands
```

работают без process spawn.

---

## Phase 2 — Path migration

Перевести existing path foreground из dynamic Tree-sitter query injection в semantic ranges.

После этого удалить необходимость pane-specific literal query для path coloring.

Base Bash Tree-sitter остаётся только для syntax layer.

Exit gate:

- same pale-green existing-path UX;
- missing path neutral;
- no per-path language registration.

---

## Phase 3 — Full regression/performance

- ghost;
- next-command;
- completion;
- Cactus;
- IME;
- multiline;
- rapid typing;
- target-Mac profiling.

Только после этого feature считать production-ready.

---

# 32. Какие файлы вероятно будут изменены в будущей итерации

**Сейчас эти файлы не менялись.**

Вероятные места:

### Dependency/UI seam

```text
Cargo.toml
Cargo.lock
third_party/...gpui-component...   # если подтверждён локальный patch
```

### Intelligence

```text
crates/nexus-intelligence/src/syntax.rs
```

или новый узкий module рядом с ним для richer shell semantic token model.

### Ergonomics

```text
crates/nexus-ergonomics/src/lib.rs
```

- prefix resolver;
- shared semantic query over command catalog/specs;
- `uv` signature/spec acceptance data.

### UI

```text
crates/nexus-ui/src/pane.rs
```

- generation orchestration;
- merge semantic ranges;
- apply style-only state;
- removal of dynamic path query workaround after migration.

### Theme

```text
crates/nexus-app/src/main.rs
```

или централизованный theme surface, если palette уже мигрирована туда.

### Tests / validators / docs

Новый iteration validator должен проверять **не строки кода**, а semantic contracts/model tests настолько, насколько это возможно dependency-free; нативный renderer обязательно проверять Rust tests + target macOS.

---

# 33. Что нельзя делать в реализации

1. Не запускать `which`, `type`, `command -v` на каждое изменение.
2. Не сканировать PATH directories на каждый символ.
3. Не делать второй mirrored editor.
4. Не окрашивать второе слово всегда как subcommand.
5. Не считать remote unknown command missing.
6. Не считать dynamic shell expression missing.
7. Не вставлять ghost text в parser buffer.
8. Не пересоздавать InputState ради изменения цвета.
9. Не использовать diagnostics как replacement semantic foreground.
10. Не расширять wildcard Tree-sitter captures.
11. Не копировать AGPL Warp implementation в Apache-2.0 Nexus.
12. Не переписывать completion architecture ради подсветки.
13. Не добавлять новую dependency, если минимальный local rendering seam решает проблему.

---

# 34. Почему предложенный подход не ломает соседний UX

## Ghost

Отдельный render layer; semantic spans действуют только внутри реального `InputState` buffer.

## Next-command

То же: prediction не становится частью buffer до принятия пользователем.

## Cactus tip

Отдельный state/render surface; semantic engine не вызывает Cactus и не участвует в tip gate.

## Completion

Переиспользуется knowledge source, но не UI state.

## Cursor / selection / IME

Сохраняется один настоящий InputState; меняются только style ranges в его собственном layout.

## Path validation

Переиспользуется существующий async service, а не новый parallel filesystem engine.

---

# 35. Расхождение «Warp source vs требуемый Nexus»

Это нужно зафиксировать, чтобы будущий разработчик не «исправил» Nexus обратно под буквальные цвета Warp.

| Поведение | Присланный Warp source | Требуемый Nexus |
|---|---|---|
| exact command | green | green |
| command prefix | обычно нет semantic foreground до exact | green при наличии любого prefix match |
| missing command | red underline | red foreground |
| subcommand | blue | turquoise |
| path/argument | Argument → cyan | exact existing path → pale green |
| normal option | yellow если semantic option | default foreground |
| normal positional arg | cyan если semantic argument | default foreground |

Следовательно:

> Warp — reference архитектуры semantic classification, cancellation и range styling.  
> Product palette/validity policy — Nexus-specific и определяется этим ТЗ.

---

# 36. Рекомендуемое Definition of Done будущей итерации

Будущая реализация считается готовой только если одновременно выполнено:

1. `uv run summaries ...` визуально соответствует acceptance.
2. first command prefix green/red работает динамически.
3. false red отсутствует для loading/remote/dynamic.
4. subcommand определяется semantic spec, а не ordinal position.
5. existing path pale green только при exact positive validation.
6. missing path normal.
7. semantic result stale generation никогда не применяется.
8. no subprocess per keypress.
9. no dynamic language registration per command edit.
10. InputState остаётся single owner text/cursor/selection/IME.
11. ghost suggestion не меняется.
12. next-command suggestion не меняется.
13. Cactus tip не меняется.
14. completion behavior не меняется.
15. multiline, Unicode, selection, IME, undo/redo tests проходят.
16. `fmt/check/clippy -D warnings/test --workspace --all-features` проходят.
17. target-mac manual + profiler acceptance проходит.

---

# 37. Финальная рекомендация

Не пытаться «ещё чуть-чуть улучшить Bash Tree-sitter query».

Следующая реализация должна рассматриваться как введение **semantic decoration pipeline** поверх уже существующих Nexus intelligence/ergonomics services.

Ключевая инвестиция — один узкий rendering seam:

```text
InputState text
+
arbitrary style ranges
```

После появления этого seam:

- command validity;
- command prefix;
- subcommands;
- paths;

становятся обычной composable domain logic, а не трюками с grammar captures.

Именно это соответствует сильной стороне Warp: semantic styling использует те же command/completion знания и безопасно применяет ranges только к актуальному snapshot.

При этом Nexus должен сохранить собственные продуктовые правила:

```text
valid/prefix command = green
definitively missing command = red
known subcommand = turquoise
exact existing path = pale green
everything else = neutral
```

и не переносить 1:1 palette или licensing-sensitive implementation Warp.

---

# 38. Source traceability

## Warp source

- `app/src/terminal/input/decorations.rs`
  - background semantic decoration jobs;
  - task cancellation;
  - stale snapshot protection;
  - range style application;
  - invalid first-token underline.
- `crates/warp_completer/src/util.rs`
  - parse commands;
  - describe every token;
  - split `--flag=value`.
- `crates/warp_completer/src/completer/describe.rs`
  - exact semantic match;
  - limited prefix behavior for unique-prefix options.
- `crates/warp_completer/src/completer/suggest/mod.rs`
  - semantic type → color class.
- `app/src/terminal/input/decorations_tests.rs`
  - multibyte/editor decoration regression.
- `crates/warp_completer/src/completer/describe_tests.rs`
  - command/subcommand semantic tests.
- root `Cargo.toml`
  - workspace license `AGPL-3.0-only`.

## Nexus source

- `crates/nexus-ui/src/pane.rs`
  - `InputState` composer;
  - semantic path token/query workaround;
  - separately rendered inline ghost;
  - Cactus/command tip state.
- `crates/nexus-ergonomics/src/lib.rs`
  - `CommandValidityState`;
  - PATH catalog exact validation;
  - `StaticCommandSpec`;
  - current command specs.
- `crates/nexus-intelligence/src/syntax.rs`
  - lexical syntax model;
  - command-position parser.
- `crates/nexus-intelligence/src/path.rs`
  - existing async path semantic states.
- `crates/nexus-app/src/main.rs`
  - current Bash syntax palette / `string.special`.
- `docs/iteration_reports/nexus-terminal-iteration-51-report.md`
  - initial semantic path capture approach.
- `docs/iteration_reports/nexus-terminal-iteration-52-report.md`
  - exact-leaf capture fix;
  - removal of wildcard over-capture;
  - explicit single-InputState invariant.

## External upstream verification

- `gpui-component` 0.5.1 official package documentation:
  - syntax highlighting is Tree-sitter based;
  - Nexus pinned dependency pair `gpui 0.2.2` / `gpui-component 0.5.1` is valid for that release.
- `longbridge/gpui-component` issue #1989, opened 2026-02-04:
  - arbitrary user-defined coloring in multiline Input is identified as a missing capability for a terminal-like interface.

---

**End of research/TZ. No Nexus production code was modified as part of this task.**
