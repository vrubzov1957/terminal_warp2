# Nexus Terminal — ТЗ на локальные Cactus Needle Command Tips

**Статус:** implementation-ready proposal  
**Дата исследования:** 2026-08-08  
**Целевая база Nexus:** iteration 71  
**Предыдущая подсистема:** local contextual Next Command / ghost suggestion  
**Новая подсистема:** local natural-language → typed command recipe → command tip  
**Модель:** Cactus Compute Needle  
**Runtime:** Cactus Engine  
**Облачный AI:** не используется  
**Исполнение команды моделью:** запрещено  
**Подтверждение подсказки:** `Tab` только заменяет текст draft, затем обычный `Enter` выполняет команду

---

# 0. Executive decision

Для Nexus стоит использовать Cactus Needle, но **не как ещё один генератор произвольных shell-строк** и не как замену уже существующему Next Command.

Нужны две независимые подсистемы:

```text
A. Existing Next Command
   история пользователя / статистика / prefix
   → ghost text прямо в строке
   → Right Arrow принимает
   → уже реализовано в iteration 71

B. New Cactus Command Tip
   natural-language намерение пользователя
   → cheap eligibility heuristic
   → небольшой curated набор typed command recipes
   → Needle выбирает action + извлекает typed arguments
   → Nexus сам рендерит корректную shell-команду для целевой OS/shell
   → компактный tip над composer
   → Tab заменяет draft готовой командой
   → Enter остаётся отдельным действием
```

Это разделение принципиально.

Needle является маленькой function-calling моделью. Сам upstream описывает её как экспериментальную модель для single-shot function calling и отдельно предупреждает, что маленькие модели могут быть капризными при неоднозначном наборе tools. Поэтому наиболее надёжное применение в Nexus:

1. не давать модели всю историю терминала;
2. не просить её писать произвольный shell;
3. не давать сотни tools;
4. дешёвой локальной эвристикой решить, есть ли смысл запускать inference;
5. дешёвым lexical retriever оставить максимум 4–8 релевантных actions;
6. дать Needle только `query + tools`;
7. получить `tool + arguments`;
8. строго провалидировать arguments;
9. сгенерировать команду собственной typed-системой Nexus;
10. показать только tip, никогда не выполнять автоматически.

Это делает Cactus progressive enhancement поверх уже быстрой ergonomics-архитектуры.

---

# 1. Что подтверждено исследованием Cactus / Needle

## 1.1. Needle

Официальный проект описывает Needle как компактную модель для function calling:

- заявлено 26M параметров;
- encoder-decoder;
- pure attention, без FFN;
- 12 encoder layers;
- 8 decoder layers;
- `d_model = 512`;
- 8192-token SentencePiece BPE;
- INT4 QAT во время обучения;
- upstream позиционирует production runtime через Cactus;
- официальный repository описывает production bundle примерно как 14 MB;
- модель обучена именно на function-call данных;
- лицензия MIT;
- upstream предоставляет playground и CLI fine-tuning.

Важно: metadata Hugging Face сейчас отображает 30.4M params, тогда как официальный README/model card описывает модель как 26M. Для Nexus это не архитектурно значимо. Release-инвариантом должен быть конкретный model revision + hash, а не маркетинговое число параметров.

## 1.2. Needle не является FIM/autocomplete моделью

Её естественный контракт:

```text
query
+
available tools
→
tool call(s)
```

Например:

```json
{
  "query": "convert input.mov to mp4",
  "tools": [
    {
      "name": "media_transcode_video",
      "description": "Convert a local video file to MP4.",
      "parameters": {
        "input": {"type": "string"},
        "output": {"type": "string"}
      }
    }
  ]
}
```

Результат:

```json
{
  "name": "media_transcode_video",
  "arguments": {
    "input": "input.mov",
    "output": "input.mp4"
  }
}
```

После этого **Nexus**, а не Needle, строит:

```bash
ffmpeg -i input.mov -c:v libx264 -crf 23 -c:a aac input.mp4
```

## 1.3. Cactus Engine

Cactus Engine предоставляет C FFI:

```text
cactus_init(...)
cactus_complete(...)
cactus_destroy(...)
```

У `cactus_complete` есть:

- `tools_json`;
- `force_tools`;
- `tool_rag_top_k`;
- `confidence_threshold`;
- локальный structured function-call result;
- latency/RAM metrics в response;
- optional cloud handoff.

Для Nexus cloud handoff должен быть **жёстко выключен**:

```json
{
  "auto_handoff": false
}
```

Никакой Cactus auth/API key этой фиче не нужен.

## 1.4. Rust bindings

Upstream Cactus имеет официальный Rust FFI layer (`cactus-sys`) поверх C API.

Документация на момент исследования прямо описывает native build для:

- macOS;
- Linux.

Windows desktop Rust/native build в доступной официальной документации не описан как готовый поддерживаемый путь. Поэтому Windows нельзя считать «автоматически работающим» до собственного CI proof.

Следствие:

```text
architecture must be cross-platform
implementation backend must be pluggable
Windows runtime support must be a tested gate, not an assumption
```

## 1.5. Upstream быстро меняется

В recent Cactus releases уже были:

- breaking FFI changes;
- необходимость refresh model weights;
- изменения tool-calling;
- изменения Rust bindings.

Поэтому Nexus не должен зависеть от `latest`.

Обязательны:

```text
exact Cactus revision
exact Needle revision
exact model bundle hash
exact ABI expectation
```

---

# 2. Как это соотносится с предоставленным draft `cl_cactus.md`

Предоставленный draft правильно фиксирует несколько базовых принципов:

- typed boundaries;
- отсутствие ambient authority;
- маленький curated tool set;
- graceful degradation;
- optional fine-tune;
- отдельный service вместо shell-side effects.

Но для желаемого сейчас UX меняется позиционирование.

В draft Needle в основном описана как:

```text
AiAsk Intent Router
→ typed tool proposal
→ approval block
```

Для текущей задачи Nexus нужен другой пользовательский контракт:

```text
Shell NativePrompt
→ natural-language command request
→ local typed intent
→ rendered shell command
→ small command tip
→ Tab inserts command
→ Enter executes later
```

То есть в этой версии **нет ToolCall execution path и нет Agent Action block**.

Needle используется как локальный semantic parser для curated command recipes.

Это проще, дешевле и лучше соответствует текущему composer/ergonomics architecture.

---

# 3. UX-контракт

## 3.1. Пример

Пользователь печатает:

```text
закрой порт 8080
```

После короткой паузы появляется компактный tip над input:

```text
kill -TERM $(lsof -tiTCP:8080 -sTCP:LISTEN)    [TAB]
```

При нажатии `Tab`:

```text
input до:
закрой порт 8080

input после:
kill -TERM $(lsof -tiTCP:8080 -sTCP:LISTEN)
```

Команда **не запускается**.

Обычный `Enter` после этого запускает её через существующий Nexus terminal submission path.

---

# 3.2. При изменении input

Любое изменение текста:

```text
insert
delete
paste
undo
redo
IME update
history navigation
programmatic replacement
```

должно мгновенно:

```text
hide current Cactus tip
increment generation
cancel pending debounce timer
mark in-flight inference stale
```

Новый tip может появиться только для новой generation.

Никогда нельзя оставлять tip, рассчитанный для предыдущего текста.

---

# 3.3. Никакого spinner

Во время debounce/load/inference UI ничего не показывает.

Причины:

- feature необязательная;
- модель должна ощущаться как «мгновенная подсказка», а не AI request;
- spinner увеличивает визуальный шум;
- slow inference должен просто ничего не показать.

---

