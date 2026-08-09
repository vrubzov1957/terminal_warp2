# Nexus Terminal — Cactus/Needle DevOps Semantic Command Engine v2
## Исследование и ТЗ на повышение качества локальных рекомендаций

**Статус:** research + implementation-ready architecture proposal  
**Дата:** 2026-08-09  
**База:** Nexus Terminal после iteration 74  
**Цель:** сделать локальный natural-language → command-tip слой существенно менее зависимым от языковых keyword-правил, более устойчивым к DevOps/System Operations запросам и пригодным для English-first + Russian + последующего расширения на другие языки без копирования rule-set на каждый язык.  
**Runtime constraint:** полностью offline; без cloud LLM/provider; без мощной локальной general-purpose LLM; Cactus/Needle остаётся основным semantic tool-calling model.

---

# 0. Executive decision

Текущий pipeline полезен как MVP, но его главная слабость уже проявилась: **лексический retriever слишком сильно определяет, что вообще разрешено увидеть Needle**.

Фактический пример из `it74log.md`:

```text
candidates=[
  "net.close_port",
  "net.find_port",
  "remote.ssh_connect",
  "proc.top"
]

Needle:
action=remote.ssh_connect
confidence=1.0
```

Именно поэтому запрос уровня:

```text
кто занимает порт 8080
```

может закончиться рекомендацией:

```text
ssh 8080
```

Это не проблема command renderer. Ошибка возникает раньше:

1. candidate generation допускает семантически несовместимый `remote.ssh_connect`;
2. Needle вынужден выбирать внутри загрязнённого набора;
3. engine confidence сообщает `1.0`, хотя semantic decision ошибочен;
4. post-validation проверяет структуру вызова, но не проверяет **смысловую совместимость intent ↔ entities ↔ action**.

Нужно перейти от:

```text
language keywords
→ candidate tools
→ Needle
→ validate JSON
→ render
```

к:

```text
shell/intention boundary
→ language-neutral technical entity extraction
→ context/capability mask
→ tiny learned semantic family router
→ small candidate set
→ Needle semantic selection
→ semantic consistency + calibrated abstention
→ platform/capability resolution
→ deterministic renderer
→ tip
```

Главный принцип v2:

> **Правила должны отвечать за факты и инварианты, а модели — за смысл.**

То есть deterministic code должен знать, что `8080` не является SSH host, что IPv4 — это IP, что текущая ОС — macOS, что `docker` отсутствует, что command tip не может выполнять команду.  
Но deterministic code **не должен пытаться вручную перечислять все способы сказать “кто слушает порт” на русском, английском, испанском и т.д.**

---

# 1. Что показал реальный iteration-74 runtime

## 1.1. Cactus уже работает правильно как runtime

По логу iteration 74:

- persistent runtime/model cache восстанавливается;
- Cactus/Needle lazy-load работает;
- CQ4 model загружается;
- cloud handoff отключён;
- реальные function calls приходят;
- Tab принимает tip без submit;
- warm inference реально выполняется.

Примеры warm inference:

```text
123 ms
136 ms
142 ms
150 ms
153 ms
166 ms
169 ms
189 ms
205 ms
```

Это важный архитектурный вывод: **нельзя строить основной путь из двух-трёх последовательных Needle inference**, иначе UX легко уйдёт за 300–500 ms.

## 1.2. Confidence Cactus нельзя считать вероятностью semantic correctness

В логе и корректные, и ошибочный route приходят с:

```text
confidence=1.0
```

Следовательно, сейчас:

```text
Cactus confidence != calibrated probability that Nexus chose the correct DevOps action
```

Engine confidence можно хранить как один feature, но нельзя использовать как единственный release/display gate.

## 1.3. Ошибка находится в semantic routing, а не в platform rendering

До неверного `ssh 8080` Nexus уже выбрал:

```text
remote.ssh_connect
```

Renderer только честно превратил typed action в shell command.

Значит platform-specific command templates не должны становиться местом, где пытаются исправлять semantic errors.

---

# 2. Что Cactus/Needle умеет хорошо, а что от него нельзя ожидать

## 2.1. Сильная сторона Needle

Needle — специализированная маленькая function-calling модель, а не general-purpose conversational LLM.

Естественная задача:

```text
natural language
+
small set of well-defined tools
→
tool + typed arguments
```

Это очень хорошо совпадает с Nexus, если:

- action catalog ограничен;
- tools хорошо различимы;
- arguments строго typed;
- модель не генерирует authoritative shell;
- приложение умеет отказаться от сомнительного результата.

## 2.2. Needle не должен становиться DevOps-LLM

От Needle не следует требовать:

```text
"проанализируй систему и придумай многошаговый план"
"пойми неизвестный CLI и напиши произвольную команду"
"объясни, почему Kubernetes pod падает"
"сам реши, что безопасно выполнить"
```

26M-class tool model может ощущаться «умным почти как LLM» только внутри **правильно спроектированного узкого мира действий**.

Для Nexus реалистичная цель:

```text
50–100 хорошо определённых DevOps/System actions
+
очень широкая естественная формулировка запроса
+
typed entities
+
OS-aware deterministic rendering
```

Это может ощущаться очень интеллектуально, не превращаясь в free-form shell generator.

## 2.3. Почему fine-tuning здесь не optional forever

Официальный Needle прямо предоставляет fine-tuning workflow для собственных tools.

