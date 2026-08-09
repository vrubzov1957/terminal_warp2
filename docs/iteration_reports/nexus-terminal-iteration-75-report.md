# nexus-terminal — iteration 75 report

## Статус: PARTIAL

Runtime-архитектура `nexus-terminal-cactus-devops-semantic-engine-v2-tz.md` реализована: command-tip больше не маршрутизируется RU/EN keyword-правилами, введены language-neutral technical entities, learned multilingual family router, platform/capability possibility mask, bounded semantic neighborhood, `nexus_no_match`, один Cactus/Needle function-call, semantic/argument grounding, application-level confidence/risk gate и поздний deterministic platform renderer.

Статус остаётся `PARTIAL`, потому что на текущем packaging host отсутствуют Rust toolchain/zsh и macOS runtime, поэтому обязательные `cargo fmt/check/clippy/test/build` и реальный GPUI/Cactus target-Mac прогон iteration 75 здесь выполнить невозможно. Кроме того, ТЗ корректно отделяет promotion собственно fine-tuned Needle weights: подготовлен безопасный reviewed action-level seed/export pipeline, но production DevOps CQ4 нельзя честно выпускать без существенно большего review-корпуса, upstream fine-tune/conversion и target-Mac eval.

## Источник итерации

- Рабочая база: `iteration-74-work`; пользователь после target-Mac `just run` явно подтвердил, что iteration 74 работает.
- Историческая линия: `archive_v72.zip` → iterations 73/74.
- ТЗ: `nexus-terminal-cactus-devops-semantic-engine-v2-tz.md`, SHA-256 `6ae8a3b6bd51380acc173a4690971ccbe0481a6ec18bd2eb6bdef298dcb67bea`.
- Runtime evidence: `it74log.md`, SHA-256 `ce2bd3e10cf21519b6b6aa4c25d88fc5cb92f0bb58f0d50d17da7c02f34938ba`.
- `current` продвинут только до принятого пользователем iteration 74; iteration 75 остаётся отдельным candidate до target-Mac проверки.

## Что сделано

### 1. Убран language-keyword authority из production routing

- Старый `natural_intent_score`/RU-EN imperative dictionary больше не определяет, какие actions увидит Cactus.
- Eligibility оставляет только structural shell/natural-language boundary и существующие hard gates: known command, shell syntax, private/remote/IME/paste/modal/ghost ownership и размеры input.
- Legacy `keywords_en/keywords_ru/examples_*` сохранены в старых catalog entries только как migration/readability metadata; v2 retriever их не читает.

### 2. Language-neutral technical entity layer

Добавлен typed extractor для integer/host-like/IP/dotted-numeric-host/URL/path/file/dimensions/duration/quoted/env сущностей и technical product tokens.

Критический invariant:

- bare `8080` = integer, не host;
- `remote.ssh_connect` требует `host_like`;
- `net.find_port`/`net.close_port` используют integer;
- `8.8.8` остаётся `DottedNumericHost`, поэтому неполный dotted host не ломается грубым IPv4-фильтром.

Это устраняет класс ошибки `кто занимает порт 8080` → `ssh 8080` без русскоязычного special-case.

### 3. Learned multilingual family router

Добавлен компактный offline artifact `router-v1.bin` и Rust loader/ranker:

- Unicode NFKC;
- hashed Unicode char 3–5-grams + token features;
- linear family logits + softmax;
- router выбирает только semantic neighborhood, не final action/command;
- top families объединяются с bounded entity/context rescue, затем максимум 8 actions.

Reproducible developer tooling создаёт 2,454 multilingual training rows и held-out EN/RU/multilingual slices. Shipped read-only evaluator проходит 44/44 reviewed family regressions после добавления SSH-port case.

### 4. Semantic action catalog вместо platform command intent

Catalog расширен с 26 до 37 first-party actions и получил:

- `family`;
- контрастное `semantic_tool_name`;
- `required_anchors`;
- `confusable_with`;
- semantic descriptions с operation/object/side-effect distinctions;
- runtime platform/dependency renderer availability.

