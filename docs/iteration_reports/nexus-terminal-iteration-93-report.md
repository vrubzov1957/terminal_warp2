# Nexus Terminal — отчёт по итерации 93

## Статус: PARTIAL

Итерация 93 выполнена поверх `nexus-terminal-iteration-92-result(1).zip` (SHA-256 `2430f7522ed9ceafff12dbc7dbcda0a45d8e4a560cca19eb0b018664c15d7675`), который использован как основной источник истины. `ch_roadmap_1-11(2).md` (SHA-256 `bbea9183ad587b14ca51b1d3aaafabceedb649adae764f413e463347d77f61c1`) использован только как дополнительный продуктовый/архитектурный ориентир. Специализированное semantic ТЗ уже находится в основном репозитории: `docs/NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md`.

Главный результат итерации — найдена и изолирована конкретная причина live-симптома «composer почти постоянно белый». Semantic classifier iteration 91–92 в целом выдаёт нужные роли, но текущий renderer bridge после каждого изменившегося semantic token set вызывает `gpui-component::InputState::set_highlighter`. В pinned `gpui-component 0.5.1` этот вызов сбрасывает уже построенный highlighter, не запрашивая его немедленную полную пересборку. Поэтому после правильного semantic recompute presentation может снова отрисоваться базовым `editor.foreground`.

Runtime-исправление не внесено: безопасный fix требует маленького range-decoration seam внутри exact pinned `InputState`, а исходник зависимости не входит в основной архив и Rust toolchain на упаковочном хосте отсутствует. Вместо опасного `set_value`/empty-insert repaint, второго overlay editor или очередного Tree-sitter literal hack итерация фиксирует воспроизводимый dependency audit, запрещает такие обходы и документирует точный backport path. Candidate не продвигался в `current`.

## Что сделано

- Повторно проверен полный pipeline `InputState → command_segments → command catalog → path truth → SemanticDecorationSnapshot → renderer`.
- Подтверждено, что пользовательский alias-кейс `github-backup` уже классифицируется доменным слоем как `KnownAlias → CommandExact`; проблема находится после classifier.
- Локализован lifecycle-дефект dynamic Tree-sitter adapter: `set_highlighter` уничтожает live highlighter после text-change update и оставляет кадр без semantic renderer.
- Проверено, что простой update `LanguageRegistry` не лечит проблему: query компилируется в живой highlighter при его создании.
- Отброшены unsafe/fragile workaround: text mutation ради repaint, mirrored overlay editor, возврат stock Bash capture competition, per-keypress process probes и broad GPUI migration.
- Добавлен `scripts/audit-gpui-component-highlighter-lifecycle.py`, который на машине с локальным source `gpui-component 0.5.1` проверяет именно контракт `clear highlighter without pending rebuild`.
- Добавлен dependency-free iteration-93 source contract; он проверяет pinned dependency, наличие известного failing bridge, отсутствие draft-mutation workaround, single-InputState invariant и обязательный backport plan.
- `scripts/validate-iteration-92.py` сделан metadata-forward-compatible для iteration 93 без ослабления semantic assertions iteration 92.
- Добавлен отдельный архитектурный документ с backport-планом `TextDecoration`/`TextDecorationCollection`, UTF-8 byte-range правилами и live acceptance matrix.
- Метаданные, CHANGELOG, implementation/build notes и manifest обновлены под iteration 93.

## Изменённые/новые файлы

- `.llm/project.json` → iteration 93, authoritative archive/hash, candidate path, проверки и renderer/toolchain limitations.
- `.llm/decisions.md` → зафиксирован renderer lifecycle root cause и решение не лечить его text mutation/query hacks.
- `CHANGELOG.md` → запись `0.3.93`.
- `BUILD_AND_VALIDATION_NOTE.md` → точный native/backport release gate.
- `docs/IMPLEMENTATION_STATUS.md` → актуальный PARTIAL status semantic renderer.
- `docs/ITERATION_93_SEMANTIC_HIGHLIGHT_RENDERER_LIFECYCLE_AUDIT_2026-08-11.md` → подробный root cause, rejected workarounds, backport plan и acceptance matrix.
- `docs/iteration_reports/nexus-terminal-iteration-93-report.md` → данный отчёт.
- `scripts/audit-gpui-component-highlighter-lifecycle.py` → воспроизводимый audit released `InputState` lifecycle.
- `scripts/validate-iteration-92.py` → только metadata-forward compatibility; функциональные assertions сохранены.
- `scripts/validate-iteration-93.py` → новый dependency-free safety/root-cause contract.
- `scripts/check.sh` → iteration-93 validator до Cargo gates.
- `MANIFEST.sha256` → пересобран перед упаковкой.

## Архитектурные решения, важные для следующих итераций

