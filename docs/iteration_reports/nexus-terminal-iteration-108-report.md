# nexus-terminal — iteration 108 report

## Статус: PARTIAL

Исправление fullscreen/alternate-screen геометрии реализовано на authoritative-срезе `archive_v107.zip` и прошло доступные dependency-free regression checks. Статус остаётся `PARTIAL`: текущий хост — Linux без `cargo`/`rustc`/`rustfmt`/`clippy`, `just` и `zsh`, поэтому обязательные Rust/macOS/GPUI runtime gates и живую проверку Vim/tmux нельзя считать пройденными.

Основной архив этой итерации — `archive_v107.zip`. `ch_roadmap_1-11.md` использован только как продуктовый/архитектурный ориентир, `current-107.png` — как evidence текущего дефекта, `ghosttty-107.png` — как визуальный reference fullscreen-поведения. `/workspace/projects` на доступном хосте отсутствует, поэтому сохранённый `current` не применялся и не обновлялся. В supplied archive есть несогласованность lineage: встроенный iteration-107 report описывает файлы/metadata, которых в самом архиве уже нет (например, validator 107); по заданному приоритету архив оставлен источником истины, без реконструкции отсутствующего iteration-107 содержимого.

## Что сделано

- Прослежены обе существующие ветки PTY resize: native/block viewport через `ResizeHandle` и classic/alternate-screen capture через callback `gpui_terminal::TerminalView`.
- Исправлен stateful handoff между владельцами геометрии. Последний реально запрошенный PTY winsize теперь хранится в общем bounded state и обновляется как block/native resize-путём, так и capture callback.
- Пока `TerminalView` скрыт за block timeline, его internal grid синхронизируется с фактическими block-mode rows/columns. Это устраняет stale-grid случай, при котором при входе Vim/Helix/tmux capture мог не инициировать нужный PTY resize.
- Исправлен обратный handoff: после выхода из fullscreen/TUI pane знает размер, который последним установил capture callback, и не пропускает возврат к измеренной block/native геометрии даже если она совпадает с размером до запуска TUI.
- `TerminalView` сохранён единственным PTY geometry owner, пока видим classic/alternate-screen capture. Второй fullscreen estimator, process-name detection и shell-specific workaround не добавлялись.
- Capture surface получил `min_w_0`, чтобы flex-контейнер не удерживал нежелательную минимальную ширину.
- По supplied current screenshot обработан связанный product-chrome случай: открытый persistent side panel больше не перекрывает настоящий `AlternateScreenCapture`. Его boolean/section state не меняется; при выходе из TUI panel появляется обратно. Native/block, inline passthrough и classic fallback сохраняют прежнее поведение панели.
- Добавлены Rust regression helpers/tests для hidden-grid handoff и для mode-specific side-panel visibility, а также dependency-free iteration-108 validator.
- Обновлены архитектурная запись, implementation status, changelog, build/validation note и `.llm` metadata/decisions.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → shared latest-winsize state, block→capture и capture→block handoff, hidden `TerminalView` grid synchronization, public alternate-screen state query, capture width hardening и regression test.
- `crates/nexus-ui/src/workspace.rs` → side panel не рендерится поверх true alternate-screen capture, но его состояние сохраняется; добавлен pure regression helper/test, подтверждающий неизменность normal-mode semantics.
- `scripts/validate-iteration-108.py` → статический контракт на shared PTY geometry state, ownership ordering, hidden-grid sync, capture callback, side-panel suppression и preserved native/block geometry.
- `scripts/check.sh` → iteration-108 validator добавлен после последнего реально присутствующего в authoritative archive validator 106; отсутствующий validator 107 не реконструировался.
- `docs/ITERATION_108_FULLSCREEN_CAPTURE_PTY_GEOMETRY_2026-08-12.md` → root-cause, invariants, correction и target-Mac acceptance matrix.
- `docs/IMPLEMENTATION_STATUS.md` → статус и scope iteration 108.
- `CHANGELOG.md` → запись 0.3.108.
- `BUILD_AND_VALIDATION_NOTE.md` → target-Mac gate для fullscreen PTY geometry.
- `.llm/decisions.md` → зафиксированы cross-owner winsize, mode-exclusive geometry ownership и alternate-screen product-chrome policy.
- `.llm/project.json` → project-id `nexus-terminal`, iteration 108, authoritative source hashes, команды и реальные ограничения текущего хоста.
- `docs/iteration_reports/nexus-terminal-iteration-108-report.md` → репозиторная копия этого отчёта.
- `MANIFEST.sha256` → пересобран после финализации repository payload; manifest не хеширует сам себя.

