# nexus-terminal iteration 61 report

## Статус: PARTIAL

Target-macOS compiler feedback from iteration 60 has been applied, and the requested popup/terminal wheel isolation has been implemented with dependency-free regression contracts. Status remains `PARTIAL` because the packaging host has no Rust toolchain or Zsh and is Linux, so the mandatory Rust/macOS GPUI gates cannot be executed here. Per repository policy, this candidate is not promoted to `/workspace/projects/nexus-terminal/current` until the target-Mac checks pass.

## Входные материалы и их роль

- `nexus-terminal-iteration-60-result.zip` — **основной source slice for iteration 61**. This is the candidate the user actually compiled and tested.
- Target-macOS compiler output from the user — **authoritative diagnostic supplement**. It reports `E0599` for `UniformListScrollHandle::offset` and `set_offset`, with `gpui_component::scroll::ScrollbarHandle` identified as the missing trait import.
- `nexus-terminal-iteration-60-report.md` — **continuity record** for iteration 60 decisions and unresolved target-Mac gates.
- `/workspace/projects/nexus-terminal/current` remains the preserved iteration-59 baseline and was not overwritten because iteration 60/61 has not yet passed native gates.

No unrelated archives or alternative project slices were mixed into this candidate.

## Что сделано

1. Fixed the reported compilation blocker without changing the intended Git Review architecture: `ScrollbarHandle` is imported from `gpui_component::scroll`, placing the trait methods `offset()` and `set_offset()` for `UniformListScrollHandle` in scope.
2. Kept the iteration-60 split Git Review routing intact: horizontal trackpad input continues to use the horizontal `ScrollHandle`, while vertical input continues to drive the virtual diff list.
3. Native picker overlays (`Ctrl+R`, `Ctrl+T`, `Cmd+Shift+F`, internal commands, Skills) now consume wheel events inside the popup instead of allowing the same gesture to continue into the terminal block timeline.
4. Picker wheel movement uses the existing picker selection/`visible_window` state rather than adding a second pixel-scroll model. Normal pickers follow ranked order; History accounts for its newest-at-bottom visual inversion.
5. Wheel navigation is clamped at the first/last picker result instead of cyclically wrapping at an edge. Existing keyboard picker wrap behavior is unchanged.
6. Mini-app panels now stop bubbled wheel events at the panel boundary. Nested GPUI scrollable areas remain the owners of their own scrolling, but the terminal timeline no longer receives the same wheel gesture afterward.
7. The same wheel boundary was applied to the block context menu, Workspace Search Review, and Git Review surfaces so popup/review scrolling is isolated consistently.
8. Added a Rust regression test for picker wheel ordering/clamping and a dependency-free iteration-61 source contract suite.
9. Updated the historical iteration-60 validator so later iteration metadata does not invalidate iteration-60 guarantees, and wired iteration 61 into the standard validation workflow.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → imports `ScrollbarHandle`; isolates wheel propagation for picker/mini-app/context/review surfaces; adds clamped picker-wheel routing and regression test.
- `scripts/validate-iteration-60.py` → iteration-60 metadata contract made historical so iteration 61 can retain the previous guarantees.
- `scripts/validate-iteration-61.py` → new dependency-free contracts for trait scope and modal wheel ownership.
- `scripts/check.sh` → adds iteration-61 validator before native Rust gates.
- `.llm/project.json` → iteration 61 metadata, source slice, candidate path, test commands, and current environment limitations.
- `.llm/decisions.md` → persistent decisions for trait-scoped GPUI scrolling and modal wheel ownership.
- `docs/ITERATION_61_COMPILE_AND_MODAL_SCROLL_2026-08-07.md` → architecture note and target-Mac acceptance matrix.
- `CHANGELOG.md` → `0.3.61` entry.
- `BUILD_AND_VALIDATION_NOTE.md` → iteration-61 build/validation note.
- `.llm/reports/nexus-terminal-iteration-61-report.md` → this report inside project state.
- `docs/iteration_reports/nexus-terminal-iteration-61-report.md` → archival report copy.
- `MANIFEST.sha256` → regenerated after finalization.

## Архитектурные решения, важные для следующих итераций