# 3.4. Tip не должен двигать timeline

Нельзя добавлять/убирать layout-height над composer при каждом inference.

Иначе вернутся проблемы с:

- bottom anchoring;
- scrolling;
- block jumping;
- ListState geometry.

Рекомендация:

```text
tip = absolute overlay anchored above composer
```

Он:

- не меняет composer measured height;
- не меняет timeline item count;
- не меняет bottom sentinel;
- не участвует в terminal virtualization;
- не получает pointer events в MVP.

---

# 3.5. Визуальный стиль

Однострочный компактный tip:

```text
<command text>                       TAB
```

Требования:

- monospace command;
- muted foreground;
- `TAB` как маленький secondary key hint;
- без карточки большого размера;
- без glow;
- без AI-gradient;
- max 1 line;
- overflow → ellipsis;
- максимальная отображаемая длина команды 512 bytes в MVP.

---

# 4. Не смешивать с iteration-71 Next Command

## 4.1. Existing ghost

Остаётся без изменений:

```text
history/statistical predictor
→ faded inline suffix
→ Right Arrow accepts
```

## 4.2. Cactus tip

Новый путь:

```text
natural-language intent
→ tool call
→ command tip above input
→ Tab accepts
```

## 4.3. Одновременная конкуренция

Cactus inference **не запускается**, если уже существует качественная inline suggestion для текущей generation.

Порядок:

```text
1. existing inline ghost / contextual Next Command
2. explicit completion state
3. Cactus natural-language tip
```

Cactus должен заполнять UX-gap, а не конкурировать с быстрыми существующими механизмами.

---

# 5. Архитектура

Предлагаемая схема:

```text
┌─────────────────────────┐
│      nexus-ui Pane      │
│  NativePrompt / GPUI    │
└────────────┬────────────┘
             │ EditorSnapshot
             ▼
┌─────────────────────────┐
│    nexus-ergonomics     │
│ IntentTipController     │
│                         │
│ eligibility             │
│ generation              │
│ debounce                │
│ visible tip state       │
└────────────┬────────────┘
             │ typed request
             ▼
┌─────────────────────────┐
│   nexus-local-intent    │
│                         │
│ CommandRecipeCatalog    │
│ CandidateRetriever      │
│ CactusWorker            │
│ ResultValidator         │
│ CommandRenderer         │
└────────────┬────────────┘
             │
             ▼
┌─────────────────────────┐
│   CactusBackend trait   │
├─────────────────────────┤
│ CactusFfiBackend        │
│ MockBackend             │
│ UnavailableBackend      │
└────────────┬────────────┘
             │
             ▼
       Cactus Engine
             │
             ▼
          Needle
```

---

# 6. Новый crate

Рекомендуется создать:

```text
crates/nexus-local-intent/
```

Почему не помещать Cactus прямо в `nexus-ergonomics`:

- ergonomics не должен линковать тяжёлый native C/C++ runtime;
- UI/ergonomics тесты должны работать без model bundle;
- Cactus должен быть заменяемым backend;
- Windows availability должна быть compile-time/runtime detail;
- mock backend нужен для deterministic tests.

Предлагаемые модули:

```text
crates/nexus-local-intent/src/
    lib.rs
    request.rs
    backend.rs
    worker.rs
    catalog.rs
    retrieve.rs
    render.rs
    validate.rs
    platform.rs
    telemetry.rs

    backend/
        cactus.rs
        unavailable.rs
        mock.rs
```

---

# 7. Typed API между ergonomics и inference

```rust
pub struct IntentTipRequest {
    pub generation: u64,
    pub text: Arc<str>,
    pub platform: TargetPlatform,
    pub shell: ShellFamily,
    pub cwd_kind: CwdKind,
    pub in_git_repo: bool,
    pub remote: RemoteKind,
    pub available_capabilities: CapabilitySnapshot,
}
```

Никакого:

```text
PTY handle
filesystem handle
network client
secrets
full history
terminal output
```

модель не получает.

Result:

```rust
pub enum IntentTipResult {
    Suggestion(CommandTip),
    NoMatch(NoMatchReason),
    Unavailable,
}
```

```rust
pub struct CommandTip {
    pub generation: u64,
    pub action_id: Arc<str>,
    pub command: Arc<str>,
    pub confidence: f32,
    pub inference_ms: u32,
}
```

---

# 8. Почему историю команд не надо передавать Needle

Iteration 71 уже имеет специализированный history predictor.

Needle upstream оптимизирован под single-shot function calling.

Передача в Needle:

```text
предыдущих команд
выводов блоков
CWD history
git history
```

не даёт гарантированного улучшения и:

- увеличивает prefill;
- повышает latency;
- усложняет privacy;
- делает маленькую модель менее предсказуемой;
- дублирует existing predictor.

История может использоваться **вне модели** только как слабый prior:

```text
какие action_id пользователь чаще принимал
```

Это optional future refinement и не входит в MVP.

---

# 9. Eligibility heuristic

Это ключ к низкой CPU-нагрузке.

Cactus нельзя запускать на каждый обычный shell draft.

## 9.1. Precondition

Inference запрещён, если:

```text
feature disabled
not NativePrompt
private mode
password_like
IME active
paste active
selection active
multiline draft
foreground/passthrough input
completion overlay active
another modal owns input
input > 512 bytes
input contains control chars
app/window not focused
```

---

# 9.2. Очевидная shell-команда

Сначала переиспользовать текущие Nexus intelligence caches:

```text
builtin
alias
function
known executable
known internal command
valid path command
```

Если первый token уже распознан как команда, Cactus не нужен.

Примеры, которые должны оставаться на старом completion path:

```text
git sta
cargo che
docker ps
ffmpeg -i
./script.sh
python3 foo.py
cd ../
```

---

# 9.3. Shell-like score

Не запускать Needle при явных shell-признаках:

```text
leading ./ ../ ~/ /
leading -
$VAR
${...}
command substitution
pipe |
redirect > >>
&&
||
;
backticks
known executable + args
```

Не все эти символы являются абсолютным запретом, но они сильно увеличивают shell-likeness score.

---

# 9.4. Natural intent score

Положительные признаки:

```text
2+ words
imperative verbs
русские/английские intent keywords
число после "port/pid"
file extension + conversion verb
"find/search/show/list/convert/resize/close/kill/download"
"найди/покажи/закрой/убей/сконвертируй/уменьши/скачай"
```

Примеры eligible:

```text
закрой порт 8080
покажи кто слушает 3000
convert input.mov to mp4
resize logo.png to 512x512
find TODO in rust files
show docker logs for api
extract audio from demo.mp4
```

---

# 9.5. Минимальный gate

Начальные значения:

```text
min_chars = 5
debounce_ms = 180
natural_score >= 2
shell_score <= 1
```

Эти числа конфигурируемы в hidden/debug config, но не должны становиться пользовательским UI tuning panel.

---

# 10. Cheap recipe retrieval

Needle не должен видеть все 25–100 будущих recipes на каждый inference.

Перед моделью выполнить простой lexical retrieval.

## 10.1. Catalog хранит

Для каждого action:

```text
keywords_ru
keywords_en
examples_ru
examples_en
categories
platform availability
required binaries
context gates
```

## 10.2. Retriever

Алгоритм без embeddings:

```text
lowercase
unicode word tokenize
exact keyword match
prefix keyword match
extension hints
numeric hints
category score
```

Никакого ML.

## 10.3. Bound

В Needle передавать:

```text
target: 4 tools
maximum: 8 tools
```

Если retriever не находит хотя бы одного разумного candidate:

```text
do not invoke Needle
```

