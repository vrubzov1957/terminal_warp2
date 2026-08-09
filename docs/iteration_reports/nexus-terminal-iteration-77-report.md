# Nexus Terminal — iteration 77 report

**Статус:** PARTIAL  
**Дата:** 2026-08-09  
**Source of truth:** `nexus-terminal-iteration-76-result.zip` + post-clean target-Mac `it76compile-after.md` + semantic-engine-v2 ТЗ  
**Candidate:** `/workspace/projects/nexus-terminal/iteration-77-work`

## Итог

Iteration 77 закрывает весь известный native inventory из target-Mac прогона после точечного
`cargo clean`, добавляет безопасные Cargo-clean recipes, нормализует double/triple click в
composer и существенно перестраивает pre-Cactus semantic routing для DevOps command tips.

Самое важное изменение качества — Nexus больше не полагается только на coarse family routing
перед Needle. Добавлен второй очень маленький **action-level multilingual router**. Он отличает
конкретные операции внутри одной семьи (`ssh` / `ping` / `traceroute`, local process / Docker
process listing, inspect / stop, service status / logs / mutations), а family router остаётся
advisory high-recall сигналом. Оба слоя — локальные linear/logistic classifiers на hashed Unicode
char 3–5-grams и token features; новых runtime keyword branches по языкам нет.

В результате шесть target-device примеров теперь получают такие semantic outcomes **до Needle**:

| Ввод | Semantic outcome |
|---|---|
| `подключись по ssh к 8.8.8.8` | `remote.ssh_connect` |
| `подключись по ssh` | abstain / `other` |
| `трассировка до 8.8.8.8` | `net.trace_route` |
| `трассировка до` | abstain / `other` |
| `доккер процессы` | `docker.ps` |
| `docker процессы` | `docker.ps` |

Для уверенных action decisions candidate set закрывается на совместимом semantic action; Needle
не получает возможность выбрать соседнюю несвязанную команду. Если уверенный action требует
отсутствующий factual anchor (например SSH без host), pipeline fail-closed вместо подстановки `du`,
`netstat` или другой «ближайшей» команды.

## Target-Mac compile / Clippy / test repair

Post-clean `it76compile-after.md` показал, что `cargo check --workspace --all-targets --all-features`
уже проходит, а оставались Clippy warnings и один local-intent unit-test failure. Все показанные
источники исправлены:

- `nexus-git-review`: `strip_diff_prefix` принимает `&str`; timeout path переведён на `let...else`;
- `nexus-local-intent/family_router.rs`: FNV literals имеют Clippy-readable separators;
- `nexus-local-intent/compatibility.rs`: char-array split pattern;
- `IntentTipState`: `Default` derived через `#[default]`;
- `nexus-local-intent/worker.rs`: nested or-pattern;
- `nexus-intelligence/filesystem.rs`: узкий rationale-bearing allowance для независимых wire flags;
- `nexus-terminal/transcript.rs`: readable ANSI test literals и checked `usize -> u16` conversions;
- прежняя stale ссылка `IntentTipConfig.tool_rag_top_k` отсутствует во всём UI/config transport.

Падавший тест `russian_ping_and_ssh_queries_keep_their_semantic_recipe_narrow` больше не зависит от
coarse family ordering: точное действие проверяется action router / semantic candidate layer.

## `just clean` / `clean-recent` / `clean-full`

Добавлены безопасные recipes:

```text
just clean
just clean-recent
```

оба выполняют:

```text
cargo clean --workspace
```

Это предназначено для периодического сброса артефактов **workspace members Nexus**, сохраняя
скомпилированные third-party dependency artifacts, когда Cargo может их переиспользовать.

Редкий recovery recipe:

```text
just clean-full
```

выполняет обычный:

```text
cargo clean
```

По Cargo Book bare `cargo clean` удаляет полностью Cargo `target` directory; он не удаляет исходный
код, `assets`, конфигурацию или Cactus runtime/model cache вне `target`. Именно поэтому custom
`rm -rf` script здесь не используется.

Официальная документация: https://doc.rust-lang.org/cargo/commands/cargo-clean.html

