# Nexus Terminal — iteration 25 report

## Статус

**PARTIAL**

Исходником итерации является `nexus-terminal-iteration-24-result.zip`. Кандидат подготовлен полностью на уровне исходного дерева, но не перенесён в `/workspace/projects/nexus-terminal/current`, поскольку в доступной среде отсутствуют Rust toolchain и macOS/GPUI runtime. Типовая, Clippy-, тестовая и нативная проверка остаются обязательным релизным шлюзом.

## Что сделано

### Два режима отображения выполняющейся команды

В General Settings добавлен реальный переключатель между двумя сохраняемыми режимами:

- **Pinned command bar** — поле остаётся на месте в заблокированном виде, CWD/Git-бейджи не двигаются, вывод продолжает отображаться в последнем блоке. После первой секунды появляется счётчик длительности, обновляемый не чаще одного раза в секунду.
- **Warp-style blocks** — после отправки скрывается только редактор. Строка CWD/Git и нижний chrome сохраняются, а созданный running block занимает освобождённое место. Поле возвращается после следующего подтверждённого native prompt.

Автоматический переход на полноэкранную terminal surface через одну секунду удалён. Настройка не вмешивается в настоящий alternate-screen protocol: Vim/htop/tmux-подобные программы по-прежнему используют авторитетную terminal capture surface.

### Полный ввод в foreground PTY

В обоих block-first режимах события клавиатуры проходят через общий input encoder `gpui-terminal`, включая обычный UTF-8-ввод, навигационные клавиши, function keys, Alt/Ctrl-комбинации и application-cursor mode. `Ctrl+C` сохраняет отдельный session interrupt path. Platform-level macOS shortcuts не превращаются в терминальные байты.

### Исправление загрузки терминала

Убрана вторая UI-задержка длительностью шесть секунд. Состояние bootstrap теперь определяется одним источником — session snapshot и shell-integration timeout.

Стандартный timeout локальной shell integration снижен до 1000 мс. Ложное сообщение `Shell integration unavailable` заменено нейтральным состоянием готового classic terminal.

Основная причина блокировки первого prompt устранена: перечисление aliases/functions/builtins/environment больше не выполняется синхронно внутри первого `precmd`/`PROMPT_COMMAND`. Оно запускается один раз в disowned subshell, поэтому OSC 133 lifecycle и OSC 7 CWD остаются на критическом пути, а completion catalog прибывает асинхронно.

### Совместимость конфигурации

Старое поле iteration 24 мигрируется автоматически:

- `keep_command_bar_for_short_commands = true` → `persistent_composer`;
- `keep_command_bar_for_short_commands = false` → `warp_like`.

При сохранении конфигурации legacy-поле больше не записывается.

## Изменённые и новые файлы

- `crates/nexus-domain/src/config.rs` → typed enum двух режимов, default, migration legacy-настройки, unit test, timeout 1000 мс.
- `crates/nexus-session/src/profile.rs` → единый one-second default integration timeout для внешнего session profile.
- `crates/nexus-ui/Cargo.toml` → прямой доступ UI adapter к совместимой версии `alacritty_terminal::TermMode` для общего input encoder.
- `crates/nexus-ui/src/pane.rs` → два running layouts, полный PTY key encoding, одногерцовый elapsed counter, удаление timed fullscreen handoff и второго bootstrap timer, нейтральный fallback state, тесты state helpers.
- `crates/nexus-ui/src/workspace.rs` → двухпозиционный iOS-style selector в General Settings и немедленное применение настройки к открытым pane.
- `assets/shell-integration/nexus-zsh-integration.zsh` → асинхронный one-shot shell catalog без блокировки первого prompt.
- `assets/shell-integration/nexus-bash-integration.bash` → аналогичный асинхронный catalog path для Bash.
- `config/nexus.example.toml` → новый enum-параметр и one-second startup timeout.
- `scripts/static-validate.py` → iteration 25 contracts и обновлённые iteration 24 guards.
- `docs/ITERATION_25_RUNNING_LAYOUT_PTY_INPUT_FAST_STARTUP_2026-08-01.md` → архитектура и ручная приёмка итерации.
- `CHANGELOG.md`, `README.md`, `docs/IMPLEMENTATION_STATUS.md`, `docs/VALIDATION_REPORT.md` → актуализация поведения, ограничений и проверки.
- `MANIFEST.sha256` → пересозданный checksum manifest итогового дерева.

## Архитектурные решения для следующих итераций

1. Running-command presentation является UI-policy и не может подменять `InteractionMode` терминального протокола.
2. Alternate screen всегда сильнее выбранного block layout.
3. В скрытом terminal-surface режиме не создаётся второй terminal widget и не выполняется фиктивный resize PTY; ввод кодируется отдельно и отправляется в существующий session writer.
4. Счётчик времени работает отдельной bounded-задачей с частотой 1 Гц только для Pinned command bar и прекращается по generation/state check.
5. Bootstrap readiness имеет один authoritative source. UI не добавляет собственные grace timers поверх session runtime.
6. Shell catalog остаётся совместимым с существующим projection/completion API, но выводится из first-prompt critical path.
7. Platform shortcuts остаются у приложения; terminal control/text keys принадлежат foreground process.

