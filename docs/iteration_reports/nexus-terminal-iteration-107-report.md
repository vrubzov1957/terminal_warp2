# nexus-terminal — iteration 107 report

## Статус: PARTIAL

README-итерация завершена по содержанию и dependency-free проверкам. Статус оставлен `PARTIAL`, потому что на текущем Linux-хосте отсутствуют `cargo`, `rustc/rustfmt/clippy`, `zsh` и `just`, поэтому обязательные нативные Rust/zsh/macOS gates нельзя выдать за успешно пройденные. Runtime Rust-код в iteration 107 не менялся.

## Что сделано

- Полностью переписан корневой `README.md` на русском как центральная GitHub-страница проекта вместо прежнего длинного перечня implementation details.
- README теперь сначала объясняет позиционирование Nexus: real shell/PTY, native UX, local-first и принцип «не заменять CLI, а убирать трение вокруг него».
- Использованы существующие icon и `assets/screenshot.webp`; новый внешний/сгенерированный artwork не добавлялся.
- Добавлены понятные секции по terminal core, native composer, semantic highlighting, Cactus, history/search, Git Review, SSH/SFTP, Project Workspaces, AI/MCP и Luau Skills.
- Будущий roadmap отделён от текущей реализации: SSH назван foundation, AI/MCP/Skills — optional layers; README не заявляет весь central roadmap завершённым.
- Добавлен раздел «что Nexus не пытается заменить» для zsh/bash, Oh My Zsh/plugins, SSH/SFTP, Claude Code/Codex CLI, fzf/ripgrep и IDE.
- Добавлена таблица актуальных hotkeys (`Ctrl+R`, `Ctrl+T`, `Ctrl+Space`, `Ctrl+Y`, `Cmd+P`, `Cmd+Shift+F`, `Cmd+Shift+T`, `Shift+Enter`).
- Добавлен фактический стек из текущего workspace (`Rust 1.97.1`, edition 2024, GPUI 0.2.2, gpui-component 0.5.1 patch, alacritty_terminal, portable-pty, Tokio, SQLite/FTS5, system OpenSSH, Luau/mlua, Cactus/Needle).
- Команды bootstrap/run/dev/QA/release/package/semantic traces синхронизированы с текущими `Justfile` и `scripts/*`, включая предупреждение не измерять latency под per-frame semantic paint TRACE.
- Добавлен dependency-free validator iteration 107, который проверяет структуру README, реальные Just recipes, локальные ссылки/изображения и ограничивает README как front page по размеру.
- Validator 106 сделан forward-compatible по iteration metadata (`>= 106`), чтобы продвижение metadata на 107 не превращало предыдущий свежий regression contract в ложный failure.

## Изменённые/новые файлы

- `README.md` → новый центральный русскоязычный GitHub README: позиционирование, миссия, screenshot, capabilities, hotkeys, стек, запуск, QA, privacy и roadmap direction.
- `scripts/validate-iteration-107.py` → новый dependency-free контракт README: наличие секций, существование документированных Just recipes и локальных ссылок/assets.
- `scripts/validate-iteration-106.py` → metadata assertion сделан forward-compatible для последующих итераций без изменения runtime invariant checks.
- `scripts/check.sh` → iteration-107 validator добавлен после iteration 106.
- `docs/ITERATION_107_GITHUB_README_REFRESH_2026-08-12.md` → design/iteration note по структуре и accuracy boundary нового README.
- `.llm/project.json` → iteration 107, источник среза/roadmap hashes, новый validator и документационная limitation.
- `docs/iteration_reports/nexus-terminal-iteration-107-report.md` → копия этого отчёта внутри полного project archive.
- `MANIFEST.sha256` → пересобран для выдаваемого состояния репозитория; сам manifest, как и раньше, не включает собственный hash.

## Архитектурные решения, важные для следующих итераций

- Root README теперь является продуктовой front page, а не полным implementation ledger. Детальные внутренности должны уходить в `docs/ARCHITECTURE.md`, `docs/IMPLEMENTATION_STATUS.md` и iteration notes.
- Формулировки README должны различать `implemented foundation` и `roadmap target`; особенно для SSH Manager, AI/Agent, MCP и Skills ecosystem.
- Product mission зафиксирована в README через неизменные инженерные идеи: real shell remains authoritative, network absent from critical terminal path, suggestions do not auto-execute, optional subsystems fail independently.
- Документируемые команды должны браться из текущего `Justfile`/scripts; новый validator специально защищает от drift.
- Existing screenshot используется как repo-owned asset. README не зависит от внешнего image hosting.