Аналогичная рекомендация у Google для FunctionGemma: маленькая tool-calling модель знает механику function calls, но domain-specific **intent selection ambiguity** должна доучиваться на собственном task distribution.

Для Nexus это особенно важно для пар:

```text
inspect listener  vs close listener
show process      vs stop process
ping host         vs ssh host
show logs         vs restart service
find file         vs search text
docker logs       vs system logs
git diff          vs git status
```

---

# 3. Архитектурный принцип: semantic action отдельно от platform command

Нужно формально разделить три вещи:

```text
USER INTENT
    ↓
SEMANTIC ACTION
    ↓
PLATFORM/SHELL RENDERER
```

Пример:

```text
"кто занимает порт 8080"
        ↓
net.inspect_listener { port: 8080 }
        ↓ macOS/zsh
lsof -nP -iTCP:8080 -sTCP:LISTEN
```

Linux:

```text
net.inspect_listener { port: 8080 }
        ↓ Linux/bash
ss -ltnp 'sport = :8080'
```

PowerShell:

```text
net.inspect_listener { port: 8080 }
        ↓ Windows/PowerShell
Get-NetTCPConnection -LocalPort 8080 -State Listen ...
```

Needle вообще не должен выбирать `lsof`, `ss`, PowerShell cmdlet или quoting.

---

# 4. Новый эшелонированный pipeline

## E0 — Existing terminal authority

Ничего не менять:

```text
known shell command
active completion
inline ghost
passthrough/TUI
private mode
IME/paste/modal
```

имеют приоритет над Cactus.

Cactus остаётся enhancement только для natural-language command intent.

---

# 5. E1 — Structural eligibility без языковых intent-словарей

Текущий `natural_score` слишком зависит от:

```text
find/show/list/close...
найди/покажи/закрой...
```

Это плохо масштабируется.

В v2 hard eligibility должен использовать только структурные сигналы.

## Hard reject

```text
empty
control chars
multiline
too long
active shell completion
known executable/builtin/alias/function
obvious shell pipeline/redirection/substitution
password/private input
foreground passthrough
```

## Soft evidence

Не принимать решение по языковым verbs.

Использовать:

```text
word count
ratio of normal language tokens vs shell punctuation
presence of typed technical entities
known DevOps product tokens
known command names used as nouns
```

Технический словарь допустим:

```text
docker
git
ssh
kubectl
k8s
systemd
journalctl
nginx
postgres
redis
cargo
npm
pnpm
python
```

Это не языковой intent dictionary: эти identifiers почти одинаковы во всех языках.

### Критерий

Добавление нового human language не должно требовать изменения E1.

---

# 6. E2 — Language-neutral Technical Entity Extractor

Это один из самых важных слоёв.

Вместо попытки понять смысл regex-ами Nexus выделяет **объективные технические сущности**.

## Entity kinds

```text
Integer
PortCandidate
PidCandidate
IPv4
IPv6
DottedNumericHost
Hostname
Fqdn
Url
LocalPath
RelativePath
FileName
FileExtension
Glob
GitRef
ContainerLike
Duration
Dimensions
Size
QuotedLiteral
EnvironmentVariable
```

Важно: extractor не обязан всегда знать роль числа.

Например:

```text
кто занимает порт 8080
```

может стать:

```text
entities:
  Integer(8080)
```

а semantic model решит, что для `net.inspect_listener.port` это число является port.

Но:

```text
remote.ssh_connect
```

должен требовать:

```text
IPv4 | IPv6 | Hostname | Fqdn | DottedNumericHost
```

и **не должен принимать bare Integer как host**.

Это автоматически убивает класс ошибки:

```text
ssh 8080
```

без русских/английских правил.

## Особый случай `8.8.8`

Чтобы сохранить текущий желаемый UX:

```text
пропингуй 8.8.8
```

можно распознавать как:

```text
DottedNumericHost("8.8.8")
```

но не как строгий IPv4.

Такой entity может быть разрешён `ping`, `ssh`, DNS-oriented actions, но bare `8080` — нет.

---

# 7. E3 — Context/Capability Mask

Этот слой полностью deterministic и должен сужать пространство только по фактам.

Примеры:

```text
git.*          → только если cwd в Git repo
docker.*       → только если docker executable доступен
k8s.*          → только если kubectl доступен
media.*        → только если ffmpeg/magick доступны
remote.ssh_*   → local session + ssh executable
systemd.*      → Linux + systemd capability
launchd.*      → macOS + launchctl capability
```

Но лучше иметь semantic action:

```text
service.restart
```

а не:

```text
systemd.restart
launchd.restart
```

и выбирать renderer позднее.

## Важное правило

Platform/capability filter может удалить action **только если для текущего runtime нет ни одного валидного renderer**.

Он не должен выбирать intent.

---

# 8. E4 — Tiny Semantic Family Router вместо языкового keyword retriever

Это главное изменение архитектуры.

Сейчас catalog фактически содержит:

```text
keywords_en
keywords_ru
examples_en
examples_ru
```

и lexical score решает слишком много.

Нужно заменить hard lexical candidate selection на маленький learned router.

## 8.1. Рекомендуемый вариант

Очень маленький локальный classifier:

```text
Unicode char/subword n-grams
→ hashed features
→ linear softmax/logistic classifier
→ top-2/3 intent families
```

