# Nexus Terminal — iteration 130 report

## Status

**PARTIAL**

Реализация задач итерации внесена целиком в baseline `archive_v129.zip`, без переноса архитектуры из `warp_v1_big.zip`. Bash/PTY transport-smoke и статические shell-проверки пройдены. Нативные Rust `fmt/check/clippy/test` в этой среде **not-run**: `cargo`, `rustc`, `rustfmt` и `clippy-driver` отсутствуют, а попытка bootstrap toolchain не прошла из-за недоступного DNS к `static.rust-lang.org`. Поэтому без target-Mac/native Rust gate статус не повышен до SUCCESS.

## Что сделано

### 1. Устранена склейка следующей native-команды со stale shell line buffer

- Native composer больше не предполагает, что очистка GPUI-поля означает очистку реального ZLE/Readline buffer.
- Bash/zsh integration объявляют capability `line-clear` и привязывают Nexus-private sequence `ESC [ 99 ; 78 ~` к очистке текущей shell-линии.
- Перед отправкой команды Nexus добавляет private clear sequence **только** для session-matched `NexusVerified` integration с capability `line-clear` и shell `bash|zsh`. Classic/старые/third-party integration получают старый payload без неизвестной escape-последовательности.
- Empty-prompt submit использует тот же reset, чтобы пустой Enter из composer не мог выполнить скрытый stale buffer.
- Для vi command mode отдельно обеспечен переход в insert-mode после очистки; иначе следующие байты могли бы интерпретироваться как vi movement commands.
- Полный Bash integration проверен через реальный PTY: stale draft заменяется на `NEW` без склейки и в emacs, и в vi-command. Аналогичный smoke пройден для Enhanced SSH Bash rcfile.

### 1.1. Добавлены repair/clear controls для истории

- В Settings добавлена секция **Debug** с двухшаговым подтверждением `Repair glued history`.
- Repair анализирует полный Nexus SQLite/history hot cache и локальные Bash/zsh history-файлы, которые приложение умеет обнаружить (`$HISTFILE`, стандартные `.zsh_history`/`.zshhistory`/`.zhistory`/`.bash_history`).
- Эвристика намеренно high-precision: подозрительна только запись с **неразделённым пробелом стыком**, если обе части отдельно наблюдались как команды, либо точный повтор command-like половины (`just devjust dev`). Single-token совпадения типа `git` + `hub` → `github` не удаляются; fuzzy/edit-distance удаление не используется.
- Nexus repair удаляет совпавшие записи через SQLite writer transaction, оставляя FTS triggers в силе, очищает производные transition stats и синхронизирует hot cache.
- Shell-history repair не следует symlink, пропускает файлы >32 MiB, сохраняет permissions, перепроверяет содержимое непосредственно перед атомарной заменой и делает best-effort directory fsync. Для Bash вместе с командой удаляется её history timestamp; zsh multiline physical record сохраняется/удаляется целиком.
- В `History & privacy` и `Debug` есть отдельная кнопка **Clear Nexus history only**: очищает всю Nexus input/search history в DB + hot cache, но не трогает системные shell history files.

### 2. Исправлена потеря короткого вывода в Enhanced SSH blocks

Причина была race ownership: terminal-model worker уже применял PTY bytes, а semantic worker позже видел `OSC 133;C` и re-anchor делал по **уже сдвинутому** курсору. Если `C` и короткий вывод (`/root`) приходили одним coalesced frame, anchor мог оказаться после вывода и блок выглядел пустым.

- Добавлен streaming scanner приватного Nexus `event=C`, устойчивый к split frames, BEL/ST termination и bounded payload.
- Он принимает только Nexus v2 marker с совпадающим `session=`.
- Terminal-model worker теперь применяет boundary **в byte order**, до последующих bytes того же PTY frame.
- Semantic projection остаётся authority lifecycle/metadata, но больше не двигает terminal-cell coordinates постфактум.
- Submit watchdog без trusted `C` сохраняет консервативный pre-submit anchor вместо прыжка к будущему cursor.
- Добавлен regression test на coalesced `pwd + C + /root` и на split private OSC.

### 3. Исправлен reflow завершённых блоков при fullscreen/layout-only resize

- `terminal_wrap_columns()` теперь в первую очередь читает `pty_dimensions_state`, которое prepaint geometry authority уже реально применило к PTY в текущей раскладке.
- `last_pty_dimensions` оставлено fallback-only.
- Это устраняет раздвоение authority: fullscreen и другие layout-only transitions не ждут отдельного platform bounds callback, поэтому уже завершённые output blocks используют ту же ширину, что и PTY resize worker.
- Добавлен unit test: prepaint geometry 160 cols должна перекрывать stale bounds geometry 80 cols.

