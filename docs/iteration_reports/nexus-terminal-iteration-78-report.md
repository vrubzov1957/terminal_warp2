# Nexus Terminal — iteration 78 report

**Статус:** PARTIAL
**Дата:** 2026-08-09
**Source of truth:** `nexus-terminal-iteration-77-result.zip` + target-Mac `it77compile.md` + `nexus-terminal-cactus-devops-semantic-engine-v2-tz.md`
**Candidate:** `/workspace/projects/nexus-terminal/iteration-78-work`

## Итог

Iteration 78 устраняет весь известный compile/Clippy inventory из `it77compile.md` и одновременно
делает Cactus command-tip UX более консервативным: обычный ввод теперь рассматривается как
**selective prediction**, где отсутствие tip лучше ошибочной команды. Для намеренного запроса у
пользователя есть отдельный explicit path — `Cmd+Enter` на macOS и `Ctrl+Enter` на остальных
desktop targets. Explicit path даёт Cactus более широкий, но всё ещё bounded semantic набор и не
разрешает модели придумывать hostname/path/PID/port либо обходить risk/platform validation.

Отдельно перепроверена Enhanced SSH модель контекста. Tip больше не должен выбирать renderer по ОС
локального Nexus-процесса. Если Nexus запущен на macOS, а Enhanced SSH session сообщает verified
`platform=debian` и `shell=bash`, semantic action рендерится как Linux/Bash. Локальный macOS PATH
не используется как доказательство наличия/отсутствия команды на удалённом сервере.

## Исправления target-Mac `it77compile.md`

### Compile blocker

Убран отсутствующий в `gpui-component 0.5.1` import:

```text
gpui_component::input::SelectRight
```

Double-click normalization теперь использует публичный `SelectToNextWordEnd`; triple-click —
публичный `SelectAll`. Прямого доступа к private selection state InputState нет.

### Clippy inventory

Исправлены показанные target-Mac warnings:

- `nexus-session/bootstrap.rs`: needless raw-string hashes; `map(...).unwrap_or_else(...)` →
  `map_or_else`;
- `nexus-session/integration.rs`: `map_or_else` и char-array patterns для CR/LF trim;
- `nexus-session/io.rs`: receive path через `let...else`, redundant `continue` удалён;
- `nexus-session/profile.rs`: `Duration::from_secs(1)`;
- `nexus-session/session.rs`: bounded numeric conversion вместо precision-loss cast, command APIs
  принимают `&str`, `SessionCommand` больше не передаётся лишним ownership, unit pattern explicit,
  одинаковые break-arms объединены, exit code использует `cast_signed()`;
- `nexus-testkit`: modern inline `format!` arguments;
- `nexus-local-intent/entities.rs`: `#[must_use]` на query method;
- `nexus-local-intent/retrieve.rs`: non-minimal boolean expression упрощён;
- `nexus-local-intent/validate.rs`: expensive default clone в optional path derivation переведён
  на `map_or_else` заранее, чтобы не открыть следующий `-D warnings` blocker.

В исходниках не добавлялся workspace-wide `allow` для этих предупреждений.

## Automatic Cactus vs explicit Cactus

### Automatic

Automatic tip запускается только после реального изменения draft и проходит строгий pre-Cactus
selective gate:

1. structural NL eligibility;
2. exact Action Router + advisory Family Router;
3. required technical entities;
4. target platform/shell renderer existence;
5. capability state, если оно достоверно известно;
6. risk-specific probability + margin thresholds;
7. только после этого — один bounded Needle function-call.

Это специально уменьшает coverage. На текущем reviewed action corpus policy evaluator показывает:

```text
visible-tip precision = 1.0000
reviewed automatic coverage ≈ 0.4938
```

То есть примерно половина reviewed фраз автоматически ничего не показывает — это ожидаемый UX,
пока маленькая модель не уверена достаточно хорошо.

### Explicit

Hotkey:

```text
macOS:          Cmd+Enter
Windows/Linux:  Ctrl+Enter
```

Explicit invocation:

- не заменяет обычный Enter;
- не заменяет Tab acceptance/completion;
- не заменяет Right Arrow ghost acceptance;
- снимает текущий Escape dismissal latch для намеренного нового запроса;
- может рассмотреть более широкий bounded candidate neighborhood;
- всё равно abstain, если узнаваемое действие требует отсутствующий host/path/PID/port;
- всё равно проходит semantic grounding, renderer, risk и confidence checks;
- никогда не выполняет команду автоматически.

## Почему это соответствует Cactus/Needle

Повторно проверены актуальные материалы разработчиков Cactus:

- https://cactuscompute.com/blog/needle
- https://docs.cactuscompute.com/latest/docs/cactus_engine/
- https://huggingface.co/Cactus-Compute/needle

Cactus описывает Needle как 26M single-shot function-calling model и прямо характеризует tool
calling как retrieval-and-assembly: сопоставить запрос tool, извлечь arguments, выдать structured
call. Разработчики отдельно предупреждают, что маленькие модели могут быть finicky, и рекомендуют
тестировать/fine-tune на собственных tools.

Поэтому Nexus не использует Needle как маленькую free-form shell LLM. Производственный контракт:

```text
learned semantic routing
→ 1..N bounded typed actions + mandatory nexus_no_match
→ one Needle call
→ grounded typed arguments
→ application confidence/risk gate
→ deterministic target OS/shell renderer
→ visible non-executing tip
```

Cactus options остаются:

```text
force_tools=true
tool_rag_top_k=0
confidence_threshold=0.0
auto_handoff=false
temperature=0.0
```

`tool_rag_top_k=0` выбран осознанно: Nexus уже сформировал bounded candidate set и обязан всегда
передать собственный `nexus_no_match`. Tool RAG можно отдельно бенчмаркать, но он не является
release-critical authority.

## Learned semantics и защита от overfitting

Action Router использует компактную multinomial logistic regression на hashed Unicode char/token
features. Перед features volatile technical values canonicalized:

```text
IP/host     → __host__
integer     → __number__
URL         → __url__
path/file   → __path__ / __path_ext_*__
dimensions  → __dimensions__
```

Это уменьшает обучение на конкретных `8.8.8.8`, `8080` и filename. Human languages добавляются
training/eval data, а не production `keywords_ru/keywords_en` ветками.

Критически важно: iteration 78 сохраняет отдельный reviewed holdout. Exact normalized phrases из
eval не допускаются в action-router training corpus. Текущий evaluator:

```text
action-router reviewed rows: 81
top-1: 88.89%
top-3: 100%
critical top-1: 16/16
exact train/eval phrase leakage: 0
```

Top-1 не маскируется красивой цифрой: automatic policy использует только высокоразделённые exact
actions, а top-3 нужен primarily explicit/bounded Needle path.

## Проверенные проблемные DevOps фразы

Обязательные reviewed contracts включают:

```text
подключись по ssh к 8.8.8.8    → remote.ssh_connect
подключись по ssh               → abstain (нет host)
трассировка до 8.8.8.8          → net.trace_route
трассировка до                  → abstain (нет host)
доккер процессы                 → docker.ps
docker процессы                 → docker.ps
кто занимает порт 8080          → net.find_port
```

`ssh 8080` по-прежнему невозможен на factual layer: `remote.ssh_connect` требует HostLike, а bare
integer `8080` HostLike не является.

## Enhanced SSH: remote OS/shell authority

Enhanced SSH launcher уже передаёт Nexus private marker с:

```text
platform=<uname or /etc/os-release ID>
shell=bash
session=<id>
```

Iteration 78 разрешает remote tips только если integration:

- detected;
- session-matched;
- `NexusVerified`;
- Enhanced SSH;
- platform распознан как поддерживаемый target.

Примеры mapping:

```text
debian/ubuntu/fedora/rhel/rocky/alpine/... → Linux
darwin/macos                               → macOS
windows/mingw/msys/cygwin                  → Windows
unknown FreeBSD-like value                 → unsupported / no tip
```

Это fail-closed политика. ОС локального Nexus окна не подменяет remote OS.

Remote executable availability пока intentionally `Unknown`: до появления bounded remote command
catalog мы не используем локальный PATH. Это означает, что Nexus может предложить корректный
`systemctl` для verified Debian target, даже если приложение запущено на Mac; окончательное наличие
`systemctl` пользователь проверит при запуске команды. Неверный macOS renderer при этом не попадёт.

Добавлен unit contract, что Linux remote service renderer возможен при unknown remote command
availability, а тот же semantic service action не рендерится как local macOS command.

## DevOps / device maintenance / ffmpeg / ImageMagick / pandoc

Каталог остаётся bounded и typed. В нём есть network/process/filesystem/log/service/docker/git
операции, плюс:

- `ffmpeg`: video → MP4, audio extraction;
- `ffprobe`: media metadata;
- `ImageMagick`: convert, resize, identify;
- `pandoc`: bounded document conversion;
- traceroute/tracert;
- SSH.

Для ffmpeg/ffprobe/ImageMagick/pandoc добавлен catalog test: требуемые действия обязаны иметь
renderer для macOS/Zsh, Linux/Bash и Windows/PowerShell с правильной dependency.

Transformation actions не требуют, чтобы Needle придумал `output`. Если пользователь его не дал,
Nexus детерминированно создаёт безопасный sibling path:

```text
logo.png resize           → logo-resized.png
photo.webp → png          → photo.png
notes.md → markdown       → notes-converted.md
```

Таким образом input не перезаписывается случайно и ungrounded output не появляется из модели.

## Cargo clean recipes

`Justfile` уже содержит и iteration 78 сохраняет:

```text
just clean
just clean-recent
    cargo clean --workspace

just clean-full
    cargo clean
```

Это соответствует Cargo Book:

- `cargo clean --workspace` чистит artifacts workspace members;
- bare `cargo clean` удаляет весь Cargo target directory, включая dependency artifacts;
- Cargo clean удаляет generated artifacts, не source files проекта.

Официальная документация:
https://doc.rust-lang.org/cargo/commands/cargo-clean.html

Для диагностики перед удалением можно вручную использовать:

```bash
cargo clean --workspace --dry-run --verbose
cargo clean --dry-run --verbose
```

## Изменённые / новые файлы

- `.llm/project.json`
- `.llm/decisions.md`
- `BUILD_AND_VALIDATION_NOTE.md`
- `CHANGELOG.md`
- `assets/intent/action-router-v1.bin`
- `assets/intent/action-router-v1.json`
- `assets/intent/command-recipes.toml`
- `assets/intent/eval/action-router-reviewed.jsonl`
- `assets/intent/eval/command-tip-regressions.jsonl`
- `assets/intent/training/action-router-training.jsonl`
- `assets/intent/training/needle-devops.jsonl`
- `crates/nexus-local-intent/src/action_router.rs`
- `crates/nexus-local-intent/src/catalog.rs`
- `crates/nexus-local-intent/src/compatibility.rs`
- `crates/nexus-local-intent/src/eligibility.rs`
- `crates/nexus-local-intent/src/entities.rs`
- `crates/nexus-local-intent/src/lib.rs`
- `crates/nexus-local-intent/src/retrieve.rs`
- `crates/nexus-local-intent/src/validate.rs`
- `crates/nexus-local-intent/src/worker.rs`
- `crates/nexus-session/src/bootstrap.rs`
- `crates/nexus-session/src/integration.rs`
- `crates/nexus-session/src/io.rs`
- `crates/nexus-session/src/profile.rs`
- `crates/nexus-session/src/session.rs`
- `crates/nexus-testkit/src/lib.rs`
- `crates/nexus-ui/src/actions.rs`
- `crates/nexus-ui/src/pane.rs`
- `scripts/check.sh`
- `scripts/validate-iteration-62.py`
- `scripts/validate-iteration-76.py`
- `scripts/validate-iteration-77.py`
- `scripts/validate-iteration-78.py` — new
- `tools/intent-training/build_action_dataset.py`
- `tools/intent-training/evaluate_action_router.py`
- `tools/intent-training/evaluate_tip_policy.py` — new
- `tools/intent-training/train_action_router.py`
- `docs/iteration_reports/nexus-terminal-iteration-78-report.md` — new