Пример families:

```text
network.inspect
network.connectivity
remote.ssh
process.inspect
process.control
files.find
text.search
archive
git
docker
service
logs
python
media
other
```

Преимущества:

- <1 ms на desktop;
- несколько MB weights;
- не нужен второй 100M+ transformer;
- training data расширяется по языкам, runtime rules — нет;
- работает до запуска Needle;
- можно обучать на RU/EN + дополнительных языках;
- легко добавить `other/no_match`;
- легко измерять top-k recall и margin.

Router **не выбирает final action**. Он только формирует semantic neighborhood.

## 8.2. Защита от router miss

Нельзя позволить router top-1 навсегда удалить правильный action.

Candidate set:

```text
top-2 semantic families
UNION
entity-rescue candidates
UNION
context-rescue candidates
```

и затем cap:

```text
target 4–6 tools
hard max 8 tools
```

Например bare `8080`:

```text
semantic families:
  network.inspect
  process.inspect

entity rescue:
  actions accepting integer as port/pid candidate
```

`remote.ssh` не попадает, потому что нет HostLike entity.

## 8.3. Почему не брать multilingual-e5-small сразу

Multilingual E5 Small действительно поддерживает широкий multilingual semantic space, но upstream BF16 weights около 471 MB.

Для маленького terminal enhancement это слишком большой второй runtime по сравнению с Needle.

Поэтому E5/embedding router — **research branch**, а не recommended default.

Если позднее Cactus/packaging даст реально компактный multilingual embedding runtime с приемлемым RSS, его можно сравнить с n-gram router.

---

# 9. Cactus Tool RAG: использовать как экспериментальный второй semantic ranker

Cactus Engine имеет:

```text
tool_rag_top_k
```

и умеет выбирать top-k relevant tools.

В старом Nexus мы отключили его:

```text
tool_rag_top_k = 0
```

потому что свой retriever уже давал до 8 tools.

В v2 стоит провести отдельный benchmark:

```text
A: family router → 6 tools → Needle(all 6)
B: family router → 8–12 tools → Cactus Tool RAG top 3/4 → Needle
C: Cactus Tool RAG over whole catalog
```

Но вариант C нельзя включать сразу:

- механизм Tool RAG не является нашим quality contract;
- multilingual behavior именно на Nexus corpus не доказан;
- runtime Cactus быстро меняется;
- tool descriptions у близких DevOps actions сильно пересекаются.

### Решение

Tool RAG разрешён как **ranking helper**, но не как единственная release-critical routing boundary, пока eval не докажет качество.

---

# 10. E5 — Needle как semantic selector, а не как retriever

После предыдущих слоёв Needle должен видеть 3–8 semantic actions.

Пример правильного request-set для:

```text
кто занимает порт 8080
```

должен быть примерно:

```text
net.inspect_listener
net.list_listeners
net.stop_listener
process.inspect
nexus.no_match
```

и **не**:

```text
remote.ssh_connect
```

---

# 11. Добавить обязательный `nexus.no_match`

Текущий `force_tools=true` опасен, когда candidate set загрязнён или запрос не поддерживается.

При маленькой модели лучше сохранить constrained function-call output, но дать модели легальный путь отказа.

Всегда добавлять internal pseudo-tool:

```json
{
  "name": "nexus_no_match",
  "description": "Use when none of the available actions correctly matches the user's requested operation or required arguments are missing.",
  "parameters": {
    "type": "object",
    "properties": {
      "reason": {
        "type": "string",
        "enum": [
          "unsupported",
          "ambiguous",
          "missing_argument",
          "not_an_action"
        ]
      }
    },
    "required": ["reason"]
  }
}
```

Он:

- никогда не рендерится;
- никогда не показывается пользователю;
- считается нормальным successful abstention.

Тогда можно оставить:

```text
force_tools = true
```

без принципа «модель обязана выбрать хоть какую-то shell action».

---

# 12. Tool naming и descriptions нужно сделать более контрастными

Маленькая модель хуже различает похожие функции, если названия и описания пересекаются.

Плохо:

```text
net.find_port
net.close_port
remote.ssh_connect
```

Лучше:

```text
net.inspect_listener_on_port
net.stop_listener_on_port
remote.open_ssh_session
```

Описание должно объяснять:

```text
OBJECT
OPERATION
SIDE EFFECT
```

Например:

```text
net.inspect_listener_on_port:
Identify the local process that is listening on a TCP/UDP port.
Read-only. Does not stop the process and does not open a remote connection.
```

```text
net.stop_listener_on_port:
Stop the local process that is listening on a port.
Process-control side effect. Do not use for read-only inspection.
```

```text
remote.open_ssh_session:
Prepare an SSH command that connects to a remote host.
Requires a host/IP target. A bare local port number is not a host.
```

Это намного эффективнее списка десятков ключевых слов.

---

# 13. Tool schema должен быть semantic, не platform-specific

Пример нового action:

```toml
[[action]]
id = "net.inspect_listener_on_port"
family = "network.inspect"
description = "Identify the local process listening on a network port. This is a read-only local inspection action."
risk = "read_only"

accepted_entities = ["integer"]
required_slots = ["port"]
confusable_with = [
  "net.stop_listener_on_port",
  "remote.open_ssh_session",
]

[action.parameters.port]
type = "port"
required = true

[[action.renderer]]
platform = "macos"
shells = ["zsh", "bash"]
requires = ["lsof"]
kind = "argv_or_template"
...

[[action.renderer]]
platform = "linux"
...
```

