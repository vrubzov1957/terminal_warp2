# nexus-terminal — iteration 110 report

## Статус: PARTIAL

Итерация 110 продолжает фактическое состояние iteration 109 из `nexus-terminal-iteration-109-result.zip` (SHA-256 `13d338952011b015f28c43e895da9231b2e05f2970f0d9c8da7da3b9d71eb35d`). Новый основной архив в этой итерации не предоставлялся, а promoted `/workspace/projects/nexus-terminal/current` отсутствует, поэтому предыдущий полный result ZIP использован как единственный однозначный continuation source. `it109run.md` (SHA-256 `3855057bcd7c67f6a2113e218b73ef1016ab6cc6ac834b1d313ac2548eb1719f`) использован только как target-macOS runtime diagnostic, `curr-109-1.png` (SHA-256 `f00eb4c8285ddaf44265dac4c31958b6fcf8441df8f98f88a728a0e4c586d9eb`) — как UI reference. Пользовательский compile-fix для `(PaneKind::Ssh { .. }, None)` включён в рабочее состояние.

Статус остаётся `PARTIAL`: dependency-free/static contracts и shell syntax проходят, но packaging host — Linux без `cargo`, `rustc`, `rustfmt`, `clippy`, `just` и `zsh`. Поэтому Rust type-check/fmt/Clippy/tests/build, живой GPUI layout и реальный OpenSSH Enhanced welcome на macOS нельзя считать проверенными. По правилу проекта `/workspace/projects/nexus-terminal/current` не обновлялся.

## Что сделано

