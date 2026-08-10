# Nexus Terminal — Iteration 84 report

## Статус

**PARTIAL**

Приложение iteration 83 на target Mac уже запускается, а `it83run.md` позволил локализовать следующий runtime-дефект Cactus online fallback. Локальный Cactus корректно abstain-ится с `NoRecipeCandidates`, online fallback действительно выбирает настроенный OpenRouter profile, находит app-local credential, отправляет structured request и несколько раз получает `HTTP 200 OK` с непустым JSON body. Однако старый non-stream normalizer не выдаёт ни одного `TextDelta`, поэтому pane завершает turn с `response_bytes=0` и strict command parser фактически получает пустую строку.

В логе несколько успешных HTTP turns ровно упираются в старые `output_tokens=128`, а один запрос не получает response headers за старые 5 секунд. Старый trace не печатает `finish_reason`, `message.content`, reasoning-token accounting или bounded raw response JSON, поэтому нельзя ретроспективно доказать, какой именно provider response shape вызвал нулевой content. Итерация 84 устраняет наиболее вероятный output-budget/reasoning failure mode и, главное, делает следующий запуск полностью диагностируемым по всему pipeline.

Статус остаётся PARTIAL, потому что packaging environment не содержит Rust toolchain/`cargo`/`rustfmt`/`clippy` и macOS GPUI runtime. Dependency-free gates проходят, но native compilation/tests и один target-Mac `just run-ai-trace` остаются обязательными.

## Что сделано

- Исправлен специализированный OpenRouter Cactus request:
  - reasoning для one-command fallback явно отключён;
  - старый hard cap 128 tokens заменён на bounded 512–1024 tokens;
  - OpenRouter JSON Schema route требует `provider.require_parameters=true`;
  - response-header/TTFB budget увеличен до bounded 5–10 s, body deadline до 10–20 s; error wording больше не называет TTFB timeout «connection timeout».
- Сокращён и уточнён command-generation system instruction: request/platform/shell/CWD остаются structured JSON context, ответ остаётся ровно одной JSON command без prose/markdown/alternatives.
- Non-stream provider path теперь до UI фиксирует correlation-safe response shape:
  - provider response id и resolved model;
  - choice count;
  - `finish_reason` / native finish reason;
  - `message.content` kind и bytes;
  - reasoning bytes/details;
  - completion/reasoning token accounting;
  - provider choice error.
- `just run-ai-trace` теперь позволяет увидеть exact provider request JSON и bounded raw provider response JSON; authorization/API-key headers не логируются.
- Non-2xx provider body и malformed JSON body также доступны в bounded debug trace с `turn_id`.
- Structured request больше не считается успешно завершённым, если provider вернул missing/null assistant content. Вместо silent `Completed` формируется causal failure с finish/token/content diagnostics.
- OpenAI-compatible non-stream normalizer теперь поддерживает как обычный string `message.content`, так и массив text parts.
- Strict one-command parser получил детальные причины отказа: empty/invalid JSON, wrong shape/extra fields, missing/non-string/empty command, multiline/NUL, oversized command.
- Pane логирует каждый полученный `TextDelta`, accumulated response bytes, final parser result и exact parse rejection reason; waiting/success/failure UI semantics и Tab-only insertion не менялись.
- Local Cactus pipeline расширен диагностикой:
  - debug trace показывает exact request, platform, shell, CWD и capability context;
  - INFO summary показывает top gate/family/action и candidate state;
  - explicit semantic abstention branches имеют стабильные reason codes (`tip_gate_hard_reject`, `no_technical_semantic_signal`, `required_entity_missing`, `entity_or_runtime_precondition`).
- В trace mode source file/line/thread name добавлены к tracing formatter, чтобы correlating `generation`/`turn_id` было проще.
- Historical validators 81–83 сделаны forward-compatible с новым bounded Cactus contract/iteration metadata; добавлен iteration-84 source contract и wiring в стандартный check pipeline.
- Случайно обнаруженная при статическом просмотре синтаксическая опечатка в новом non-stream extraction path устранена до packaging.
- Новых crate dependencies и архитектурного provider failover не добавлено.

## Изменённые/новые файлы