- The compiler error was a **trait-scope failure**, not evidence that `UniformListScrollHandle` or the split Git Review routing should be replaced. Keep one established scroll owner per surface.
- Popup wheel input is modal. A wheel gesture must terminate in the visible popup/review surface and must never simultaneously mutate terminal timeline position.
- Picker overlays continue to own **selection state**, not a separate pixel offset. Their visible window follows selection, preserving a single authoritative picker model.
- History keeps its newest-at-bottom presentation, so mouse-wheel direction is mapped through that visual inversion. Mouse wheel is edge-clamped; keyboard navigation remains cyclic.
- Nested mini-app/review scrollables remain standard GPUI scroll owners. Parent popup handlers exist to stop bubbling to unrelated underlying surfaces, not to reimplement child scrolling.
- Do not promote the candidate to `current` until target-Mac compile/lint/test and runtime wheel interaction pass.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Workspace/source validation passed. |
| `python3 scripts/validate-iteration-58.py` | passed | Historical iteration-58 contracts passed. |
| `python3 scripts/validate-iteration-59.py` | passed | Historical iteration-59 contracts passed. |
| `python3 scripts/validate-iteration-60.py` | passed | Historical iteration-60 contracts passed after metadata handoff. |
| `python3 scripts/validate-iteration-61.py` | passed | 10/10 iteration-61 compile/scroll ownership contracts passed. |
| `bash -n scripts/check.sh` | passed | Check workflow shell syntax valid. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax valid. |
| `python3 -m py_compile scripts/validate-iteration-60.py scripts/validate-iteration-61.py` | passed | Validators compile; generated cache removed. |
| `bash scripts/check.sh` | failed | All dependency-free validators pass, then host stops at `cargo: command not found` (exit 127). |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` unavailable on packaging host. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo` unavailable. This is the first authoritative target-Mac compiler gate after the reported `E0599` fix. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo` unavailable. |
| `cargo test --workspace --all-features` | not-run | `cargo` unavailable. |
| `cargo build -p nexus-app --release` | not-run | `cargo` unavailable. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` unavailable. |
| GPUI modal wheel runtime acceptance | not-run | Requires the target macOS app runtime and real mouse/trackpad interaction. |
| `sha256sum -c MANIFEST.sha256` | passed | All 393 packaged repository file hashes verified after final report copies were written. |

## Как собрать / запустить / проверить вручную

From repository root on the target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Manual acceptance:

1. Start with the exact command that previously failed. Compilation must pass the former `pane.rs` `offset`/`set_offset` errors. If a new compiler error appears, preserve its complete diagnostic for the next iteration.
2. Open `Ctrl+R` with enough history to exceed the visible rows. Scroll over the picker. Only picker rows/selection should move; the terminal block scrollbar and block position must remain unchanged.
3. Repeat with `Ctrl+T`, `Cmd+Shift+F`, `/` internal command picker and `/skill`/Skills picker.
4. Open a mini-app with a path/output list large enough to scroll. Wheel over its scrollable content: the mini-app content should move, terminal blocks should not.
5. Open a long block context menu and wheel over it; only the menu may move.
6. Open Workspace Search Review and Git Review. Their own file/content/diff areas should scroll normally, with no scroll leaking into terminal history.
7. In Git Review split layout, verify vertical wheel movement scrolls diff rows and horizontal trackpad movement pans the no-wrap split columns.

## Известные ограничения

- Native Rust compilation is not available in this environment, so source-level correction of the reported `ScrollbarHandle` error is not yet equivalent to a successful target-Mac `cargo check`.
- GPUI wheel propagation order and nested native scrollbar behavior require real runtime verification on macOS. The code follows the existing event-bubbling pattern already used by the project, but this cannot be proven by the dependency-free checks alone.
- Remote workspace file search remains intentionally disabled in SSH panes until a real remote search service exists.
- Iteration 61 remains a candidate and is not promoted to `current`.

## Что важно для следующей итерации

- Run `cargo check` first. The iteration-60 errors could have hidden later diagnostics, so any new compiler output should be treated as continuation of compiler discovery rather than unrelated breakage.
- Then run `clippy -D warnings` and tests before further feature work.
- Runtime-test wheel isolation with both a discrete mouse wheel and a Mac trackpad, especially nested mini-app scrollables and Git Review split layout.
- If a popup still leaks wheel input, fix ownership at the popup/event boundary. Do not disable scrolling globally or add a second terminal timeline scroll state.