## Изменённые / новые файлы

- `assets/shell-integration/nexus-bash-integration.bash` → capability `line-clear`, private Readline reset, vi-command-safe macro, bootstrap prompt caps.
- `assets/shell-integration/nexus-zsh-integration.zsh` → capability `line-clear`, ZLE reset widget, vi-command → viins handoff, prompt-time rebinding.
- `crates/nexus-domain/src/history_repair.rs` → общий conservative detector вероятных command concatenations + unit tests.
- `crates/nexus-domain/src/lib.rs` → экспорт history-repair policy.
- `crates/nexus-history/src/lib.rs` → transactional Nexus history repair, cache/transition cleanup, repair report + test.
- `crates/nexus-intelligence/src/shell_history.rs` → repair local Bash/zsh history files с bounded/atomic safety policy + tests.
- `crates/nexus-session/src/bootstrap.rs` → integration contract tests для новых capabilities/bindings.
- `crates/nexus-session/src/session.rs` → negotiated clear-before-submit, byte-ordered trusted C scanner, lifecycle changes + tests.
- `crates/nexus-session/src/terminal_surface.rs` → exactly-once confirmation active block output boundary at current cursor.
- `crates/nexus-ssh/src/openssh.rs` → Enhanced SSH Bash rcfile advertises/implements `line-clear`; tests updated.
- `crates/nexus-terminal/src/projection.rs` → verified capability gate; semantic layer больше не считается coordinate authority; test.
- `crates/nexus-ui/src/pane.rs` → completed-output wrap reads prepaint-applied PTY geometry first; fullscreen regression test.
- `crates/nexus-ui/src/workspace.rs` → Settings > Debug repair UI, отдельный Nexus-only clear, async combined reports.
- `docs/adr/0026-native-submit-and-byte-ordered-output-boundaries.md` → архитектурное решение iteration 130.
- `docs/iteration_reports/nexus-terminal-iteration-130-report.md` → этот отчёт.

Новых зависимостей не добавлено.

## Важные архитектурные решения

Зафиксированы в `docs/adr/0026-native-submit-and-byte-ordered-output-boundaries.md`:

1. Shell line reset — явная negotiated capability, а не неявное предположение или захват пользовательского Ctrl-U/Ctrl-P.
2. Terminal-cell lifecycle coordinates принадлежат byte-ordered terminal worker; semantic projection не имеет права поздно re-anchor уже применённый PTY stream.
3. Если trusted metadata отсутствует, fallback консервативен и не должен удалять реальный output.
4. Prepaint-applied dimensions — единый geometry authority для PTY и historical-output reflow.
5. History cleanup предпочитает precision recall: сомнительный glue остаётся, а не удаляется fuzzy-эвристикой.

`warp_v1_big.zip` использован только как read-only reference для инварианта clear-shell-buffer-before-command; код/архитектура Warp в Nexus не переносились.

## Checks

| Команда / проверка | Статус | Результат / причина |
|---|---|---|
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | **passed** | Bash integration синтаксически валиден. |
| Extract `REMOTE_BASH_RCFILE` + `bash -n /tmp/nexus-remote-bash-rcfile.bash` | **passed** | Embedded Enhanced SSH rcfile синтаксически валиден. |
| PTY smoke: полный local Bash integration, stale buffer + private reset + new command, emacs/vi-command | **passed** | В обоих режимах выполнено только `NEW`; склейка не воспроизводится. |
| PTY smoke: Enhanced SSH Bash rcfile, emacs/vi-command | **passed** | В обоих режимах выполнено только `NEW`. |
| Readline binding syntax (`emacs-standard`, `emacs-meta`, `vi-insert`, `vi-command`, `vi-move`) | **passed** | Private sequence принимается Readline; vi macro валиден. |
| `bash -n scripts/check.sh scripts/run-dev.sh scripts/cargo-nexus.sh scripts/prepare-gpui-component-semantic-patch.sh` | **passed** | Затронутый native check path синтаксически валиден. |
| `git diff --no-index --check pristine baseline` | **passed (whitespace)** | Whitespace diagnostics отсутствуют; exit 1 ожидаем, потому что деревья различаются. |
| `python3 scripts/static-validate.py` | **failed (pre-existing baseline)** | И modified, и pristine v129 дают идентичные ошибки: stale local dependency entries в `Cargo.lock` и старый iteration-22 mascot marker. Diff outputs = empty. Изменениями iteration 130 не внесено. |
| `./scripts/check.sh` | **failed (pre-existing baseline)** | Останавливается на том же `scripts/static-validate.py` до Cargo gates. |
| `./scripts/cargo-nexus.sh fmt --all -- --check` | **not-run** | Wrapper exit 127: `cargo: command not found`. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **not-run** | Wrapper exit 127: `cargo: command not found`. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | Wrapper exit 127: `cargo: command not found`. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | **not-run** | Wrapper exit 127: `cargo: command not found`. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not-run** | `zsh` отсутствует в среде. |
| Bootstrap Rust toolchain через `static.rust-lang.org` | **not-run** | `curl` не может разрешить host; toolchain нельзя честно установить в этой среде. |
| Target macOS GPUI runtime/manual UI | **not-run** | Текущая среда Linux, GUI target недоступен. |