Добавлены безопасные/read-oriented DevOps actions: network interfaces/routes, memory/process inspection, free space/tail, Git branch, Docker inspect, system logs, service status/logs там, где renderer действительно определён.

Mutating Docker/service actions намеренно не добавлялись до action-level Needle quality proof.

### 5. SSH semantic contract усилен

- SSH требует host-like target и больше не принимает bare numeric port как host.
- Добавлен optional typed SSH port.
- `argv` renderer получил generic optional-argument groups, поэтому `host + port` остаётся одним semantic action и рендерится как `ssh -p <port> <host>` без platform intent в модели.

### 6. Cactus получает правильный bounded tool surface

- Needle получает raw query и только v2 semantic action schemas, surviving factual/context filters.
- В каждый request добавляется internal `nexus_no_match`.
- `force_tools=true` сохраняет constrained call format, но модель теперь может корректно abstain.
- Cloud handoff остаётся `false`.
- Cactus Tool RAG подключён как hidden experiment `tool_rag_top_k`, default `0`, clamp `0..4`; release-critical default не менялся без eval.
- По-прежнему ровно один Needle inference на tip; второй sequential model pass не добавлен.

### 7. Post-model semantic/grounding validation

После function-call проверяются:

- tool принадлежит bounded candidate set;
- typed args/ranges;
- required entity anchors;
- required-slot coverage;
- argument grounding against original draft;
- no hallucinated host/PID/path/URL authority;
- process-control action совпадает с primary learned family;
- renderer/dependency/platform availability;
- command escaping/size/control-character bounds.

Safe deterministic output defaults (уже существовавшие media extension derivations) остаются Nexus-owned, не model-owned.

### 8. Application-level confidence и selective prediction

Raw Cactus `confidence` больше не является display authority. Добавлен post-hoc confidence layer, который использует:

- family-router probability;
- router margin;
- family agreement;
- required-slot coverage;
- grounding ratio;
- Needle confidence.

Есть отдельные thresholds для `read_only`, `local_write`, `process_control`, `network_request`. `confidence-v1.json` — conservative initial gate; tooling для fit по real held-out Needle observations подготовлен, но artifact нельзя называть production-calibrated до реального eval.

### 9. Offline multilingual data/training/eval pipeline

Добавлен `tools/intent-training/` без runtime Python dependency:

- deterministic multilingual family dataset generation;
- router training;
- shipped-router read-only evaluation;
- reviewed action-level Needle JSONL export;
- post-hoc confidence calibration.

`needle-devops.jsonl` теперь содержит reviewed positive action/typed-argument seed rows из end-to-end corpus плюс safe `nexus_no_match` negatives. Coarse family labels никогда не превращаются в придуманный final action.

Production Needle fine-tune остаётся gated на расширение reviewed action-level corpus примерно до исследовательской цели 8k–15k, upstream training/conversion и target-Mac quality/performance acceptance.

### 10. Performance/terminal ownership не переписан

Не изменены release invariants:

- `TIMELINE_OUTPUT_CHUNK_LINES = 24`;
- `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`;
- GPUI `ListState` остаётся единственным scroll model;
- iteration-69 repaint coalescing сохранён;
- history ghost/Right Arrow, Cactus Tab/Escape ownership и single-worker lifecycle сохранены.

## Изменённые/новые файлы

