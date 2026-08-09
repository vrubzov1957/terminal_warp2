# Nexus Terminal — отчёт по iteration 80

**Статус:** PARTIAL до повторного native-прогона на target Mac  
**Дата:** 2026-08-10  
**Candidate:** `/workspace/projects/nexus-terminal/iteration-80-work`  
**Источник:** `nexus-terminal-iteration-79-result.zip` SHA-256 `ab2a2068cedccf7d9f0ed6a06c0532625bad0310a92dc419466e45bc681234eb`  
**Target evidence:** `it79check.md` SHA-256 `9cf4dfa1f54df76c5e0f949a1100147271804c4079e66e63266309a5802d2480`; `it79train.md` SHA-256 `4c673508de08ef75e0907e312f4064d34a702d7d9b5fee5b4857f8855f1deefc`

## 1. Цель iteration 80

Закрыть все проблемы, которые реально проявились при проверке iteration 79 на Mac, не маскируя их lint-allow'ами и не ослабляя precision-first Cactus Tip архитектуру:

- разобрать результаты `just intent-ml-train`, `intent-ml-train-external`, `cargo check`, `cargo clippy` и `cargo test`;
- устранить Clippy/warning inventory;
- понять причину четырёх semantic Rust test failures;
- сделать training pipeline безопасным: неуспешный эксперимент не должен менять release-модели;
- не позволять external positive-only CLI datasets ухудшать TipGate;
- привести Python/venv workflow к одному предсказуемому interpreter;
- перенести explicit Cactus shortcut с modified Enter на свободный `Ctrl+Y`;
- документировать нормальные размеры моделей, метрики, retraining/eval/manual QA.

## 2. Что показал `it79train.md`

### 2.1. Curated training — показатели нормальные для текущей архитектуры

Bundled curated path дал:

```text
Family Router:
  all accuracy = 0.9065
  all top3     = 0.9928
  EN top3      = 1.0000
  RU top3      = 0.9778
  multi top3   = 1.0000

Action Router:
  reviewed top1 = 0.8889
  reviewed top3 = 1.0000
  critical      = 16/16

TipGate:
  raw accuracy       = 0.8696
  raw auto_precision = 0.8333
  raw auto_recall    = 1.0000
  thresholded visible_precision = 1.0000

Combined tip policy:
  reviewed_visible_precision = 1.0000
  reviewed_coverage          ≈ 0.2222
```

Интерпретация:

- для **Family Router** важнее `top3`, а не top1: он должен сохранить правильное semantic neighborhood; `99.28% top3` — хороший текущий regression baseline;
- для **Action Router** `top1≈89%` ещё показывает дефицит corpus, но `top3=100%` соответствует архитектуре, где окончательный bounded choice делает Needle;
- для **TipGate** raw accuracy/precision не являются конечной UX-метрикой. Product operating point специально строгий; `visible_precision=100%` на reviewed holdout важнее coverage;
- holdout пока небольшой, поэтому эти цифры — regression metrics, а не статистическая гарантия для всех пользовательских формулировок.

### 2.2. External training iteration 79 был неприемлем

После добавления 3059 weak rows:

```text
Family top3: 0.9928 → 0.9784
Action top3: 1.0000 → 0.9877
Action top1: 0.8889 → 0.8272
TipGate raw auto precision: 0.8333 → 0.6452
```

Появились critical failures:

```text
перезапусти docker контейнер api
подключись по ssh
трассировка до
```

То есть external data в том виде **не улучшал release candidate**. Причины:

1. common tldr/NL2Bash actions создавали слишком большой class imbalance;
2. weak rows дополнительно размножались punctuation variants;
3. TipGate получил тысячи почти исключительно positive/actionable descriptions, хотя эти datasets вообще не содержат честных `NO_TIP` / incomplete product examples;
4. external action data влияло слишком сильно по сравнению с reviewed Nexus data.

## 3. Найден корень четырёх Rust test failures

`it79check.md` показывает важную последовательность: сначала выполнялся `intent-ml-train-external`, который закончился quality failure, а затем `cargo test`.

В iteration 79 trainers писали:

```text
assets/intent/router-v1.bin
assets/intent/action-router-v1.bin
assets/intent/tip-gate-v1.bin
```

**до** финальных evaluators. Когда external candidate проваливал `evaluate_action_router.py`, Python завершался traceback, но degraded `.bin` уже оставались в рабочем дереве.