Historical validators 62/76/77 изменены только для forward-compatible recognition текущего safe API/
iteration state; старые архитектурные invariants не ослаблены.

## Проверка на packaging host

Dependency-free проверки, успешно пройденные на packaging host:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-58.py ... scripts/validate-iteration-78.py
python3 tools/intent-training/evaluate_router.py
python3 tools/intent-training/evaluate_action_router.py
python3 tools/intent-training/evaluate_tip_policy.py
python3 -m compileall -q scripts tools/intent-training
bash -n scripts/setup-cactus-needle.sh
bash -n scripts/prepare-cactus-needle.sh
bash -n scripts/run-dev.sh
bash -n scripts/dev-macos.sh
bash -n scripts/package-macos.sh
bash -n assets/shell-integration/nexus-bash-integration.bash
```

Packaging environment не содержит Cargo/rustc/rustfmt/Clippy/just/zsh и не является macOS.
Все перечисленные dependency-free gates прошли; `scripts/check.sh` дошёл до первого native gate и
остановился только на `cargo: command not found` (exit 127). Поэтому authoritative Rust target
gates здесь выполнить невозможно.

## Обязательный target-Mac прогон

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' just run
```

Если подозревается stale Cargo state:

```bash
just clean-recent
cargo check --workspace --all-targets --all-features
```

Полный `just clean-full` использовать только как редкий recovery step.

## Manual acceptance

1. Double-click в composer по русскому/английскому слову — выделяется слово, не один символ.
2. Triple-click — выделяется весь draft.
3. Обычный ввод `show me stuff`, `why is docker slow`, незавершённые `подключись по ssh` /
   `трассировка до` — tip не появляется.
4. `подключись по ssh к 8.8.8.8`, `трассировка до 8.8.8.8`, `доккер процессы`,
   `кто занимает порт 8080` — проверить точные полезные actions.
5. `Cmd+Enter` на валидном, но недостаточно уверенном natural-language draft — explicit Cactus path;
   команда только появляется как tip/draft и не исполняется сама.
6. Escape закрывает tip и не возвращает его до нового edit; explicit Cmd+Enter может намеренно
   запросить его снова.
7. Enhanced SSH на Debian/Linux: service/docker/network tip должен использовать Linux renderer,
   даже если Nexus запущен на macOS.
8. Unknown/unverified remote platform — Cactus tip не показывать.
9. ffmpeg/ffprobe/magick/pandoc: проверить наличие binary; команды должны соответствовать remote/local
   target platform и не перезаписывать input автоматически.

## Ограничения / следующий шаг

- Нативные Rust checks не доказаны на packaging host — candidate остаётся PARTIAL и не продвигается
  в `/workspace/projects/nexus-terminal/current`.
- Action Router top-1 на полном reviewed corpus = 88.89%, поэтому automatic path намеренно не
  стремится показывать tip всегда; product gate сейчас precision-first.
- Production Needle DevOps CQ4 fine-tune пока не promoted. Checked-in `needle-devops.jsonl` — seed/
  export. Следующее увеличение coverage следует делать расширением reviewed multilingual data и
  fine-tune/eval Needle, а не ослаблением automatic threshold и не добавлением runtime language
  keyword rules.
- Remote executable capability catalog можно добавить позже как bounded Enhanced-SSH feature; до
  этого `Unknown` безопаснее, чем использование local host PATH.