Это резко уменьшает:

- token count;
- prefill;
- неоднозначность;
- false positives;
- CPU.

---

# 11. Command Recipe Catalog

Источник истины не должен быть Rust-кодом.

Рекомендованный файл:

```text
assets/intent/command-recipes.toml
```

Почему TOML:

- Nexus уже широко использует TOML;
- удобен для code review;
- человекочитаем;
- хорошо сериализуется через `serde`;
- проще diff, чем JSON;
- не требует нового YAML parser.

---

# 11.1. Пример recipe

```toml
schema_version = 1

[[recipe]]
id = "net.close_port"
tool_name = "net_close_port"
title = "Close a listening port"
description = "Stop the local process that is listening on a TCP port."
category = "network"
risk = "process_control"

keywords_en = ["close port", "free port", "kill port", "stop listener"]
keywords_ru = ["закрой порт", "освободи порт", "убей порт", "останови порт"]

examples_en = [
  "close port 8080",
  "free tcp port 3000",
]

examples_ru = [
  "закрой порт 8080",
  "освободи 3000 порт",
]

[recipe.parameters.port]
type = "port"
required = true
description = "TCP port from 1 to 65535"

[[recipe.renderer]]
platform = "macos"
shells = ["zsh", "bash"]
kind = "shell_template"
template = "kill -TERM $(lsof -tiTCP:{{port}} -sTCP:LISTEN)"
requires = ["lsof", "kill"]

[[recipe.renderer]]
platform = "linux"
shells = ["bash", "zsh"]
kind = "argv"
program = "fuser"
args = ["-k", "{{port}}/tcp"]
requires = ["fuser"]

[[recipe.renderer]]
platform = "windows"
shells = ["powershell"]
kind = "powershell_template"
template = "Get-NetTCPConnection -LocalPort {{port}} -State Listen | Select-Object -ExpandProperty OwningProcess -Unique | ForEach-Object { Stop-Process -Id $_ -ErrorAction Stop }"
requires = ["Get-NetTCPConnection", "Stop-Process"]
```

---

# 11.2. Typed parameter kinds

MVP:

```text
string
integer
port
pid
path
output_path
url
hostname
duration
dimensions
enum
container_name
git_ref
glob
regex_literal
```

Каждый type имеет:

- parser;
- length bound;
- validation;
- shell escaping policy.

---

# 11.3. Renderer kinds

MVP:

```text
argv
shell_template
powershell_template
```

Предпочтение:

```text
argv > shell_template
```

`argv` безопаснее и проще правильно quote-ить.

`shell_template` разрешён только first-party catalog, когда нужен:

- pipe;
- command substitution;
- redirect;
- conditional.

---

# 12. Tool schemas для Needle

Catalog компилируется в Cactus/OpenAI-style tools.

Пример:

```json
[
  {
    "name": "net_close_port",
    "description": "Stop the local process that is listening on a TCP port.",
    "parameters": {
      "type": "object",
      "properties": {
        "port": {
          "type": "integer",
          "description": "TCP port from 1 to 65535"
        }
      },
      "required": ["port"]
    }
  }
]
```

Needle не получает:

```text
actual command template
shell escaping rules
dangerous execution API
```

Он знает только intent + argument schema.

---

# 13. Как учитывать target platform

Не рекомендуется заставлять маленькую модель рассуждать о platform-specific shell syntax.

Правильный путь:

```text
IntentTipRequest.platform
        │
        ▼
filter recipes/renderers
        │
        ▼
Needle chooses semantic action
        │
        ▼
Nexus renders platform command
```

То есть target platform является частью typed orchestration context.

Модель получает только tools, которые действительно можно отрендерить на этой платформе.

Это лучше, чем:

```text
"you are on macOS, please write a zsh command..."
```

Платформа всё равно считается «переданной» inference pipeline, но не тратит capacity Needle.

## 13.1. Optional platform token

Только если eval покажет реальное улучшение, можно экспериментально подавать:

```text
[platform=macos][shell=zsh]
закрой порт 8080
```

Но это **не MVP default**, потому что Needle upstream обучался прежде всего на обычных natural-language queries + tool schemas.

---

# 14. Platform resolution

```text
local macOS     → TargetPlatform::MacOS
local Linux     → TargetPlatform::Linux
local Windows   → TargetPlatform::Windows
WSL             → TargetPlatform::Linux
Enhanced SSH    → remote-reported platform, future stage
Classic SSH     → feature suppressed
```

MVP рекомендуется включить Cactus tips только для local sessions.

Remote support добавить отдельным small iteration после local acceptance.

---

# 15. Dependency-aware catalog filtering

До model call не передавать recipe, если нужный binary отсутствует.

Примеры:

```text
ffmpeg recipe → only if ffmpeg resolved
magick recipe → only if magick resolved
rg recipe     → only if rg resolved
docker recipe → only if docker resolved
```

Использовать existing command validity / PATH caches Nexus.

Никакого synchronous filesystem scan на keystroke.

Cache обновляется тем же способом, что уже применяется для executable validity.

---

# 16. Cactus runtime integration

## 16.1. Рекомендация для MVP

Использовать **in-process Cactus C FFI через официальный Rust `cactus-sys` boundary**.

Не использовать:

```text
cactus serve
localhost HTTP
spawn cactus CLI per request
Python process
WASM runtime
needle-rs community runtime
```

Причина:

- модель очень маленькая;
- нужен low-latency UX;
- один долгоживущий model handle дешевле IPC;
- у Nexus уже Rust native app;
- FFI boundary небольшой и тестируемый.

---

# 16.2. Но Cactus не должен жить на UI thread

Создать один dedicated inference worker:

```text
Nexus UI thread
      │
      │ bounded request
      ▼
CactusWorker thread
      │
      ▼
cactus_complete
```

Invariant:

```text
cactus_init
cactus_complete
cactus_destroy
```

никогда не вызываются из GPUI render/input callback напрямую.

---

# 16.3. Worker ownership

Один process-wide worker:

```rust
pub struct CactusWorker {
    latest_request: LatestSlot<IntentModelRequest>,
    result_tx: Sender<IntentModelResult>,
}
```

Один Needle model handle на process.

Не создавать модель per-pane и per-tab.

---

# 16.4. Почему one-worker

Это ограничивает:

- peak CPU;
- memory duplication;
- concurrent native runtime calls;
- GPU/CPU contention.

Максимум:

```text
1 inference in flight
1 latest pending request
```

Все старые queued requests заменяются новым.

---

# 17. Debounce/cancellation state machine

```text
Idle
 │
 │ eligible input changed
 ▼
Debouncing(generation)
 │
 │ 180 ms без нового input
 ▼
Queued(generation)
 │
 ▼
InFlight(generation)
 │
 ├── input changed ─────────► stale
 │
 ├── valid high confidence ─► Ready
 │
 └── no match/slow/error ───► Idle
```

---

# 17.1. Настоящая cancellation

Debounce task отменяется физически:

```text
CancellationToken
```

Inference через C FFI может не иметь безопасной cooperative cancellation.

Поэтому in-flight call:

- не пытаемся аварийно убить;
- его result помечается stale generation;
- UI его игнорирует;
- следующий pending request остаётся единственным latest.

Это лучше, чем запускать несколько concurrent Cactus calls.

---

# 17.2. Soft deadline

Warm inference result старше:

```text
250 ms
```

не должен показываться как tip.

Он может завершиться для worker health statistics, но UI result discarded.

Целевой warm latency существенно ниже.

---

# 17.3. Slow inference circuit breaker

Если подряд:

```text
3 inference > 250 ms
```

то:

