# nexus-terminal iteration 60 report

## Статус: PARTIAL

Реализация запрошенного scope завершена на уровне исходного кода и dependency-free контрактов. Статус не повышен до `SUCCESS`, потому что packaging host не содержит `cargo`, `rustc`, `rustfmt` и `zsh`, работает под Linux и не может выполнить обязательные Rust/macOS GPUI/Metal проверки или реальный SSH runtime acceptance. По правилам проекта кандидат не продвигается в `current` до этих проверок.

## Входные материалы и их роль

- `archive_v59.zip` — **основной архив и источник истины итерации**.
- `ch_roadmap_1-11.md` — **архитектурный/продуктовый ориентир**, использован для проверки инвариантов terminal truth, session restore, remote/search boundaries.
- `logs-59.md` — **диагностический материал**, подтверждает состояние runtime iteration 59; не применялся как кодовый патч.
- `current-59-1.png` — **визуальный снимок текущего UI**.
- `warp-59-1.png` — **визуальный референс** для tab/composer/restored-session chrome.

Других архивов или альтернативных срезов проекта в этой итерации не применялось.

## Что сделано

1. Исправлена логика цвета вкладок: стандартные неактивные вкладки используют более тёмный фон приложения, активная вкладка более светлую surface; пользовательские цвета сохраняют тот же принцип через затемнение только неактивного swatch.
2. Сообщение о восстановленной сессии в обоих путях timeline стало центрированным inline-контекстом без рамки, карточного фона и скруглённой обводки.
3. Нижний editor/composer лишён собственной rounded/bordered/background карточки и визуально живёт на общей поверхности composer, ближе к предоставленному Warp reference.
4. Возвращён всегда видимый вертикальный scrollbar, напрямую связанный с GPUI `ListState`, поэтому thumb показывает реальную позицию в гетерогенном списке блоков.
5. Исправлен exact-bottom selection/hover bug: hit testing получил bounded fallback вокруг логической позиции `ListState` и отдельное покрытие хвоста, если requested/materialized range от render pipeline отстаёт.
6. SSH reconnect больше не выбрасывает историю вкладки: перед заменой pane сохраняются bounded snapshot, draft и `TabLineageId`, после чего они seed-ятся в новую SSH session. Старый remote process при этом честно не считается восстановленным.
7. Rich semantic renderer теперь сохраняет terminal underline decorations. Existing Cmd-hover/Cmd-click semantic targets продолжают работать, поэтому переключение в semantic mode больше не должно само по себе убирать подчёркивания из `eza`/OSC-style output.
8. `clear` интегрирован через PTY/VT signal: full-display erase `CSI 2J`/`3J` вне alternate screen помечает semantic history удалённой и увеличивает visual epoch. Это не парсинг строки команды. Synthetic restored/mini-app blocks также удаляются при смене epoch. Alternate-screen clear не трогает shell history.
9. `Cmd+Shift+F`/workspace file search в SSH pane теперь блокируется с понятным status message вместо ошибочного запуска локального поиска. Настоящий remote grep/SFTP search оставлен отдельной будущей веткой.
10. Добавлены regression/source contracts iteration 60, обновлён общий `scripts/check.sh`, а iteration-59 validator сделан историческим, чтобы он продолжал проверять собственные гарантии после перехода metadata на iteration 60.

## Изменённые/новые файлы

- `crates/nexus-ui/src/workspace.rs` → tab color state logic; общие persistence caps; сохранение SSH tab lineage/history/draft при reconnect.
- `crates/nexus-ui/src/pane.rs` → SSH search guard; restored notice/composer styling; `ListState` scrollbar; bottom-tail pointer hit-test fallback; restored/synthetic visual-epoch clearing; rich underline preservation; regression test helper.
- `crates/nexus-terminal/src/projection.rs` → единый semantic visual-history clear helper; PTY `CSI 2J/3J` integration; alternate-screen guard; projection regression tests.
- `scripts/validate-iteration-59.py` → iteration-59 metadata check переведён в historical-registration contract, чтобы не требовать, что проект навсегда остаётся на iteration 59.
- `scripts/validate-iteration-60.py` → новый dependency-free contract suite по всем ключевым изменениям iteration 60.
- `scripts/check.sh` → добавлен iteration-60 validator; native Rust checks выстроены в `fmt → check → clippy → test`.
- `.llm/project.json` → iteration 60, новый candidate path, источники текущей итерации, test commands и актуальные ограничения среды.
- `.llm/decisions.md` → постоянные решения по PTY clear, SSH lineage/history, remote search boundary, scrollbar/hit-test и semantic decorations.
- `docs/ITERATION_60_TERMINAL_UX_AND_SESSION_CONTINUITY_2026-08-07.md` → архитектурная записка и target-Mac acceptance plan.
- `CHANGELOG.md` → запись `0.3.60`.
- `BUILD_AND_VALIDATION_NOTE.md` → build/validation note iteration 60.
- `.llm/reports/nexus-terminal-iteration-60-report.md` → этот отчёт внутри project state.
- `docs/iteration_reports/nexus-terminal-iteration-60-report.md` → архивная копия отчёта рядом с предыдущими итерациями.
- `MANIFEST.sha256` → регенерирован после финализации файлов iteration 60.

## Архитектурные решения, важные для следующих итераций