Поэтому Rust test binary через `include_bytes!` компилировался уже с невалидированными external weights. Это объясняет failures вроде:

```text
media query не нашёл ffmpeg action
"трассировка до" упала в net.interfaces
```

Это не просто проблема тестов — это был release-tooling integrity bug.

## 4. Исправление training pipeline: transactional promotion

`tools/intent-training/train_pipeline.py` полностью переведён на candidate staging:

```text
accepted assets/intent
        │
        ├── copy → .intent-build-XXXX/
        │           │
        │           ├─ build datasets
        │           ├─ train models
        │           ├─ evaluate family/action/gate/policy
        │           ├─ export Needle seed
        │           └─ validate hashes/sizes
        │
        └──── promote ONLY after every gate passed
```

Если любой script/evaluator падает:

- release `assets/intent/*.bin` не меняются;
- нет Python traceback для обычного safe external workflow;
- пишется `.intent-data/last-training-report.json`;
- выводится понятный `candidate rejected ... release artifacts were not modified`;
- `just intent-ml-train-external-strict` остаётся non-zero вариантом для CI/release.

Таким образом эксперимент с tldr/NL2Bash больше не может отравить следующий Rust build/test.

### External derived data не продвигается в Git

Если external model когда-нибудь пройдёт gates, в release tree продвигаются только:

```text
*.bin
*.json model metadata
model-bundle-v1.json
training/source-provenance.json
```

Generated weak JSONL остаётся в ignored `.intent-data/`.

Это соответствует принятой архитектуре: модели фиксируются в Git, public raw/derived datasets — нет.

## 5. External weak-data policy iteration 80

В `build_external_corpus.py`:

```text
MAX_EXTERNAL_ROWS_PER_ACTION_SOURCE = 24
```

Rows выбираются round-robin по языкам внутри `(action, source)`, а не первым встретившимся языком.

В Family/Action datasets:

```text
external sample weight = 0.10
```

Weak rows больше не получают `simple_variants()`.

В TipGate:

```text
external weak rows полностью исключены
```

Обоснование: tldr/NL2Bash отвечают на вопрос «какая команда соответствует этому описанию», но не на product-вопрос «следует ли Nexus автоматически показывать tip прямо сейчас». Нельзя обучать AUTO/NO-TIP boundary на positive-only CLI documentation.

## 6. Python environment исправлен

Target log показывал три разных interpreter:

```text
.venv-intent       → CPython 3.11
uv project venv    → CPython 3.12.9
actual train       → Homebrew Python 3.14
```

Теперь один контракт:

```text
tools/intent-training/pyproject.toml:
  requires-python = ">=3.11,<3.12"

just intent-ml-setup:
  uv sync --project tools/intent-training --python 3.11

train/eval:
  uv run --project tools/intent-training --python 3.11 ...
```

`/.venv-intent/` оставлен только как legacy ignored path. Рабочая среда — `tools/intent-training/.venv/`.

**Важно:** committed iteration-80 model bundle честно записывает `training_python: 3.13.5`, потому что именно такой Python доступен на packaging host, где были пересобраны текущие curated weights. Это не маскируется. Новый reproducible developer/release workflow с этой итерации pinned на CPython 3.11; повторная target-Mac тренировка создаёт новый candidate/hash и продвигает его только после gates.

## 7. Размеры моделей: они нормальные

Размеры из проверки пользователя соответствуют точной dense `f32` layout модели:

```text
router-v1.bin         328006 bytes ≈ 320.3 KiB
action-router-v1.bin  770908 bytes ≈ 752.8 KiB
tip-gate-v1.bin        49211 bytes ≈  48.1 KiB
```

Три classifiers вместе:

```text
1,148,125 bytes ≈ 1.095 MiB без confidence JSON
```

С `confidence-v1.json` текущий bundle:

```text
1,148,499 bytes ≈ 1.095 MiB
```

Почему Action Router больше: у всех dense models `feature_dim=4096`, но Action Router содержит 47 labels, Family Router — 20, TipGate — 3. Основная матрица масштабируется примерно как:

```text
4096 × class_count × sizeof(f32)
```

Поэтому `~770 KB` для 47 action classes — ожидаемый, а не подозрительный размер.

Добавлен `tools/intent-training/validate_model_bundle.py`, который:

- читает binary header;
- сверяет feature dimension / labels;
- вычисляет **точный** ожидаемый размер dense matrix;
- проверяет SHA-256 из model bundle;
- проверяет общий budget `< 4 MiB`.

Такой pre-Cactus runtime остаётся практически бесплатным относительно Needle inference.

## 8. Исправления `it79check.md`

### `nexus-local-intent`

- удалён unused production import `IntentTipInvocation`; он импортируется только в tests;
- `CandidateSelection.gate` теперь реально читается worker'ом и логируется как observability signal (`gate_class`, probability, margin), поэтому dead field устранён;
- semantic tests, которые проверяют routing/grounding, используют explicit invocation и не зависят от того, насколько строг текущий automatic product gate;
- worker tests проверяют конечный safety invariant «не показывать Suggestion», а не требуют одного конкретного внутреннего suppress reason, когда более ранний эшелон имеет право fail-closed.

### `nexus-session`

Clippy `unnested-or-patterns` исправлен nested `WorkerMessage` pattern без изменения shutdown/error semantics.

### `nexus-workspace-search`

- `run_search` принимает `&WorkspaceSearchRequest`;
- reader thread spawn использует `let ... else`;
- `.pem`/`.key` определяются через `Path::extension().eq_ignore_ascii_case`, что одновременно исправляет lint и лучше защищает uppercase secret-file extensions.

## 9. Explicit Cactus hotkey

`Cmd+Enter` и `Ctrl+Enter` больше не привязаны к `RequestIntentTip`.

Новый explicit gesture:

```text
Ctrl+Y
```

Binding установлен в:

```text
NexusPrompt
NexusPrompt && Input
```

и action handler находится на interactive composer root. То есть `Ctrl+Y` работает именно когда input активен.

При этом:

- plain `Enter` сохраняет Nexus submit;
- `Shift+Enter` остаётся явно обработанным newline;
- `Cmd+Enter` / `Ctrl+Enter` не перехватываются Cactus и остаются modified Enter behavior input widget;
- `Tab` по-прежнему принимает уже готовый Cactus tip, но не запускает команду.

Footer теперь показывает `⌃Y ask Cactus`.

## 10. Как тренировать модель

### Первичная настройка

```bash
just intent-ml-setup
```

### Рекомендуемый release baseline — curated/offline

```bash
just intent-ml-train
just intent-ml-eval
```

### Optional external experiment

```bash
just intent-ml-train-external
cat .intent-data/last-training-report.json
just intent-ml-eval
```

Если candidate отклонён, это нормальный результат эксперимента; release model должна остаться прежней.

### Strict CI/release external test

```bash
just intent-ml-train-external-strict
```

### Exact external snapshot reproduction

```bash
just intent-ml-train-locked
```

## 11. Как проверить модель

```bash
just intent-ml-eval
```

В частности должны пройти:

```text
Family Router top-3 gate
Action Router reviewed top-3 + critical cases
TipGate thresholded visible precision
combined selective-tip policy
model-bundle exact layout/hash/size
```

После этого native project gates:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

И запуск:

```bash
RUST_LOG='nexus=info,nexus::intent_tip=debug,nexus::cactus=debug' just run
```

## 12. Ручной QA Cactus Tip

### Automatic — должен быть редким и уверенным

Проверить:

```text
кто занимает порт 8080
подключись по ssh к 8.8.8.8
трассировка до 8.8.8.8
покажи docker контейнеры
convert demo.mov to mp4
resize logo.png to 512x512
convert notes.md to html
```

Automatic tip не обязан показываться во всех валидных случаях: precision важнее coverage.

### Неполные/объяснительные

```text
подключись по ssh
трассировка до
why is docker slow
что такое systemd
```

Не должно быть случайной команды.

### Explicit Ctrl+Y

1. поставить focus в Nexus input;
2. набрать natural-language draft;
3. нажать `Ctrl+Y`;
4. убедиться по `nexus::intent_tip=debug`, что request имеет explicit path;
5. tip может быть шире automatic режима, но не должен придумывать отсутствующий host/path/PID/port;
6. `Cmd+Enter` и `Ctrl+Enter` отдельно проверить как multiline gestures, они не должны запускать Cactus.

### Remote SSH

На локальном macOS подключиться Enhanced SSH к Debian/Linux host и проверить, что tip использует remote target platform/shell, а не локальные macOS commands.

