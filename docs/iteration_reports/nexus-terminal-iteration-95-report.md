# Nexus Terminal — отчёт по итерации 95

## Статус: PARTIAL

Итерация 95 выполнена поверх `nexus-terminal-iteration-94-result.zip` (SHA-256 `29137d805b6c03c93314cecb5c7bc5bf2c9045c69250b04979587836adf3f7cc`), который использован как основной источник истины. `it94run.md` (SHA-256 `fd7ca697b5174d8ba6edef99764abedb7666c64ac7277beeef4dbcfe08270ae1`) использован как target-Mac runtime evidence. `nexus-terminal-semantic-input-highlighting-research-tz.md` (SHA-256 `7f405b1f27ef18cde668f3358e91274b8057e31d4d265b3f3625fcf5f2b2df0f`) использован как специализированный Warp/Nexus architecture contract.

Итерация переводит semantic foreground composer на требуемую ТЗ схему: semantic byte ranges больше не превращаются обратно в literal strings и не перепарсиваются динамическим Tree-sitter query. Вместо этого Nexus передаёт `Range<usize> + HighlightStyle` прямо в тот же `gpui-component::InputState`, который уже владеет draft/caret/selection/IME/undo/multiline. Для отсутствующего public seam в pinned `gpui-component 0.5.1` добавлен узкий идемпотентный exact-version source patch, применяемый к repo-local копии dependency под `target/`.

Статус остаётся `PARTIAL`, а не `SUCCESS`: на упаковочном Linux-host отсутствуют Cargo/Rustfmt/Clippy/zsh и нет macOS GPUI runtime, поэтому native Rust compile/lint/test и визуальная проверка реального text layout не могут быть выданы за пройденные. Dependency-free source contracts и полный non-native regression contour пройдены; `current` не продвигался.

## Что сделано

- Удалён production semantic foreground bridge iterations 91–94:
  - больше нет dynamic semantic Bash language/query generation;
  - больше нет конвертации byte ranges в literal tokens;
  - больше нет literal deduplication;
  - больше нет `set_highlighter()` на semantic refresh;
  - больше нет same-text `set_value()` repaint bridge;
  - больше нет synthetic same-text `InputEvent::Change` guard, который был нужен только для этого bridge.
- `SemanticDecorationSnapshot` теперь сохраняется до paint как position-aware UTF-8 byte ranges.
- Добавлен direct semantic style mapper:
  - exact/prefix command → green;
  - definitive missing command → red;
  - known subcommand → turquoise;
  - positively validated existing path → pale green;
  - `PlainText` → style range не создаётся, остаётся neutral foreground.
- Composer переведён на neutral `.code_editor("text")`, чтобы generic Bash syntax foreground не конкурировал с Nexus semantic foreground и обычные args/options/values оставались нейтральными по ТЗ.
- Path truth продолжает использовать существующий async validator и generation gating. Direct command paths могут финализировать command color по executable/missing path truth; обычные missing paths не получают ложный красный foreground.
- Добавлен узкий patch `gpui-component 0.5.1`:
  - `InputState` получает presentation-only custom highlight ranges;
  - ranges clip-ятся к валидным UTF-8 boundaries;
  - setter не меняет text/caret/selection/IME/history/highlighter;
  - реальные text/IME edits очищают старые ranges до публикации свежей generation;
  - `TextElement::highlight_lines()` merge-ит custom ranges в тот же native text layout;
  - diagnostics/hover/selection/IME остаются отдельными native presentation layers.
- Patch не мутирует Cargo registry cache:
  - exact `gpui-component-0.5.1` копируется в `target/nexus-third-party`;
  - patcher идемпотентен и поддерживает crates.io package layout и GitHub workspace layout;
  - build wrapper передаёт local-only `[patch.crates-io]` через generated Cargo config;
  - исходный repository `Cargo.lock` не меняется: project-pinned Cargo 1.97.1 использует target-local `resolver.lockfile-path`.
