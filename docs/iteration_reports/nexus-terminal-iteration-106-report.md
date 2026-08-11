# Nexus Terminal — Отчёт об итерации 106

## Статус

**PARTIAL** — требуемая оптимизация UX запуска реализована и dependency-free проверки/модельные регрессии проходят, но сборочный хост не содержит `cargo`/Rust toolchain, `zsh` и `just`, поэтому нативные Rust/Clippy/test/zsh/macOS GPUI gates нельзя считать пройденными. По правилам проекта `current` не продвигался; результат оставлен отдельным кандидатом iteration 106.

## Входные данные / роли материалов

- **Основной архив / источник истины:** `archive_v105.zip`, SHA-256 `d646c121c3642bcf26ba679167039a735bca714cf3f5827c3b6bcb2e9df1ee83`.
- **Runtime evidence:** `it105run.md`, SHA-256 `dcf3c5b2e4deb73581cd86d1a2d2f27eeeffd7031412c07e95febde7de7aa118`.
- **Продуктовый/архитектурный контекст:** `ch_roadmap_1-11(4).md`, SHA-256 `bbea9183ad587b14ca51b1d3aaafabceedb649adae764f413e463347d77f61c1`.
- Сохранённый `current` не использовался как база, потому что основной архив был предоставлен явно.

## Что показал `it105run.md`

Итерация 105 добавила разделяющий marker `bootstrap-precmd-ready`, поэтому оставшуюся задержку теперь можно атрибутировать без догадок.

| Сессия | runtime workers ready | first terminal snapshot | `integration-loaded → precmd-ready` | `precmd-ready → catalog committed` |
|---|---:|---:|---:|---:|
| первая | ~20 ms | ~188 ms | 2701.292 ms | 0.847 ms |
| вторая | ~9 ms | ~16 ms | 2125.040 ms | 0.810 ms |
| третья | ~9 ms | ~12 ms | 2086.961 ms | 0.959 ms |

Выводы:

- PTY/process backend не является источником ~2.4 s задержки;
- alias/function catalog уже запускается после первого `precmd` и в предоставленном trace фиксируется менее чем через 1 ms;
- оставшиеся ~2.1–2.7 s проходят **до первого user-zsh `precmd`**, то есть внутри shell startup lifecycle после загрузки Nexus integration;
- уменьшение symbol limits, дополнительное batching или перенос каталога ещё «асинхроннее» не сократит этот интервал по данным текущего trace;
- обход `.zshrc`/login startup semantics был бы изменением поведения shell и без target-профилирования не принят.

## Что сделано

### 1. Native draft editor стал доступен сразу во время local shell startup

Ранее внутренний lifecycle уже отличал PTY attachment от prompt readiness, но оба render path делали composer interactive только при `SessionBootstrapPhase::Ready`. Поэтому первый snapshot мог прийти за миллисекунды, а UI всё равно показывал presentation-only composer примерно две секунды.

Теперь один и тот же существующий `InputState` остаётся редактируемым в локальной вкладке во время `Spawning`, `Attaching` и `WaitingForPrompt`.

Критический safety invariant сохранён: **редактирование draft не означает выполнение**. `submit()` по-прежнему требует verified `Ready`; Enter до этого состояния не отправляет байты в PTY и сохраняет draft.

### 2. Украшения/дополнительная работа отложены до verified prompt

Чтобы «можно печатать сразу» не превратилось в конкуренцию с запуском пользовательского shell, во время pending startup draft update ограничен дешёвым локальным editor/syntax snapshot.

До `Ready` не запускаются:

- filesystem path validation;
- shell-catalog semantic foreground publication;
- history ghost lookup;
- contextual next-command suggestion;
- Cactus intent-tip work.

После первого verified prompt вызывается существующий `enhance_composer()`: неизменённый startup draft один раз проходит обычный full pipeline. Поэтому alias/function/path semantics, history suggestion и Cactus возвращаются автоматически без второго editor, потери текста или раннего PTY submission.

### 3. Startup presentation теперь различает PTY и shell startup

После attach status сообщает `PTY connected · starting shell…`; пустой активный composer предлагает печатать во время startup, footer объясняет, что Enter включится после готовности prompt.

Это устраняет ложное ощущение, что Nexus всё ещё «подключает PTY», когда PTY уже подключён, а zsh выполняет пользовательскую конфигурацию.

### 4. Убрана идентичная глобальная перезапись shell catalog

`CompletionBroker::update_shell_catalog` теперь возвращает `false`, если новый catalog полностью равен текущему, и в этом случае не заменяет значение под write lock.

При этом `PaneView` **всегда** сохраняет pane-local command semantic recomputation на поступившей catalog generation. Это важно: no-op глобального catalog не доказывает, что конкретная вкладка уже классифицировала свой текущий draft после гонки между вкладками.

Добавлен unit regression contract для exact duplicate catalog update.

### 5. Check pipeline и исторические validators сделаны future-compatible там, где это требовалось

`validate-iteration-106.py` добавлен в `scripts/check.sh` до native Cargo gates.