- `crates/nexus-ai/src/lib.rs` → Cactus request budget/reasoning/structured routing, response diagnostics, bounded trace bodies, non-stream normalization, causal structured failures, detailed command parser и regressions.
- `crates/nexus-ui/src/pane.rs` → correlated fallback preparation, `cactus-online-v3`, TextDelta accumulation logging и detailed parser outcome.
- `crates/nexus-local-intent/src/worker.rs` → local semantic pipeline entry/debug context и richer no-candidate summary.
- `crates/nexus-local-intent/src/retrieve.rs` → stable reason codes/INFO diagnostics для explicit abstention paths.
- `crates/nexus-app/src/main.rs` → trace-only file/line/thread correlation metadata.
- `scripts/run-dev.sh` → explicit verbose Cactus/LLM trace banner/targets.
- `scripts/validate-iteration-81.py` → historical bounded-request assertion допускает актуальный contract.
- `scripts/validate-iteration-82.py` → historical prompt/time/token/version assertions допускают актуальный contract.
- `scripts/validate-iteration-83.py` → historical metadata gate сделан forward-compatible для следующей iteration lineage.
- `scripts/validate-iteration-84.py` → новый 17-check dependency-free contract для request/transport/response/parser/local-routing diagnostics.
- `scripts/check.sh` → iteration-84 validator добавлен до native Cargo gates.
- `docs/ITERATION_84_CACTUS_PROVIDER_RESPONSE_DIAGNOSTICS_2026-08-10.md` → evidence, diagnosis boundary, repair и ожидаемая trace sequence.
- `docs/IMPLEMENTATION_STATUS.md` → фактический статус target runtime repair.
- `docs/iteration_reports/nexus-terminal-iteration-84-report.md` → этот отчёт.
- `BUILD_AND_VALIDATION_NOTE.md` → target-Mac trace acceptance gate.
- `CHANGELOG.md` → `0.3.84`.
- `.llm/project.json` → iteration 84, candidate/source lineage, команды и ограничения.
- `.llm/decisions.md` → persistent decisions по reasoning/output budget/TTFB/structured-response observability.
- `MANIFEST.sha256` → пересобран после финализации repository payload.

## Архитектурные решения, важные для следующих итераций

1. **HTTP 200 не является success критерием для structured command path.** Успех — это валидный assistant content, прошедший local one-command parser и stale-generation checks.
2. **Cactus online fallback не является reasoning task.** Для OpenRouter one-command route reasoning отключается; это сокращает latency/cost и не позволяет hidden reasoning съедать command token budget.
3. **Provider-side structured output не заменяет local validation.** JSON Schema повышает надёжность, но command всё равно проходит строгий локальный parser и safety limits.
4. **OpenRouter route должен уметь параметры, от которых зависит contract.** `require_parameters=true` предпочтительнее silent parameter dropping.
5. **Timeouts называются по реальной фазе.** Hyper request future здесь охватывает путь до response headers, поэтому это TTFB/header budget, а не только TCP connect timeout.
6. **Observability делится на INFO и opt-in DEBUG.** INFO содержит safe metadata/causal outcome; exact user/provider payload и bounded raw body — только `run-ai-trace`. Credentials/Authorization не логируются.
7. **Structured missing content — ошибка, не пустой успех.** Это предотвращает ситуацию iteration 83, где transport завершён, но pane получает `Completed` с нулём байт.
8. **Automatic tips остаются local-only.** Online fallback по-прежнему вызывается только explicit `Ctrl+Y` после local abstain/unavailable; никакого фонового network generation не добавлено.
9. **Remote platform остаётся verified-only.** Classic Remote не получает guessed Linux даже ради online fallback.
10. **Transitive Rust future-compat warnings не смешиваются с этим runtime repair.** `block 0.1.6` / `proc-macro-error2 2.0.1` остаются отдельным dependency-maintenance debt.

## Проверки

| Команда | Результат | Причина / примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Полный dependency-free source validation проходит. |
| `python3 scripts/validate-iteration-84.py` | passed | `17/17 PASS`. |
| `scripts/validate-iteration-58.py` … `scripts/validate-iteration-84.py` | passed | Standard pipeline дошёл до native Cargo gate без historical regression failure. |
| `python3 tools/intent-training/evaluate_router.py` | passed | Holdout accuracy ≈ `0.8849`, top-3 ≈ `0.9928`. |
| `python3 tools/intent-training/evaluate_action_router.py` | passed | `76` reviewed rows; top-1 ≈ `0.8947`, top-3 `1.0`, critical `16/16`. |
| `python3 tools/intent-training/evaluate_tip_gate.py` | passed | `46` rows; accuracy ≈ `0.8696`, visible precision `1.0`. |
| `python3 tools/intent-training/evaluate_tip_policy.py` | passed | Reviewed visible precision `1.0`, failures `0`. |
| `python3 tools/intent-training/validate_model_bundle.py` | passed | Pre-Cactus bundle `1.095 MiB`, budget `4 MiB`. |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python tooling compiles; generated `__pycache__` removed afterwards. |
| `bash -n scripts/setup-cactus-needle.sh` | passed | Shell syntax. |
| `bash -n scripts/prepare-cactus-needle.sh` | passed | Shell syntax. |
| `bash -n scripts/run-dev.sh` | passed | Shell syntax. |
| `bash -n scripts/dev-macos.sh` | passed | Shell syntax. |
| `bash -n scripts/package-macos.sh` | passed | Shell syntax. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax. |
| TOML/JSON parse (`Cargo.toml`, `nexus-ai/Cargo.toml`, `rust-toolchain.toml`, example config, `.llm/project.json`) | passed | Config/metadata syntax valid. |
| `bash scripts/check.sh` | failed | Все dependency-free/history/router/model/iteration gates 58–84 прошли; затем `scripts/check.sh: line 37: cargo: command not found`. |
| `cargo fmt --all -- --check` | not-run | Packaging host: `cargo`/`rustfmt` отсутствуют. |
| `cargo check --workspace --all-targets --all-features` | not-run | Packaging host: `cargo`/`rustc` отсутствуют. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Packaging host: `cargo`/`clippy` отсутствуют. |
| `cargo test --workspace --all-features` | not-run | Packaging host: `cargo`/`rustc` отсутствуют. |
| `cargo build -p nexus-app --release` | not-run | Packaging host: Rust toolchain отсутствует. |
| `just run` / `just run-ai-trace` | not-run | Packaging host: `just` и macOS GPUI runtime отсутствуют. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | Packaging host: `zsh` отсутствует. |
| `sha256sum -c MANIFEST.sha256` | passed | Финальный repository integrity manifest проверен после отчёта/metadata. |
| extracted result ZIP → `sha256sum -c MANIFEST.sha256` | passed | Финальная archive round-trip integrity проверена; build/cache/generated мусор отсутствует. |