- Исправлен build-helper contract: prepare-script пишет в stdout **только** путь patched source, а diagnostic patch status — в stderr. Иначе command substitution мог сформировать невалидный Cargo `path`.
- Добавлен end-to-end DEBUG target `nexus::composer_semantics`:
  - input snapshot/generation;
  - command classification/state/detail/range;
  - semantic role/range;
  - path classification;
  - published renderer ranges;
  - фактически принятые `InputState` custom ranges;
  - actual `TextElement` paint pass, включая `custom_range_count=0`;
  - actual paint range + color.
- `NEXUS_SEMANTIC_TRACE=1` и `just run-semantic-trace` включают полный semantic trace. Для обратной совместимости с присланным пользователем diagnostic workflow `NEXUS_AI_TRACE=1` теперь также включает semantic target, если `RUST_LOG` не задан вручную.
- Sensitive/password/token-like drafts остаются redacted в semantic logs.
- Добавлены Rust model/regression tests для:
  - command/subcommand/plain/path merge;
  - одинаковых literal в разных byte positions;
  - одинаковых literal с разными semantic roles;
  - stale generation/source-text rejection;
  - direct command path executable/missing truth;
  - invalid UTF-8 boundaries;
  - semantic debug redaction.
- Historical validators 91–94 сделаны forward-compatible только там, где iteration 95 намеренно supersede-ит Tree-sitter renderer bridge. Исходные classifier/catalog/path/single-owner invariants сохранены.
- Historical iteration-74 validator дополнен новым разрешённым run path через `scripts/cargo-nexus.sh`; Cactus/runtime требования не ослаблены.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → production migration на direct semantic byte ranges; removal Tree-sitter semantic bridge/rebuild state; direct style mapping; end-to-end classification/render logging; regression tests.
- `crates/nexus-ui/src/theme.rs` → explicit Nexus semantic palette constants/accessors для valid/missing/subcommand/existing-path.
- `crates/nexus-app/src/main.rs` → semantic trace включает source file/line independently of ordinary INFO mode.
- `scripts/patch-gpui-component-semantic-input.py` → новый exact-0.5.1 idempotent patcher presentation-only range seam.
- `scripts/prepare-gpui-component-semantic-patch.sh` → новый repo-local dependency materializer; exact-version source discovery/fetch/copy/fingerprint; machine-readable stdout.
- `scripts/cargo-nexus.sh` → новый Cargo wrapper с local-only dependency patch и target-local lockfile.
- `scripts/run-dev.sh` → build через wrapper; `NEXUS_SEMANTIC_TRACE`; legacy AI trace также включает semantic renderer evidence.
- `Justfile` / `Makefile` → build/check/test/clippy/run/release через wrapper; `run-semantic-trace`.
- `.github/workflows/ci.yml` → dependency-resolving native gates через wrapper; format остаётся raw Cargo.
- `scripts/check.sh` → iteration-95 validator и wrapper-based native gates.
- `scripts/dev-macos.sh` / `scripts/package-macos.sh` / `scripts/setup-cactus-needle.sh` → Rust build/run paths используют wrapper, чтобы release/dev не обходили renderer patch.
- `scripts/validate-iteration-74.py` → forward compatibility для wrapper-based normal run.
- `scripts/validate-iteration-91.py` / `scripts/validate-iteration-92.py` → historical semantic classifier contracts принимают intentional direct-range supersession старого query adapter.
- `scripts/validate-iteration-93.py` / `scripts/validate-iteration-94.py` → historical renderer-lifecycle contracts принимают direct-range seam вместо требования вернуть compatibility workaround.
- `scripts/validate-iteration-95.py` → новый 16-point dependency-free direct-range renderer contract.
- `docs/ITERATION_95_SEMANTIC_INPUT_DIRECT_RANGE_RENDERER_2026-08-11.md` → root cause, Warp-like integration, renderer seam, trace interpretation matrix, target-Mac acceptance.
- `docs/IMPLEMENTATION_STATUS.md` → актуальный iteration-95 status.
- `docs/iteration_reports/nexus-terminal-iteration-95-report.md` → данный отчёт внутри полного repository result.
- `.llm/project.json` → iteration 95, authoritative source/material hashes, wrapper build/test commands, limitations.
- `.llm/decisions.md` → direct-range renderer становится текущим архитектурным инвариантом; old query bridge superseded.
- `CHANGELOG.md` → запись `0.3.95`.
- `BUILD_AND_VALIDATION_NOTE.md` → exact target-Mac semantic trace/native commands.
- `MANIFEST.sha256` → пересобирается после финальной очистки source tree и проверяется до/после ZIP round-trip.

