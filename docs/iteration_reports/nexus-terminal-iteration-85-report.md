# Nexus Terminal — Iteration 85 report

## Статус: PARTIAL

Кодовая итерация собрана как полный candidate repository и dependency-free проверки пройдены. Native Rust/GPUI проверки на packaging host выполнить нельзя: в окружении отсутствуют `cargo`, `rustc`, `rustfmt`, `clippy`, `just` и `zsh`. Поэтому `/workspace/projects/nexus-terminal/current` не продвигался; target-Mac `fmt/check/clippy/test` и ручная проверка drag/drop остаются обязательным gate.

## Что сделано

- Разобран `it84run.md` по всему Cactus pipeline: 31 локальный enqueue, только 1 реальный native Needle inference и ровно 3 внешних LLM-запроса; все внешние запросы были explicit Ctrl+Y.
- Устранён выявленный лишний LLM fallback: explicit Ctrl+Y теперь допускает до 2 секунд на cold local Cactus, тогда как automatic tips сохраняют строгий configured deadline.
- Добавлен causal slow-result log с deadline/elapsed/function-call/tool/confidence.
- Повторный Ctrl+Y не создаёт дубликат provider request, если online fallback для той же editor generation уже выполняется.
- Cactus online output budget уменьшен с iteration-84 recovery envelope до 128–256 tokens после подтверждения, что reasoning отключён и реальные ответы занимают 6–16 tokens.
- Prompt обновлён до `cactus-online-v4`: direct command приоритетен; разрешены короткий pipe и простой one-line shell expression только при необходимости; запрещены multiline/heredoc/functions/loops/deep nesting/generated code/package install.
- В structured request добавлен bounded positive hint доступных Cactus recipe dependencies; он явно не трактуется как полный PATH catalog.
- Сохранены verified platform/shell/CWD, strict one-command JSON contract, local parser, reasoning-off OpenRouter route и credential redaction.
- Убрано визуальное растягивание trace-строк thread-name padding; target/file/line/generation/turn-id диагностика сохранена.
- Tab reorder переведён с ручного mouse-state workaround на GPUI 0.2.2 native typed drag/drop: `on_drag`, `on_drag_move`, `drag_over`, `on_drop`, drag preview и live slot reorder.
- Левый press таба выбирает вкладку, не останавливая gesture propagation; right-click остаётся tab-owned; `WindowControlArea::Drag` остаётся только на пустых областях шапки.
- Historical validators 81/82 сделаны forward-compatible с новым framework-owned DnD и новым bounded Cactus contract; их исходные safety invariants не отключены.

## Изменённые/новые файлы

- `crates/nexus-ai/src/lib.rs` → Prompt v4, 128–256 token budget, bounded positive command availability hints, pipeline/one-line expression policy, regression tests.
- `crates/nexus-ui/src/pane.rs` → explicit local cold-start deadline, provider-request dedupe, fallback trigger/hint diagnostics.
- `crates/nexus-local-intent/src/worker.rs` → causal slow-result logging with deadline and selected tool.
- `crates/nexus-app/src/main.rs` → trace formatting without padded thread-name column.
- `crates/nexus-ui/src/workspace.rs` → GPUI native typed tab drag/drop, drag preview, live reordering and drop feedback.
- `scripts/validate-iteration-81.py` → forward-compatible preservation of iteration-81 invariants.
- `scripts/validate-iteration-82.py` → forward-compatible preservation of iteration-82 invariants.
- `scripts/validate-iteration-84.py` → forward-compatible checks for evolved output budget/prompt/trace formatting.
- `scripts/validate-iteration-85.py` → new source contract for Cactus efficiency and native GPUI DnD.
- `scripts/check.sh` → iteration-85 validator wired before Cargo gates.
- `docs/ITERATION_85_CACTUS_EFFICIENCY_AND_NATIVE_TAB_DRAG_2026-08-10.md` → target-log analysis, prompt/pipeline decision and GPUI 0.2.2 API rationale.
- `docs/IMPLEMENTATION_STATUS.md` → iteration-85 candidate status.
- `docs/iteration_reports/nexus-terminal-iteration-85-report.md` → repository copy of this report.
- `.llm/project.json` → iteration 85 candidate lineage/commands/limitations.
- `.llm/decisions.md` → persistent architecture decisions for this iteration.
- `CHANGELOG.md` → iteration-85 summary.
- `BUILD_AND_VALIDATION_NOTE.md` → current native validation state and target commands.
- `MANIFEST.sha256` → regenerated complete source manifest.

## Архитектурные решения, важные для следующих итераций