Исторические validators 91/100/101 больше не требуют, чтобы новый кандидат навсегда содержал provenance/candidate metadata конкретной старой итерации; функциональные contracts этих итераций сохранены. Для intent-training восстановлены documented ignore patterns (`.intent-data`, venv/staging paths), чтобы generated training state не попадал в source/result package.

## Изменённые / новые файлы

### Runtime / product code

- `crates/nexus-ui/src/pane.rs` → startup draft interactivity, strict pre-Ready submit gate, deferred startup adornments, Ready-time reprocessing, explicit startup presentation, duplicate-catalog diagnostic.
- `crates/nexus-ergonomics/src/lib.rs` → no-op exact duplicate shell-catalog replacement + unit regression test.

### Validation / metadata

- `.gitignore` → restored generated intent-training/venv/staging exclusions already required by project reports/contracts.
- `.llm/project.json` → iteration 106 metadata, authoritative inputs/hashes, current candidate path, commands and limitations.
- `.llm/decisions.md` → iteration-106 architectural decisions.
- `scripts/check.sh` → iteration-106 source contract before native gates.
- `scripts/validate-iteration-91.py` → future-compatible metadata lineage assertion; semantic behavior contract unchanged.
- `scripts/validate-iteration-100.py` → future-compatible iteration lineage assertion; history/AutoGrow behavior contract unchanged.
- `scripts/validate-iteration-101.py` → future-compatible lineage plus validation of the current canonical generated Cargo-wrapper patch graph rather than a stale checked-in config shape.
- `scripts/validate-iteration-105.py` → historical contract accepts iteration 105 or newer.
- `scripts/validate-iteration-106.py` → new dependency-free contract for editable startup draft, strict submit gate, deferred work, post-Ready reprocessing and catalog no-op correctness.

### Documentation

- `CHANGELOG.md` → iteration 106 entry.
- `BUILD_AND_VALIDATION_NOTE.md` → target-Mac acceptance procedure.
- `docs/IMPLEMENTATION_STATUS.md` → iteration 106 current status.
- `docs/ITERATION_106_STARTUP_DRAFT_DEFERRED_ADORNMENTS_2026-08-12.md` → root cause, timings, design and manual acceptance.
- `docs/iteration_reports/nexus-terminal-iteration-106-report.md` → this report.

`MANIFEST.sha256` is regenerated at packaging time and therefore is also changed in the final result archive.

## Архитектурные решения, важные для следующих итераций

1. **PTY attached ≠ user shell prompt ready.** Эти состояния должны оставаться раздельными и в lifecycle, и в UX.
2. **Native editor остаётся authoritative до Enter.** Пользователь может редактировать draft во время startup, но shell execution ownership начинается только после verified prompt.
3. **Startup progressive enhancement:** editor first; path/history/semantic/model adornments after prompt readiness. Это соответствует local-first/native-editor roadmap и не создаёт параллельный input stack.
4. **Не подделывать ранний Ready.** Нельзя объявлять prompt готовым только потому, что PTY/process уже запущен; это может отправить command bytes во время выполнения `.zshrc`/startup scripts.
5. **Не обходить user shell config ради benchmark.** Если требуется уменьшить именно execution-readiness с ~2 s, следующая работа должна профилировать target `.zprofile/.zshrc/.zlogin`, а не отключать login/profile semantics вслепую.
6. **Shell catalog остаётся one-shot async post-prompt.** `it105run.md` показывает, что его текущий commit не является bottleneck.
7. **Global catalog no-op и pane-local semantic freshness — разные вопросы.** Идентичную глобальную запись можно пропустить, но вкладка всё равно должна re-resolve draft на своей generation.
8. Не вводились новые dependencies, subprocess lookup на keypress, новый editor, alias side-table или shell-regex prompt heuristic.

## Проверки

### Passed

| Команда | Статус | Результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | source/static contract passed |
| `python3 scripts/validate-iteration-100.py` | passed | 19/19 |
| `python3 scripts/validate-iteration-101.py` | passed | 25/25 |
| `python3 scripts/validate-iteration-102.py` | passed | 19/19 |
| `python3 scripts/validate-iteration-103.py` | passed | 19/19 |
| `python3 scripts/validate-iteration-104.py` | passed | 14/14 |
| `python3 scripts/validate-iteration-105.py` | passed | 14/14 |
| `python3 scripts/validate-iteration-106.py` | passed | 13/13 |
| `python3 tools/intent-training/evaluate_router.py` | passed | all accuracy 0.884892; top3 0.992806; EN 0.9/1.0; RU 0.933333/0.977778; multi 0.833333/1.0 |
| `python3 tools/intent-training/evaluate_action_router.py` | passed | top1 0.894737; top3 1.0; critical 16/16; leakage 0 |
| `python3 tools/intent-training/evaluate_tip_gate.py` | passed | visible precision 1.0; leakage 0 |
| `python3 tools/intent-training/evaluate_tip_policy.py` | passed | failures 0; reviewed visible precision 1.0 |
| `python3 tools/intent-training/validate_model_bundle.py` | passed | 1.095 MiB / 4 MiB budget |
| `find scripts ... | xargs ... bash -n` | passed | repository shell scripts syntax accepted by Bash |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax accepted |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python compilation passed; generated `__pycache__` removed afterwards |