## Архитектурные решения, важные для следующих итераций

- Semantic foreground source of truth — byte ranges из `SemanticDecorationSnapshot`, не Tree-sitter capture и не literal token string.
- Нельзя снова дедуплицировать semantic decorations по literal: одинаковый текст в разных byte positions может иметь разные роли.
- `InputState` остаётся единственным editor owner. Renderer extension имеет право менять только style ranges и repaint state.
- Generic Bash syntax foreground не является semantic command validity. Для текущего Nexus UX composer base intentionally neutral; shell intelligence остаётся в Nexus resolver/catalog/path services.
- Warp используется как архитектурный ориентир semantic snapshot/cancellation/range styling; AGPL implementation не копируется. Nexus palette и prefix/missing policy остаются собственными.
- Patch dependency должен оставаться узким и exact-version. Broad GPUI upgrade не смешивается с этой задачей.
- `scripts/cargo-nexus.sh` является обязательной границей для dependency-resolving Cargo commands, пока local gpui-component patch нужен. Raw `cargo run/check/test/clippy/build` обойдёт patch и не является поддерживаемым путем этой итерации.
- `nexus::composer_semantics` должен проходить до actual paint. Если будущий лог содержит correct classification и paint ranges с правильным color, classifier менять нельзя — проблема уже ниже, в text-run/style precedence/theme paint.
- `current` нельзя продвигать, пока target-Mac не подтвердит native compile/lint/test и визуальный acceptance direct-range renderer.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | `Static validation passed: 566 files; workspace manifest 29cfa3409193` on the final clean source tree. |
| `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-95.py` | passed | Historical dependency-free contracts 58–95 проходят; semantic: 91 `17/17`, 92 `17/17`, 93 `10/10`, 94 `12/12`, 95 `16/16`. |
| `python3 tools/intent-training/evaluate_router.py` | passed | Holdout all accuracy `0.8849`, top3 `0.9928`; multi accuracy `0.8333`, top3 `1.0`. |
| `python3 tools/intent-training/evaluate_action_router.py` | passed | Reviewed rows `76`, top1 `0.8947`, top3 `1.0`, critical `16/16`, leakage `0`. |
| `python3 tools/intent-training/evaluate_tip_gate.py` | passed | Reviewed accuracy `0.8696`, visible precision `1.0`, leakage `0`. |
| `python3 tools/intent-training/evaluate_tip_policy.py` | passed | failures `0`, reviewed visible precision `1.0`. |
| `python3 tools/intent-training/validate_model_bundle.py` | passed | Pre-Cactus artifact bundle `1.095 MiB < 4 MiB`. |
| Exact `gpui-component 0.5.1` patcher test — crates.io + GitHub source layouts, second idempotent run | passed | Patcher применён к exact source snapshots в обоих layout; повторный запуск не дублирует seam. |
| Fake Cargo-home prepare/wrapper contract | passed | Prepare stdout содержит ровно один source path; diagnostics идут stderr; generated Cargo config содержит exact local patch + target-local `Cargo.lock`; source lock совпадает до запуска resolver. |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python scripts compile cleanly; generated caches удаляются перед packaging. |
| `bash -n` для modified/new shell scripts и Bash integration | passed | Exit `0`. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` отсутствует на packaging host. |
| `cargo fmt --all -- --check` | failed / not-run natively | Host: `cargo: command not found`, exit `127`. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | failed / not-run natively | `[nexus-semantic-input] cargo: command not found`, exit `127`. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | failed / not-run natively | `[nexus-semantic-input] cargo: command not found`, exit `127`. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | failed / not-run natively | `[nexus-semantic-input] cargo: command not found`, exit `127`. |
| `sha256sum -c MANIFEST.sha256` | passed | Final clean source manifest: `565/565` tracked files verified; manifest excludes itself. |
| clean ZIP extract + manifest/static/iteration-95 revalidation | passed | Preliminary round-trip: ZIP readable, `565/565` manifest entries, `Static validation passed: 566 files`, iteration-95 `16/16`; new executable scripts preserved mode `755`. Final artifact is rechecked after this report update. |

## Как собрать / запустить / проверить вручную

На target Mac из корня репозитория:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
just run-semantic-trace
```

