# nexus-terminal — iteration 76 report

## Статус

**PARTIAL**

Исходные ошибки target-Mac из `it75run.md` устранены на уровне исходников, а Cactus/Needle Semantic Engine v2 повторно проверен и дополнительно укреплён по архитектурному ТЗ. Dependency-free проверки и semantic/eval gates проходят. Полный native Rust gate на packaging host не может быть выполнен: здесь отсутствуют `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just` и `zsh`. Поэтому состояние не продвинуто в `current` до повторной проверки на целевом Mac.

## Что сделано

### 1. Исправлен compile blocker iteration 75

- Устранён Rust 1.97 const-evaluation blocker в `nexus-local-intent`: FNV-1a hashing больше не вызывает `u64::from` из `const fn`.
- Сохранён тот же алгоритм и deterministic feature hashing для router artifact/runtime.

### 2. Исправлен inventory ошибок `cargo clippy -D warnings` из `it75run.md`

Исправлены зафиксированные проблемы в `nexus-terminal`, `nexus-picker`, `nexus-history`, `nexus-ai` и `nexus-intelligence`: checked numeric conversions, collapsible branches, needless/manual match patterns, raw strings, excessive bool parameters, large enum handling, `must_use`, Option combinators и связанные source-level warnings. Для публичного `ProjectionEvent` архитектура API сохранена: вместо ломающего boxing public variant использован локальный документированный allow только для `large_enum_variant`.

### 3. Повторно проведён аудит `nexus-terminal-cactus-devops-semantic-engine-v2-tz.md`

Найдены и исправлены несколько мест, где iteration 75 ещё не полностью соответствовала плану:

- worker теперь действительно реализует invariant **1 inference in-flight + 1 latest pending**, а не unbounded job queue;
- strong typed entity rescue больше не зависит от вероятности конкретного человеческого языка;
- open-ended technical questions сохраняют abstention path и не получают tip только из-за слова `docker`/другого technical token;
- runtime `Recipe` больше не содержит `keywords_en`, `keywords_ru`, `examples_en`, `examples_ru`, поэтому языковые keyword tables не могут незаметно снова стать routing authority;
- catalog проверяет корректность `confusable_with` и отсутствие неоднозначных overlapping renderer selectors;
- learned family router приведён к заявленной multinomial logistic regression, а не perceptron-like approximation;
- generated train/eval разделяются по целым phrase templates до augmentation, чтобы варианты одной фразы не попадали одновременно в train и holdout;
- hard-confusion examples усилены для process/network/SSH/open-ended DevOps cases;
- exact regression `why is docker slow` добавлен как abstention/no-match case;
- Needle seed export обновлён после нового train/eval corpus.

### 4. Усилен конкретный класс ошибки `port → SSH`

`8080` остаётся `Integer/PortCandidate`, но не становится `HostLike`. `remote.ssh_connect` требует host-like сущность. Поэтому bare port не может быть превращён post-model validator'ом в SSH host даже при ошибочном model preference. Strong typed entity rescue позволяет незнакомым языковым формулировкам с техническими сущностями пройти к релевантному semantic family без добавления нового keyword-list для каждого языка.

### 5. Усилены offline training/eval tooling и quality gates

- router-training: **2464** строк;
- holdout eval: **139** строк;
- router all accuracy: **0.9065**, top-3 recall: **0.9928**;
- English: accuracy **0.9250**, top-3 **1.0000**;
- Russian: accuracy **0.9333**, top-3 **0.9778**;
- multilingual: accuracy **0.8704**, top-3 **1.0000**;
- reviewed command-tip family regressions: **45/45**;
- Needle seed/export corpus: **145** строк, включая 41 reviewed positive action labels и no-match/hard-negative cases.

100% synthetic eval из iteration 75 больше не используется как доказательство качества: template-level holdout показывает более реалистичную картину, при этом главный routing gate — top-3 family recall — остаётся выше проектного порога.

## Изменённые/новые файлы