## 13. Проверки iteration 80 на packaging host

Фактически выполнено перед упаковкой:

```text
python3 scripts/static-validate.py
  PASS: 516 files; workspace manifest 0b1af90636bb

validators 58–76
  PASS
iteration 77
  20/20 PASS
iteration 78
  18/18 PASS
iteration 79
  21/21 PASS
iteration 80
  23/23 PASS

Family Router
  all top3 0.9928058
  EN top3 1.0000
  RU top3 0.9777778
  multi top3 1.0000

Action Router
  reviewed rows 76
  top1 0.8947368
  top3 1.0000
  critical 16/16
  exact leakage 0

TipGate
  reviewed rows 46
  raw accuracy 0.8696
  thresholded visible_precision 1.0000
  exact leakage 0

Combined tip policy
  reviewed_visible_precision 1.0000
  reviewed_coverage 0.2105
  failures 0

Model bundle
  1,148,499 bytes / 1.095 MiB
  exact dense-layout + SHA checks PASS

python3 -m compileall -q scripts tools/intent-training
  PASS

bash -n check/setup/prepare/run/dev/package/bash-integration
  PASS
```

Дополнительно проведён synthetic cached-external smoke test: 40 EN + 40 RU tldr descriptions и 40 NL2Bash examples для одного action были сжаты до `24` tldr + `24` NL2Bash rows; tldr cap распределился `12 EN + 12 RU`. Это подтверждает новый round-robin language balancing и per-action/source cap. Synthetic `.intent-data` после теста удалён.

Перед packaging сформирован `MANIFEST.sha256` на **510** repository files (сам manifest исключён из самопроверки); `sha256sum -c MANIFEST.sha256` проходит для 510/510 записей.

Native Rust toolchain отсутствует на packaging host (`cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just`, `zsh` не установлены), поэтому iteration-80 `cargo fmt/check/clippy/test/build` должен подтвердить target Mac. Попытка `cargo fmt --all -- --check` здесь завершается только `cargo: command not found`. Предыдущий `it79check.md` уже доказал, что iteration 79 `cargo check` доходил до успешного завершения; iteration 80 исправляет именно оставшийся показанный inventory и training artifact poisoning.

## 14. Изменённые/новые файлы

Основные изменения:

```text
.gitignore
.llm/decisions.md
.llm/project.json
BUILD_AND_VALIDATION_NOTE.md
CHANGELOG.md
Justfile
assets/intent/*-v1.json
assets/intent/action-router-v1.bin
assets/intent/tip-gate-v1.bin
assets/intent/training/*.jsonl
assets/intent/eval/action-router-reviewed.jsonl
assets/intent/model-bundle-v1.json
crates/nexus-local-intent/src/retrieve.rs
crates/nexus-local-intent/src/worker.rs
crates/nexus-session/src/session.rs
crates/nexus-ui/src/actions.rs
crates/nexus-ui/src/pane.rs
crates/nexus-workspace-search/src/lib.rs
scripts/check.sh
scripts/validate-iteration-78.py
scripts/validate-iteration-79.py
scripts/validate-iteration-80.py (new)
tools/intent-training/README.md
tools/intent-training/pyproject.toml
tools/intent-training/build_external_corpus.py
tools/intent-training/build_dataset.py
tools/intent-training/build_action_dataset.py
tools/intent-training/build_tip_gate_dataset.py
tools/intent-training/evaluate_action_router.py
tools/intent-training/evaluate_tip_policy.py
tools/intent-training/train_pipeline.py
tools/intent-training/validate_model_bundle.py (new)
```

## 15. Ограничения

- target-Mac должен повторно подтвердить iteration 80 через `cargo fmt/check/clippy/test`;
- external public-data candidate считается полезным только если **не ухудшает** locked reviewed gates; больше данных сами по себе не являются преимуществом;
- текущий 46-row TipGate holdout и 76-row action reviewed holdout ещё малы для population-level оценки;
- `confidence-v1.json` всё ещё initial conservative calibrator; полноценная статистическая calibration требует настоящих Needle decision traces;
- production fine-tuned DevOps Needle CQ4 по-прежнему требует существенно большего reviewed corpus.

## 16. Решение о promotion

`current` не продвигается до нового target-Mac native прогона iteration 80. Предыдущий candidate iteration 79 сохраняется как lineage source; iteration 80 упаковывается отдельным результатом.
