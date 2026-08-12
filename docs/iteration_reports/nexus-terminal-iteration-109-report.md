# nexus-terminal — iteration 109 report

## Статус: PARTIAL

Итерация 109 выполнена на явно указанном основном срезе `archive_v108.zip` (SHA-256 `03d6346d092ce4063a16b6ab2dddd40374d2893abed3a93922a89dfb9f76a8eb`), который использован как источник истины. `ch_roadmap_1-11.md` (SHA-256 `bbea9183ad587b14ca51b1d3aaafabceedb649adae764f413e463347d77f61c1`) использован как продуктовый/архитектурный ориентир, а `warp_v1_big.zip` (SHA-256 `26a3e436179fa5620f0ac59a3c5547df2a1a780cfc36010f055217bce8038e05`) — только как reference архитектуры completion notification; код Warp в Nexus не смешивался и не переносился механически.

Статус остаётся `PARTIAL`: dependency-free repository contracts проходят, но доступный packaging host — Linux без `cargo`, `rustc`, `rustfmt`, `clippy`, `just` и `zsh`. Поэтому обязательные native Rust gates, live GPUI/macOS acceptance, реальные SSH Banner/MOTD сценарии и platform notification delivery нельзя считать проверенными. По правилу проекта `/workspace/projects/nexus-terminal/current` не продвигался.

## Что сделано

- Исправлена ранняя идентификация SSH-pane. Fresh pane получает `PaneKind::Ssh` и remote-context из уже известного `SessionCommand` **до** history prefetch и до первого асинхронного PTY snapshot, поэтому SSH больше не стартует с локальной общей history веткой.
- Up/Down history для SSH теперь использует стабильный scope `ssh:<host-id>`: cold/reopen/restart остаются на SQLite + существующем remote shell-history import, а уже открытые вкладки одного host получают свежие команды друг друга через bounded in-memory hot cache с exact `session_template_id` и `remote_context=true`. Local и другие SSH hosts не попадают в этот набор.
- `ProjectionEngine::set_pane_kind` сразу фиксирует remote identity. OSC 7 по-прежнему уточняет remote CWD, но больше не является неявным владельцем local/remote history scope.
- Восстановлена потерянная SSH welcome-информация до интерактивного PTY: bounded successful ControlMaster `stderr` Banner и successful Enhanced Bash probe prelude сохраняются как pre-session output. Из server-welcome исключается локальное OpenSSH-сообщение `Warning: Permanently added ...`.
- Enhanced Bash probe теперь допускает безопасный greeting/MOTD до точного `NEXUS_BASH:` marker, сохраняет pre-marker stdout и успешный stderr, но по-прежнему валидирует Bash version marker. Добавлена pure parser regression fixture с `Welcome to Ubuntu 24.04 LTS`.
- Greeting передаётся через единый `SshTerminalSpec -> SessionCommand -> ProjectionEngine` seam и попадает в уже существующий отдельный startup-card `Remote server welcome`; он не становится synthetic command и не приклеивается к output первой команды.
- Добавлены desktop notifications для завершения structured Nexus block, когда **окно GPUI не активно**. Lifecycle detection остаётся в pane, platform delivery вынесен в app-scoped bounded worker и не блокирует UI/PTY.
- Notification body специально не содержит command/output text: только success, exit code, cancellation/interruption/failure-to-start. Это снижает риск утечки команды в системном notification surface/lock screen.
- Реализованы платформенные backend-ветки без новых Rust dependencies: macOS через `/usr/bin/osascript` Notification Center request с default sound, Linux/FreeBSD через `notify-send` и sound hint, Windows через PowerShell + Windows Runtime toast.
- Existing in-app background-tab attention не заменялся: active-window/background-tab badge и OS-level inactive-window notification остаются разными механизмами.
- Historical `validate-iteration-108.py` сделан evergreen по iteration metadata (`>=108` вместо exact 108), иначе canonical chain неизбежно ломалась бы на любой следующей итерации. Runtime contracts iteration 108 не ослаблены.
- Generated `.intent-data` из входного среза удалена из release candidate согласно уже задокументированной repository policy; `target/build/dist/node_modules`, Python caches и agent logs в результат не включаются.

## Изменённые/новые файлы

