# Nexus Terminal — iteration 131 report

## Status

**PARTIAL**

Задача iteration 131 реализована в baseline `nexus_v130.zip`: Tab-completion переведён на prefix-only семантику, filesystem suggestions для Tab ограничены одним уровнем относительно текущего completion-root, а `Ctrl+T`/explicit completion сохраняют прежний fuzzy-поиск. Новых зависимостей и архитектурных authority boundaries не добавлено.

Статус не повышен до SUCCESS, потому что в текущей среде отсутствует Rust toolchain (`cargo`, `rustc`, `rustfmt`, `clippy-driver`), а canonical `scripts/check.sh` ещё до Rust gates останавливается на уже существующих ошибках pristine v130 в `scripts/static-validate.py`. Modified и pristine v130 дают идентичный static-validation output.

## Что сделано

### 1. Tab completion теперь использует только начало введённого токена

- Для `CompletionTrigger::Tab` введена отдельная match policy: candidate проходит только если начинается с уже введённого токена без учёта регистра.
- Policy применена к существующим источникам completion broker: PATH executables, shell catalog/aliases/functions/builtins, static command specs, options/subcommands, environment names, project tasks, Git refs и history.
- Для history в Tab-режиме сравнивается весь draft до курсора, чтобы строка из истории не проходила только из-за совпадения последнего токена.
- Explicit completion не изменён и по-прежнему использует fuzzy subsequence matching.

Пример целевого инварианта: для `che<Tab>` `checkout` допустим, а `feature-checkout` — нет. Для аргумента `demo che<Tab>` действует тот же инвариант.

### 2. Файлы и папки Tab ограничены текущим уровнем

- Tab filesystem provider теперь запрашивает `max_depth = 1` вместо рекурсивной глубины 25.
- Для обычного токена без path prefix root остаётся текущей рабочей директорией.
- Для токена с директорией, например `src/ut`, root остаётся существующим completion-root `src`, а показывается только один уровень внутри него.
- После scanner batch добавлена Tab-specific prefix-проверка по имени файла/папки, поэтому прежний contains prefilter shared scanner не может вернуть `xalpha.txt` для `al<Tab>`.
- Глобальный `FileScanner` и его default semantics не изменялись; это сохраняет существующий fuzzy/recursive сценарий `Ctrl+T`.

### 3. Сам popup Tab не возвращается к fuzzy после открытия

- Shared picker получил явный `PickerMatchMode::{Fuzzy, Prefix}` с default `Fuzzy`.
- Только completion overlay, открытый через `CompletionTrigger::Tab`, переключается в `Prefix`.
- `Ctrl+T` (`OverlayKind::Files`) и explicit completion остаются на default `Fuzzy`.
- Это важно для дальнейшей фильтрации уже открытого selector: Tab не может снова показать sparse/inner match через общий picker refilter.

### 4. Добавлены regression tests

- Prefix-vs-fuzzy policy: Tab отвергает inner/sparse match, Explicit сохраняет его.
- Existing shell catalog: `checkout` остаётся, `feature-checkout` отбрасывается для `che<Tab>`.
- Static command argument/subcommand: тот же prefix-only инвариант после имени команды.
- Filesystem: `alpha.txt` и `alpha-dir` проходят для `al<Tab>`, `xalpha.txt` и вложенный `alpha-dir/alpha-child.txt` не проходят.
- Shared picker: default fuzzy mode остаётся совместимым, Prefix mode отдельно отвергает sparse match.

## Изменённые / новые файлы

- `crates/nexus-ergonomics/src/lib.rs` → trigger-aware prefix matching для Tab по completion providers; shallow filesystem Tab; Tab history policy; regression tests command/argument/filesystem.
- `crates/nexus-picker/src/lib.rs` → reusable `PickerMatchMode` с default fuzzy и отдельным Unicode-normalized prefix matcher; regression test совместимости режимов.
- `crates/nexus-ui/src/pane.rs` → Tab completion overlay включает `PickerMatchMode::Prefix`; explicit completion и file picker не меняются.
- `docs/iteration_reports/nexus-terminal-iteration-131-report.md` → отчёт текущей итерации.
- `MANIFEST.sha256` → регенерирован после завершения iteration 131.

Новых зависимостей не добавлено.

## Важные архитектурные решения

Новый ADR не создавался: root cause не меняет архитектурные authority boundaries, уже зафиксированные в существующих ADR/ergonomics addendum.

1. **Trigger определяет match policy, provider остаётся владельцем generation/filtering.** Tab использует shell-like prefix semantics; Explicit остаётся fuzzy.
2. **Shared picker не должен навязывать один matcher всем overlays.** Match mode хранится в `PickerState`, default остаётся fuzzy, поэтому существующие callers совместимы без миграции.
3. **`Ctrl+T` не смешивается с Tab semantics.** File picker сохраняет recursive/fuzzy UX; shallow/prefix ограничение применяется только к `CompletionTrigger::Tab`.
4. **Shared FileScanner не переписывается ради одного UX path.** Для Tab broker задаёт depth=1 и выполняет окончательную prefix-проверку; default scanner semantics для остальных consumers не изменены.
5. **Path token сохраняет shell-like locality.** `src/ut<Tab>` означает один уровень внутри `src`, а не глобальный recursive search от cwd.

