# Nexus Terminal — отчёт по итерации 94

## Статус: PARTIAL

Итерация 94 выполнена поверх `nexus-terminal-iteration-93-result.zip` (SHA-256 `79879d30dd1f1238ba36bb0024e275e32a7864e3077b5699fdd14671435491bf`), который использован как основной источник истины. `nexus-terminal-iteration-93-report.md` (SHA-256 `c9f62df6b124b3771957e88c8dd75d9a63574f515797f7b7ea22a307088a5656`) использован как контекст диагностированной renderer-lifecycle проблемы. Специализированное ТЗ `docs/NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md` находится внутри основного репозитория и остаётся контрактом semantic highlighting.

В отличие от iteration 93, эта итерация **меняет production Rust-код** и устраняет непосредственно диагностированный lifecycle failure pinned `gpui-component 0.5.1`: после динамического semantic query Nexus больше не оставляет `InputState` с очищенным highlighter без pending rebuild. Добавлен guarded same-value rebuild через публичный API `InputState`, разделены desired/applied semantic token sets, добавлена защита от IME/selection/focus side effects и от synthetic `InputEvent::Change`. Также добавлено подробное DEBUG-логирование полного пути `input → command classification → semantic spans/path truth → Tree-sitter capture/query → actual highlighter rebuild/palette`.

Статус остаётся `PARTIAL`, а не `SUCCESS`, только потому что упаковочный Linux-host по-прежнему не содержит Cargo/Rustfmt/Clippy/zsh и не может выполнить обязательные native Rust/macOS GPUI gates. Dependency-free source contracts, exact dependency lifecycle audit, historical regressions и intent/model checks пройдены. `current` не продвигался без native проверки.

## Что сделано

- Исправлен runtime lifecycle semantic highlighter в `PaneView`:
  - отдельно хранятся latest desired semantic tokens и tokens, которые реально применены к live `InputState`;
  - semantic query не считается применённым только потому, что был зарегистрирован;
  - если apply небезопасен из-за blur, selection или IME, текущий highlighter **не очищается**, а latest generation остаётся pending;
  - после возврата focus pending semantic generation применяется на следующем GPUI frame, без рекурсивного Focus path.
- Для pinned `gpui-component 0.5.1` добавлен узкий compatibility rebuild:
  - регистрируется semantic-only Tree-sitter query;
  - exact same draft повторно передаётся через `InputState::set_value`, что в этой версии framework идёт с `history.ignore = true` и выставляет `_pending_update` для code-editor mode;
  - затем устанавливается semantic language через `set_highlighter`, pending flag сохраняется;
  - exact cursor position восстанавливается.
- Synthetic same-text `InputEvent::Change`, порождённый framework rebuild, распознаётся по expected text и `last_editor_text` и поглощается **до** intent-tip invalidation/editor-generation/completion/path/Cactus/AI pipeline. Если текст отличается, событие не поглощается и обрабатывается как реальный пользовательский edit.
- Сохранены semantic rules iteration 91–92 без искажения classifier ради renderer bug:
  - exact executable/builtin/alias/function → green;
  - known command prefix → green;
  - definitive local missing command → red;
  - known static subcommand → turquoise;
  - positively validated existing path → pale green;
  - plain/dynamic/unresolved text → neutral editor foreground.
- Добавлен DEBUG target `nexus::composer_semantics`:
  - input generation/text bytes/bounded preview/cursor/selection/IME/paste;
  - `CommandValidityState`, range, detail и token;
  - `InputSemanticKind`, byte range, renderer capture;
  - path validation state;
  - desired/applied renderer token sets;
  - semantic query registration и query size;
  - stale/deferred/applied rebuild decisions;
  - synthetic Change consumption;
  - фактически установленная semantic palette.
- Добавлена защита debug-логов: drafts, похожие на password/token/API-key material, не выводятся verbatim, а заменяются на `<redacted:N bytes>`/range placeholders.
- Расширен exact-source audit `gpui-component 0.5.1`: теперь он проверяет не только iteration-93 blocker, но и iteration-94 assumptions (`set_value` ignores history, arms pending update, resets selection). Результат — 7/7.
- Добавлены Rust regression-тесты для:
  - apply/defer policy по focus/selection/IME;
  - synthetic rebuild guard, который не должен поглощать реальный edit;
  - redaction semantic debug preview.