- `crates/nexus-history/src/lib.rs` → exact host-template hot-cache query API и regression на разделение `ssh:host-a`/`ssh:host-b` в SQLite и RAM.
- `crates/nexus-terminal/src/projection.rs` → remote identity (`cwd_is_remote`) устанавливается из `PaneKind::Ssh` до OSC 7.
- `crates/nexus-ui/src/pane.rs` → SSH identity before prefetch, same-host Up/Down hot-history merge, focus-aware completion edge и desktop notification enqueue; сохранена отдельная remote welcome presentation.
- `crates/nexus-session/src/profile.rs` → bounded pre-session `startup_output` transport field/builder в `SessionCommand`.
- `crates/nexus-session/src/session.rs` → `startup_output` подаётся в projection worker перед первыми PTY bytes.
- `crates/nexus-ssh/src/model.rs` → `SshTerminalSpec` переносит startup/welcome bytes.
- `crates/nexus-ssh/src/openssh.rs` → capture/filter/merge ControlMaster welcome, Enhanced Bash probe prelude parser, 32 KiB bound, startup transport и unit regression fixtures.
- `crates/nexus-ui/src/desktop_notifications.rs` → новый bounded platform dispatcher для macOS/Linux/FreeBSD/Windows и unit tests для request/escaping contracts.
- `crates/nexus-ui/src/services.rs` → один app-scoped `DesktopNotificationService`.
- `crates/nexus-ui/src/lib.rs` → регистрация notification module.
- `scripts/validate-iteration-108.py` → historical validation metadata сделана forward-compatible без изменения runtime assertions.
- `scripts/validate-iteration-109.py` → dependency-free contract для SSH history scope, welcome transport и notification boundary.
- `scripts/check.sh` → iteration-109 validator добавлен в canonical pipeline.
- `docs/ITERATION_109_SSH_HISTORY_WELCOME_NOTIFICATIONS_2026-08-12.md` → root causes, invariants и manual acceptance matrix.
- `docs/IMPLEMENTATION_STATUS.md` → статус iteration 109.
- `CHANGELOG.md` → release note `0.3.109`.
- `BUILD_AND_VALIDATION_NOTE.md` → target acceptance commands/scenarios iteration 109.
- `.llm/decisions.md` → зафиксированы stable SSH history identity, welcome projection seam и notification responsibility split.
- `.llm/project.json` → актуализированы project-id, iteration 109, source roles/hashes, commands и известные ограничения.
- `docs/iteration_reports/nexus-terminal-iteration-109-report.md` → репозиторная копия этого отчёта.
- `MANIFEST.sha256` → пересобран после финализации payload; manifest не хеширует сам себя.

## Архитектурные решения, важные для следующих итераций

1. Saved SSH host UUID — единственный stable identity для shared command history; runtime scope хранится как `ssh:<host-id>`. Нельзя выводить host identity из label/hostname/CWD/command text.
2. SSH-pane должен знать remote identity до любых contextual/history operations. OSC 7 отвечает за точный remote CWD, но не за факт remote session.
3. Up/Down для SSH может разделять историю между вкладками **только** в пределах exact host template. RAM hot cache — live sibling-tab layer; SQLite/remote shell history — cold/reopen layer.
4. OpenSSH data, полученная до interactive PTY, остаётся terminal startup projection data. Для welcome не создаётся отдельный terminal emulator, fake command block или второй source of terminal truth.
5. ControlMaster/probe welcome capture bounded до 32 KiB. Local OpenSSH trust diagnostic не должен маскироваться под remote welcome.
6. Command/block completion detection и OS notification delivery — разные ответственности. Pane формирует semantic event + focus decision, dispatcher выполняет platform I/O вне GPUI thread.
7. Notification payload не должен включать raw terminal command/output по умолчанию.
8. Classic SSH fallback остаётся heuristic-free: без trusted semantic block boundaries Nexus не угадывает command completion по prompt regex/process name только ради notification.
9. Platform notification failure — optional UX failure; она не влияет на PTY, command status, history или session lifecycle.
10. Warp reference используется на уровне архитектурного паттерна, а не как источник кода или доменных типов Nexus.

## Проверки

| Команда | Статус | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | repository static contracts проходят на финальном source candidate |
| `python3 scripts/validate-iteration-71.py` | passed | 13/13; contextual history/privacy boundaries сохранены |
| `python3 scripts/validate-iteration-104.py` | passed | 14/14 |
| `python3 scripts/validate-iteration-105.py` | passed | 14/14 |
| `python3 scripts/validate-iteration-106.py` | passed | 13/13 |
| `python3 scripts/validate-iteration-108.py` | passed | fullscreen/capture contracts сохранены; validator теперь принимает later iteration metadata |
| `python3 scripts/validate-iteration-109.py` | passed | SSH identity/history, welcome transport, bounded notification worker/platform seams |
| `python3 -m compileall -q scripts tools` | passed | Python syntax accepted; generated `__pycache__/*.pyc` удалены перед packaging |
| `bash -n` для repository shell scripts и Bash integration | passed | доступный Bash принимает syntax |
| `./scripts/check.sh` | failed | historical chain останавливается на pre-existing iteration-79 policy check: `raw external corpora and training venv are ignored while release models are not`; authoritative v108 падает на том же assertion (и ещё на двух stale baseline assertions), поэтому это не runtime regression iteration 109 |
| `python3 scripts/validate-iteration-79.py` | failed | тот же pre-existing `.gitignore`/intent-training policy debt; не исправлялся как несвязанный scope |
| `cargo fmt --all -- --check` | failed | `cargo: command not found` (exit 127) |
| `./scripts/prepare-gpui-component-semantic-patch.sh` | failed | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | failed | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | failed | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | failed | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `cargo build -p nexus-app --release` | failed | `cargo: command not found` (exit 127) |
| `just run` | failed | `just: command not found` (exit 127) |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | failed | `zsh: command not found` (exit 127) |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | exit 0 |
| `./scripts/bootstrap-macos.sh` | failed | `bootstrap-macos.sh must run on macOS` (текущий host Linux) |
| `sha256sum -c MANIFEST.sha256` | passed | финальный repository payload hashes совпали |
| result ZIP test + clean-unpack manifest/static/iteration checks + forbidden-artifact scan | passed | финальный ZIP читается; clean extraction проходит manifest/static/iteration-108/109 и не содержит forbidden generated artifacts |

