# Nexus intent ML training

Этот каталог содержит только developer/release tooling для pre-Cactus ML. Сам Nexus Terminal не
запускает Python, не скачивает датасеты во время работы и не требует ML framework в runtime.

## Что фиксируется в Git

Release-модели под `assets/intent/` **должны быть закоммичены**:

- `tip-gate-v1.bin` — `AUTO_TIP / EXPLICIT_ONLY / NO_TIP` product gate;
- `router-v1.bin` — coarse semantic-family router;
- `action-router-v1.bin` — concrete semantic action router;
- `confidence-v1.json` — post-Cactus application confidence policy;
- `model-bundle-v1.json` — SHA-256, размеры и provenance release artifacts.

Это намеренное решение: Rust загружает маленькие модели через `include_bytes!`/`include_str!`,
поэтому обычный checkout/build полностью offline и не зависит от training environment.

В Git/result archive **не должны попадать**:

- `.intent-data/` — полностью игнорируемый developer-кэш: cloned public sources,
  `provenance.json`, `last-training-report.json` и generated weak corpus;
- `tools/intent-training/.venv/` — isolated Python environment;
- `assets/intent/.intent-next-*` / `.intent-prev-*` — страховка на случай аварийного прерывания
  atomic promotion (обычно удаляются сразу);
- derived external JSONL. Даже если external weak model принят, в release продвигаются только
  model/meta/provenance artifacts; curated Nexus JSONL остаётся отдельной audited базой.

## Размеры committed pre-Cactus моделей

Для iteration 80 / текущего curated bundle:

```text
router-v1.bin         328006 bytes  (~320.3 KiB)
action-router-v1.bin  770908 bytes  (~752.8 KiB)
tip-gate-v1.bin        49211 bytes  (~48.1 KiB)
```

Суммарно с `confidence-v1.json`: около **1.095 MiB**. Это нормальный ожидаемый размер: модели —
dense `f32` matrices с `feature_dim=4096`; `validate_model_bundle.py` вычисляет точный размер из
числа classes и проверяет общий budget 4 MiB. На фоне одного warm Needle inference этот слой очень
лёгкий.

Проверка:

```bash
just intent-ml-eval
```

или отдельно:

```bash
uv run --project tools/intent-training --python 3.11 \
  python tools/intent-training/validate_model_bundle.py
```

## Python environment

Training pipeline pinned к **CPython 3.11**. Это исправляет ситуацию, когда один `just` command
создавал Python 3.11 venv, `uv sync` выбирал другой interpreter, а scripts фактически выполнялись
с системным Homebrew Python 3.14.

Создание среды:

```bash
just intent-ml-setup
```

Эквивалент:

```bash
uv sync --project tools/intent-training --python 3.11
```

`pyproject.toml` также ограничивает runtime tooling диапазоном `>=3.11,<3.12`.
GPU не нужен. Production trainers используют Python stdlib; optional benchmark dependencies
(`numpy`, `scikit-learn`) ставятся только через:

```bash
just intent-ml-setup-benchmark
```

## Базовая offline-тренировка

Из bundled curated data:

```bash
just intent-ml-train
```

Pipeline выполняет в изолированном staging во временной директории системы
(`tempfile.TemporaryDirectory(prefix="nexus-intent-build-")`, не в корне репозитория):

1. build Family Router dataset;
2. build Action Router dataset;
3. build TipGate dataset;
4. train три tiny linear models;
5. evaluate Family Router;
6. evaluate Action Router;
7. evaluate TipGate;
8. evaluate combined selective-tip policy;
9. export Needle seed dataset;
10. write и validate model bundle;
11. **только после всех успешных gates** atomically promote candidate в `assets/intent/`.

Если любой evaluator падает, ранее принятые release-модели не меняются.

## External weak training

Для controlled experiment с публичными источниками:

```bash
just intent-ml-train-external
```

Используются pinned snapshots:

- `tldr-pages/tldr` — multilingual human CLI descriptions;
- `withfig/autocomplete` — command/capability inventory, не NL authority;
- `TellinaTool/nl2bash` — English NL↔Bash weak data.