## Как собрать / запустить / проверить вручную

Из корня iteration-84 repository на target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

Затем один обычный запуск:

```bash
just run
```

И для воспроизведения Cactus provider pipeline:

```bash
just run-ai-trace
```

### Минимальная acceptance именно для iteration 84

1. В AI settings выбран Cactus provider и API key уже сохранён.
2. В пустом/обычном Native Prompt написать natural-language запрос, для которого local recipes нет, и нажать `Ctrl+Y`.
3. Tip показывает `Cactusing...`, затем либо одну runnable command, либо понятный failure state.
4. В trace для одного `turn_id` должны последовательно присутствовать:
   - local request/routing или explicit abstain reason;
   - `prepared Cactus online fallback request` с platform/shell/CWD/model/token budget;
   - provider request с `response_format_type=json_schema`, `require_parameters=true`, `reasoning_enabled=Some(false)`;
   - HTTP status/headers/body timing;
   - `AI provider non-stream response shape decoded` с `finish_reason`, `content_kind`, `content_bytes`, token/reasoning accounting;
   - `AI provider assistant content extracted`;
   - pane TextDelta accumulation;
   - provider completion и successful strict parser outcome.
5. Если результата нет, сохранить bounded `nexus::ai_payload` response JSON из этого же `turn_id`: новый trace должен уже показывать точную причину — timeout/HTTP/provider error/null content/token limit/malformed JSON/parser rejection.
6. Убедиться, что API key/Authorization header отсутствуют в trace.

Полный repository check:

```bash
bash scripts/check.sh
```

Future-compatibility inventory после native build:

```bash
cargo report future-incompatibilities --id 1
```

Если Cargo выдаст другой report id, использовать актуальный id.

## Известные ограничения

- Packaging environment не может доказать native Rust compilation/Clippy/tests; target Mac остаётся обязательным gate.
- Старый `it83run.md` не содержит raw 200-response JSON и finish/reasoning details. Поэтому предположение, что 128-token cap был съеден reasoning/output budget, очень хорошо согласуется с observed token accounting, но окончательно подтверждается только новым trace.
- Отключение reasoning и larger bounded budget устраняют известный вероятный failure mode, но provider всё ещё может вернуть policy refusal, malformed compatible response или timeout; теперь эти случаи должны быть различимы в логах.
- Один target request в `it83run.md` не получил headers за старые 5 s; новый 10 s TTFB budget уменьшает ложные timeout на routed provider, но не делает external service бесконечно ожидаемым.
- Transitive future-incompat warnings `block 0.1.6` и `proc-macro-error2 2.0.1` не исправлялись в этой итерации.
- `current` не продвигается, пока target native gates не прошли успешно.

## Что важно для следующей итерации

- Прислать полный вывод четырёх native gates iteration 84, даже если один обнаружит compile/Clippy/test error.
- После успешного запуска приложить `just run-ai-trace` для **одного-двух** конкретных `Ctrl+Y` запросов. Самые важные строки — один и тот же `turn_id` от preparation до response-shape/parser outcome.
- Если `content_kind=null/missing`, сохранить `finish_reason`, `completion_tokens`, `reasoning_tokens`, `resolved_model` и bounded raw response JSON — теперь это штатно логируется.
- Если provider возвращает command, отдельно проверить, что Tip показывает именно эту command и `Tab` только вставляет её, не исполняя.
- Не расширять fallback на automatic requests и не добавлять provider failover без отдельного product/security решения.