```text
suspend Cactus tips for 60 seconds
```

Existing terminal features продолжают работать.

Это защищает слабые/аномальные устройства от CPU storm.

---

# 18. Model lifecycle

## 18.1. Startup

Нельзя загружать Needle синхронно при запуске Nexus.

Startup path остаётся прежним.

Initial:

```text
ModelState::Cold
```

## 18.2. First eligible request

Worker lazily:

```text
Cold
→ Loading
→ Ready
```

Первый request может ничего не показать, если load слишком долгий.

UI не ждёт.

## 18.3. После загрузки

Model handle остаётся жив до shutdown.

Не делать unload после каждой подсказки.

14 MB class model слишком мал, чтобы оправдать постоянный load/unload churn.

## 18.4. Memory pressure

Future optional:

```text
OS memory pressure event
→ destroy model
→ state Cold
```

Не требуется для первой реализации.

---

# 19. CPU vs Metal

Для этой конкретной tiny-модели default должен быть:

```text
backend = CPU
```

даже на Apple Silicon, пока benchmark не доказал обратное.

Почему:

- GPUI терминал уже использует GPU;
- не хотим конкурировать с UI renderer;
- Needle маленькая;
- CPU inference должен быть достаточно быстрым;
- минимизируется риск frame pacing regression.

После Instruments/perf testing можно разрешить:

```text
backend = auto
```

если Metal реально снижает latency без ухудшения rendering.

---

# 20. Cactus completion options

Начальная конфигурация:

```json
{
  "max_tokens": 96,
  "temperature": 0.0,
  "top_p": 0.0,
  "top_k": 0,
  "force_tools": true,
  "tool_rag_top_k": 0,
  "auto_handoff": false
}
```

Почему `tool_rag_top_k = 0`:

Nexus уже выполняет собственный cheap retrieval и передаёт максимум 8 tools.

Не нужен второй retrieval layer.

## 20.1. Confidence

Application display threshold:

```text
initial = 0.72
```

Но это calibration value, а не догма.

Перед release выбрать threshold по held-out dataset так, чтобы:

```text
wrong visible tip rate <= 2%
```

Для `risk = process_control`:

```text
min confidence = max(global threshold, 0.80)
```

---

# 21. Response validation

Needle result проходит strict pipeline:

```text
Cactus JSON
→ success?
→ exactly one supported function call?
→ tool name was in request?
→ action id exists?
→ argument types?
→ required arguments?
→ bounds?
→ platform renderer exists?
→ dependencies still available?
→ render?
→ command length bound?
→ generation still current?
→ tip
```

Любая ошибка:

```text
NoMatch
```

Не показывать пользователю model/parser error.

---

# 22. Argument bounds

Пример:

```text
port        1..65535
pid         1..u32::MAX
path        <= 2048 bytes
url         <= 2048 bytes
hostname    <= 253 chars
duration    bounded
dimensions  1..32768
enum        exact allowlist
container   <= 256 chars
git_ref     <= 512 chars
```

Control characters запрещены.

NUL запрещён.

Newline в argument запрещён в MVP.

---

# 23. Shell quoting

Нельзя:

```rust
format!("ffmpeg -i {} {}", input, output)
```

с raw model strings.

Renderer должен иметь shell-specific escaping.

Минимум:

```text
PosixShellEscaper
PowerShellEscaper
```

Например path:

```text
My Video.mov
```

должен стать:

```bash
'My Video.mov'
```

в POSIX shell.

В PowerShell:

```powershell
'My Video.mov'
```

с корректным escaping внутренних `'`.

---

# 24. Tab priority state machine

Сейчас plain `Tab` открывает completion popup.

После добавления Cactus:

```text
plain Tab
│
├── overlay/picker active
│      → existing picker behavior
│
├── current valid Cactus tip exists
│      → replace whole composer draft
│      → move cursor to end
│      → hide Cactus tip
│      → DO NOT submit
│
└── otherwise
       → existing completion behavior
```

Это главный input invariant.

---

# 24.1. Right Arrow

Не менять.

```text
Right Arrow
→ accepts existing inline ghost
```

Cactus tip никогда не принимается Right Arrow.

---

# 25. Tip state

В `nexus-ergonomics`:

```rust
pub enum IntentTipState {
    Idle,
    Debouncing {
        generation: u64,
    },
    InFlight {
        generation: u64,
    },
    Ready(CommandTip),
    Suppressed(IntentTipSuppressReason),
}
```

Suppress reasons полезны для debug:

```text
Disabled
Private
NotNativePrompt
KnownCommand
ShellLike
TooShort
TooLong
Selection
Ime
Paste
Overlay
GhostAlreadyAvailable
NoRecipeCandidates
ModelUnavailable
LowConfidence
InvalidArguments
MissingDependency
Stale
Slow
```

---

# 26. Config

Добавить отдельную секцию внутри ergonomics autosuggestions:

```toml
[ergonomics.autosuggestions.intent_tip]
enabled = true
provider = "cactus-needle"
debounce_ms = 180
max_input_bytes = 512
max_tip_bytes = 1024
max_candidate_tools = 8
min_confidence = 0.72
process_control_min_confidence = 0.80
```

В обычном Settings UI на первом этапе нужен только один toggle:

```text
Local command tips
```

Остальные параметры hidden/debug.

---

# 27. Model distribution

## 27.1. Рекомендуемый first release

**Bundle CQ4 Needle вместе с Nexus installer/app bundle.**

Причины:

- upstream позиционирует модель примерно как 14 MB;
- offline работает сразу;
- нет first-use download UX;
- нет runtime network;
- нет проблемы удалённого model deletion;
- проще reproduce bug;
- проще подписать и hash-pin.

Для desktop приложения 14 MB оправдано ради deterministic local feature.

---

# 27.2. Не bundle full BF16 checkpoint

Нельзя тянуть Hugging Face repository целиком.

Release pipeline получает:

```text
Cactus-compatible CQ4 runtime bundle
```

а не:

```text
60 MB BF16 safetensors
52 MB pickle checkpoint
training code
```

---

# 27.3. Model lock

Создать:

```text
third_party/cactus/LOCK.toml
```

Пример:

```toml
cactus_version = "PINNED_TESTED_VERSION"
cactus_git_revision = "..."
needle_model = "Cactus-Compute/needle"
needle_revision = "..."
quantization = "cq4"
model_sha256 = "..."
runtime_abi = 1
```

Также:

```text
LICENSE-CACTUS
LICENSE-NEEDLE
```

---

# 27.4. Hash verification

SHA-256 проверяется:

```text
release CI
installer/update extraction
```

Не нужно перечитывать 14 MB и хешировать модель на каждый app launch.

App bundle/code signature + immutable resource location достаточно после проверенной установки.

---

# 28. Runtime packaging per platform

## macOS

Target first:

```text
Apple Silicon arm64
```

Build/pin Cactus native library и link через FFI.

Model resource:

```text
Nexus.app/Contents/Resources/models/needle-cq4/
```

Cactus runtime:

```text
linked static or signed dylib/framework
```

Выбор static/dynamic должен определяться тем, какой путь даёт более простой codesign/notarization и upstream build.

## Linux

Паковать:

```text
libcactus_engine
+
model bundle
```

в Nexus distribution.

Проверить минимум:

```text
x86_64 glibc
aarch64 glibc
```

Конкретный support matrix Nexus фиксируется отдельно.

## Windows

Architecture уже должна иметь:

```text
CactusBackend trait
catalog Windows renderers
UI state
tests
```

Но production `CactusFfiBackend` включается только после CI proof Cactus runtime на Windows.