## Checks

| Команда / проверка | Статус | Результат / причина |
|---|---|---|
| `TERM=dumb python3 scripts/static-validate.py` | **failed (pre-existing baseline)** | Modified и pristine v130 завершаются rc=1 с одинаковыми четырьмя сообщениями: stale local dependency entries в `Cargo.lock` (`nexus-app`, `nexus-domain`, `nexus-session`) и старый iteration-22 mascot marker. Diff outputs = empty. |
| `TERM=xterm ./scripts/check.sh` | **failed (pre-existing baseline)** | Останавливается на первом `scripts/static-validate.py`, до остальных validators и Rust gates; failure идентичен pristine v130. |
| `git diff --no-index --check /mnt/data/nexus_pristine /mnt/data/nexus_work` | **passed (whitespace)** | Whitespace diagnostics отсутствуют; exit 1 ожидаем, потому что деревья различаются. |
| `./scripts/cargo-nexus.sh fmt --all -- --check` | **not-run** | Wrapper exit 127: `[nexus-semantic-input] cargo: command not found`. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **not-run** | Wrapper exit 127: `cargo: command not found`. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | Wrapper exit 127: `cargo: command not found`. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | **not-run** | Wrapper exit 127: `cargo: command not found`. |
| Target macOS GPUI runtime/manual UI | **not-run** | Текущая среда не является target Mac GUI environment. |
| `sha256sum -c MANIFEST.sha256` | **passed** | После финальной регенерации manifest проверены 716/716 файлов. |

## Точные команды build / run / manual verify

На target Mac из корня репозитория:

```bash
./scripts/bootstrap-macos.sh
./scripts/cargo-nexus.sh fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build -p nexus-app
just dev
```

Focused tests после доступности Rust toolchain:

```bash
./scripts/cargo-nexus.sh test -p nexus-picker prefix_mode_rejects_sparse_matches_without_changing_default_fuzzy_mode
./scripts/cargo-nexus.sh test -p nexus-ergonomics tab_matching_is_prefix_only_while_explicit_completion_keeps_fuzzy_matching
./scripts/cargo-nexus.sh test -p nexus-ergonomics tab_shell_catalog_completion_rejects_inner_matches
./scripts/cargo-nexus.sh test -p nexus-ergonomics tab_static_argument_completion_rejects_inner_matches
./scripts/cargo-nexus.sh test -p nexus-ergonomics tab_filesystem_completion_is_shallow_and_prefix_only
```

Manual verify iteration 131:

1. В cwd создать `alpha.txt`, `xalpha.txt`, директорию `alpha-dir/` и внутри `alpha-dir/alpha-child.txt`. В новом native prompt набрать `al`, нажать Tab: selector должен показать `alpha.txt` и `alpha-dir`, но не `xalpha.txt` и не nested child.
2. Ввести prefix известной shell-команды/alias/function, например такой, где есть одновременно prefix и inner-match варианты. Tab должен оставлять только варианты, начинающиеся с введённого текста.
3. Для команды со static spec набрать неполный subcommand/option после пробела. Варианты, где введённое сочетание встречается только в середине, не должны показываться.
4. Проверить path-root: при `src/ut<Tab>` показываются только непосредственные элементы `src`, начинающиеся с `ut`; descendants второго уровня не появляются.
5. Открыть explicit completion штатным action/shortcut: fuzzy inner-match должен оставаться доступным.
6. Открыть `Ctrl+T`: recursive/fuzzy file picker должен работать как до iteration 131 и находить вложенные/sparse matches.
7. В открытом Tab selector ввести query фильтра: inner/sparse matches не должны возвращаться через picker-side refilter.

## Известные ограничения

- Новые Rust unit tests и compile/clippy/fmt не выполнены в этой среде из-за отсутствующего Rust toolchain; это основной reason статуса PARTIAL.
- Pristine v130 уже не проходит canonical static gate из-за `Cargo.lock`/iteration-22 contract drift. Iteration 131 не маскирует и не исправляет эту несвязанную проблему.
- Target-Mac GPUI interaction matrix (реальные keyboard routing/focus/selector rendering) здесь не может быть выполнена.
- Remote/interactive contexts сохраняют существующую policy: local filesystem completion может быть отключён provider-ом; эта итерация её не расширяет.
- Tab filesystem scan по-прежнему использует общий bounded scanner (`max_candidates = 10_000`); extremely large single directories остаются bounded по существующей memory/latency policy.

## Что важно следующей итерации

1. На target Mac закрыть native Rust gates и manual matrix Tab / explicit completion / `Ctrl+T`.
2. Отдельной, явно scoped итерацией синхронизировать pristine `Cargo.lock` и устаревший iteration-22 static contract, чтобы `scripts/check.sh` снова доходил до Rust gates.
3. Если manual UX покажет, что Tab должен отдельно обрабатывать dotfiles/quoted path prefixes, зафиксировать эти shell-specific cases тестами до расширения matcher policy.