## Проверки

| Команда | Статус | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 602 файла, workspace manifest принят |
| `python3 scripts/validate-iteration-100.py` … `107.py` | passed | 19/19, 25/25, 19/19, 19/19, 14/14, 14/14, 13/13 и README contract passed |
| `python3 scripts/validate-iteration-107.py` | passed | README sections/Just recipes/local links/images/size contract |
| `python3 tools/intent-training/evaluate_router.py` | passed | holdout all accuracy 0.8849, top3 0.9928 |
| `python3 tools/intent-training/evaluate_action_router.py` | passed | top1 0.8947, top3 1.0, critical 16/16 |
| `python3 tools/intent-training/evaluate_tip_gate.py` | passed | visible precision 1.0 |
| `python3 tools/intent-training/evaluate_tip_policy.py` | passed | failures 0, reviewed visible precision 1.0 |
| `python3 tools/intent-training/validate_model_bundle.py` | passed | 1.095 MiB / 4 MiB budget |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python syntax/bytecode compile; generated caches removed before packaging |
| `find scripts ... | bash -n` | passed | Bash scripts syntax accepted |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax accepted |
| `cargo fmt --all -- --check` | failed / unavailable | `cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | failed / unavailable | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | failed / unavailable | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | failed / unavailable | `[nexus-semantic-input] cargo: command not found` (exit 127) |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | failed / unavailable | `zsh: command not found` (exit 127) |
| `just verify-gpui-patch` | failed / unavailable | `just: command not found` (exit 127) |

`./scripts/check.sh` содержит большой набор исторических snapshot-validator'ов; часть старого окна 92–99 остаётся не evergreen по provenance/старому README/старым patch assumptions и поэтому не используется как доказательство correctness iteration 107. Актуальное окно 100–107 и новый README contract проходят. Эта итерация не расширяла scope на переписывание всей исторической QA-цепочки.

## Как собрать / запустить / проверить вручную

На целевом Mac:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
python3 scripts/validate-iteration-107.py
just run
```

Для визуальной проверки README на GitHub или локальном Markdown preview убедиться, что:

1. icon и screenshot отображаются из `assets/`;
2. local links на Architecture / Implementation Status / Development / Compatibility / Contributing / License открываются;
3. таблицы hotkeys и stack не расползаются;
4. первая экранная область сразу отвечает на вопросы «что это», «зачем», «какой target»;
5. sections SSH/AI/MCP/Skills не читаются как обещание полного завершённого roadmap.

## Известные ограничения

- Нативные Rust/zsh/macOS GPUI gates на этом хосте недоступны; runtime остаётся на статусе iteration 106 до target-Mac проверки.
- README использует текущий repository screenshot; если UI существенно изменится, screenshot следует обновлять отдельной визуальной итерацией.
- README намеренно не перечисляет каждую implemented capability/edge-case. Полная детализация остаётся в `docs/IMPLEMENTATION_STATUS.md` и iteration notes.
- Старые historical validators 92–99 частично кодируют provenance/README/patch snapshots и не являются evergreen после последующих итераций; это отдельный QA-maintenance debt.

## Что важно для следующей итерации

1. На целевом Mac прогнать native gates из раздела выше; runtime Rust не менялся, но release status всё равно нельзя повышать без них.
2. Посмотреть новый README именно в GitHub rendering, а не только как raw Markdown: ширина screenshot, таблицы и first-screen composition важнее ещё одной технической секции.
3. Если появится новый актуальный UI screenshot/branding hero, заменить только asset/reference, не возвращая README к длинному implementation dump.
4. При добавлении/переименовании Just recipes обновлять README и `validate-iteration-107.py` вместе.
5. Если отдельно будет время на QA hygiene, сделать historical validators 92–99 semantic/forward-compatible или вывести source-snapshot assertions из canonical `check.sh`.

## Проверка упаковки результата

Финальный archive contract: **602 файла** в выдаваемом project tree, из них **601** покрыт `MANIFEST.sha256` (manifest не хеширует сам себя). Чистая распаковка проверяется через `sha256sum -c MANIFEST.sha256`, `python3 scripts/static-validate.py`, `python3 scripts/validate-iteration-107.py` и свежий iteration-106 contract. Generated `target/build/dist/node_modules`, Python caches, venv, `.intent-data`, `.log/.trace` в архив не включаются.