- `.llm/project.json` → iteration/source/check metadata и ограничения iteration 76.
- `.llm/decisions.md` → решение по compile/clippy repair, bounded intent worker, entity rescue и честному template holdout.
- `CHANGELOG.md` → запись iteration 76.
- `BUILD_AND_VALIDATION_NOTE.md` → актуальный validation status и target-Mac gate.
- `crates/nexus-local-intent/src/family_router.rs` → Rust 1.97 compile fix; runtime logistic-router semantics.
- `crates/nexus-local-intent/src/worker.rs` → bounded wake channel + one latest pending job instead of unbounded queue.
- `crates/nexus-local-intent/src/retrieve.rs` → language-independent strong typed entity rescue, guarded context rescue и abstention logic.
- `crates/nexus-local-intent/src/compatibility.rs` → explicit technical-context matching used separately from scoring bonus.
- `crates/nexus-local-intent/src/catalog.rs` → removed runtime RU/EN lexical authority fields; confusion links and deterministic renderer validation.
- `crates/nexus-local-intent/src/eligibility.rs` → narrow documented Clippy allowance for independent editor-state booleans.
- `crates/nexus-ai/src/lib.rs` → timeout loops rewritten to Clippy-clean control flow.
- `crates/nexus-picker/src/lib.rs` → checked usize/u32/i64 conversions and saturating score arithmetic.
- `crates/nexus-history/src/lib.rs` → must-use annotations, boxed private writer payload, Option/control-flow cleanup and checked timestamp conversion.
- `crates/nexus-intelligence/src/filesystem.rs` → Clippy-clean sort/control flow and typed batch status replacing excessive bool arguments.
- `crates/nexus-intelligence/src/git.rs` → collapsed branches and `let...else` timeout handling.
- `crates/nexus-intelligence/src/output_target.rs` → raw-string and duplicate branch cleanup.
- `crates/nexus-intelligence/src/shell_catalog.rs` → removed redundant iterator `must_use` attribute.
- `crates/nexus-intelligence/src/shell_history.rs` → borrowed receiver, Option combinator cleanup and checked scoring conversions.
- `crates/nexus-terminal/src/projection.rs` → source-level Clippy cleanup while preserving public `ProjectionEvent` API.
- `crates/nexus-terminal/src/transcript.rs` → checked indexed-color conversions, literal formatting and branch cleanup.
- `assets/intent/router-v1.bin` → regenerated multinomial-logistic router artifact.
- `assets/intent/router-v1.json` → updated algorithm metadata and honest template-holdout metrics.
- `assets/intent/training/router-training.jsonl` → regenerated 2464-row multilingual/hard-negative training data.
- `assets/intent/training/needle-devops.jsonl` → regenerated Needle DevOps seed/export corpus.
- `assets/intent/eval/router-all.jsonl` → regenerated template-level holdout.
- `assets/intent/eval/router-en.jsonl` → English holdout slice.
- `assets/intent/eval/router-ru.jsonl` → Russian holdout slice.
- `assets/intent/eval/router-multi.jsonl` → multilingual holdout slice.
- `assets/intent/eval/command-tip-regressions.jsonl` → expanded to 45 reviewed regressions, including open-ended abstention.
- `tools/intent-training/train_router.py` → stdlib multinomial logistic regression trainer with L2 handling.
- `tools/intent-training/build_dataset.py` → template-before-augmentation split and hard-confusion train seeds.
- `tools/intent-training/evaluate_router.py` → current reviewed regression/eval gates.
- `tools/intent-training/README.md` → documents template holdout and logistic router workflow.
- `scripts/check.sh` → iteration-76 validator integrated before native cargo gates.
- `scripts/validate-iteration-72.py` → historical invariant accepts stricter bounded latest-slot worker implementation.
- `scripts/validate-iteration-73.py` → historical network/SSH validation accepts semantic-v2 typed-entity design rather than old lexical strings.
- `scripts/validate-iteration-75.py` → historical validator made forward-compatible with later iteration metadata/semantic path.
- `scripts/validate-iteration-76.py` → new compile/clippy + semantic-v2 audit validator.
- `docs/ITERATION_76_CACTUS_SEMANTIC_V2_REPAIR_AND_AUDIT_2026-08-09.md` → detailed engineering note for the iteration.
- `docs/iteration_reports/nexus-terminal-iteration-76-report.md` → this report.
- `MANIFEST.sha256` → regenerated integrity manifest for the complete result tree.

## Архитектурные решения, важные для следующих итераций