- Historical semantic validators 91–93 сделаны forward-compatible с intentional iteration-94 renderer repair без ослабления их исходных classification/query invariants.
- Добавлен iteration-94 dependency-free contract и подробный manual/debug документ.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → production lifecycle fix semantic highlighter; desired/applied state; safe rebuild; synthetic-change guard; focus/IME/selection gating; DEBUG classification/render tracing; Rust regression tests.
- `crates/nexus-app/src/main.rs` → DEBUG-лог фактически установленной semantic palette (`editor.foreground`, green/red/turquoise/pale-green roles).
- `scripts/audit-gpui-component-highlighter-lifecycle.py` → расширен с 4 до 7 exact-source lifecycle assumptions, включая свойства `set_value`, на которых основан compatibility rebuild.
- `scripts/validate-iteration-91.py` → только forward compatibility для нового `Window`-aware semantic repaint signature и iteration-94 lineage; semantic assertions сохранены.
- `scripts/validate-iteration-92.py` → только forward compatibility signature/lineage; alias/prefix/query/palette assertions сохранены.
- `scripts/validate-iteration-93.py` → iteration-93 no-mutation restriction сохраняется для самой iteration 93, а later candidate допускается только при explicit guarded rebuild contract.
- `scripts/validate-iteration-94.py` → новый source contract runtime fix + DEBUG observability, 12 checks.
- `scripts/check.sh` → iteration-94 validator добавлен до native Cargo gates.
- `docs/ITERATION_94_SEMANTIC_HIGHLIGHT_RUNTIME_REPAIR_2026-08-11.md` → root cause, exact runtime mechanism, DEBUG trace map, acceptance matrix, remaining renderer debt.
- `docs/IMPLEMENTATION_STATUS.md` → актуальный iteration-94 runtime status.
- `docs/iteration_reports/nexus-terminal-iteration-94-report.md` → копия данного отчёта внутри полного repo.
- `.llm/project.json` → iteration 94, authoritative source/hash, candidate path, validator и актуальные limitations.
- `.llm/decisions.md` → узкое supersede iteration-93 repaint restriction, invariants compatibility bridge и logging policy.
- `CHANGELOG.md` → запись `0.3.94`.
- `BUILD_AND_VALIDATION_NOTE.md` → exact target-Mac debug/run command и native release gates.
- `MANIFEST.sha256` → пересобран по финальному clean source tree; проверяется перед упаковкой и повторно после clean-unpack.

## Архитектурные решения, важные для следующих итераций

- `SemanticDecorationSnapshot` остаётся source of truth. Runtime fix не меняет command/path semantic authority.
- `InputState` остаётся единственным владельцем draft/cursor/selection/IME/undo. Compatibility rebuild повторно задаёт **то же значение** только как framework lifecycle trigger, не создаёт второй editor и не принимает/исполняет текст.
- Desired и applied renderer state должны оставаться раздельными, пока используется dynamic query bridge. Нельзя снова считать `LanguageRegistry::register` эквивалентом live paint.
- Нельзя вызывать `set_highlighter` в состоянии, где Nexus не может безопасно гарантировать rebuild: blur/active selection/IME должны defer, а не очищать renderer.
- Synthetic framework repaint event не является user edit. Он не должен менять editor generation и запускать completion/path/Cactus/AI.
- DEBUG target `nexus::composer_semantics` — основной будущий triage path. По одному trace можно разделить defect на classifier, semantic range merge, renderer token/capture, query registration/rebuild или theme/paint.
- Same-value rebuild — compatibility bridge pinned `gpui-component 0.5.1`, а не конечная архитектура. Preferred cleanup остаётся arbitrary UTF-8 byte-range presentation seam в compile-verified exact dependency line.
- Broad GPUI upgrade не включён и не должен быть скрыто связан с этим исправлением.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Финальный source-tree validation пройден после очистки cache artifacts. |
| `TERM=xterm bash scripts/check.sh` | failed | Весь pre-Cargo contour прошёл; script остановился только на первом native gate: `cargo: command not found` (exit `127`). |
| `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-94.py` | passed | Все historical dependency-free contracts 58–94 прошли. Semantic: 91 `17/17`, 92 `17/17`, 93 `10/10`, 94 `12/12`. |
| `python3 scripts/audit-gpui-component-highlighter-lifecycle.py /workspace/projects/nexus-terminal/incoming/gpui-component-state-v0.5.1-raw.rs` | passed | `7/7`: подтверждены blocker iteration 93 и exact `set_value` rebuild assumptions iteration 94. |
| `python3 tools/intent-training/evaluate_router.py` | passed | Holdout multi accuracy `0.8333`, top3 `1.0`; existing advisory command-regression diagnostic retained. |
| `python3 tools/intent-training/evaluate_action_router.py` | passed | Reviewed rows `76`, top1 `0.8947`, top3 `1.0`, critical top1 `16/16`, leakage `0`. |
| `python3 tools/intent-training/evaluate_tip_gate.py` | passed | Reviewed accuracy `0.8696`, visible precision `1.0`, leakage `0`. |
| `python3 tools/intent-training/evaluate_tip_policy.py` | passed | failures `0`, reviewed visible precision `1.0`. |
| `python3 tools/intent-training/validate_model_bundle.py` | passed | Tip-gate binary layout valid; pre-Cactus bundle `1.095 MiB < 4 MiB`. |
| `bash -n scripts/setup-cactus-needle.sh` / `prepare-cactus-needle.sh` / `run-dev.sh` / `dev-macos.sh` / `package-macos.sh` | passed | Bash syntax exit `0`. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax exit `0`. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh: command not found`. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found`; `rustfmt` unavailable. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found`. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found`; Clippy unavailable. |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found`. |
| target-macOS live GPUI semantic matrix | not-run | Packaging host is Linux and has no AppKit/Metal/macOS runtime. |
| `sha256sum -c MANIFEST.sha256` | passed | Финальный manifest полного source tree проверен перед упаковкой; повторная проверка выполняется на clean-unpack archive. |

## Как собрать / запустить / проверить вручную

```bash
cd <repo>
python3 scripts/static-validate.py
python3 scripts/validate-iteration-91.py
python3 scripts/validate-iteration-92.py
python3 scripts/validate-iteration-93.py
python3 scripts/validate-iteration-94.py
python3 scripts/audit-gpui-component-highlighter-lifecycle.py \
  "$HOME/.cargo/registry/src/<registry>/gpui-component-0.5.1/src/input/state.rs"

cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release

RUST_LOG='nexus::composer_semantics=debug,nexus_ui=info' cargo run -p nexus-app
```

В live test сначала проверить `github-backup`. В debug trace ожидается цепочка:

1. input snapshot текущего draft;
2. `command classification ... state=KnownAlias`;
3. `semantic foreground classification ... kind=CommandExact capture=variable.special`;
4. renderer token `CommandExact / variable.special`;
5. semantic query registration;
6. `semantic highlighter applied and synchronously armed for rebuild`;
7. synthetic same-text Change consumed.

Затем проверить prefix → exact → missing, `uv run --modes`, `echo echo`, pipelines, existing path, direct executable/missing command path, rapid typing/backspace, Unicode/multiline, catalog refresh, selection/IME, blur/focus и undo/redo. Полная матрица находится в `docs/ITERATION_94_SEMANTIC_HIGHLIGHT_RUNTIME_REPAIR_2026-08-11.md`.

## Известные ограничения

- Native Rust compile/fmt/clippy/test не доказаны на packaging host из-за отсутствия toolchain. Source validators не заменяют эту проверку.
- Live GPUI/macOS paint не может быть воспроизведён на Linux host; пользовательский visual test iteration 94 остаётся обязательным.
- Dynamic exact-literal Tree-sitter transport сохраняет известное per-occurrence limitation для одинакового non-command literal в разных semantic roles. Domain byte-range snapshot корректен; окончательное устранение ограничения требует direct range-style seam.
- Compatibility rebuild делает full same-value `InputState::set_value` на semantic query change. Он не создаёт undo entry и не меняет logical draft/generation благодаря guards, но имеет большую внутреннюю стоимость, чем будущий direct range repaint API.
- `current` не обновлён до native target checks в соответствии с project workflow.

## Что важно для следующей итерации

1. На target Mac прогнать `fmt/check/clippy/test` и приложить exact compiler/runtime output, если появятся errors/warnings.
2. Запустить Nexus с `RUST_LOG='nexus::composer_semantics=debug,nexus_ui=info'` и прислать trace для `github-backup`, prefix/exact/missing и `uv run --modes`, если визуальная покраска ещё расходится с контрактом.
3. Если trace доходит до correct capture + applied rebuild, а цвет на экране неверный — следующая диагностика должна идти в `HighlightTheme`/`SyntaxHighlighter` paint resolution, а не обратно в classifier.
4. Если iteration 94 live-fix стабилен, вынести renderer transport на byte-range decorations, чтобы убрать full same-value text-wrapper work и exact-literal limitation, не меняя semantic model.