## Архитектурные решения, важные для следующих итераций

1. В pane по-прежнему только два geometry owner, и они mode-exclusive: measured timeline viewport для native/block и `TerminalView` canvas для classic/alternate-screen capture. Нельзя снова вводить конкурирующий capture resize из pane/window estimate.
2. PTY winsize — shared runtime state между этими владельцами. Pane-local «последний block size» недостаточен, потому что capture callback тоже меняет реальный PTY.
3. Lossless hidden `TerminalView` mirror должен следовать реальной block-mode grid geometry, иначе его внутреннее состояние не является надёжной базой для следующего capture takeover.
4. Fullscreen compatibility исправляется protocol/layout state, а не распознаванием `vim`, `tmux`, `hx`, `htop` по process name.
5. Persistent side panel остаётся overlay для обычного terminal UX, чтобы не переформатировать blocks при открытии панели. Для true `AlternateScreenCapture` это presentation chrome временно скрывается, не меняя user preference.
6. Native/block measured geometry из iteration 45/47 (реальный `ListState` viewport, shaped cell width, 40 px content inset) не изменена.

## Проверки

| Команда | Статус | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | финальный source tree проходит repository static contracts |
| `python3 scripts/validate-iteration-100.py` … `106.py` | passed | 19/19, 25/25, 19/19, 19/19, 14/14, 14/14, 13/13 |
| `python3 scripts/validate-iteration-108.py` | passed | PTY handoff, hidden-grid, capture owner, panel suppression и preserved block geometry contracts |
| `python3 scripts/validate-iteration-45.py` | passed | исходный measured native/block PTY geometry contract всё ещё выполняется |
| `python3 scripts/validate-iteration-59.py` / `60.py` | passed | virtualization/terminal interaction contracts, затрагивающие этот путь, сохранены |
| `python3 scripts/validate-iteration-47.py` / `48.py` / `55.py` | failed / stale historical | exact snapshot assertions уже не evergreen: palette constant, старый `record_snapshot_update` signature и старые changelog/renderer assumptions; failures не относятся к iteration-108 resize diff и подтверждают существующий historical-validator debt |
| `python3 tools/intent-training/evaluate_router.py` | passed | holdout all accuracy 0.8849; top-3 0.9928 |
| `python3 tools/intent-training/evaluate_action_router.py` | passed | top-1 0.8947; top-3 1.0; critical 16/16 |
| `python3 tools/intent-training/evaluate_tip_gate.py` | passed | reviewed visible precision 1.0 |
| `python3 tools/intent-training/evaluate_tip_policy.py` | passed | failures 0; reviewed visible precision 1.0 |
| `python3 tools/intent-training/validate_model_bundle.py` | passed | 1.095 MiB / 4 MiB budget |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python files compile; generated caches removed before packaging |
| `bash -n` для repository shell scripts + Bash integration | passed | синтаксис принят доступным Bash |
| `./scripts/check.sh` | not-run to completion | два запуска остановлены sandbox timeout (120 s и 300 s) в длинной historical validator chain; второй дошёл через iteration 76 без зафиксированной ошибки, но это не считается complete gate. Актуальное окно 100–106/108 запущено отдельно и прошло |
| `./scripts/bootstrap-macos.sh` | failed / unavailable | `bootstrap-macos.sh must run on macOS` (текущий хост Linux) |
| `just verify-gpui-patch` | failed / unavailable | `just: command not found` (exit 127) |
| `cargo fmt --all -- --check` | failed / unavailable | `cargo: command not found` (exit 127) |
| `./scripts/prepare-gpui-component-semantic-patch.sh` | failed / unavailable | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | failed / unavailable | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | failed / unavailable | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | failed / unavailable | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `cargo build -p nexus-app --release` | failed / unavailable | `cargo: command not found` (exit 127) |
| `just run` | failed / unavailable | `just: command not found` (exit 127) |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | failed / unavailable | `zsh: command not found` (exit 127) |
| `sha256sum -c MANIFEST.sha256` | passed | финальный payload hashes совпали |
| result ZIP test + clean-unpack manifest/static/iteration-108 checks + forbidden-artifact scan | passed | archive читается, clean source contract сохранён |