- Network fallback stays explicit-only. Automatic typing can use local gates/models but may never invoke an external LLM provider.
- Passive and explicit Cactus inference have different latency contracts. Passive UX optimizes immediacy; explicit Ctrl+Y may wait for a cold local model to avoid unnecessary network cost.
- The online fallback still returns exactly one command because Tab has one acceptance target. Pipelines/one-line expressions expand representational power, not the number of suggestions.
- `known_available_commands` is a positive bounded hint for Cactus recipe dependencies, not an authoritative complete PATH inventory.
- OpenRouter reasoning remains disabled for command generation; strict schema + strict local parser are both required.
- Repeated explicit input must not duplicate an in-flight network turn for the same editor generation.
- Tab reordering is owned by GPUI's typed DnD APIs. Do not reintroduce raw mouse-button polling/manual drag state unless a pinned-GPUI regression is demonstrated.
- Platform window dragging belongs only to explicit blank `WindowControlArea::Drag` surfaces; tabs are normal interactive elements.

## Проверки

- `python3 scripts/static-validate.py` → **passed** → 528 source files; workspace manifest fingerprint `9ce509531c0b`.
- `python3 scripts/validate-iteration-{58..85}.py` (all existing validators in this range) → **passed** → all historical contracts passed; iteration 85: 22/22.
- `bash scripts/check.sh` → **failed (environment after pre-Cargo gates passed)** → all dependency-free validators/model evaluators completed successfully, then the script stopped at `cargo fmt` with `cargo: command not found` (exit 127).
- Family Router / Action Router / TipGate / combined tip-policy / model-bundle gates inside `scripts/check.sh` → **passed** → reviewed Action Router top-3 = 1.0, critical top-1 = 16/16; TipGate reviewed visible precision = 1.0; combined tip-policy failures = 0; pre-Cactus artifact bundle = 1.095 MiB under the 4 MiB budget.
- Python source compile check (`compile(...)` over `scripts/**/*.py` and `tools/**/*.py`) → **passed** → 79 files.
- `bash -n` over repository Bash scripts → **passed** → 8 files.
- Python `json` / `tomllib` parse over repository configs → **passed** → 11 JSON and 40 TOML files.
- `cargo fmt --all -- --check` → **not-run** → `cargo`/`rustfmt` absent on packaging host.
- `cargo check --workspace --all-targets --all-features` → **not-run** → `cargo`/`rustc` absent on packaging host.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` → **not-run** → `cargo`/`cargo-clippy` absent on packaging host.
- `cargo test --workspace --all-features` → **not-run** → `cargo`/`rustc` absent on packaging host.
- `zsh -n` integration scripts → **not-run** → `zsh` absent on packaging host.
- `MANIFEST.sha256` verification → **passed after final manifest regeneration**.
- Result ZIP `unzip -t` and manifest verification from a fresh extraction → **passed after final artifact assembly**.

## Как собрать / запустить / проверить вручную

```bash
cd <repository-root>
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run-ai-trace
```

For normal run after validation:

```bash
just run
```

Manual acceptance is described in `docs/ITERATION_85_CACTUS_EFFICIENCY_AND_NATIVE_TAB_DRAG_2026-08-10.md`.

## Известные ограничения

- Native compile/Clippy/tests and live GPUI drag/drop cannot be proven on the Linux packaging host without the Rust/macOS toolchain.
- Smooth interpolated tab-position animation is not separately implemented; the pinned GPUI native drag preview, live slot movement and `drag_over` highlight are the intentional feedback primitives. Target-Mac acceptance must confirm they feel native before adding a custom animation layer.
- The positive command hint is intentionally not a full PATH inventory; prompt policy remains responsible for normal base-OS utilities outside the Cactus dependency set.
- The app-local AES-256-GCM AI credential store remains basic at-rest protection, not OS-Keychain-grade same-user process isolation.
- Transitive future-Rust warnings for `block 0.1.6` and `proc-macro-error2 2.0.1` remain tracked dependency debt.

## Что важно для следующей итерации

- Bring back target-Mac outputs for `fmt/check/clippy/test` first; repair any compile/API mismatch before adding more UX.
- Include a `just run-ai-trace` sample of one local-hit Ctrl+Y and one genuine online fallback. The expected invariant is no automatic provider turns and no duplicate in-flight provider turn for the same generation.
- Record `nexus::tab_drag` logs while dragging at least first→middle, middle→last and last→first, plus a plain click and a blank-titlebar window drag.
- If native GPUI DnD compiles but does not produce the expected movement, debug the pinned 0.2.2 event/hitbox behavior rather than layering another manual drag state machine over it.