- SSH reconnect сохраняет **tab lineage + bounded archived context**, но всегда создаёт новую session instance. Никакой ложной «реставрации» умершего remote process.
- `clear` определяется по **terminal-side full-display erase**, а не по тексту введённой команды. Alternate-screen erase изолирован от shell block history.
- GPUI `ListState` остаётся единственным владельцем позиции timeline. Scrollbar не вводит параллельную scroll model.
- Pointer hit testing не может полагаться только на potentially stale render-pipeline range. При interaction разрешён bounded logical-position fallback.
- Rich semantic output обязан сохранять визуальные terminal decorations, уже поддерживаемые direct renderer.
- Пока нет typed remote search service, SSH workspace search должен быть **явно недоступен**, а не давать локальные результаты под remote UX.
- Визуальный clear применяется не только к live projection blocks, но и к pane-owned restored/mini-app synthetic history через `visual_epoch`.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Dependency-free workspace/source validation passed. |
| `python3 scripts/validate-iteration-58.py` | passed | Все historical iteration-58 contracts passed. |
| `python3 scripts/validate-iteration-59.py` | passed | Все 12 historical iteration-59 contracts passed. |
| `python3 scripts/validate-iteration-60.py` | passed | Все 12 iteration-60 contracts passed. |
| `bash -n scripts/check.sh` | passed | Shell syntax valid. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax valid. |
| `python3 -m py_compile scripts/validate-iteration-59.py scripts/validate-iteration-60.py` | passed | Python validators compile successfully; generated cache removed afterwards. |
| `sha256sum -c MANIFEST.sha256` | passed | All 389 packaged repository file hashes verified before artifact creation. |
| `bash scripts/check.sh` | failed | Dependency-free validators pass, then host stops at `scripts/check.sh: line 8: cargo: command not found` (exit 127). |
| `cargo fmt --all -- --check` | not-run | `bash: line 1: cargo: command not found` (exit 127). |
| `cargo check --workspace --all-targets --all-features` | not-run | `bash: line 1: cargo: command not found` (exit 127). |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `bash: line 1: cargo: command not found` (exit 127). |
| `cargo test --workspace --all-features` | not-run | `bash: line 1: cargo: command not found` (exit 127). |
| `cargo build -p nexus-app --release` | not-run | `bash: line 1: cargo: command not found` (exit 127). |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `bash: line 1: zsh: command not found` (exit 127). |
| GPUI/Metal visual acceptance | not-run | Packaging host is Linux, not the target macOS environment. |
| Real SSH disconnect/reconnect acceptance | not-run | Requires reachable SSH host and target application runtime. |

## Как собрать / запустить / проверить вручную

На целевом macOS host из корня репозитория:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Для проверки release binary:

```bash
RUST_LOG=${RUST_LOG:-nexus=info} ./target/release/nexus-terminal
```

Manual acceptance:

1. Открыть несколько стандартных и custom-color tabs: inactive должны быть темнее active.
2. Reopen/restored tab: notice должен быть по центру, без рамки/карточки; нижний input не должен иметь собственную rounded border/background поверхность.
3. Создать длинную историю blocks, прокрутить вверх/вниз: scrollbar thumb должен постоянно отображать позицию.
4. Дойти до exact bottom и мышью выделять output/command text. Выделение и block hover должны работать без предварительного scroll вверх.
5. В SSH tab выполнить несколько команд и набрать незапущенный draft, затем инициировать remote `exit`/обрыв и reconnect. Старые blocks/draft должны остаться; новая live session должна иметь новый process/session semantics.
6. Вывести `eza`/OSC-8/ANSI underlined content. Подчёркивание не должно исчезать при удержании Cmd; распознанный target должен открываться по Cmd+Click.
7. Выполнить `clear`: старые semantic blocks должны исчезнуть. Затем проверить `vim`, `htop` или другое alternate-screen приложение: его внутренний screen clear не должен удалять shell history.
8. В SSH tab нажать Cmd+Shift+F: должен появиться status о недоступности remote file search, без локальных filesystem results.

## Известные ограничения

- На packaging host нет Rust toolchain и Zsh, поэтому compile/lint/test/fmt и Zsh syntax gates не подтверждены.
- Packaging host не macOS, поэтому GPUI/Metal layout/paint и визуальное соответствие референсу не проверены runtime-ом.
- Remote workspace search в SSH сознательно отключён до отдельной typed remote implementation.
- PTY clear semantics основаны на `CSI 2J/3J` вне alternate screen. Программы, которые используют full-display erase в normal screen для собственного repaint, также означают визуальный clear для текущей terminal surface.
- SSH history continuity ограничена существующими bounded persistence caps; это намеренно предотвращает бесконтрольное копирование scrollback при reconnect.
- Кандидат **не продвинут в `/workspace/projects/nexus-terminal/current`** до native/target-Mac verification.

## Что важно для следующей итерации

- Сначала прогнать обязательные Rust gates на macOS; не накладывать новую feature work поверх непроверенного candidate.
- Особое внимание compiler feedback вокруг GPUI `Scrollbar::vertical(&ListState)`, ownership в SSH pane replacement и rich-element decoration APIs.
- Провести реальный SSH lifecycle test: host `exit`, network disconnect, broker reconnect, history/draft continuity, new-session identity.
- Если remote search нужен в следующем scope, реализовывать его отдельным typed service с явным remote root/provenance/cancellation, а не расширять локальный filesystem branch условными путями.
- Если `CSI 2J/3J` окажется слишком широким clear signal в реальных CLI, уточнять сигнал на уровне shell integration/VT events, но не возвращаться к парсингу строки `clear`.