## Composer double/triple click

Для native composer добавлена нормализация mouse multi-click:

- double-click — полное Unicode word selection;
- triple-click — native `SelectAll` всего composer draft.

Реализация не пишет напрямую во внутренние selection-поля `gpui-component::InputState`: она
использует public `EntityInputHandler`, `set_cursor_position` и Input actions. Word boundary
определяется через уже используемый `unicode-segmentation`, поэтому кириллица не сводится к
одному байту/символу.

## Semantic engine v2: повторный аудит и доработка

### 1. Action router вместо увеличения rules

Добавлены:

- `crates/nexus-local-intent/src/action_router.rs`;
- `assets/intent/action-router-v1.bin`;
- `assets/intent/action-router-v1.json`;
- `assets/intent/training/action-router-training.jsonl`;
- `assets/intent/eval/action-router-reviewed.jsonl`;
- `build_action_dataset.py`, `train_action_router.py`, `evaluate_action_router.py`.

Family router теперь отвечает за broad semantic neighborhood, action router — за конкретную
DevOps operation. Это соответствует цели ТЗ: hard code знает факты/инварианты, learned layers
понимают естественный язык.

Текущий action model: около **705 KiB**, без отдельного transformer runtime.

### 2. Traceroute стал отдельным semantic action

Catalog расширен до **43 recipes**. Новый `net.trace_route`:

- semantic function `net_trace_route_to_host`;
- обязательный `host_like` anchor;
- macOS/Linux renderer: `traceroute`;
- Windows renderer: `tracert`;
- confusable set включает ping, DNS, routes и SSH.

`трассировка до` без host abstains; `трассировка до 8.8.8.8` адресуется только traceroute action.

### 3. Capability cache теперь tri-state

Найден скрытый источник «правильный запрос → ничего»: пока PATH/completion capability cache ещё
не прогрет, пустой set раньше интерпретировался как «бинарник точно отсутствует».

Теперь request несёт отдельно:

```text
available_commands
command_availability_known
```

Пока cache **unknown/loading**, action не отбрасывается как невозможный. Когда cache authoritative,
отсутствующая dependency снова фильтруется. Это соответствует ТЗ: pre-model capability mask может
отсечь только действительно невозможное, а не неизвестное.

### 4. Known executable больше не убивает product-prefixed natural language

Старый boundary считал любой draft с известным первым executable shell-командой. Поэтому
`docker процессы` мог быть подавлен ещё до semantic routing.

Теперь CompletionBroker умеет распознавать известную **static invocation** по CLI spec:

```text
docker ps   -> shell authority
git status  -> shell authority
cargo check -> shell authority
```

но `docker processes` / `docker процессы` не являются известными Docker subcommands и могут
попасть в learned semantic routing. Structural operands (`-p`, path, host-like literal и т.п.)
по-прежнему сохраняют shell authority.

Как последний guard уже отрендеренная shell command не показывается как tip повторно.

### 5. Family router больше не является hard veto

Iteration 76 слишком жёстко связывал final semantic action с top-2 coarse families. Это могло
подавлять верный action внутри похожих network/process families.

Теперь:

- action router — specific semantic evidence;
- family router — advisory/high-recall evidence;
- entity/capability contracts — hard factual gate;
- Needle — single-shot final action/argument selector внутри bounded candidates;
- post-Needle validator — grounding/risk/disagreement gate;
- renderer — late OS/shell authority.

### 6. Cactus/Needle integration audit

Проверены актуальные upstream материалы:

- Needle: https://cactuscompute.com/blog/needle
- Cactus Engine FFI: https://docs.cactuscompute.com/latest/docs/cactus_engine/

Разработчики Needle описывают 26M модель как single-shot function caller и прямо характеризуют tool
calling как retrieval-and-assembly: сопоставить query с tool, извлечь arguments, вернуть JSON. Они
также рекомендуют тестировать и fine-tune на собственных tools. Это подтверждает архитектуру Nexus:
не заставлять Needle быть general DevOps LLM, а давать ему маленький качественный semantic action
neighborhood.