- `.llm/project.json` → iteration/source/candidate/test/limitation metadata 75.
- `.llm/decisions.md` → архитектурные инварианты semantic engine v2.
- `CHANGELOG.md` → release entry `0.3.75`.
- `BUILD_AND_VALIDATION_NOTE.md` → validation/runtime limitations iteration 75.
- `assets/intent/command-recipes.toml` → semantic ontology, anchors, tool names/descriptions, expanded DevOps actions, optional SSH port.
- `assets/intent/router-v1.bin` → compact learned family-router artifact.
- `assets/intent/router-v1.json` → router metadata/eval metrics.
- `assets/intent/confidence-v1.json` → initial application confidence model/risk thresholds.
- `assets/intent/training/router-training.jsonl` → multilingual family training corpus.
- `assets/intent/training/needle-devops.jsonl` → reviewed action-level Needle fine-tune seed + no-match negatives.
- `assets/intent/eval/router-{all,en,ru,multi}.jsonl` → held-out router slices.
- `assets/intent/eval/command-tip-regressions.jsonl` → reviewed end-to-end action/family/argument regression corpus.
- `config/nexus.example.toml` → hidden experimental `tool_rag_top_k = 0`.
- `crates/nexus-domain/src/config.rs` → bounded Tool RAG setting.
- `crates/nexus-local-intent/Cargo.toml` → existing workspace `unicode-normalization` dependency.
- `crates/nexus-local-intent/src/lib.rs` → v2 modules/request field exports.
- `crates/nexus-local-intent/src/eligibility.rs` → structural eligibility; no runtime language imperative dictionary.
- `crates/nexus-local-intent/src/entities.rs` → new technical entity extractor/grounding.
- `crates/nexus-local-intent/src/family_router.rs` → new compact learned router loader/inference.
- `crates/nexus-local-intent/src/compatibility.rs` → runtime/entity compatibility and semantic consistency.
- `crates/nexus-local-intent/src/confidence.rs` → application confidence/risk gate.
- `crates/nexus-local-intent/src/catalog.rs` → semantic fields/schema, optional argv groups and validation.
- `crates/nexus-local-intent/src/retrieve.rs` → learned family + entity/context candidate selection replacing lexical keyword scoring.
- `crates/nexus-local-intent/src/backend.rs` → semantic tool names, `nexus_no_match`, Tool RAG option, local-only Cactus contract.
- `crates/nexus-local-intent/src/worker.rs` → end-to-end v2 selection/grounding/calibrated display decision.
- `crates/nexus-local-intent/src/render.rs` → optional typed argv groups; deterministic renderer remains authoritative.
- `crates/nexus-ui/src/pane.rs` → forwards bounded Tool RAG option only; no terminal rendering architecture rewrite.
- `tools/intent-training/*` → offline dataset/router/Needle-export/calibration/eval tooling.
- `docs/NEXUS_CACTUS_DEVOPS_SEMANTIC_ENGINE_V2_TZ.md` → source specification copied into repo.
- `docs/ITERATION_75_CACTUS_DEVOPS_SEMANTIC_ENGINE_V2_2026-08-09.md` → implementation architecture note.
- `scripts/validate-iteration-75.py` → iteration-75 dependency-free release contracts.
- `scripts/check.sh` → iteration-75 validator/router eval wiring.
- `scripts/validate-iteration-72.py`, `scripts/validate-iteration-73.py`, `scripts/validate-iteration-74.py` → historical validators made future-iteration compatible where iteration 75 legitimately supersedes exact catalog/metadata assumptions; their original behavioral contracts remain asserted.
- `docs/iteration_reports/nexus-terminal-iteration-75-report.md` → this report.

## Архитектурные решения, важные для следующих итераций

1. Rules own facts/invariants; learned models own semantic interpretation.
2. Final shell text is never generated authoritatively by Needle.
3. Human languages enter through data/eval, not copied runtime keyword branches.
4. Entity grounding is an authority boundary, not only a ranking hint.
5. Platform-specific command choice happens after semantic action selection; pre-model platform logic may only remove impossible actions.
6. `nexus_no_match` is a normal successful abstention.
7. Cactus raw confidence is not application correctness probability.
8. One command tip = at most one Needle inference.
9. Tool RAG remains experimental/off until measured.
10. Mutating action coverage grows only after confusable-pair action-level eval proves precision.
11. A fine-tuned Needle model revision cannot replace the current lock without reviewed action labels, conversion/hash pin and target-Mac eval.

## Проверки