Отсутствие native Rust/toolchain и target-platform runtime является причиной `PARTIAL`; static contracts не считаются заменой compile/clippy/test/live acceptance.

## Как собрать / запустить / проверить вручную

На целевом macOS development host из корня чисто распакованного результата:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
bash -n assets/shell-integration/nexus-bash-integration.bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-108.py
python3 scripts/validate-iteration-109.py
cargo build -p nexus-app --release
just run
```

Manual SSH history acceptance:

1. Открыть local tab `L`, host A в `A1` и `A2`, другой host B в `B1`.
2. Ввести уникальные команды во всех контекстах.
3. Проверить Up/Down в `A1/A2`: должны быть команды обеих A-вкладок, но не `L/B`.
4. Проверить `B1` и local tab: scopes не должны смешиваться с A.
5. Закрыть A tabs, снова открыть host A и проверить persistent history.
6. Перезапустить Nexus и снова проверить A/B separation.

Manual SSH welcome acceptance:

1. Использовать OpenSSH host с server `Banner` и/или Ubuntu MOTD/login greeting.
2. В Enhanced Remote убедиться, что greeting появляется до первой команды в отдельной карточке `Remote server welcome` и не входит в history/output command #1.
3. Повторить в Classic Remote.
4. Для first-connect/AcceptNew убедиться, что локальное `Warning: Permanently added ...` не показывается как server welcome.
5. Проверить длинный/ANSI greeting и убедиться, что app остаётся responsive; capture ограничен 32 KiB.

Manual desktop notification acceptance:

1. Запустить заметно долгую structured command, перевести окно Nexus в background и дождаться completion: должен появиться system notification; на macOS должен быть запрошен default sound.
2. Повторить с exit code `0` и non-zero, затем cancellation/interruption.
3. Повторить при активном окне Nexus: system notification быть не должно.
4. Убедиться, что notification не показывает raw command/output.
5. Проверить несколько быстрых completions: bounded queue не должна влиять на terminal/session lifecycle.
6. На Linux отдельно проверить наличие `notify-send` и notification daemon; sound hint может быть проигнорирован desktop environment.
7. На Windows проверить WinRT toast на целевой версии ОС.

## Известные ограничения

- Rust workspace не компилировался на текущем host; compile/type/lint regressions всё ещё должны быть исключены target-native gates.
- Реальный OpenSSH server с `Banner`, Ubuntu MOTD, ControlMaster reuse и несколькими одновременными tabs в этой среде не прогонялся.
- macOS Notification Center/sound/focus behavior не проверялся runtime; текущая macOS delivery использует системный `osascript`, поэтому app attribution/icon необходимо отдельно оценить на target Mac. Если нужен полностью native branded notifier как у Warp, это должен быть следующий platform-layer hardening, а не shell-text workaround.
- Linux/FreeBSD delivery зависит от установленного `notify-send`/desktop notification service; audible sound — hint, а не гарантия.
- Windows WinRT bridge требует target-Windows runtime acceptance.
- Classic SSH без trusted semantic block boundaries не генерирует completion toast по эвристике prompt; это сознательная compatibility/safety граница.
- Welcome capture до interactive PTY ограничен 32 KiB; последующий обычный PTY startup output продолжает жить по существующим terminal limits.
- Canonical `scripts/check.sh` имеет исторический iteration-79 debt во входном baseline и поэтому не доходит до native commands без отдельного QA-maintenance ремонта.
- `/workspace/projects/nexus-terminal/current` не обновлён: promotion запрещён до успешных обязательных native checks.

## Что важно для следующей итерации

1. На reference macOS host первым делом прогнать `fmt/check/clippy/test/build/run`; только после этого кандидат может стать `SUCCESS/current`.
2. Провести live A1/A2/B1/L matrix и cold restart test для host-scoped Up/Down history.
3. Проверить отдельно SSH server Banner и shell/PAM MOTD, в том числе Enhanced probe path и ControlMaster reuse.
4. Протестировать notification focus edge при переключении между окнами/приложениями, success/failure/cancel и burst completions.
5. Оценить macOS notification attribution/icon. Если UX должен быть полностью branded/native, заменить только platform backend на native `UNUserNotifications`/эквивалентный GPUI platform seam, сохранив текущий lifecycle/queue API.
6. Отдельной QA-итерацией исправить stale iteration-79 `.gitignore` contract и сделать historical validators последовательно evergreen; не смешивать это с SSH/runtime behavior.
7. После target-native acceptance пересобрать manifest/result и только затем обновлять persistent `current`.