Production Cactus options остаются:

```text
temperature=0
top_p=0
top_k=0
min_p=0
repetition_penalty=1
force_tools=true
tool_rag_top_k=0
confidence_threshold=0
auto_handoff=false
```

`nexus_no_match` добавляется всегда. Upstream Tool RAG умеет выбирать top-k tools, но документация
не даёт Nexus contract «mandatory tool cannot be removed». Поэтому Tool RAG по-прежнему выключен:
Nexus уже сделал retrieval и обязан сохранить abstention tool.

Raw Cactus confidence не является application correctness probability; final display проходит
Nexus semantic grounding + application confidence/risk gate.

## Почему lightweight linear semantic router — осознанный выбор

Дополнительно проверены работы fastText/compact text classification. Простые subword/linear
classifiers способны быть очень быстрыми и компактными, а character n-grams особенно полезны при
морфологии, опечатках и OOV tokens. Для нашего узкого action ontology это даёт хороший intermediate
semantic layer без второй тяжёлой neural model.

References:

- https://arxiv.org/abs/1607.01759
- https://arxiv.org/abs/1612.03651

Это не означает, что Nexus использует fastText runtime. Используется собственный bounded hashed
Unicode n-gram + logistic artifact с похожими инженерными свойствами.

## Quality metrics

### Family router — advisory/high-recall holdout

| Slice | rows | top-1 | top-3 |
|---|---:|---:|---:|
| all | 139 | 0.9065 | **0.9928** |
| English | 40 | 0.9250 | **1.0000** |
| Russian | 45 | 0.9333 | **0.9778** |
| multilingual | 54 | 0.8704 | **1.0000** |

Training rows: **2464**.

### Action router — reviewed exact semantic regressions

- reviewed action-router regressions: **73**;
- top-1: **95.89%**;
- top-3: **100%**;
- critical top-1: **8/8**;
- action-router training rows: **670**.

Critical top-1 set includes the six user-reported queries plus Russian ping and local-port
inspection.

The regenerated upstream-compatible Needle seed/export dataset contains **167 rows**, including
**61 reviewed positive exact-action labels**. It remains training material, not a promoted CQ4.

Family command-regression diagnostic is 59/67 top-1, 66/67 top-3; this is intentionally not an
exact-action gate because the family layer is no longer final action authority.

## Files changed / added relative to iteration 76

### Native repair / UX

- `Justfile`
- `crates/nexus-git-review/src/lib.rs`
- `crates/nexus-intelligence/src/filesystem.rs`
- `crates/nexus-terminal/src/transcript.rs`
- `crates/nexus-ui/src/pane.rs`
- `crates/nexus-ergonomics/src/lib.rs`

### Cactus semantic engine

- `crates/nexus-local-intent/src/action_router.rs` — new
- `crates/nexus-local-intent/src/backend.rs`
- `crates/nexus-local-intent/src/catalog.rs`
- `crates/nexus-local-intent/src/compatibility.rs`
- `crates/nexus-local-intent/src/entities.rs`
- `crates/nexus-local-intent/src/family_router.rs`
- `crates/nexus-local-intent/src/lib.rs`
- `crates/nexus-local-intent/src/retrieve.rs`
- `crates/nexus-local-intent/src/validate.rs`
- `crates/nexus-local-intent/src/worker.rs`
- `crates/nexus-domain/src/config.rs`
- `config/nexus.example.toml`
- `assets/intent/command-recipes.toml`

### Training / eval

- `assets/intent/action-router-v1.bin` — new
- `assets/intent/action-router-v1.json` — new
- `assets/intent/training/action-router-training.jsonl` — new
- `assets/intent/eval/action-router-reviewed.jsonl` — new
- `assets/intent/eval/command-tip-regressions.jsonl`
- `assets/intent/training/needle-devops.jsonl`
- `tools/intent-training/build_action_dataset.py` — new
- `tools/intent-training/train_action_router.py` — new
- `tools/intent-training/evaluate_action_router.py` — new
- `tools/intent-training/evaluate_router.py`
- `tools/intent-training/README.md`