- Применён обнаруженный на target Mac exhaustiveness fix в SSH prompt-history navigation: `(PaneKind::Ssh { .. }, None) => Vec::new()`. Missing SSH history template теперь fail-closed и не может провалиться в local/global history.
- По `it109run.md` локализована оставшаяся welcome-проблема: Enhanced SSH успешно выбирает Bash integration и доходит до `bootstrap-prompt-ready`, но между этими стадиями нет welcome payload. Iteration 109 сохраняла connection-level SSH `Banner`, однако обычный Ubuntu/Debian `Welcome to ...` чаще является login/PAM MOTD и не гарантируется для ControlMaster `-N` + explicit remote command path.
- Enhanced Bash capability probe теперь перед точным `NEXUS_BASH:` marker читает только уже подготовленный remote MOTD: сначала `/run/motd.dynamic`, fallback `/etc/motd`, с учётом `~/.hushlogin`. `update-motd.d`, `run-parts`, login shell и remote dotfile mutation не запускаются.
- Исправлена quoting-регрессия в новой probe-команде до упаковки: `$HOME/.hushlogin`, `printf` и `$BASH_VERSION` теперь имеют shell-синтаксические кавычки, а не literal escaped quotes; marker parser снова имеет единственный `rfind`.
- Probe stdout/stderr дренируются параллельно bounded reader workers, поэтому до 32 KiB welcome payload не может заблокировать child на заполненном pipe перед `wait_timeout`. Timeout/error paths завершают child и readers best-effort.
- Existing `connection_welcome` и recovered MOTD объединяются через один bounded `startup_output` seam. В projection это остаётся pre-session transcript: не создаётся fake command block и приветствие не приклеивается к первой команде.
- Добавлен regression test projection-level: SSH prelude должен дать `startup_lines` при `blocks.is_empty()`, то есть отдельная startup/welcome card остаётся архитектурным контрактом.
- Добавлены только byte-count diagnostics (`connection_welcome_bytes`, `probe_welcome_bytes`, `startup_output_bytes`, projection payload bytes); содержимое Banner/MOTD в logs не пишется.
- Переработано presentation Workspace Search (`Cmd+Shift+F`): content result на первой строке показывает bounded excerpt вокруг найденного совпадения с background highlight; нижняя muted строка показывает `path · line:column`.
- Для path match первая строка показывает только leaf file/directory; query highlight применяется к leaf, а при ancestor-only match — к parent path во второй строке. Нижняя строка показывает parent directory, а не дублирует полный найденный путь.
- Excerpt helper сохраняет UTF-8 byte ranges после trim/truncation и добавляет ellipsis вокруг match, не меняя search execution/source ranking.
- Исправлена причина визуального clipping из `curr-109-1.png`: picker материализовал до 6 Workspace Search rows по 48 px (= 288 px), но внутренний list дополнительно имел `max_h(220px)`. Этот несогласованный cap удалён; rendered list height теперь равен materialized row window height, поэтому keyboard selection не должен уходить в скрытые 13/14 элементы.
- `validate-iteration-109.py` сделан forward-compatible по iteration metadata (`>=109`) без ослабления runtime assertions; добавлен validator 110 и wiring в canonical check chain.
- Новых Rust dependencies не добавлено; terminal/SSH/search services не дублируются.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → compile fix для SSH/None history scope; двухстрочное Workspace Search presentation, match excerpt/highlight, leaf/parent path rows; removal stale 220 px inner picker cap; UI regression tests.
- `crates/nexus-ssh/src/openssh.rs` → Enhanced cached-MOTD recovery, correct shell quoting, bounded concurrent stdout/stderr capture, byte-count diagnostics и unit contracts.
- `crates/nexus-session/src/session.rs` → observable byte-count diagnostic при projection captured startup output; содержимое не логируется.
- `crates/nexus-terminal/src/projection.rs` → regression test, подтверждающий, что SSH pre-session welcome остаётся `startup_lines` до первого command block.
- `scripts/validate-iteration-109.py` → previous iteration validator принимает later project metadata (`iteration >= 109`).
- `scripts/validate-iteration-110.py` → новый dependency-free contract для compile fix, MOTD probe/quoting, startup projection и Workspace Search geometry/presentation.
- `scripts/check.sh` → iteration-110 validator добавлен в canonical chain.
- `docs/ITERATION_110_SSH_WELCOME_SEARCH_PICKER_2026-08-12.md` → runtime finding, architectural boundary, UI contract и manual acceptance.
- `docs/IMPLEMENTATION_STATUS.md` → статус и scope iteration 110.
- `CHANGELOG.md` → release note `0.3.110`.
- `BUILD_AND_VALIDATION_NOTE.md` → native target commands и acceptance scenarios iteration 110.
- `.llm/decisions.md` → Banner/MOTD distinction, cached MOTD policy, search-row hierarchy, picker geometry invariant и fail-closed history decision.
- `.llm/project.json` → iteration 110, exact continuation/input hashes, commands, candidate path и known limitations.
- `docs/iteration_reports/nexus-terminal-iteration-110-report.md` → репозиторная копия этого отчёта.
- `MANIFEST.sha256` → пересобран после окончательной фиксации payload; manifest не хеширует сам себя.

## Архитектурные решения, важные для следующих итераций

1. SSH transport `Banner` и login/PAM MOTD — разные welcome sources. Connection-level Banner capture iteration 109 сохраняется; Enhanced explicit-command path может дополнительно использовать только bounded read-only already-generated MOTD.
2. Enhanced recovery не пытается эмулировать PAM: Nexus не запускает `update-motd.d`, `run-parts`, login shell или user startup hooks ради приветствия. Это снижает side effects и не изменяет remote host.
3. `~/.hushlogin` — explicit suppression signal для Enhanced cached-MOTD recovery. Classic SSH не получает duplicate synthetic MOTD и остаётся authoritative real PTY path.
4. Любой pre-session SSH welcome идёт через `SshTerminalSpec -> SessionCommand.startup_output -> ProjectionEngine.startup_lines`. Fake command blocks/отдельный terminal state запрещены.
5. Logs для welcome могут содержать размеры/source decisions, но не raw Banner/MOTD text.
6. Workspace Search renderer получает display metadata отдельно от search execution: первая строка — orientation payload (excerpt/leaf), вторая — location context. Search ranking и filesystem/ripgrep source не меняются UI-представлением.
7. Highlight ranges остаются byte-based и должны быть remapped после trim/truncation с соблюдением UTF-8 boundaries.
8. Picker visible window и list viewport обязаны использовать одну row-height model. Нельзя материализовать 6 rows и потом обрезать list меньшим независимым `max_h`.
9. Missing SSH history template остаётся fail-closed (`Vec::new()`), а не fallback в local/global history.