Официальная текущая Rust/native документация Cactus явно описывает macOS/Linux build requirements, но не даёт столь же готового Windows desktop path.

Поэтому нельзя в ТЗ утверждать, что Windows backend «просто соберётся».

Windows gate:

```text
1. pin Cactus revision
2. MSVC/CMake build experiment
3. cactus_init
4. Needle tool call
5. 1000 inference stress
6. shutdown/leak test
7. only then enable feature
```

Если upstream пока не build-clean:

```text
feature unavailable on Windows
```

лучше, чем:

- Python dependency;
- hidden local HTTP server;
- unmaintained WASM runtime;
- arbitrary community inference fork.

---

# 29. Automatic installation UX

Пользователь **не устанавливает Cactus и Needle вручную**.

Нельзя требовать:

```text
brew install cactus
pip install ...
git clone ...
```

Это developer workflow, не product workflow.

Production:

```text
Nexus installer
→ already contains runtime + model
→ feature works offline
```

Если позже model будет вынесена в optional download:

```text
signed Nexus model package
→ background download
→ SHA-256
→ atomic install
→ no UI blocking
```

Но для 14 MB first version это лишняя сложность.

---

# 30. Command catalog: macOS references

Ниже initial reference set. Это не обязательный финальный product list, а стартовый curated corpus.

Целевая shell family: `zsh` / `bash`.

| # | Action | Example command | Requires |
|---|---|---|---|
| 1 | List TCP listeners | `lsof -nP -iTCP -sTCP:LISTEN` | `lsof` |
| 2 | Find process on port | `lsof -nP -iTCP:8080 -sTCP:LISTEN` | `lsof` |
| 3 | Close TCP port | `kill -TERM $(lsof -tiTCP:8080 -sTCP:LISTEN)` | `lsof`, `kill` |
| 4 | HTTP headers | `curl -I -- 'https://example.com'` | `curl` |
| 5 | Download file | `curl -L --fail --output 'file.zip' -- 'https://example.com/file.zip'` | `curl` |
| 6 | DNS lookup | `dig example.com` | `dig` |
| 7 | Ping host | `ping -c 4 example.com` | `ping` |
| 8 | Top CPU processes | `ps -Ao pid,ppid,%cpu,%mem,command -r | head -n 21` | `ps`, `head` |
| 9 | Stop PID | `kill -TERM 1234` | `kill` |
| 10 | Find files | `find . -type f -name '*.rs'` | `find` |
| 11 | Search text | `rg --line-number --hidden --glob '!target' 'TODO' .` | `rg` |
| 12 | Directory sizes | `du -sh ./* | sort -h` | `du`, `sort` |
| 13 | Create ZIP | `ditto -c -k --sequesterRsrc --keepParent 'folder' 'folder.zip'` | `ditto` |
| 14 | Extract ZIP | `ditto -x -k 'archive.zip' 'output'` | `ditto` |
| 15 | Video → MP4 | `ffmpeg -i 'input.mov' -c:v libx264 -crf 23 -c:a aac 'output.mp4'` | `ffmpeg` |
| 16 | Extract MP3 audio | `ffmpeg -i 'input.mp4' -vn -c:a libmp3lame -q:a 2 'output.mp3'` | `ffmpeg` |
| 17 | Convert image | `magick 'input.webp' 'output.png'` | `magick` |
| 18 | Resize image | `magick 'input.png' -resize '512x512>' 'output.png'` | `magick` |
| 19 | Git status | `git status --short --branch` | `git` |
| 20 | Git diff | `git diff` | `git` |
| 21 | Recent Git log | `git log --oneline --decorate -n 20` | `git` |
| 22 | Docker containers | `docker ps --format 'table {{.ID}}\t{{.Names}}\t{{.Status}}\t{{.Ports}}'` | `docker` |
| 23 | Docker logs | `docker logs --tail 200 -f 'api'` | `docker` |
| 24 | Create Python venv | `python3 -m venv '.venv'` | `python3` |
| 25 | Pretty-print JSON | `python3 -m json.tool 'input.json'` | `python3` |

---

# 31. Command catalog: Linux references

Целевая shell family: `bash` / `zsh`.

| # | Action | Example command | Requires |
|---|---|---|---|
| 1 | List TCP listeners | `ss -ltnp` | `ss` |
| 2 | Find process on port | `ss -ltnp 'sport = :8080'` | `ss` |
| 3 | Close TCP port | `fuser -k 8080/tcp` | `fuser` |
| 4 | HTTP headers | `curl -I -- 'https://example.com'` | `curl` |
| 5 | Download file | `curl -L --fail --output 'file.zip' -- 'https://example.com/file.zip'` | `curl` |
| 6 | DNS lookup | `dig example.com` | `dig` |
| 7 | Ping host | `ping -c 4 example.com` | `ping` |
| 8 | Top CPU processes | `ps -eo pid,ppid,%cpu,%mem,cmd --sort=-%cpu | head -n 21` | `ps`, `head` |
| 9 | Stop PID | `kill -TERM 1234` | `kill` |
| 10 | Find files | `find . -type f -name '*.rs'` | `find` |
| 11 | Search text | `rg --line-number --hidden --glob '!target' 'TODO' .` | `rg` |
| 12 | Directory sizes | `du -sh ./* | sort -h` | `du`, `sort` |
| 13 | Create ZIP | `zip -r 'archive.zip' 'folder'` | `zip` |
| 14 | Extract ZIP | `unzip 'archive.zip' -d 'output'` | `unzip` |
| 15 | Video → MP4 | `ffmpeg -i 'input.mov' -c:v libx264 -crf 23 -c:a aac 'output.mp4'` | `ffmpeg` |
| 16 | Extract MP3 audio | `ffmpeg -i 'input.mp4' -vn -c:a libmp3lame -q:a 2 'output.mp3'` | `ffmpeg` |
| 17 | Convert image | `magick 'input.webp' 'output.png'` | `magick` |
| 18 | Resize image | `magick 'input.png' -resize '512x512>' 'output.png'` | `magick` |
| 19 | Git status | `git status --short --branch` | `git` |
| 20 | Git diff | `git diff` | `git` |
| 21 | Recent Git log | `git log --oneline --decorate -n 20` | `git` |
| 22 | Docker containers | `docker ps --format 'table {{.ID}}\t{{.Names}}\t{{.Status}}\t{{.Ports}}'` | `docker` |
| 23 | Docker logs | `docker logs --tail 200 -f 'api'` | `docker` |
| 24 | Create Python venv | `python3 -m venv '.venv'` | `python3` |
| 25 | Pretty-print JSON | `python3 -m json.tool 'input.json'` | `python3` |

---

# 32. Command catalog: Windows references

Целевая shell family: PowerShell.