- `python3 scripts/static-validate.py` → **passed** (`529 files`).
- `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-75.py` → **passed**; iteration 75 = `16/16`.
- `python3 tools/intent-training/build_dataset.py` → **passed** (`2454` router training rows, `202` held-out router rows).
- `python3 tools/intent-training/train_router.py` → **passed**; synthetic held-out all/en/ru/multi top-1 and top-3 = `1.0` on the generated slices.
- `python3 tools/intent-training/evaluate_router.py` → **passed** (`44/44` reviewed family regressions).
- `python3 tools/intent-training/export_needle_dataset.py` → **passed** (`116` seed rows; `41` reviewed positive action labels + no-match data).
- `python3 -m compileall -q scripts tools/intent-training` → **passed**; generated `__pycache__` removed before packaging.
- `bash -n scripts/setup-cactus-needle.sh` → **passed**.
- `bash -n scripts/prepare-cactus-needle.sh` → **passed**.
- `bash -n scripts/run-dev.sh` → **passed**.
- `bash -n scripts/dev-macos.sh` → **passed**.
- `bash -n scripts/package-macos.sh` → **passed**.
- `bash -n assets/shell-integration/nexus-bash-integration.bash` → **passed**.
- `cargo fmt --all -- --check` → **not-run**: `cargo/rustfmt` absent on packaging host.
- `cargo check --workspace --all-targets --all-features` → **not-run**: `cargo/rustc` absent.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` → **not-run**: `cargo/clippy-driver` absent.
- `cargo test --workspace --all-features` → **not-run**: `cargo/rustc` absent.
- `cargo build -p nexus-app --release` → **not-run**: `cargo/rustc` absent.
- `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` → **not-run**: `zsh` absent.
- `just run` / real GPUI+Cactus iteration-75 target-Mac behavior → **not-run on this host**: Linux packaging environment, no Rust/macOS runtime.

## Как собрать / запустить / проверить вручную

На target Mac из корня iteration-75 source:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
python3 scripts/static-validate.py
python3 scripts/validate-iteration-75.py
python3 tools/intent-training/evaluate_router.py
just run
```

Если prepared Cactus cache ещё не существует, используется прежний explicit-license setup flow:

```bash
NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh
just run
```

Для quality smoke вручную проверить как минимум:

```text
кто занимает порт 8080       → port/process inspection, никогда SSH/stop
what is using 8080?          → port/process inspection
закрой порт 8080             → process-control close-port tip
ssh to 1.2.3.4               → SSH
ssh to 1.2.3.4 on port 2222  → SSH with -p 2222
пропингуй 8.8.8              → ping
why is docker slow?          → no tip / no-match
```

Tab по-прежнему только вставляет tip; Enter отдельно запускает команду; Escape dismisses tip до следующего фактического изменения draft.

## Известные ограничения

- Native Rust compile/clippy/test не подтверждены в текущем packaging environment.
- Real Cactus semantic accuracy/latency/RSS iteration 75 не измерены на target Mac; iteration-74 supplied log остаётся только baseline runtime evidence.
- `confidence-v1.json` — initial conservative gate, не real-observation calibrated artifact.
- Checked-in Needle training JSONL — seed, не достаточный production fine-tune corpus.
- Pinned CQ4 Needle model в `third_party/cactus/LOCK.toml` намеренно не заменён без validated fine-tune/conversion/hash.
- Tool RAG disabled by default.
- Windows Cactus native backend остаётся feature-gated как и раньше.
- Native Cactus/Needle binaries/model bundle не входят в source ZIP; durable prepared cache/staging workflow iteration 74 сохраняется.

## Что важно для следующей итерации

1. На target Mac первым делом прогнать fmt/check/clippy/test и исправить любые compiler/lint findings iteration 75.
2. Снять real decision traces для reviewed action corpus: candidate families/actions, Needle action/arguments/confidence, semantic validation, final correctness.
3. Fit `confidence-v1` только после достаточного held-out observation set и сравнить precision/coverage по risk class.
4. Расширить reviewed action-level corpus к 8k–15k с hard-negative pairs и tool-order randomization; затем выполнить официальный pinned Needle fine-tune, CQ4 conversion, hash lock и target-device eval.
5. A/B проверить `tool_rag_top_k=0/3/4` на том же corpus; default менять только по precision/latency evidence.
6. При росте catalog сохранять semantic ontology и late renderer; не возвращаться к language keyword branches.