Historical validators that encode source provenance were checked where relevant to the current `check.sh` path and updated only for forward metadata compatibility. Very old pre-check-pipeline validators are not treated as evergreen release gates.

### Native gates invoked but unavailable on this host

| Команда | Статус | Причина / точная ошибка |
|---|---|---|
| `cargo fmt --all -- --check` | failed / unavailable | `bash: line 1: cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | failed / unavailable | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | failed / unavailable | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | failed / unavailable | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | failed / unavailable | `bash: line 1: zsh: command not found` (exit 127) |
| `just verify-gpui-patch` | failed / unavailable | `bash: line 1: just: command not found` (exit 127) |

Из-за этих unavailable native gates статус не повышен до SUCCESS и `/workspace/projects/nexus-terminal/current` не заменён кандидатом.

## Как собрать / запустить / проверить вручную на целевом Mac

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
NEXUS_SEMANTIC_TRACE=1 ./scripts/run-dev.sh
```

Для latency acceptance **не** включать `NEXUS_SEMANTIC_PAINT_TRACE=1`: этот режим намеренно пишет per-frame paint TRACE и искажает субъективную/логовую оценку задержки.

### Ручная acceptance matrix

1. Открыть первую local tab и начать печатать сразу, пока отображается startup spinner. Символы должны появляться в native composer до первого zsh prompt.
2. До `Ready` нажать Enter на непустом draft. Команда не должна быть отправлена/выполнена; draft должен остаться, status должен сообщить, что shell startup ещё идёт.
3. После `Ready` тот же draft без дополнительного edit должен получить обычные semantic/path/history features; Enter выполняет command штатно.
4. Проверить `github-backup`: после shell-catalog arrival он должен перейти в `KnownAlias -> CommandExact` и остаться зелёным.
5. Открыть ещё 2 local tabs. Для полностью идентичного каталога допустим diagnostic `catalog_changed=false`; при этом current pane draft всё равно должен классифицироваться корректно.
6. Проверить command exact/prefix/missing, subcommand, existing path, ordinary neutral args/options, multiline AutoGrow, Up/Down history, UTF-8 и terminal/TUI passthrough — без функционального ухудшения.
7. Сравнить timestamps:
   - `bootstrap-integration-loaded -> bootstrap-precmd-ready`;
   - `bootstrap-precmd-ready -> shell catalog generation committed`.
   Вторая величина по текущему trace должна оставаться малой; первая может по-прежнему быть ~2 s, потому что iteration 106 не изменяет user zsh startup semantics.

## Известные ограничения

- Реальный target Rust compile/format/Clippy/tests не выполнен на этом Linux host из-за отсутствия toolchain.
- zsh syntax/runtime и macOS GPUI visual/focus behavior должны быть подтверждены на целевом Mac.
- Итерация 106 улучшает **perceived/input responsiveness**, но не делает ложного обещания execution before shell is actually ready. До первого zsh `precmd` command submission остаётся заблокированным по design.
- Фактические ~2.1–2.7 s user-zsh startup не сокращены. Для сокращения именно этой величины необходим target profiling пользовательских startup files; потенциальный diagnostic `shell.login=false` нельзя превращать в default без проверки shell semantics.
- PowerShell/Fish всё ещё не публикуют Nexus shell catalog.
- Транзитивные future-incompat warnings `block 0.1.6` и `proc-macro-error2 2.0.1` остаются dependency debt.

## Что важно для следующей итерации

1. Сначала прогнать native gates и live acceptance именно на выдаваемом iteration-106 archive.
2. Снять normal trace **без paint TRACE** и проверить, что typing доступен сразу после открытия tab, а pre-Ready Enter не выполняется.
3. Если UX теперь воспринимается быстрым, не оптимизировать zsh startup только ради числа `Ready` — это реальная пользовательская shell initialization.
4. Если требуется уменьшить actual command-readiness, добавить/использовать target-only startup profiling по user zsh startup stages/files и определить конкретный медленный plugin/init step. Не отключать `.zshrc`/login semantics глобально.
5. Если multiple tabs показывают одинаковые catalogs, проверить diagnostic `catalog_changed`; `false` должен исключать глобальную replacement work, но не pane-local semantics.
6. Если обнаружится Rust compile/Clippy issue из-за новой helper/return-value signature, исправлять точечно, не откатывая separation `editable draft` / `verified submission`.

## Проверка упаковки результата

Финальная упаковка выполняется без `target/`, `build/`, `dist/`, `node_modules/`, `__pycache__`, `.intent-data`, venv/staging, `.log`/`.trace` и других generated cache/log artifacts. `MANIFEST.sha256` покрывает **598** файлов репозитория (сам manifest не включает себя). Финальный ZIP проверяется через чистую распаковку, сверку **598/598** hashes, `scripts/static-validate.py`, `validate-iteration-105.py` и `validate-iteration-106.py`.