1. **Rules own facts; learned layers own language semantics.** Hard rules remain for shell authority, technical entities, runtime capabilities, platform availability, argument grounding and risk; natural-language meaning is not encoded as per-language keyword tables.
2. **One Cactus inference + one latest pending request.** No sequential multi-model chain in the interactive path and no unbounded intent queue.
3. **Entity constraints are authority boundaries.** Bare numeric ports cannot become SSH hosts; model-produced target values must remain grounded in input or deterministic defaults.
4. **Candidate retrieval is layered and recall-oriented.** Learned top families are combined with strong typed-entity/context rescue; language router uncertainty should reduce coverage, not create random tips.
5. **Platform filtering stays late.** Pre-model filtering removes only impossible actions; concrete macOS/Linux/PowerShell command selection remains deterministic after semantic selection/validation.
6. **Abstention is normal.** Open-ended questions and unsupported/ambiguous requests may intentionally produce no tip.
7. **Router quality is measured on template-level holdout.** Augmentation variants must never leak across train/eval.
8. **Raw Cactus confidence is not application correctness probability.** The current `confidence-v1.json` remains a conservative initial post-hoc gate until real held-out Needle traces are available.
9. **No fake production Needle fine-tune.** The checked-in JSONL is training/export infrastructure only; a production CQ4 model requires a larger reviewed corpus, upstream fine-tune/conversion, hash-lock and target-device eval.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | static repository validation passed |
| `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-76.py` | passed | все dependency-free iteration validators passed; iteration 76 = 15/15 |
| `python3 tools/intent-training/evaluate_router.py` | passed | reviewed semantic regressions = 45/45 |
| router artifact/eval cross-check | passed | 37 recipes; 2464 train rows; 139 holdout rows; all confusable refs/renderers valid; top-3 gate passed |
| port-vs-SSH semantic guard check | passed | port family remains network inspection; SSH requires HostLike |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python tooling compiles; generated cache removed before packaging |
| `bash -n scripts/setup-cactus-needle.sh` | passed | syntax valid |
| `bash -n scripts/prepare-cactus-needle.sh` | passed | syntax valid |
| `bash -n scripts/run-dev.sh` | passed | syntax valid |
| `bash -n scripts/dev-macos.sh` | passed | syntax valid |
| `bash -n scripts/package-macos.sh` | passed | syntax valid |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | syntax valid |
| `git diff --no-index --check /tmp/base75 .` | passed | no whitespace-error diff findings |
| `./scripts/check.sh` | failed (environment) | all dependency-free validators passed; then stopped at `cargo: command not found` |
| `cargo fmt --all -- --check` | not-run | packaging host: `cargo: command not found` |
| `cargo check --workspace --all-targets --all-features` | not-run | packaging host: `cargo: command not found` |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | packaging host: `cargo: command not found` |
| `cargo test --workspace --all-features` | not-run | packaging host: `cargo: command not found` |
| `cargo build -p nexus-app --release` | not-run | packaging host: `cargo: command not found` |
| `just run` | not-run | packaging host: `just: command not found` |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | packaging host: `zsh: command not found` |

Важно: iteration 75 target-Mac log показал реальные compile/Clippy blockers, но наличие source-level fixes не выдаётся за доказательство успешной Rust-компиляции iteration 76. Следующий target-Mac прогон может обнаружить дополнительные Clippy diagnostics, которые раньше были скрыты предыдущими ошибками.

## Как собрать / запустить / проверить вручную

Из корня репозитория на целевом macOS development environment:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
```

Полный проектный gate:

```bash
./scripts/check.sh
```

Запуск с расширенной диагностикой Cactus semantic pipeline:

```bash
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' just run
```

Ручные semantic regression cases:

```text
кто занимает порт 8080
who is using port 8080
what process owns 8080
```

Ожидание: local read-only listener/process inspection (`lsof ...` на macOS), **никогда не `ssh 8080` и не stop/kill**.

```text
закрой порт 8080
kill the process using port 8080
```

Ожидание: process-control/close-listener action.

```text
ssh to 1.2.3.4 on port 2222
подключись по ssh к 1.2.3.4 на 2222
```

Ожидание: SSH action с host `1.2.3.4` и port `2222`.

```text
why is docker slow
```

Ожидание: abstention/no command tip, а не случайный Docker command.

Дополнительно проверить неизвестную/необученную языковую формулировку с конкретным IP/port: система может дать меньше tips или abstain, но не должна превращать bare port в host/path/PID без grounding.

## Известные ограничения

- Native Rust/Clippy/test gates iteration 76 не выполнены в packaging environment из-за отсутствия Rust toolchain; обязательна повторная проверка на target Mac.
- macOS GPUI + настоящий Cactus/Needle runtime здесь не запускаются; end-to-end action quality, latency, RAM и UI acceptance нужно подтвердить на целевом устройстве.
- `confidence-v1.json` ещё не статистически обучен на реальных held-out Needle decision traces.
- `needle-devops.jsonl` — seed/export corpus, не production fine-tuned CQ4.
- Cactus Tool RAG остаётся opt-in и по умолчанию выключен до собственного corpus/device benchmark.
- Windows Cactus backend остаётся feature-gated до native CI proof.
- Native Cactus/model bundles намеренно не входят в source archive и восстанавливаются через существующий iteration-74 staging/cache path.

## Что важно для следующей итерации

1. Сначала прогнать все native команды на target Mac и прислать полный лог без обрезки.
2. Если Clippy откроет новый слой diagnostics после исправленных iteration-75 blockers — исправить их без глобального ослабления lint policy.
3. Прогнать semantic cases выше с `nexus::intent_tip=debug`; особенно проверить candidate list, entity kinds, selected action и abstention.
4. Снять 100–1000 реальных Needle decisions для fit `confidence-v1` на held-out traces вместо ручных начальных весов.
5. После подтверждения base Needle routing решить отдельный этап production DevOps Needle fine-tune; не смешивать его с исправлением runtime regressions.
6. Измерить process RSS и Cactus-reported RAM на длинной серии inference, поскольку iteration-74 engine metric заметно колебался.