External rows **не создают новые Nexus actions/renderers**. Команда сначала должна структурно
сопоставиться уже существующей reviewed ontology.

Iteration 79 показала, почему external data нельзя просто добавить «чем больше, тем лучше»:
положительные weak descriptions захлестнули curated distribution, ухудшили Family/Action metrics и
TipGate abstention. Поэтому iteration 80 вводит:

- максимум `24` weak rows на `(action, source)`;
- round-robin по языкам внутри cap;
- external weight `0.10` для Family/Action Router;
- **никаких external weak rows в TipGate**: public CLI docs не отвечают на product-вопрос
  «нужно ли автоматически прерывать пользователя подсказкой?»;
- никаких punctuation-augmentation для weak rows;
- transactional training и quality-gated promotion.

Если external candidate не проходит quality gates, обычный `just intent-ml-train-external` пишет
понятный `candidate rejected ... release artifacts were not modified`, сохраняет отчёт в опциональном
кэше `.intent-data/last-training-report.json` и не оставляет испорченные `.bin` в source tree.

Для CI/release, где отклонение должно возвращать non-zero:

```bash
just intent-ml-train-external-strict
```

## Reproducible locked external build

После успешного `sync_datasets.py` exact Git commits находятся в:

```text
.intent-data/provenance.json
```

и для accepted external release копируются в:

```text
assets/intent/training/source-provenance.json
```

Воспроизведение exact snapshot:

```bash
just intent-ml-train-locked
```

Этот путь делает `sync_datasets.py --locked`, затем запускает transactional training из cached
exact commits.

## Жизненный цикл `.intent-data/` (кэш и пайплайны)

`.intent-data/` — **не часть репозитория и не зависимость сборки/рантайма**. Это полностью
игнорируемый Git-кэш (~550 МБ) для опционального external-эксперимента:

- `sources/tldr`, `sources/fig`, `sources/nl2bash` — клоны публичных датасетов (`sync_datasets.py`);
- `provenance.json` — точные commit'ы использованных источников (пишет `sync_datasets.py`);
- `generated/external-actions.jsonl`, `generated/external-capabilities.json` — слабый производный
  корпус, отобранный только по существующей reviewed-онтологии (`build_external_corpus.py`);
- `last-training-report.json` — статус последней тренировки (`train_pipeline.py`).

Кэш можно удалить в любой момент (`rm -rf .intent-data`): `cargo check/test`, `scripts/check.sh`,
сборка релиза и установленный Nexus Terminal от него не зависят — модель подгружается из
закоммиченных `assets/intent/`. При необходимости кэш воссоздаётся отдельным пайплайном.

| Команда | Создаёт / использует `.intent-data`? | Что делает |
|---|---|---|
| `just intent-ml-setup` | Нет | Создаёт только `tools/intent-training/.venv` (Python 3.11) |
| `just intent-ml-train` | **Нет** | Офлайн-тренировка из bundled curated corpora; staging в system tmp |
| `just intent-ml-eval` | Нет | Проверяет закоммиченные `assets/intent/` |
| `just intent-ml-train-external` | **Да, создаёт** | `sync_datasets.py` → клоны + `provenance.json` → weak corpus → transactional train |
| `just intent-ml-train-external-strict` | **Да, создаёт** | То же, но rejection возвращает non-zero (CI/release) |
| `just intent-ml-train-locked` | **Да, создаёт** | `sync_datasets.py --locked` (точные коммиты из `assets/intent/training/source-provenance.json`) → `--use-cached-external` |

Временный staging `train_pipeline.py` создаёт в системной временной директории
(`nexus-intent-build-*`), а не в корне репозитория; после завершения он удаляется автоматически.
Только принятый результат атомарно продвигается в `assets/intent/` (через временные
`.intent-next-*` / `.intent-prev-*`, которые тоже не остаются в дереве). Для проверки целостности
закоммиченных файлов используется `just manifest-verify`, а после правок — `just manifest-refresh`.

## Как читать метрики

Главная ошибка — оценивать models только по training accuracy.

### Family Router