## Точные команды build / run / manual verify

На target Mac из корня репозитория:

```bash
./scripts/bootstrap-macos.sh
./scripts/cargo-nexus.sh fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
just dev
```

Для обычного запуска вместо dev:

```bash
just run
```

Manual verify iteration 130:

1. **Duplicate submit, local Bash/zsh**: в native composer выполнить `just dev`, прервать `Ctrl+C`, вызвать предыдущую команду/историю и повторно submit 20–50 раз. В shell не должно появляться `just devjust dev` или видимой private escape sequence. Отдельно проверить vi editing mode.
2. **Empty stale line**: оставить текст в реальном shell editor через passthrough/history handoff, вернуть native composer и нажать пустой Enter — скрытый текст не должен выполниться.
3. **Enhanced SSH short output**: 20–50 раз выполнить `pwd`, затем `printf x`; каждый block должен содержать `/root`/реальный cwd или `x`, без случайных пустых output blocks.
4. **Fullscreen reflow**: создать завершённый block с длинными строками, войти/выйти из fullscreen и несколько раз изменить sidebar/window width. Старые строки должны сразу reflow к текущей ширине и обратно.
5. **Debug history repair**: сделать backup тестового shell history; добавить clean `just dev`, `ls -la`, glued `just devls -la`, `just devjust dev`; Settings → Debug → `Repair glued history` → confirm. Clean записи должны остаться, обе glued — исчезнуть.
6. **Nexus-only clear**: сохранить hash/копию `.zsh_history`/`.bash_history`, Settings → Debug → `Clear Nexus history only` → confirm. Nexus history/search должен стать пустым, hash системных history files — не измениться.

## Известные ограничения

- Rust code structurally reviewed и покрыт новыми unit tests, но эти tests/compile/clippy/fmt **не выполнены** здесь из-за отсутствующего toolchain. Это главный reason статуса PARTIAL.
- zsh runtime/syntax gate не выполнен, потому что `zsh` отсутствует; Bash path проверен реальным PTY.
- System repair касается только локальных Bash/zsh history files; remote SSH history files не изменяются.
- `$HISTFILE` учитывается, если доступен процессу Nexus; дополнительно проверяются стандартные имена. Неэкспортированный кастомный путь, известный только внутреннему shell state, приложение определить не может.
- Активный shell может позже снова записать из своей in-memory history строку, удалённую из файла; repair не мутирует память уже запущенных внешних shell processes.
- Проверка shell history на конкурентное изменение выполняется непосредственно перед atomic rename, но POSIX не даёт content-CAS с произвольным shell writer; остаётся минимальное TOCTOU-окно. Поэтому repair намеренно skip-on-change и high-precision.
- Эвристика не использует fuzzy matching: ambiguous concatenations могут остаться. Это сознательная защита от удаления легитимных команд.
- В pristine v129 уже сломан `scripts/static-validate.py` из-за рассинхрона `Cargo.lock`/старого iteration-22 contract; iteration 130 это не маскирует и не расширяет scope.

## Что важно следующей итерации

1. На target Mac обязательно закрыть native Rust gates и выполнить manual matrix для local zsh/Bash + Enhanced SSH + fullscreen.
2. Отдельно привести baseline `Cargo.lock`/`scripts/static-validate.py` к согласованному состоянию: сейчас canonical `./scripts/check.sh` не может дойти до Rust gates даже на машине с Cargo.
3. Если repair telemetry покажет реальные glued формы, которые high-precision policy пропускает, расширять detector только на основании наблюдаемых corpus patterns и negative tests, а не fuzzy-distance по умолчанию.
4. Если короткий SSH output всё ещё потеряется, собирать raw ordered PTY/lifecycle trace вокруг private `C/D/A/B`; coordinate re-anchor после semantic projection больше не должен быть возможным root cause.