- `SemanticDecorationSnapshot` остаётся source of truth semantic foreground; classifier не надо менять ради renderer bug.
- `InputState` остаётся единственным владельцем Rope/text/cursor/selection/IME/undo/wrap. Нельзя использовать mirrored editor или мутацию текста как repaint API.
- Dynamic Tree-sitter language/query injection больше не считается приемлемой долгосрочной semantic transport архитектурой.
- Следующий production fix: exact local fork/vendor `gpui-component 0.5.1` + минимальный presentation-only arbitrary UTF-8 byte-range decoration seam, затем прямое применение semantic spans и удаление per-edit highlighter churn.
- Base Bash Tree-sitter после seam может остаться syntax layer; semantic foreground обязан перекрывать его только на собственных ranges.
- Pinned GPUI 0.2.2 нельзя одновременно мигрировать на current upstream только ради decorations: это отдельный dependency upgrade со своей compile/live матрицей.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `TERM=xterm bash scripts/check.sh` | failed | Весь pre-Cargo контур прошёл: `static-validate`, validators 58–93, router/action-router/tip/model gates. Затем workflow штатно остановился на первом native gate: `scripts/check.sh: line 46: cargo: command not found`, exit `127`. |
| `python3 scripts/static-validate.py` | passed | Source/package sanity прошёл; на финальном clean-source запуске 555 файлов, workspace manifest `29cfa3409193`. |
| `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-93.py` | passed | Все dependency-free historical contracts прошли; iteration 91 `17/17`, iteration 92 `17/17`, iteration 93 `10/10`. |
| `python3 scripts/audit-gpui-component-highlighter-lifecycle.py /workspace/projects/nexus-terminal/incoming/gpui-component-state-v0.5.1.rs` | passed | `4/4`: `set_highlighter` очищает live highlighter, не выставляет pending rebuild; render rebuild действительно gated pending flag. |
| `python3 -m compileall -q scripts` | passed | Python scripts компилируются. |
| `sha256sum -c MANIFEST.sha256` | passed | Финальный source manifest проверен после обновления iteration-93 файлов. |
| `bash -n scripts/setup-cactus-needle.sh` / `prepare-cactus-needle.sh` / `run-dev.sh` / `dev-macos.sh` / `package-macos.sh` | passed | Bash syntax checks exit `0`. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax exit `0`. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `bash: zsh: command not found`, exit `127`. |
| `cargo fmt --all -- --check` | not-run | `bash: cargo: command not found`, exit `127`; `rustfmt` также отсутствует в PATH. |
| `cargo check --workspace --all-targets --all-features` | not-run | `bash: cargo: command not found`, exit `127`. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `bash: cargo: command not found`, exit `127`; `clippy-driver` отсутствует в PATH. |
| `cargo test --workspace --all-features` | not-run | `bash: cargo: command not found`, exit `127`. |

## Как собрать / запустить / проверить вручную

```bash
cd <repo>
python3 scripts/static-validate.py
python3 scripts/validate-iteration-93.py
python3 scripts/audit-gpui-component-highlighter-lifecycle.py \
  "$HOME/.cargo/registry/src/<registry>/gpui-component-0.5.1/src/input/state.rs"
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
cargo run -p nexus-app
```

После backport renderer seam вручную проверить матрицу из `docs/ITERATION_93_SEMANTIC_HIGHLIGHT_RENDERER_LIFECYCLE_AUDIT_2026-08-11.md`, особенно `github-backup`, prefix→exact→missing, `uv run --modes`, pipelines, existing path, rapid typing/backspace, Unicode, multiline, selection/IME/undo и catalog refresh без изменения draft.

## Известные ограничения

- Live semantic foreground в iteration 93 **ещё не исправлен**: текущий production bridge продолжает использовать dynamic `set_highlighter`, поэтому исходный белый-render symptom остаётся до dependency seam.
- В основном архиве нет vendored source `gpui-component 0.5.1`; автоматически менять внешний crate без полного source/lock/license ownership не стали.
- Упаковочный host не имеет Rust toolchain и zsh, поэтому native compile/fmt/clippy/test и macOS GPUI acceptance не подтверждены.
- `current` не обновлён.

## Что важно для следующей итерации

1. Получить exact source `gpui-component 0.5.1` как локальный vendored dependency с Apache-2.0 notice и lockfile discipline.
2. Backport только presentation decoration collection/range seam, совместимый с GPUI 0.2.2; не тянуть current Zed GPUI.
3. Добавить API установки/очистки semantic foreground ranges, который вызывает repaint без изменения text/history/selection/IME.
4. Перевести `CommandExact/Prefix/Missing`, `Subcommand` и `ExistingPath` с dynamic language query на ranges; убрать per-edit `set_highlighter`.
5. Добавить Rust tests для precedence, UTF-8 boundaries, stale generation и no-text-mutation.
6. Прогнать полный target-Mac `fmt/check/clippy/test`, затем live matrix; только после этого продвигать `current`.