Главная метрика — `top3`, потому что router формирует semantic neighborhood, а не final command.
Текущий curated holdout:

```text
all  accuracy 0.9065, top3 0.9928
EN   accuracy 0.9250, top3 1.0000
RU   accuracy 0.9333, top3 0.9778
multi accuracy 0.8704, top3 1.0000
```

Это хороший текущий baseline, но holdout небольшой и не является population guarantee.

### Action Router

Текущий curated reviewed holdout:

```text
top1 0.8947
top3 1.0000
critical DevOps top1 16/16
exact phrase leakage 0
```

Для pipeline важнее `top3=1.0`: Needle получает bounded candidate set и делает final function
selection. `top1≈89%` показывает, что corpus ещё нужно расширять — это не повод ослаблять safety.

### TipGate

Raw 3-class accuracy сама по себе не product metric. Automatic path intentionally работает на
строгой thresholded operating point. Текущий reviewed gate:

```text
raw accuracy ≈ 0.8696
thresholded visible precision = 1.0000
```

Combined auto-tip policy также обязана держать:

```text
reviewed_visible_precision=1.0000
```

Coverage вторична: лучше не показать tip, чем показать неправильный.

### Что было не так с iteration-79 external run

Лог с ~3059 weak rows показал регрессию:

```text
Family top3: 0.9928 → 0.9784
Action top3: 1.0000 → 0.9877
TipGate raw auto precision: 0.8333 → 0.6452
critical semantic misses появились
```

Такой candidate **не должен быть release model**. В iteration 79 training scripts успевали
перезаписать committed `.bin` до того, как evaluator завершался ошибкой; последующий Rust test
видел эти degraded artifacts. Transactional iteration-80 pipeline устраняет этот failure mode.

## Проверка модели

После любой тренировки:

```bash
just intent-ml-eval
```

Должны пройти:

- Family Router holdout;
- Action Router reviewed top-3/critical suite;
- TipGate thresholded visible precision;
- combined auto/explicit policy;
- exact binary/hash/size validation.

Затем обязательные Rust gates:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

Rust tests специально не требуют native Needle model: они проверяют structural shell boundary,
TipGate/semantic retrieval contracts, entity grounding, remote target OS, typed validation,
renderer safety, bounded candidates и abstention через deterministic/mock backend seams.

## Ручная проверка в приложении

Запуск:

```bash
just run
```

Проверить два режима.

### Automatic

Просто печатать natural-language запрос. Tip должен появляться только на высокоуверенных случаях.
Неполные/объяснительные запросы должны чаще оставаться без подсказки.

Примеры:

```text
кто занимает порт 8080
подключись по ssh к 8.8.8.8
трассировка до 8.8.8.8
покажи docker контейнеры
convert demo.mov to mp4
resize logo.png to 512x512
convert notes.md to html
```

### Explicit

**Ctrl+Y** при активном Nexus input принудительно просит Cactus обработать текущий draft.

`Cmd+Enter` и `Ctrl+Enter` не принадлежат Cactus Tip и остаются у multiline input behavior.
Обычный `Enter` сохраняет существующий submit contract Nexus, `Tab` принимает уже готовый tip.

Для explicit режима по-прежнему действуют hard invariants: нельзя выдумать host/path/PID/port,
обойти target OS/capability filter, renderer или risk policy.

Проверить также:

```text
подключись по ssh          → не угадывать host
трассировка до             → не угадывать target
why is docker slow         → automatic tip отсутствует
docker ps                  → обычная shell-команда, не Cactus tip
```

Для Enhanced SSH справа обязательно проверить Linux/Debian host при локальном macOS: renderer и
capabilities должны относиться к remote target, а не к локальному Mac.

## External source policy

`tldr` content — CC-BY-4.0; Fig autocomplete specs — MIT; NL2Bash `data/bash` — MIT.
`dataset_sources.json` фиксирует роли и лицензии. External derived JSONL намеренно остаётся в
`.intent-data/` и не продвигается в Git/result archives. Перед публикацией release weights,
обученных на external corpus, необходимо сохранять exact provenance и выполнить требуемый license /
attribution review.