## Проверки

| Команда | Статус | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | dependency-free repository contracts проходят |
| `python3 scripts/validate-iteration-71.py` | passed | 13/13; contextual history/privacy contracts сохранены |
| `python3 scripts/validate-iteration-104.py` | passed | 14/14 |
| `python3 scripts/validate-iteration-105.py` | passed | 14/14 |
| `python3 scripts/validate-iteration-106.py` | passed | 13/13 |
| `python3 scripts/validate-iteration-108.py` | passed | existing fullscreen/capture contracts |
| `python3 scripts/validate-iteration-109.py` | passed | prior SSH history/welcome/notification contracts remain wired |
| `python3 scripts/validate-iteration-110.py` | passed | compile fix, MOTD read-only/quoting, projection welcome, search rows и list geometry contracts |
| extracted `ENHANCED_BASH_PROBE` executed through an extra `sh -c` layer | passed | local shell produced normal MOTD text followed by clean `NEXUS_BASH:<version>` marker without literal quote contamination |
| crude lexical bracket-balance scan for the four changed Rust files | passed | no unmatched Rust delimiters found; this is supplemental only, not a compiler substitute |
| `python3 -m compileall -q scripts tools` | passed | Python syntax accepted; generated `__pycache__`/`.pyc` removed afterward |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | exit 0 |
| `bash -n` for `scripts/*.sh` | passed | available Bash accepts repository script syntax |
| `./scripts/check.sh` | failed | historical chain stops at pre-existing iteration-79 assertion `raw external corpora and training venv are ignored while release models are not`; unrelated training/.gitignore debt, native gates are never reached |
| `cargo fmt --all -- --check` | not-run | exit 127: `cargo: command not found` |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | not-run | exit 127: `[nexus-semantic-input] cargo: command not found` |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | not-run | exit 127: `[nexus-semantic-input] cargo: command not found` |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | not-run | exit 127: `[nexus-semantic-input] cargo: command not found` |
| `cargo build -p nexus-app --release` | not-run | exit 127: `cargo: command not found` |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | exit 127: `zsh: command not found` |
| `just run` | not-run | exit 127: `just: command not found` |
| `./scripts/bootstrap-macos.sh` | not-run | current host is Linux: `bootstrap-macos.sh must run on macOS` |
| `sha256sum -c MANIFEST.sha256` on final source payload | passed | 610/610 payload entries совпали; manifest self-file intentionally excluded |
| final ZIP `unzip -t` | passed | archive structure/CRC читаются без ошибок |
| clean-unpack `sha256sum -c MANIFEST.sha256` | passed | распакованный payload совпал с manifest |
| clean-unpack `static-validate.py` + validators 108/109/110 | passed | финальная выдаваемая копия проходит dependency-free contracts |
| final archive forbidden-artifact scan | passed | 611 files including manifest; нет `target/build/dist/node_modules/__pycache__/.intent-data`, `*.pyc`, `*.log`, `.DS_Store` |

Native/toolchain checks помечены `not-run`, а не `passed`: отсутствие executable/toolchain не является доказательством корректности Rust кода.

## Как собрать / запустить / проверить вручную