Отсутствие native toolchain — именно причина `PARTIAL`: dependency-free checks подтверждают source contracts, но не заменяют compile/clippy/test и live PTY/AppKit acceptance.

## Как собрать / запустить / проверить вручную

На целевом macOS host из корня репозитория:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
python3 scripts/static-validate.py
python3 scripts/validate-iteration-108.py
cargo build -p nexus-app --release
just run
```

Manual fullscreen acceptance:

1. В обычном native/block prompt выполнить `stty size` и сохранить rows/cols.
2. Открыть правую persistent panel, затем выполнить `vim -Nu NONE` (или `hx`, `tmux`, `less`). При настоящем alternate screen панель должна временно исчезнуть, а terminal surface — остаться полностью видимой.
3. В Vim выполнить `:set columns? lines?`; изменить размер окна несколько раз и включить/выключить macOS fullscreen. `columns`/`lines` должны следовать видимой capture surface без застревания на исходном block размере и без resize oscillation.
4. Выйти `:q`. Ранее открытая side panel должна вернуться с тем же состоянием/section. Снова выполнить `stty size`: shell должен вернуться к measured native/block geometry.
5. Повторить с закрытой side panel, затем с `tmux`/`hx` или другим TUI, чтобы проверить не Vim-specific path.
6. После выхода выполнить обычные длинные non-fullscreen команды и проверить, что block wrapping, composer width, selection, scroll virtualization и side-panel overlay ведут себя как до iteration 108.
7. Отдельно пройти совместимость из `docs/COMPATIBILITY.md`: Vim/Neovim/tmux/less/fzf/htop, rapid resize, alternate-screen enter/exit, keyboard routing и mouse reports.

## Известные ограничения

- На текущем хосте не было возможности скомпилировать Rust workspace, запустить Clippy/tests или проверить точный GPUI/AppKit layout/runtime на Mac.
- Live доказательство фактических `TIOCSWINSZ`/`TIOCGWINSZ` transitions для Vim/tmux остаётся target-Mac acceptance gate.
- Supplied archive содержит stale iteration lineage metadata относительно своего embedded iteration-107 report. Iteration 108 не пытается восстановить отсутствующие файлы по тексту отчёта.
- Canonical `scripts/check.sh` остаётся тяжёлой historical chain и на этом sandbox не завершилась за 300 секунд; это отдельный QA-maintenance debt, не исправлявшийся в geometry iteration.
- Side panel скрывается только для true `AlternateScreenCapture`; classic terminal fallback и explicit inline capture намеренно сохраняют прежний product-chrome contract.

## Что важно для следующей итерации

1. На reference Mac обязательно прогнать native Rust gates и manual matrix выше до promotion в `current`/SUCCESS.
2. Снять фактические `stty size` / Vim `columns`+`lines` до, во время и после alternate-screen takeover, включая resize и macOS fullscreen transitions.
3. Если останется mismatch, собирать evidence по callback-issued rows/cols и measured TerminalView canvas, а не добавлять process-specific workaround или возвращать whole-window estimate.
4. Проверить side panel open→Vim→exit sequence: UI preference должен сохраняться, а panel не должен участвовать в fullscreen PTY geometry.
5. Отдельной QA-итерацией стоит укоротить/сделать evergreen historical `scripts/check.sh`, чтобы canonical gate не тратил минуты на snapshot-era validators до актуальных checks.
6. После успешного target-Mac gate можно promoted candidate в persistent `/workspace/projects/nexus-terminal/current`; в этой среде promotion сознательно не выполнялся.