| # | Action | Example command | Requires |
|---|---|---|---|
| 1 | List TCP listeners | `Get-NetTCPConnection -State Listen | Sort-Object LocalPort` | PowerShell |
| 2 | Find process on port | `Get-NetTCPConnection -LocalPort 8080 -State Listen | Select-Object LocalAddress,LocalPort,OwningProcess` | PowerShell |
| 3 | Close TCP port | `Get-NetTCPConnection -LocalPort 8080 -State Listen | Select-Object -ExpandProperty OwningProcess -Unique | ForEach-Object { Stop-Process -Id $_ -ErrorAction Stop }` | PowerShell |
| 4 | HTTP headers | `Invoke-WebRequest -Method Head -Uri 'https://example.com'` | PowerShell |
| 5 | Download file | `Invoke-WebRequest -Uri 'https://example.com/file.zip' -OutFile 'file.zip'` | PowerShell |
| 6 | DNS lookup | `Resolve-DnsName example.com` | PowerShell |
| 7 | Ping host | `Test-Connection example.com -Count 4` | PowerShell |
| 8 | Top CPU processes | `Get-Process | Sort-Object CPU -Descending | Select-Object -First 20 Id,ProcessName,CPU,WorkingSet` | PowerShell |
| 9 | Stop PID | `Stop-Process -Id 1234` | PowerShell |
| 10 | Find files | `Get-ChildItem -Path . -Recurse -File -Filter '*.rs'` | PowerShell |
| 11 | Search text | `rg --line-number --hidden --glob '!target' 'TODO' .` | `rg` |
| 12 | Directory sizes | `Get-ChildItem -Directory | ForEach-Object { [PSCustomObject]@{Name=$_.Name; Bytes=(Get-ChildItem $_.FullName -Recurse -File -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum} } | Sort-Object Bytes` | PowerShell |
| 13 | Create ZIP | `Compress-Archive -Path '.\folder' -DestinationPath '.\archive.zip'` | PowerShell |
| 14 | Extract ZIP | `Expand-Archive -Path '.\archive.zip' -DestinationPath '.\output'` | PowerShell |
| 15 | Video → MP4 | `ffmpeg -i 'input.mov' -c:v libx264 -crf 23 -c:a aac 'output.mp4'` | `ffmpeg` |
| 16 | Extract MP3 audio | `ffmpeg -i 'input.mp4' -vn -c:a libmp3lame -q:a 2 'output.mp3'` | `ffmpeg` |
| 17 | Convert image | `magick 'input.webp' 'output.png'` | `magick` |
| 18 | Resize image | `magick 'input.png' -resize '512x512>' 'output.png'` | `magick` |
| 19 | Git status | `git status --short --branch` | `git` |
| 20 | Git diff | `git diff` | `git` |
| 21 | Recent Git log | `git log --oneline --decorate -n 20` | `git` |
| 22 | Docker containers | `docker ps --format 'table {{.ID}}\t{{.Names}}\t{{.Status}}\t{{.Ports}}'` | `docker` |
| 23 | Docker logs | `docker logs --tail 200 -f 'api'` | `docker` |
| 24 | Create Python venv | `python -m venv '.venv'` | `python` |
| 25 | Pretty-print JSON | `Get-Content '.\input.json' -Raw | ConvertFrom-Json | ConvertTo-Json -Depth 100` | PowerShell |

---

# 33. Initial recipe exclusions

Не включать в first catalog:

```text
rm -rf
format disk
dd
mkfs
registry deletion
firewall disable
chmod 777
recursive chown
package manager system upgrades
sudo privilege changes
credential operations
ssh-key modification
cloud destructive operations
kubectl delete
terraform destroy
database DROP
```

Не потому, что модель «опасна», а потому что command tip должен сначала доказать UX-quality на понятных low/medium-risk задачах.

---

# 34. Risk classes

```text
read_only
local_write
process_control
network_request
```

MVP допускает:

```text
read_only
local_write
process_control
network_request
```

но с повышенным confidence для process control.

Не допускает:

```text
privilege_escalation
destructive_system
credential
```

---

# 35. Context gates

Некоторые recipes не надо даже показывать модели вне relevant context.

Примеры:

```text
git.*       → current cwd inside git repo
docker.*    → docker binary available
ffmpeg.*    → ffmpeg available
image.*     → magick available
python.*    → python executable available
```

Это одновременно:

- повышает качество;
- уменьшает tool prompt;
- уменьшает CPU;
- сокращает false matches.

---

# 36. Model request example

Внутри Nexus:

```rust
IntentModelRequest {
    generation: 812,
    query: "сконвертируй demo.mov в mp4",
    candidate_actions: [
        "media.video_transcode_mp4",
        "media.video_extract_audio",
    ],
    target_platform: MacOS,
    target_shell: Zsh,
}
```

Cactus получает:

```json
messages = [
  {
    "role": "user",
    "content": "сконвертируй demo.mov в mp4"
  }
]
```

и 2 tool schemas.

Platform остаётся typed orchestration metadata.

---

# 37. Result example

Needle:

```json
{
  "function_calls": [
    {
      "name": "media_video_transcode_mp4",
      "arguments": {
        "input": "demo.mov",
        "output": "demo.mp4"
      }
    }
  ],
  "confidence": 0.91
}
```

Nexus validation:

```text
tool exists        yes
platform renderer  yes
ffmpeg available   yes
paths valid         yes
confidence >= .72  yes
```

Renderer:

```bash
ffmpeg -i 'demo.mov' -c:v libx264 -crf 23 -c:a aac 'demo.mp4'
```

Tip becomes Ready.

---

# 38. NoMatch examples

Не показывать tip для:

```text
git st
cargo
ffmpeg -i input.mov
hello
why is my build broken?
rewrite this function
explain docker networking
```

Последние natural-language queries могут быть AI questions, а не shell-command intent.

Cactus Command Tip не должен превращаться в общий local assistant.

---

# 39. Отличие command intent от AI question

Cheap heuristic:

Command-like natural intent:

```text
verb + concrete local operation + extractable args
```

Примеры:

```text
close port 8080
resize a.png to 512
show docker logs api
find TODO in src
```

Open-ended:

```text
why does docker use so much memory
what is ffmpeg
how should I optimize this project
```

→ Cactus tip suppressed.

В будущем AiAsk сможет обрабатывать это отдельно.

---

# 40. Logging

Target:

```text
nexus::intent_tip
```

INFO только lifecycle:

```text
Cactus Needle backend ready
Cactus backend unavailable
```

DEBUG:

```text
eligibility reason
candidate recipe count
debounce generation
inference start/end
latency
confidence
action id
stale result dropped
tip presented
tip accepted
tip dismissed
circuit breaker
```

Не логировать raw query по умолчанию.

Вместо этого:

```text
input_len
input_hash
action_id
```

Developer opt-in env flag может включать sanitized query.

---

# 41. Privacy

Cactus tip полностью local.

Запрещено:

```text
network call
Cactus cloud handoff
telemetry upload
sending query to Nexus server
sending terminal history
```

Private mode:

```text
Cactus tips disabled
```

хотя inference локальный.

Причина: private mode уже является простым и предсказуемым пользовательским boundary для intelligent/history features.

---

# 42. Telemetry/performance counters

Локальные debug counters:

```text
eligible_inputs
heuristic_rejects
retrieval_no_match
inference_started
inference_completed
inference_stale
inference_slow
model_no_match
invalid_output
tip_presented
tip_accepted
tip_dismissed
average_inference_ms
p95_inference_ms
model_load_ms
```

Никакой автоматической upload telemetry в scope.

---

# 43. Performance budget

## UI hot path

На каждое изменение editor:

```text
target added CPU <= 0.2 ms
no filesystem I/O
no SQLite
no model call
no JSON tool serialization from scratch
```

Tool schemas должны быть precompiled/cached.

## Inference

Apple Silicon warm target:

```text
P50 <= 20 ms
P95 <= 50 ms
```

General desktop target:

```text
P95 <= 100 ms
```

UI display deadline:

```text
250 ms
```

## CPU

Idle:

```text
0 Cactus CPU work
```

Typing recognized shell command:

```text
0 Cactus inference
```

Natural-language eligible input:

```text
one inference after debounce
```

No more than one in-flight inference.

## RAM

Target incremental warm RSS:

```text
<= 64 MB
```

Release gate maximum:

```text
<= 96 MB
```

Измеряется фактически, не выводится только из 14 MB веса.

---

# 44. Не трогать render pipeline