На target macOS из корня чисто распакованного результата:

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
python3 scripts/validate-iteration-109.py
python3 scripts/validate-iteration-110.py
cargo build -p nexus-app --release
just run
```

Focused SSH welcome acceptance:

1. Подключить saved host в `Enhanced` mode, где обычный `ssh host` показывает `Welcome to Ubuntu ...` и нет `~/.hushlogin`.
2. В log ожидать `SSH enhanced Bash integration selected` с `probe_welcome_bytes > 0` и `startup_output_bytes > 0`, затем `projecting captured terminal startup output` с non-zero bytes; raw MOTD в log отсутствует.
3. В UI до первой команды должен появиться отдельный `Remote server welcome`/`<platform> server welcome` card. Greeting не должен быть частью output command #1.
4. На тестовом host с `~/.hushlogin` Enhanced recovery не должен синтезировать cached MOTD.
5. Если configured SSH `Banner` присутствует, он должен по-прежнему объединяться в welcome; local `Warning: Permanently added ...` не должен показываться как remote greeting.
6. Проверить `Classic` mode отдельно: обычный real-PTY login output остаётся единственным источником, synthetic duplicate MOTD не появляется.

Focused Workspace Search acceptance:

1. Нажать `Cmd+Shift+F` и ввести запрос, найденный в содержимом файла.
2. Первая строка result должна показывать короткий excerpt вокруг match; query имеет background highlight. Вторая muted строка — `relative/path · line:column`.
3. Ввести запрос, совпадающий с filename/directory. Первая строка — только leaf name с highlight; вторая — parent directory.
4. Получить минимум 14 результатов и стрелками перейти на `13/14` и `14/14`: обе строки результата должны быть полностью видимы, selected row не уходит под composer/footer.
5. Проверить narrow window/long path: primary content не должен вытеснять source badge, overflow остаётся clipped внутри text column.

Focused history regression:

1. Повторить host A/A2/host B/local matrix iteration 109.
2. Особенно проверить ранний SSH state до stable template: он не должен показывать local/global history и приложение должно собираться без E0004.

## Известные ограничения

- Rust source в этой среде не прошёл `fmt/check/clippy/test/build`; target-native compile всё ещё обязательный gate, особенно после уже обнаруженной пользователем iteration-109 exhaustiveness ошибки.
- Реальный OpenSSH/PAM stack не доступен; cached-MOTD recovery проверен только как source/shell contract. Не утверждается точное воспроизведение всех distro PAM modules, `Last login`, vendor scripts или custom profile output.
- Enhanced recovery показывает только already-generated `/run/motd.dynamic` либо `/etc/motd`; оно сознательно не запускает dynamic generators. Если server генерирует greeting исключительно side-effectful login hooks и не имеет этих caches/Banner, Nexus не будет эмулировать их.
- Classic SSH поведение не менялось и требует target live test на отсутствие duplicate welcome.
- GPUI popup layout/highlighting не может быть визуально принят на Linux packaging host; нужен target Mac screenshot/runtime pass.
- Outer picker overlay maximum остаётся существующим global guard; исправлен именно конфликтующий inner 220 px list cap. Extreme tiny-window UX следует отдельно проверить live.
- Canonical `scripts/check.sh` по-прежнему блокируется historical iteration-79 training/.gitignore debt до Rust gates; это не исправлялось в runtime/UI итерации.
- `/workspace/projects/nexus-terminal/current` не обновлён, потому что mandatory native gates не прошли.

## Что важно для следующей итерации

1. На target Mac первым делом запустить `fmt/check/clippy/test/build` и прислать любую Rust diagnostic без локального hand-fix, чтобы candidate оставался source of truth.
2. Снять короткий SSH trace после iteration 110: важны `connection_welcome_bytes`, `probe_welcome_bytes`, `startup_output_bytes`, projection bytes и факт появления welcome card.
3. Если `probe_welcome_bytes == 0`, проверить наличие/права `/run/motd.dynamic`, `/etc/motd` и `.hushlogin`; не добавлять login-shell execution как быстрый workaround.
4. Снять screenshot `Cmd+Shift+F` для content match, path match и selected `14/14`; при необходимости уже калибровать typography/spacing, не возвращая независимый clipping cap.
5. После успешных native/live gates обновить persistent `current`; до этого iteration 109/current lineage не заменять.
6. Historical iteration-79 validator debt лучше вынести в отдельную QA/tooling итерацию, не смешивая с SSH/search runtime.