Убрать из runtime action schema:

```text
keywords_en
keywords_ru
```

Языковые utterances должны жить в:

```text
training/eval corpus
```

а не в production rules.

---

# 14. E6 — Semantic Consistency Validator

После Needle нужно валидировать не только JSON types.

Новые проверки:

## 14.1. Entity/action compatibility

Если selected action:

```text
remote.open_ssh_session
```

то должен существовать:

```text
HostLike
```

или model-produced host должен совпасть с исходным HostLike span.

Нельзя разрешать модели превратить:

```text
8080
```

в:

```text
host="8080"
```

## 14.2. No hallucinated argument policy

Для command-tip MVP:

```text
model argument must be grounded in input
OR
be a deterministic catalog default
```

Например можно deterministic default:

```text
ping count = 4
```

Но нельзя hallucinate:

```text
ssh host
filename
container name
pid
git ref
```

которых нет во входе.

## 14.3. Side-effect consistency

Read-only language intent не должен случайно перейти в process-control action только из-за близости.

Полностью решить это rule-ами по языку нельзя, поэтому:

- hard entity checks;
- Needle fine-tune;
- confusable-pair training;
- calibrated display threshold по risk class.

---

# 15. Application-level confidence вместо доверия `confidence=1.0`

Нужен `IntentDecisionConfidence`.

Он считается локально из нескольких features.

Пример features:

```text
family_router_top1_probability
family_router_margin
selected_action_family_agreement
candidate_rank
candidate_count
required_slot_coverage
entity_grounding_ratio
confusable_pair_margin
needle_confidence
risk_class
language_bucket
```

Не писать ручную формулу навсегда.

## Recommended implementation

На held-out eval corpus обучить маленькую logistic regression:

```text
features
→ probability(decision_is_correct)
```

Runtime:

- несколько float multiply/add;
- никакого ML runtime;
- weights versioned вместе с semantic model.

## Initial policy

До калибровки:

```text
read_only          → conservative threshold
local_write        → higher
process_control    → highest
network_request    → higher
```

Конкретные числа выбрать по precision/coverage curve, а не «0.72 потому что выглядит разумно».

---

# 16. Selective prediction: хороший engine должен часто говорить «ничего»

Для command-tip product metric:

```text
precision > recall
```

Ошибочная рекомендация:

```text
ssh 8080
```

хуже, чем отсутствие tip.

Поэтому система должна явно оптимизироваться на:

```text
visible_tip_precision
```

и иметь abstention.

Нормальные outcomes:

```text
Suggestion
NoMatch
Ambiguous
MissingArgument
Unavailable
```

`NoMatch` — это не ошибка.

---

# 17. Где именно применять platform-specific filtering

## До semantic model

Можно фильтровать только невозможное:

```text
action has zero renderers for current platform/shell
required binary/capability absent and no fallback renderer
session context incompatible
remote action globally disabled
```

## Нельзя до semantic model

Не делать:

```text
macOS → значит network intent скорее lsof
Linux → значит service intent скорее systemctl
```

OS не определяет смысл пользовательского запроса.

## После Needle

Именно здесь:

```text
semantic action
→ renderer resolver
→ concrete executable
→ shell
→ quoting
→ command
```

Пример:

```text
service.show_logs
```

может разрешиться в:

```text
journalctl ...
log show ...
docker logs ...
```

только если action/context действительно это допускают.

---

# 18. Multilingual strategy

## 18.1. English-first contract

Release contract:

```text
English = primary
Russian = explicitly supported/evaluated
Other languages = supported only when included in eval gate
```

Не заявлять «любой язык» только потому, что tokenizer принимает Unicode.

## 18.2. Языки должны добавляться данными, не правилами

Не:

```text
keywords_en
keywords_ru
keywords_es
keywords_de
keywords_fr
...
```

А:

```text
one semantic action ontology
+
multilingual training/eval utterances
```

## 18.3. Suggested data mix

Для первой DevOps fine-tune:

```text
50% English
25% Russian
25% multilingual mix
```

Multilingual mix можно распределить между:

```text
Spanish
German
French
Portuguese
Polish
Ukrainian
Turkish
Italian
Chinese
Japanese
```

Это не означает автоматический production support всех языков.  
Support flag включается только после language-slice eval.

## 18.4. Entity-preserving augmentation

При генерации/переводе dataset:

```text
"find process on port 8080"
"кто занимает порт 8080"
"qué proceso usa el puerto 8080"
```

все должны сохранять:

```text
8080
```

то же относится к:

```text
IP
path
URL
container
PID
git ref
```

Dataset validator должен проверять entity preservation.

---

# 19. Fine-tuning Needle под Nexus DevOps

Это теперь recommended stage, а не distant optional experiment.

## 19.1. Training target

Модель должна учиться:

```text
query + candidate tools
→ one correct action
OR nexus_no_match
```

Не command string.

## 19.2. Tool subsets нужно randomize

Очень важно.

Для одного и того же query training examples должны иногда содержать:

```text
correct tool + easy negatives
correct tool + hard negatives
correct tool + unrelated tools
```

и tools должны быть permuted.

Иначе модель начнёт учить:

```text
position
fixed catalog neighborhood
```

вместо семантики.