### Validation / records

- `scripts/check.sh`
- `scripts/static-validate.py`
- `scripts/validate-iteration-45.py`
- `scripts/validate-iteration-47.py`
- `scripts/validate-iteration-48.py`
- `scripts/validate-iteration-50.py`
- `scripts/validate-iteration-72.py`
- `scripts/validate-iteration-73.py`
- `scripts/validate-iteration-75.py`
- `scripts/validate-iteration-76.py`
- `scripts/validate-iteration-77.py` — new
- `.llm/project.json`
- `.llm/decisions.md`
- `CHANGELOG.md`
- `BUILD_AND_VALIDATION_NOTE.md`
- `docs/ITERATION_77_CACTUS_SEMANTIC_V2_NATIVE_REPAIR_AND_AUDIT_2026-08-09.md`
- `docs/iteration_reports/nexus-terminal-iteration-77-report.md`
- `MANIFEST.sha256` regenerated after final validation.

Historical validator changes only accept mechanisms superseded by semantic-v2; they retain the
older behavior/invariant checks. The iteration-45/47/48/50/static palette checks were also made
format-insensitive to Clippy-required underscore/leading-zero hex literals without changing the
expected RGB values.

## Validation performed in packaging environment

Passed on the final candidate tree:

```text
python3 scripts/static-validate.py                     -> passed, 486-file scan
python3 scripts/validate-iteration-58.py ... -77.py   -> all passed; iteration 77 = 20/20
python3 tools/intent-training/evaluate_router.py      -> passed
python3 tools/intent-training/evaluate_action_router.py -> passed, 73 reviewed / critical 8/8
python3 -m compileall -q scripts tools/intent-training -> passed
bash -n scripts/*.sh                                  -> passed
bash -n assets/shell-integration/nexus-bash-integration.bash -> passed
```

`bash scripts/check.sh` reaches and passes all dependency-free validators/evaluators and then exits
`127` at `cargo fmt` because this packaging host has no Cargo. This is an environment limitation,
not recorded as a native pass.

## Native checks still required

This packaging host has no `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just`, `zsh` and is not
macOS. Therefore these cannot be honestly marked passed here:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' just run
```

Do **not** run `clean-full` routinely. If incremental state looks stale, first use:

```bash
just clean
cargo check --workspace --all-targets --all-features
```

Use `just clean-full` only for rare recovery when a complete `target` rebuild is intended.

## Target-Mac manual acceptance

After native gates pass, check at least:

```text
подключись по ssh к 8.8.8.8      -> ssh 8.8.8.8
подключись по ssh                -> no tip
трассировка до 8.8.8.8           -> traceroute 8.8.8.8
трассировка до                   -> no unrelated tip
доккер процессы                  -> docker ps
docker процессы                  -> docker ps
пропингуй адрес 8.8.8.8          -> ping 8.8.8.8 (platform renderer options may differ)
кто занимает порт 8080           -> local listener inspection, never SSH
```

Also verify:

- `docker ps`, `git status`, `cargo check` stay normal shell input, not Cactus tips;
- double-click in composer selects a whole Latin/Cyrillic word;
- triple-click selects the complete composer text;
- no tip automatically submits or executes a command.

## Remaining limitations

- Production DevOps Needle CQ4 has **not** been fine-tuned/promoted from the small seed corpus.
  Upstream itself recommends fine-tuning/testing small function callers on the application's own
  tools. Promotion still requires a larger reviewed exact action+arguments corpus, upstream Needle
  fine-tune/CQ4 conversion, hash lock, and target-device accuracy/latency/RSS evaluation.
- `confidence-v1.json` remains a conservative initial application gate, not a statistically fitted
  calibration from a large real Needle trace set.
- Real GPUI multi-click behavior and the latest Rust/Clippy surface require target-Mac proof.
- Cactus runtime/Needle artifacts and their redistribution/license conditions remain outside the
  source ZIP as in prior iterations.

Because these native/target gates are unavailable here, iteration 77 remains **PARTIAL** and is not
promoted to `/workspace/projects/nexus-terminal/current`.