Старый diagnostic workflow пользователя также теперь включает semantic trace:

```bash
NEXUS_AI_TRACE=1 ./scripts/run-dev.sh
```

Если задан собственный `RUST_LOG`, нужно явно добавить:

```text
nexus::composer_semantics=debug
```

Manual acceptance:

1. `github-backup` → весь exact alias token зелёный.
2. `gi` при наличии `git` → green prefix; гарантированно отсутствующий local prefix → red.
3. `git status` / `cargo test` / `uv run` → command green, known subcommand turquoise.
4. `echo hello` → command green, `hello` neutral.
5. exact existing path argument → pale green; missing ordinary path → neutral.
6. `git status && cargo test` → оба command segments независимо.
7. одинаковый literal в разных позициях не должен наследовать чужую semantic role.
8. rapid type/backspace/paste, Unicode, quoted path, multiline, selection, IME, undo/redo.
9. ghost/Next Command/completion/Cactus не должны меняться от style-only repaint.
10. Classic Remote без authoritative catalog → unknown command neutral, не false-red.
11. В trace проверить последовательность `classification -> composer semantic render range -> accepted custom ranges -> paint pass -> paint range`.

## Известные ограничения

- Native Rust format/check/clippy/test не выполнены на packaging host из-за отсутствия Rust toolchain; compile correctness direct dependency patch ещё требует target-Mac proof.
- Live GPUI paint, theme/style precedence, IME/selection/caret и визуальные цвета нельзя подтвердить на Linux без macOS window/runtime.
- Patch materialизуется из exact Cargo-registry `gpui-component 0.5.1` source. При неожиданном несовпадении upstream source shape patcher fail-closed, а не пытается модифицировать неизвестную версию.
- `NEXUS_AI_TRACE=1` теперь более подробный: вместе с AI логирует semantic input pipeline. Sensitive drafts редактируются, но обычные не-sensitive command tokens видимы для диагностирования по дизайну.
- Cactus/Needle external runtime/license constraints предыдущих итераций не изменялись.

## Что важно для следующей итерации

- Первый приоритет — target-Mac native gates и один `just run-semantic-trace` trace на `github-backup`, `git status`, missing prefix и existing path.
- Если classification correct, setter count > 0 и actual paint range присутствует с нужным color, **не менять command resolver**: дефект будет локализован в GPUI text-run/style precedence.
- Если setter получает ranges, но `paint pass custom_range_count=0`, исследовать visible range/layout storage patched `InputState`.
- Если classification отсутствует/неверна, только тогда возвращаться в catalog/segment/subcommand/path semantics.
- После подтверждённого native compile + визуального acceptance можно удалить исторический renderer-lifecycle audit debt iterations 93–94 и продвинуть `current`.