## Проверки

| Команда / проверка | Результат | Причина / примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 209 файлов; TOML/plist, локальные зависимости, Rust lexical scan, assets, shell syntax и iteration 17–25 contracts. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration синтаксически корректна. |
| `python3 -m py_compile scripts/*.py` | passed | Python-скрипты синтаксически корректны; cache удалён перед упаковкой. |
| TOML parse workspace/config/crates | passed | Все проверенные Cargo/config TOML разобраны `tomllib`. |
| `python3 scripts/git-review-stress-fixture.py /tmp/nexus-git-review-stress --force` | passed | Fixture: 2000 additions, 400 deletions, 2408 patch lines. |
| `git diff --no-index --check <iteration-24> <iteration-25>` | passed | Диагностик whitespace/EOF нет; status 1 соответствует наличию изменений. |
| Source audit: timed handoff | passed | `SHORT_COMMAND_CAPTURE_GRACE` и `LOCAL_BOOTSTRAP_FALLBACK_GRACE` отсутствуют. |
| Source audit: PTY routing | passed | Shared terminal key encoder, APP_CURSOR и explicit Ctrl+C path присутствуют. |
| Source audit: shell startup | passed | Catalog выполняется через one-shot scheduler, а не синхронный first-prompt call. |
| Secret/cache/build artifact scan | passed | В результат не включены target/build/dist/node_modules, Python cache и агентские логи. |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют. |
| `cargo check --workspace --all-features` | not-run | Rust toolchain отсутствует. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Rust toolchain отсутствует. |
| `cargo test --workspace --all-features` | not-run | Rust toolchain отсутствует. |
| zsh syntax/runtime | not-run | `zsh` отсутствует в контейнере. |
| macOS GPUI/AppKit/PTY manual test | not-run | Среда Linux; недоступны AppKit, native focus/input, Instruments и реальный macOS shell lifecycle. |

## Как собрать и запустить

На Apple Silicon macOS 14+ из корня распакованного проекта:

```bash
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
python3 scripts/static-validate.py
cargo run -p nexus-app
```

## Как проверить вручную

1. Открыть Settings → General → Running command layout.
2. В режиме **Pinned command bar** выполнить `sleep 5`, затем `ping 8.8.8.8`; проверить стабильные бейджи, заблокированное поле, `(2s)`, `(3s)` и остановку `Ctrl+C`.
3. Запустить программу, читающую текст/стрелки/function keys/`Ctrl+Z`/`Ctrl+\`; проверить доставку в foreground PTY.
4. В режиме **Warp-style blocks** повторить команды и убедиться, что скрывается только editor, новый block поднимает timeline без timed terminal switch, а editor возвращается после завершения.
5. Открыть Vim/htop/tmux и проверить, что реальный alternate screen всё равно открывает terminal capture.
6. Создать 10 новых tabs с zsh, Bash, Oh My Zsh, Starship и Powerlevel10k; замерить tab-open → editable prompt. Цель обычного профиля — до 1 секунды, при этом пользовательский shell startup остаётся внешней переменной.
7. Проверить профиль без shell integration: через 1 секунду должен появиться нейтральный `Classic terminal ready`, без промежуточного состояния ошибки.
8. Переключить layout во время выполняющейся команды и проверить немедленное перестроение без потери PTY input.

## Известные ограничения

- Реальная типовая совместимость с GPUI/gpui-terminal не подтверждена Cargo build в текущей среде.
- Фокус и доставка всех macOS key events должны быть проверены нативно, особенно после скрытия editor в Warp-style режиме.
- `Cmd+V` и другие platform-owned shortcuts должны пройти отдельную AppKit clipboard-проверку; они намеренно не преобразуются в PTY key bytes.
- Асинхронный shell catalog пишет private OSC events из disowned subshell; требуется soak с большими Oh My Zsh-конфигурациями и проверка отсутствия визуальных prompt artifacts.
- Startup до одной секунды является целевым бюджетом Nexus path, но тяжёлый пользовательский `.zshrc`/`.bashrc` может сам превышать этот предел.
- Кандидат не заменяет persistent `current` до прохождения Rust и macOS gates.

## Что важно для следующей итерации

- Сначала предоставить фактические `cargo` логи и два screen recordings для обоих layouts.
- Замерить `session bootstrap`, first snapshot, first OSC A/B и editable prompt по существующим structured logs.
- При проблемах фокуса не монтировать скрытый второй `TerminalView`: это может отправить ложный resize в PTY. Исправлять через pane-level focus owner/input router.
- После подтверждения startup latency отдельно профилировать пользовательский rc и асинхронный catalog, не возвращая enumeration в synchronous prompt hook.