Запрещено менять ради Cactus:

```text
24-line output chunks
256-item viewport cache
ListState ownership
direct output renderer
live repaint coalescing
PTY snapshot cadence
block virtualization
terminal glyph atlas
```

Tip является composer overlay, поэтому terminal block renderer вообще не должен знать о Cactus.

---

# 45. Fine-tune: MVP не требует

Первая версия должна запускаться на base Needle без fine-tuning.

Качество достигается:

```text
curated actions
small candidate set
clear descriptions
typed args
lexical prefilter
confidence gate
context filtering
```

Это важно: сначала измерить baseline.

---

# 46. Manual developer fine-tune

Если baseline недостаточен, использовать официальный upstream workflow.

Upstream рекомендует минимум:

```text
120 examples per tool
100 train
10 validation
10 test
```

Для 25 tools:

```text
3000 examples minimum
```

## 46.1. Формат upstream

JSONL:

```json
{
  "query": "закрой порт 8080",
  "tools": "[...]",
  "answers": "[{\"name\":\"net_close_port\",\"arguments\":{\"port\":8080}}]"
}
```

## 46.2. Dataset generation

Для каждого tool:

- RU paraphrases;
- EN paraphrases;
- short variants;
- noisy variants;
- parameter positions;
- ambiguous negatives;
- multiple candidate tools.

Например `net_close_port`:

```text
закрой порт 8080
освободи 8080
останови процесс на 8080
что слушает 8080 и закрой его
close port 8080
free up 8080
stop the listener on tcp 8080
```

## 46.3. Negative/ambiguous tests

Обязательно:

```text
show port 8080
close port 8080
find process on 8080
kill pid 8080
```

Модель должна различать:

```text
find
close
kill pid
```

---

# 47. Fine-tune release workflow

```text
training repo/tooling
→ needle finetune data.jsonl
→ held-out eval
→ action-level metrics
→ adversarial eval
→ command-render integration eval
→ convert/package CQ4
→ hash
→ Nexus compatibility CI
→ release
```

Training никогда не запускается в normal Nexus runtime.

---

# 48. Automatic learning from history: не делать сразу

Shell history не является хорошим training dataset для Needle.

Почему:

```text
history contains commands
Needle needs natural-language query → tool call pairs
```

У нас нет правильного `query`.

Автоматически учить:

```text
command → command
```

бессмысленно для этой модели.

---

# 49. Что можно персонализировать дешево

Вместо fine-tune можно позже хранить локально:

```text
action_id acceptance count
action_id rejection count
per-project action prior
per-cwd action prior
```

И использовать только в retriever rank.

Например пользователь часто принимает:

```text
docker.logs
git.diff
```

→ эти recipes получают небольшой local prior.

Это:

- дешево;
- reversible;
- не требует training;
- не трогает модель;
- не отправляет данные наружу.

Это рекомендуемый первый personalization path.

---

# 50. Возможное будущее opt-in dataset

Если когда-нибудь нужна персональная Needle adaptation, полезный dataset может собираться только из явных событий:

```text
natural-language input
+
tip shown
+
tip accepted
+
final edited command before Enter
```

Но даже это не должно автоматически запускать training.

Сначала:

```text
local export
explicit user/developer action
review
offline finetune
```

Automatic background fine-tune не рекомендуется.

---

# 51. Future Skills / Lua mini-app architecture

В MVP:

```text
recipe.kind = "shell_command"
```

Schema можно сразу сделать extensible:

```toml
kind = "shell_command"
```

В будущем возможны:

```text
skill_action
mini_app_action
internal_action
```

Но parser первой реализации обязан отклонять всё кроме:

```text
shell_command
```

Это даёт future seam без преждевременного permission design.

---

# 52. Почему нельзя сразу вызывать Lua skill через Tab

Command tip UX означает:

```text
Tab inserts visible shell text
```

Skill invocation имеет другой authority model.

Смешивание приведёт к вопросу:

```text
что именно Tab подтвердил?
вставку текста?
исполнение skill?
filesystem side effect?
network?
```

Поэтому будущий skill route должен иметь отдельный typed approval UX.

Не реализовывать его в этой итерации.

---

# 53. Suggested file changes для реализации

## New

```text
crates/nexus-local-intent/Cargo.toml
crates/nexus-local-intent/src/lib.rs
crates/nexus-local-intent/src/backend.rs
crates/nexus-local-intent/src/backend/cactus.rs
crates/nexus-local-intent/src/backend/mock.rs
crates/nexus-local-intent/src/backend/unavailable.rs
crates/nexus-local-intent/src/catalog.rs
crates/nexus-local-intent/src/retrieve.rs
crates/nexus-local-intent/src/render.rs
crates/nexus-local-intent/src/request.rs
crates/nexus-local-intent/src/validate.rs
crates/nexus-local-intent/src/worker.rs
crates/nexus-local-intent/src/telemetry.rs

assets/intent/command-recipes.toml
assets/models/needle-cq4/<bundle files>
third_party/cactus/LOCK.toml
third_party/cactus/LICENSE
third_party/needle/LICENSE

docs/CACTUS_NEEDLE_COMMAND_TIPS.md
```

## Modify

```text
Cargo.toml
Cargo.lock

crates/nexus-domain/src/config.rs
crates/nexus-ergonomics/src/lib.rs
crates/nexus-ui/src/pane.rs
crates/nexus-ui/src/workspace.rs

packaging/macos/*
future packaging/linux/*
future packaging/windows/*

scripts/check.sh
MANIFEST.sha256
```

---

# 54. Build dependency policy

Не добавлять remote crates/git dependencies без pin.

Рекомендация:

```text
vendor/pin Cactus source or exact git revision
```

Rust wrapper можно держать внутри:

```text
nexus-local-intent
```

и вызывать небольшой subset C API.

Не нужно экспортировать весь огромный `cactus-sys` API в product layer.

Создать safe wrapper:

```rust
trait CactusBackend {
    fn load(&mut self, model_path: &Path) -> Result<()>;
    fn infer(&mut self, request: &ModelRequest) -> Result<ModelResult>;
}
```

Unsafe FFI остаётся в одном module.

---

# 55. Cactus error isolation

Любой:

```text
load failure
invalid JSON
runtime error
model missing
ABI mismatch
```

приводит к:

```text
IntentTip unavailable
```

Не должен:

- падать Nexus;
- ломать composer;
- ломать completion;
- ломать history ghost.

На повторяющемся backend failure feature отключается до restart или cooldown.

---

# 56. Model/version diagnostics

About/debug dump:

```text
local_command_tips.enabled
backend=cactus
cactus_version
cactus_revision
needle_revision
needle_quantization
model_hash
model_state
last_load_ms
last_inference_ms
circuit_breaker
```

Полезно при реальных regression reports.

---

# 57. Testing strategy

## Unit

```text
eligibility heuristic
natural/shell score
retriever ranking
catalog parser
platform filtering
dependency filtering
argument validation
POSIX quoting
PowerShell quoting
command renderer
risk threshold
generation/stale state
Tab priority
```

## Mock backend integration

Не требует Cactus model.

Сценарии:

```text
query → mock tool → rendered tip
input mutation → stale drop
Tab → replacement
Tab with no tip → completion
Right Arrow → old ghost
```

## Real model integration

Отдельный ignored/feature test:

```text
cargo test -p nexus-local-intent --features cactus-integration -- --ignored
```

Model path через env/resource fixture.

---

# 58. Initial eval corpus

Для каждого initial action минимум до release:

```text
20 positive RU
20 positive EN
10 ambiguous/negative
```

Это ещё не training corpus.