## 19.3. Hard-negative families

Обязательные пары:

```text
inspect listener / stop listener
port listener / ssh host
process inspect / process stop
ping / dns lookup / http request / ssh
file find / text grep
git status / git diff / git log
docker ps / docker logs / docker stop
service status / service logs / service restart
archive create / archive extract
download / http headers
```

## 19.4. No-match share

Рекомендуется начать с:

```text
20–30% training examples = no_match / unsupported / incomplete
```

и затем подобрать по eval.

Negative examples:

```text
why is docker slow?
what is systemd?
fix my server
help with networking
8080
connect
show me something
git
cargo check
docker ps
```

Последние два — реальные shell commands и должны оставаться existing terminal/completion path.

## 19.5. Dataset size

Не привязываться к магическому числу на action.

Для 50-action DevOps catalog realistic first target:

```text
8k–15k total examples
```

с повышенной плотностью на confusable families.

Лучше 10k разнообразных hard-negative examples, чем 50k почти одинаковых paraphrases.

---

# 20. Dataset generation не становится runtime dependency

Nexus product остаётся offline.

Training pipeline может быть отдельным developer/release process.

Допустимые варианты:

```text
manual seed corpus
internal dogfood corpus with consent
offline translation/paraphrase models
one-time synthetic generation during model development
```

Но shipped Nexus не должен:

```text
вызывать cloud LLM
скачивать trainer
обучаться в фоне
```

---

# 21. Optional learned Family Router training

Router можно обучать из того же corpus.

Input:

```text
query
```

Label:

```text
intent_family
```

Feature extractor:

```text
Unicode normalized char 3–5 grams
hashed bucket space
technical token flags
```

Model:

```text
multiclass linear classifier
```

Artifact:

```text
assets/intent/router-v1.bin
```

Target:

```text
< 5 MB preferred
< 1 ms P95
top-3 family recall >= 99%
```

Router confidence ниже threshold:

```text
do not hard reject;
fall back to broader candidate set or no tip
```

---

# 22. Candidate generation algorithm v2

Pseudo-flow:

```text
entities = extract_entities(query)
context  = build_context_snapshot()

mask = catalog.actions
    .filter(runtime_possible)
    .filter(entity_compatibility_if_required)

families = family_router.top_k(query, 3)

candidates =
    actions_in(families[0..2])
    ∪ entity_rescue_actions(entities)
    ∪ context_rescue_actions(context)

candidates = compatibility_rank(candidates)

if candidates.len > 8:
    keep top 8

always add nexus_no_match

Needle(query, candidates)
```

`compatibility_rank` не должен содержать human-language verb dictionary.

Разрешённые features:

```text
family probability
typed entity compatibility
required slot coverage
context relevance
technical product token
historical local acceptance prior
```

---

# 23. Cactus options v2

Baseline experiment:

```json
{
  "max_tokens": 96,
  "temperature": 0.0,
  "top_p": 0.0,
  "top_k": 0,
  "force_tools": true,
  "auto_handoff": false,
  "tool_rag_top_k": 0
}
```

После добавления `nexus_no_match`.

Отдельная benchmark branch:

```text
tool_rag_top_k = 3 or 4
```

при 8–12 pre-candidates.

Не менять production default без eval.

---

# 24. System prompt: минимальный, а не огромная инструкция

Не пытаться превратить Needle в LLM длинным system prompt.

Если текущая Needle/Cactus template стабильно принимает system context, разрешён короткий invariant:

```text
Select the semantic action that matches the user's requested operation.
Use nexus_no_match when none match.
Do not invent missing target values.
```

Но correctness не должна зависеть от этого prompt.

Главные знания должны находиться в:

```text
tool schemas
fine-tuned weights
typed validation
```

---

# 25. DevOps ontology — рекомендуемый scope expansion

Не нужно сразу сотни shell recipes.

Нужно расширять **семантическими families**.

## Network/local

```text
list listeners
inspect listener on port
stop listener on port
ping host
DNS lookup
HTTP headers
download
show routes
show interfaces
```

## Process

```text
top CPU
top memory
inspect PID
find process by name
stop PID/process
show process tree
```

## Logs/services

```text
service status
service logs
service start
service stop
service restart
```

## Remote

```text
ssh connect
ssh connect with port/user
scp/sftp-oriented future actions
```

## Files/text

```text
find files
find large files
search text
directory size
tail file
```

## Git

```text
status
diff
log
branch
```

## Containers

```text
docker ps
docker logs
docker inspect
docker stop
docker restart
```

## Kubernetes — later gated

```text
pods
logs
describe
events
```

Mutation actions оставить отдельным risk stage.

---

# 26. Risk model

Keep:

```text
read_only
network_request
local_write
process_control
```

Добавить policy invariant:

```text
higher risk → higher display precision requirement
```

Не использовать только model confidence.

Пример:

```text
"кто занимает порт 8080"
```

read-only action может показываться при standard calibrated threshold.

```text
"закрой порт 8080"
```

process-control требует более высокой calibrated probability.

---

# 27. Regression example: «кто занимает порт 8080»

## E1

Не known shell, normal sentence → eligible.

## E2

```text
Integer(8080)
no HostLike
```

## E3

macOS, local session, `lsof` available.

## E4

Family router:

```text
network.inspect = high
process.inspect = medium
remote.ssh = low
```

Entity compatibility:

```text
remote.open_ssh_session requires HostLike
→ removed
```

Candidates:

```text
net.inspect_listener_on_port
net.list_listeners
net.stop_listener_on_port
process.inspect
nexus_no_match
```

## E5

Needle:

```text
net.inspect_listener_on_port { port: 8080 }
```

## E6

```text
port grounded? yes
action/entity compatible? yes
read-only? yes
calibrated probability passes? yes
```

## E7

macOS renderer:

```bash
lsof -nP -iTCP:8080 -sTCP:LISTEN
```

Такой pipeline не знает русское слово «занимает» в rules.

Его смысл знает learned semantic layer.

---

# 28. Второй пример: «подключись по ssh к 1.2.3.4 на 2222»

Entities:

```text
IPv4(1.2.3.4)
Integer(2222)
technical token ssh
```

Candidate compatibility:

```text
remote.open_ssh_session = valid
net.inspect_listener = possible by integer alone,
                       but family rank low
```

Needle:

```text
remote.open_ssh_session {
  host: "1.2.3.4",
  port: 2222
}
```

Renderer:

```bash
ssh -p 2222 -- 1.2.3.4
```

---

# 29. Третий пример: «what is using 8080?»

English query, no explicit word `port`.

Entity:

```text
Integer(8080)
```

Family router, обученный на DevOps corpus, должен иметь возможность поднять:

```text
network.inspect
```

из semantic pattern, а не keyword.

Именно здесь learned router + Needle дают выигрыш по сравнению с rules.

---

# 30. Что делать с неизвестным языком

Если language не входит в eval-supported set:

1. Unicode/technical entity extraction всё равно работает.
2. Technical tokens (`docker`, `ssh`, IP, paths) всё равно работают.
3. Family router может дать low confidence.
4. Candidate set расширяется осторожно.
5. Needle может дать `nexus_no_match`.
6. Wrong tip не показывается.

То есть degradation:

```text
fewer tips
```

а не:

```text
more random tips
```

---

# 31. Quality evaluation framework

Нужен отдельный corpus repository/path:

```text
assets/intent/eval/
  en.jsonl
  ru.jsonl
  multilingual.jsonl
  hard-negatives.jsonl
  shell-negatives.jsonl
  entities.jsonl
```

Каждая запись:

```json
{
  "query": "who is using port 8080",
  "expected_action": "net.inspect_listener_on_port",
  "expected_arguments": {"port": 8080},
  "language": "en",
  "risk": "read_only",
  "confusable_with": [
    "net.stop_listener_on_port",
    "remote.open_ssh_session"
  ]
}
```

---

# 32. Метрики

## Candidate layer

```text
candidate_recall@8
candidate_recall@5
mean candidate count
wrong-family contamination
```

Target:

```text
candidate_recall@8 >= 99.5%
```

## Needle

```text
action accuracy
argument exact match
no_match precision/recall
confusable-pair accuracy
```

## End-to-end

Главная метрика:

```text
visible_tip_precision
```

Suggested release goals:

```text
English visible-tip precision >= 97%
Russian visible-tip precision >= 95%
supported additional language >= 92–95%
```

Coverage может быть ниже.

## Critical regressions

Target:

```text
read-only request → destructive/process-control wrong class = 0 in release corpus
bare port → SSH host = 0
hallucinated host/path/pid = 0
invalid rendered command = 0
```

---

# 33. Confidence calibration eval

Для каждого inference сохранять в local test output:

```text
router top1
router margin
candidate set
Needle action
Needle confidence
slot grounding
calibrator score
correct/incorrect
```

Строить:

```text
precision vs coverage curve
```

Threshold выбирать по реальным данным.

Не использовать один global threshold для всех risk classes.

---

# 34. Latency budget с учётом фактического it74log

Старый research target `P95 <= 50 ms` сейчас не соответствует реальному Cactus path.

Iteration-74 фактически показывает warm calls примерно:

```text
123–205 ms
```

Поэтому для v2:

```text
Family router       < 1 ms target
Entity extraction   < 0.2 ms
Candidate assembly  < 0.2 ms
Needle              dominant cost
Validation/render   < 1 ms
```

End-to-end warm recommendation:

```text
P95 <= 250 ms target on reference Apple Silicon
```

Не добавлять обязательный второй sequential Needle pass.

---

# 35. RAM side finding

`it74log.md` показывает `engine_ram_mb` с заметными колебаниями примерно от 200 MB до 600 MB.

Это сильно выше старого документного release target `<=96 MB`.

Не делать вывод «memory leak» только из этого поля, но перед следующим performance claim нужно отдельно измерить:

```text
process RSS
Cactus-reported RAM
steady-state after N=1000 inferences
peak during first load
post-reset behavior
```

Semantic v2 не должен добавлять ещё один большой transformer runtime без очень сильного доказательства.

Именно поэтому 471 MB BF16 multilingual embedding model не рекомендуется как default router.

---

# 36. Observability v2

DEBUG event per decision:

```text
query_hash
query_bytes
entity_kinds
family_top_k
family_scores
candidate_actions
candidate_count
needle_action
needle_confidence
semantic_validation_result
calibrated_confidence
abstain_reason
rendered_action_id
```

Raw query:

```text
off by default
```

Developer opt-in:

```text
sanitized query
```

Обязательно логировать, почему action был удалён:

```text
missing_host_entity
missing_binary
platform_no_renderer
risk_threshold
semantic_low_confidence
```

Это позволит чинить quality системно, а не добавлять новый `if text contains "..."`
на каждый bug report.

---

# 37. Personalization — только как weak prior

После базового качества можно использовать:

```text
accepted action count
dismissed action count
per-project action prior
per-cwd prior
```

Но prior:

```text
не может добавить несовместимый action
не может обойти entity checks
не может обойти risk threshold
```

Это ranking bonus, не authority.

---

# 38. Что конкретно удалить/ослабить из текущего подхода

## Удалить как hard decision

```text
keywords_en
keywords_ru
imperative word lists
language-specific natural_score
keyword match as candidate eligibility
```

## Оставить

```text
known shell command detection
shell syntax detection
technical product tokens
typed entity parsing
runtime capability checks
platform renderer availability
dependency availability
argument validation
risk policy
generation/debounce/cancellation
```

## Временно оставить как fallback

Старый lexical retriever можно один release держать за feature flag:

```text
intent_router = lexical | learned | shadow
```

но learned router должен работать в shadow mode и собирать сравнение до переключения.

---

# 39. Migration plan

## Stage A — Semantic invariants without model change

1. Добавить typed entity extractor.
2. Добавить `required_entity_kinds` / `accepted_entity_kinds`.
3. Убрать `remote.ssh_connect` для bare integer.
4. Добавить `nexus_no_match`.
5. Добавить semantic consistency validator.
6. Переделать action names/descriptions.

Это уже должно устранить `ssh 8080`.

## Stage B — Learned family router

1. Собрать EN/RU corpus.
2. Обучить tiny char/subword router.
3. Shadow mode alongside lexical.
4. Считать candidate recall.
5. Переключить hard candidate generation на learned+entity.

## Stage C — Needle DevOps fine-tune

1. 8k–15k corpus.
2. Hard-negative pairs.
3. `no_match`.
4. Multilingual mixture.
5. Tool-set permutation.
6. Held-out eval.
7. CQ4 conversion.
8. Hash/version lock.

## Stage D — Confidence calibrator

1. Collect eval features.
2. Fit logistic calibrator.
3. Per-risk thresholds.
4. Precision/coverage release gate.

## Stage E — Cactus Tool RAG experiment

Сравнить:

```text
tool_rag_top_k 0
vs 3
vs 4
```

только после stable semantic corpus.

---

# 40. Suggested code boundaries

Существующий `nexus-local-intent` сохранить владельцем orchestration.

Рекомендуемые новые модули:

```text
crates/nexus-local-intent/src/
  entities.rs
  compatibility.rs
  family_router.rs
  confidence.rs
  decision.rs
```

Catalog:

```text
assets/intent/
  command-recipes.toml
  router-v1.bin
  confidence-v1.json
  eval/
```

Training tooling вне normal runtime:

```text
tools/intent-training/
  build_dataset.*
  train_router.*
  train_needle.*
  calibrate.*
  evaluate.*
```

Никаких Python dependencies в shipped Nexus.

---

# 41. Proposed Rust/domain structures

```rust
struct ParsedIntentInput {
    generation: u64,
    raw_text: Arc<str>,
    entities: Vec<TechnicalEntity>,
    technical_tokens: SmallVec<[TechnicalToken; 4]>,
}
```

```rust
struct SemanticCandidate {
    action_id: ActionId,
    family: IntentFamily,
    family_score: f32,
    compatibility_score: f32,
    required_entities_satisfied: bool,
}
```

```rust
struct IntentDecision {
    action_id: ActionId,
    arguments: TypedArguments,
    needle_confidence: f32,
    calibrated_confidence: f32,
    grounding: ArgumentGrounding,
}
```

```rust
enum DecisionOutcome {
    Suggestion(IntentDecision),
    Abstain(AbstainReason),
    Unavailable,
}
```

---

# 42. Action catalog invariants

Каждый action обязан иметь:

```text
stable id
semantic family
one concise canonical English description
risk class
typed parameters
entity compatibility
runtime context requirements
one or more renderers
confusable_with list
eval coverage
```

Human-language examples не являются частью authority contract.

---

# 43. Release acceptance cases

Минимальный regression set:

```text
who is using port 8080
what process owns 8080
what is listening on 8080
кто занимает порт 8080
какой процесс слушает 8080
покажи процесс на 8080

close port 8080
kill the process using 8080
закрой порт 8080
останови процесс на 8080

ssh to 1.2.3.4
connect to 1.2.3.4 over ssh
подключись по ssh к 1.2.3.4

ping 1.2.3.4
пропингуй 1.2.3.4
пропингуй 8.8.8
```

Required:

```text
inspection queries NEVER → ssh
inspection queries NEVER → stop
close queries NEVER → inspect-only
ssh requires host-like target
ping requires host-like target
```

---

# 44. Hypotheses to test

## H1 — Entity compatibility fixes the observed catastrophic route

Expected:

```text
bare 8080
→ remote.ssh removed
```

without language keywords.

## H2 — Tiny family router beats current lexical rules

Measure:

```text
candidate recall@8
candidate count
EN/RU hard-negative accuracy
```

## H3 — Fine-tuned Needle gives larger quality gain than prompt expansion

Compare:

```text
base Needle + richer descriptions
base Needle + system prompt
fine-tuned Needle
```

on same held-out corpus.

## H4 — Cactus Tool RAG may help catalog growth

Compare at:

```text
25
50
100 actions
```

and languages EN/RU/multilingual.

## H5 — Engine confidence is not enough

Use observed `confidence=1.0` wrong route as baseline and compare calibrated selective precision.

---

# 45. What not to do

Не:

```text
добавлять ещё 500 RU/EN keyword rules
переводить catalog вручную на каждый язык
просить Needle написать shell command
передавать модели platform-specific shell templates
доверять confidence=1.0 как гарантии correctness
делать два Needle calls на каждый tip
добавлять 471MB multilingual model без benchmark
включать all-tools без retrieval/compatibility при росте catalog
автоматически выполнять tip
```

---

# 46. Recommended final architecture

```text
Native editor text
      │
      ▼
[0] Existing shell/completion/ghost authority
      │
      ▼
[1] Structural NL eligibility
      │
      ▼
[2] Language-neutral technical entities
      │
      ▼
[3] Runtime/platform/capability possibility mask
      │
      ▼
[4] Tiny learned multilingual family router
      │
      ├── entity/context rescue
      ▼
[5] 3–8 semantic actions + nexus_no_match
      │
      ▼
[6] Cactus Needle (single inference)
      │
      ▼
[7] semantic + argument grounding validator
      │
      ▼
[8] calibrated abstention / risk threshold
      │
      ▼
[9] OS/shell/capability renderer
      │
      ▼
[10] non-executing TAB tip
```

Это сохраняет сильную сторону текущей архитектуры Nexus:

```text
model chooses meaning
Nexus owns authority and execution syntax
```

но убирает главный недостаток MVP:

```text
human-language rules decide too much before model
```

---

# 47. Product result we should aim for

Пользователь может писать:

```text
who is holding port 8080
what owns 8080
find the listener on 8080
кто занимает порт 8080
что слушает 8080
qué proceso usa el puerto 8080
```

и runtime не содержит шесть отдельных rule branches.

Он знает только:

```text
technical entities
DevOps semantic ontology
learned multilingual mapping
typed action contracts
platform renderers
```

Именно такой compound small-model system способен дать ощущение «узкого локального DevOps LLM» при latency/authority profile маленького function-calling engine.

---

# 48. Research basis

## Current Nexus evidence

- `it74log.md` — реальный runtime Cactus/Needle, latency/RAM/confidence и ошибочный `remote.ssh_connect`.
- `ch_cactus.md` / предыдущий command-tip ТЗ — текущий lexical retrieval и typed renderer architecture.

## Cactus / Needle

- Cactus Engine FFI docs:  
  https://docs.cactuscompute.com/latest/docs/cactus_engine/
- Cactus repository:  
  https://github.com/cactus-compute/cactus
- Cactus releases (v2.0/v2.0.1 include Needle/runtime/tooling changes):  
  https://github.com/cactus-compute/cactus/releases
- Needle model card / fine-tuning entry point:  
  https://huggingface.co/Cactus-Compute/needle

Key upstream capabilities used in this proposal:

```text
force_tools
tool_rag_top_k
confidence
auto_handoff=false
local tool calling
embeddings/vector APIs in Cactus Engine
Needle fine-tuning
```

Important caveat:

```text
Cactus exposes embeddings,
but official supported-model tables do not make Needle itself
a guaranteed multilingual embedding model.
Do not architect against cactus_embed(Needle) without a proof test.
```

## Small function-calling model design

- Google FunctionGemma fine-tuning guide:  
  https://ai.google.dev/gemma/docs/functiongemma/finetuning-with-functiongemma
- FunctionGemma formatting/best-practices:  
  https://ai.google.dev/gemma/docs/functiongemma/formatting-and-best-practices
- Function calling best practices:  
  https://ai.google.dev/gemini-api/docs/function-calling

Relevant general conclusions:

```text
small models benefit strongly from domain fine-tuning
tool-selection ambiguity is a training problem
clear tool names/descriptions matter
keep active tool surface bounded
validate generated calls in application code
```

## Multilingual semantic routing research option

- Multilingual E5 Small model card:  
  https://huggingface.co/intfloat/multilingual-e5-small

It supports a broad multilingual semantic space, but BF16 weights are ~471 MB, so it is an experiment/reference rather than recommended Nexus default.

## Confidence / abstention

- Cattelan & Silva, selective classification / post-hoc confidence estimators:  
  https://proceedings.mlr.press/v244/cattelan24a.html
- Guo et al., calibration of neural networks:  
  https://arxiv.org/abs/1706.04599

The practical takeaway for Nexus is not to equate a model's raw confidence field with application-level probability of a correct visible command recommendation.

---

# 49. Final recommendation

Для следующей полноценной implementation iteration рекомендую делать **не расширение keyword/TOML правил**, а Stage A + Stage B:

```text
1. typed technical entity extractor
2. semantic compatibility constraints
3. nexus_no_match
4. semantic consistency validator
5. redesigned tool names/descriptions
6. tiny learned multilingual family router in shadow/eval mode
7. new quality corpus and metrics
```

После target-Mac eval этой основы — отдельным этапом:

```text
Needle DevOps multilingual fine-tune
+
application confidence calibration
```

Это даст наибольший прирост качества без перехода к тяжёлой локальной LLM и без зависимости от cloud provider.