25 actions:

```text
~1250 evaluation prompts
```

Проверяется:

```text
correct action
argument extraction
confidence
render success
latency
```

---

# 59. Quality gates

Показываемые пользователю tips:

```text
precision >= 95%
```

Предпочтительнее:

```text
меньше tips, но правильных
```

чем высокий recall.

Wrong visible tip rate:

```text
<= 2%
```

Invalid rendered command:

```text
0
```

---

# 60. Performance regression matrix

После реализации повторить существующие Nexus performance tests.

## A. Static idle

Без typing:

```text
no inference
no timer loop
no polling
```

CPU должен остаться baseline.

## B. Huge block scrolling

Cactus не должен участвовать вообще.

Сравнить iteration 59/69 baseline.

## C. Rich animation

Если пользователь не меняет composer:

```text
no Cactus work
```

Никакого влияния на 10–20% workload прогресс-бара.

## D. Rapid typing known command

Например:

```text
cargo check
```

Eligibility heuristic должна отсеять и не запускать model.

## E. Rapid natural typing

Каждый char отменяет debounce.

За ввод:

```text
"закрой порт 8080"
```

при непрерывном наборе должен быть:

```text
0 inference во время typing
1 inference после idle
```

---

# 61. Platform acceptance

## macOS gate

```text
Apple Silicon
zsh
bash
model bundled
cold load
warm inference
all 25 recipes
Tab UX
codesign/notarization
CPU/RSS benchmark
```

## Linux gate

```text
x86_64
aarch64 if supported Nexus target
bash
zsh
dependency filtering
package install layout
```

## Windows gate

```text
Cactus native compile first
PowerShell
x64
arm64 if Nexus targets arm64
model load
tool calls
shutdown
DLL packaging
all 25 renderers
```

Until Windows native runtime is proven, feature flag remains off there.

---

# 62. Implementation sequence

Рекомендуется не делать всё одним огромным patch.

## Stage 1 — model-independent plumbing

```text
new crate
catalog parser
retriever
renderers
tip state
absolute UI
Tab priority
mock backend
tests
```

Никакого Cactus.

Gate: UX работает от deterministic mock.

## Stage 2 — Cactus macOS backend

```text
pin runtime
bundle Needle CQ4
FFI
dedicated worker
lazy model
metrics
```

Gate: target Mac compile + real model eval.

## Stage 3 — quality/performance tuning

```text
threshold
debounce
candidate-tool limit
recipe descriptions
eval corpus
Instruments
```

## Stage 4 — Linux

Native package and tests.

## Stage 5 — Windows

Only after Cactus build proof.

---

# 63. Recommended first implementation scope

Чтобы не переусложнять, первая product implementation должна быть ровно:

```text
local sessions only
NativePrompt only
25 first-party recipes
RU + EN keywords/examples
Cactus Needle CQ4
CPU backend
one worker
180 ms debounce
max 8 tools
no history context
no remote SSH
no Skills
no Mini-Apps
no cloud
no training
absolute command tip
Tab replace
Enter execute
```

Всё остальное отдельными improvements.

---

# 64. Acceptance criteria

Фича считается готовой, когда выполнены все пункты:

1. Existing iteration-71 ghost работает без изменения semantics.
2. Right Arrow по-прежнему принимает inline ghost.
3. Tab с Cactus tip заменяет draft и ничего не выполняет.
4. Tab без Cactus tip работает как старый completion Tab.
5. Tip исчезает в тот же editor generation change.
6. Stale result никогда не появляется.
7. Во время быстрого typing не создаётся inference per keystroke.
8. На одну idle-паузу максимум один inference.
9. Одновременно максимум один Cactus inference.
10. Model никогда не вызывается из GPUI UI/render thread.
11. Known shell commands проходят без Cactus.
12. Cactus получает максимум 8 tools.
13. Cactus не получает terminal history/output/secrets.
14. Cloud handoff выключен.
15. Нет runtime HTTP server.
16. Нет Python runtime dependency.
17. Нет manual model install для пользователя.
18. CQ4 bundle pinned/hash-locked.
19. Model загружается lazy.
20. Model load не блокирует input.
21. Invalid model output превращается в NoMatch.
22. Model не пишет shell string напрямую.
23. Command renderer использует typed args.
24. Arguments shell-escaped.
25. Missing binaries suppress corresponding recipes.
26. Wrong visible tip rate проходит quality gate.
27. Process-control tips имеют более высокий confidence gate.
28. Private mode suppresses feature.
29. Huge-scroll performance не регрессирует.
30. Rich animation performance не регрессирует.
31. Static idle CPU не регрессирует.
32. Warm inference P95 проходит platform target.
33. RSS delta проходит release budget.
34. Backend failure не влияет на terminal/completion.
35. Debug diagnostics содержат runtime/model revision.

---

# 65. Non-goals

Эта система **не** должна:

```text
заменять shell completion
заменять history ghost
заменять AiAsk
генерировать произвольный shell
выполнять command автоматически
изменять PTY
читать terminal output
индексировать filesystem
обучаться в background
отправлять user input в cloud
исполнять Skills/Mini-Apps
```

---

# 66. ADR recommendation

Принять решение:

```text
ADR: Local Natural-Language Command Tips

Nexus uses Cactus Needle only as a bounded local function-calling
semantic parser over a small first-party CommandRecipe catalog.

Needle never produces authoritative shell text.

The model returns a typed action + arguments.

Nexus validates the arguments and renders platform/shell-specific
command text itself.

The result is a non-executing Command Tip above the native composer.

Tab accepts the tip into the draft.
Enter remains the only ordinary submit action.

The subsystem is asynchronous, debounced, generation-cancelled,
single-worker, lazy-loaded, local-only, and fully optional.

Existing contextual Next Command remains a separate statistical
history engine and keeps Right Arrow acceptance.

No cloud fallback, no runtime HTTP server, no Python dependency,
no background training, no Skills execution in MVP.
```

---

# 67. Final recommendation

Cactus/Needle действительно может улучшить Nexus UX, но максимальная ценность здесь не в том, чтобы добавить «ещё один AI autocomplete».

Наиболее прагматичный вариант:

```text
user natural language
→ cheap heuristic
→ cheap recipe retrieval
→ Needle function call
→ typed validation
→ deterministic OS-aware command renderer
→ tiny [TAB] command tip
```

При такой архитектуре модель находится **за пределами горячего terminal/render path** и включается только когда обычные дешёвые механизмы Nexus уже не дают нужного UX.

Именно поэтому эта интеграция может быть добавлена без повторения прежних проблем с CPU/rendering и без превращения terminal core в AI-runtime.

---

# 68. Research basis

Документ основан на:

- предоставленном `cl_cactus.md`;
- текущей Nexus iteration 71 architecture;
- предыдущем `nexus-terminal-next-command-warp-research-and-tz.md`;
- официальном Cactus repository;
- официальной Cactus Engine FFI documentation;
- официальных Cactus Rust bindings;
- официальном Cactus function-calling contract;
- официальном Cactus Needle repository/model card;
- Needle fine-tuning format и upstream recommendation по минимуму examples per tool.

Ключевые upstream-факты, на которых строится решение:

```text
Needle = tiny function-calling model
Cactus = recommended production inference runtime
Rust FFI exists
Cactus supports structured tool calls
Cactus exposes confidence
Cactus supports disabling cloud handoff
Needle upstream recommends testing/fine-tuning on own tools
Needle upstream recommends >=120 examples/tool for fine-tune
small models can be finicky
```

Поэтому conservative curated-tool approach является не ограничением модели, а правильным способом использовать её сильную сторону.
