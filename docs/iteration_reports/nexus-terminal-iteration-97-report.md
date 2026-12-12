# Nexus Terminal — отчёт по итерации 97

## Статус: PARTIAL

Исходный код, dependency-free контракты и доступные статические/модельные проверки проходят, но `current` **не продвигается**: packaging host не содержит Rust toolchain, `zsh`, `just` и не может запустить macOS GPUI runtime. Поэтому нативные `fmt/check/clippy/test`, реальная проверка AutoGrow/внутреннего scrolling и измерение input-to-paint latency на target Mac остаются обязательными gates.

## Вход и роль материалов

- **Основной источник истины:** `nexus-terminal-iteration-96-result.zip` (`SHA-256 276f7f704fb35c62008b63ee0529a997a9ae584ca15dffa325d44afe96d99ba0`) — полное состояние предыдущего candidate, использованное как база iteration 97. Сохранённый `current` не использован, потому что iteration 96 намеренно не продвигался без native gates.
- **Доп. материал:** `it96run.md` (`SHA-256 22633c9a9df5a52f86714399c74c6759899c7163f703436950a14166d341a889`) — target-Mac runtime/performance/UTF-8 trace; использован как диагностическое доказательство, не как patch source.
- **Архитектурный референс:** `docs/NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md` — ранее выполненное исследование Nexus/Warp, сохраняющее invariant одного `InputState` для draft/cursor/selection/IME/multiline/wrap.
- Упомянутого отдельного `warp_v1_big.zip` в доступной project/incoming/mounted FS этой итерации нет; его выводы уже представлены в repository research document, поэтому неизвестный внешний архив не подмешивался.

## Что сделано

### 1. Убраны явные semantic/input hot-path неоптимальности

- По `it96run.md` подтверждено, что timeline renderer сам по себе не является узким местом: `render_average` около `0.142 ms`, `render_max` около `0.244 ms`, `direct_paint_average` около `0.120 ms`.
- При этом 11 editor snapshots дали 22 semantic range publications, а один и тот же существующий путь `$HOME/Desktop/subtitles/` валидировался 11 раз при изменениях текста после него.
- Добавлен короткий exact-token `PathValidationCache`: если complete semantic `PathToken` set не изменился и недавний deterministic result ещё свеж, filesystem worker повторно не вызывается. Изменение token/range/path context по-прежнему приводит к normal async validation; stale generation protection сохранена.
- Per-frame renderer logging окончательно отделён от обычного semantic DEBUG: `gpui input semantic paint pass/range` теперь принадлежат отдельному `nexus::composer_semantic_paint` TRACE target. `NEXUS_SEMANTIC_TRACE=1` остаётся change-driven; глубокий renderer trace требует `NEXUS_SEMANTIC_PAINT_TRACE=1`.
- Исправлена причина, по которой target build iteration 96 всё ещё мог писать старый DEBUG paint spam: stamp prepared `gpui-component` dependency ранее зависел только от upstream source fingerprint. Теперь он включает и fingerprint Nexus patch implementation, поэтому изменение patcher гарантированно пересоздаёт prepared dependency.

### 2. Поле ввода переведено на нативный Warp-like AutoGrow lifecycle

- Удалена production-зависимость composer от фиксированного `rows(3)`/`CodeEditor` layout. Pane держит один lifetime-long `gpui_component::input::InputState` в native AutoGrow + soft-wrap режиме.
- GPUI patch расширен только узкими host seams: получить текущие visible AutoGrow rows, total wrapped visual rows и обновить AutoGrow `max_rows` без замены editor state.
- Высота composer рассчитывается по фактическим visual rows, поэтому soft-wrap одной длинной строки и явные Shift+Enter строки увеличивают editor по высоте и выталкивают timeline/blocks вверх.
- Полный composer ограничен **50% высоты viewport**. Важный архитектурный момент: ограничение отражается в `InputMode::AutoGrow.max_rows`, а не только в parent clipping. Благодаря этому native input сам знает реальный visible viewport и остаётся владельцем `scroll_size`/cursor reveal при overflow.
- `max_rows` пересчитывается при создании pane, resize окна и изменении terminal font size/line-height. Изменение шрифта без resize больше не оставляет stale row cap.
- После достижения 50% дальнейшие wrapped/hard lines остаются внутри того же native editor. Старый wheel-capture/suppression для composer удалён, поэтому mouse wheel и cursor navigation используют штатный internal scrolling `InputState`.
- History Up/Down routing теперь учитывает **total wrapped visual rows**, а не только hard `\n`. Если draft визуально занимает больше одной строки, вертикальные действия остаются у editor и не заменяют draft случайной history entry.

### 3. Проверена и укреплена UTF-8 цепочка composer → PTY → history

- В предоставленном `it96run.md` строка `Документы` встречается 99 раз; `Ѓ�алом` и replacement-character форма не встречаются. Current trace видит корректный UTF-8 в composer snapshot и path classifier.
- Production path аудирован целиком:
  - `InputState.value()` → Rust `String`;
  - `PreparedCommand` сохраняет строку;
  - terminal projection сохраняет тот же command `String`;
  - PTY получает `command.as_bytes()` через `writer.write_all(...)`;
  - Nexus history получает `block.command.clone()` и передаёт command в rusqlite как text value.
- `to_string_lossy()` в history-related коде относится к path metadata, не к command payload.
- Добавлены byte-exact Rust regression tests с кириллицей `Документы` и emoji на четырёх границах:
  - command preparation;
  - PTY submission, включая bracketed-paste transport;
  - semantic block projection;
  - SQLite insert/read round-trip.
- Историческая причина прежнего `Документы → Ѓ�алом` **не объявляется найденной**, потому что supplied iteration-96 evidence её не воспроизводит. Итерация защищает текущую корректную цепочку regression-тестами вместо speculative encoding conversion/normalization.

### 4. Сохранена архитектура iteration 96

- Правила semantic colouring не переписывались: exact/prefix command, known subcommand, existing path и neutral text сохраняют уже принятую модель.
- Не добавлены новые зависимости, subprocess-per-keypress, второй editor owner, mirrored text layer, custom host text wrapping или GPUI upgrade.
- Historical validators, конфликтовавшие с намеренно удалённым fixed CodeEditor/wheel-capture path, обновлены только на forward-compatible source contract: старый contract допустим для старого среза, iteration 97 обязан иметь native AutoGrow/direct semantic ranges.

## Изменённые/новые файлы

- `.llm/project.json` → iteration 97 candidate lineage, hashes входных материалов, актуальные команды и ограничения среды.
- `.llm/decisions.md` → новые invariants AutoGrow/50% cap/history routing/path cache/trace separation/UTF-8 authority.
- `BUILD_AND_VALIDATION_NOTE.md` → target-Mac native + visual + latency + UTF-8 acceptance matrix iteration 97.
- `CHANGELOG.md` → запись `0.3.97`.
- `crates/nexus-domain/src/command.rs` → byte-exact UTF-8 regression для `PreparedCommand`.
- `crates/nexus-history/src/lib.rs` → SQLite UTF-8 command round-trip regression.
- `crates/nexus-session/src/session.rs` → PTY submission UTF-8 bytes regression, включая bracketed paste.
- `crates/nexus-terminal/src/projection.rs` → semantic block command UTF-8 preservation regression.
- `crates/nexus-ui/src/pane.rs` → short exact path-result cache; native AutoGrow composer; visual/wrapped row geometry; half-window cap; dynamic max_rows sync; multiline Up/Down ownership; removal old wheel suppression; regression tests.
- `docs/IMPLEMENTATION_STATUS.md` → iteration 97 status.
- `docs/ITERATION_97_COMPOSER_AUTOGROW_UTF8_LATENCY_2026-08-11.md` → architecture/data-flow/performance analysis и target acceptance.
- `docs/iteration_reports/nexus-terminal-iteration-97-report.md` → данный отчёт.
- `scripts/check.sh` → validator 97 добавлен до Cargo gates.
- `scripts/patch-gpui-component-semantic-input.py` → native visual/wrapped-row/max_rows host seams; dedicated paint TRACE target.
- `scripts/prepare-gpui-component-semantic-patch.sh` → prepared dependency stamp включает upstream + Nexus patcher fingerprints.
- `scripts/run-dev.sh` → ordinary semantic DEBUG и deep per-frame paint TRACE разведены по разным tracing targets/env switches.
- `scripts/static-validate.py` → fixed-row historical contract сделан forward-compatible с iteration-97 native AutoGrow architecture.
- `scripts/validate-iteration-81.py` → historical wheel-routing assertion принимает iteration-97 native AutoGrow supersession.
- `scripts/validate-iteration-82.py` → historical wheel-canvas assertion принимает удаление obsolete composer wheel layer.
- `scripts/validate-iteration-91.py` → metadata/source candidate lineage forward compatibility для iteration 97.
- `scripts/validate-iteration-92.py` → metadata/source candidate lineage forward compatibility для iteration 97.
- `scripts/validate-iteration-95.py` → renderer/editor assertion принимает direct-range native AutoGrow successor.
- `scripts/validate-iteration-96.py` → paint-trace target assertion принимает split trace architecture iteration 97 без ослабления semantic contract.
- `scripts/validate-iteration-97.py` → новый 18-point dependency-free contract AutoGrow/performance/UTF-8/patch invalidation.
- `MANIFEST.sha256` → пересобран по финальному clean repository tree перед packaging.

## Архитектурные решения, важные для следующих итераций

- Composer остаётся одним native `InputState`. Surrounding Nexus layout может читать visual row counts, но wrapping/cursor/selection/IME/undo/scroll не дублируются снаружи.
- 50% cap должен жить одновременно в product geometry и в native AutoGrow `max_rows`; parent clipping alone недостаточен для корректного editor-owned internal scroll.
- AutoGrow cap зависит от viewport + font metrics и должен синхронизироваться как на resize, так и на config font change.
- History Up/Down разрешено перехватывать только в truly single-visual-row draft. Soft wrap является реальной multiline presentation и остаётся editor-owned.
- Path cache разрешён только для exact unchanged semantic token set и короткого TTL; он не заменяет generation/cancellation/stale-result rules.
- Per-frame paint logging не является normal semantic debug. Future latency measurements следует делать без `nexus::composer_semantic_paint=trace`.
- Prepared dependency cache обязан учитывать patch implementation identity, иначе source changes могут не попасть в target build.
- Command payload authority — Rust UTF-8 `String`/raw bytes; любые future conversions должны доказывать отсутствие lossy/normalizing преобразования.
- Не приписывать найденную причину историческому encoding incident без воспроизводимого evidence.

## Проверки

- `python3 scripts/static-validate.py` → **passed** → финальный pre-package source tree validation passed.
- `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-97.py` → **passed** → все существующие iteration contracts 58–97 прошли; iteration 97: **18/18**.
- `python3 tools/intent-training/evaluate_router.py` → **passed/advisory metrics preserved** → holdout accuracy `0.8849`, top-3 `0.9928`; EN top-3 `1.0`, RU `0.9778`, multi `1.0`; command-regression diagnostic top-1 `63/75`, top-3 `70/75` остаётся advisory.
- `python3 tools/intent-training/evaluate_action_router.py` → **passed** → reviewed top-3 `1.0`, critical top-1 `16/16`, exact phrase leakage `0`.
- `python3 tools/intent-training/evaluate_tip_gate.py` → **passed** → reviewed visible precision `1.0`.
- `python3 tools/intent-training/evaluate_tip_policy.py` → **passed** → failures `0`, reviewed visible precision `1.0`.
- `python3 tools/intent-training/validate_model_bundle.py` → **passed** → pre-Cactus bundle `1.095 MiB` under `4 MiB` budget.
- `python3 -m compileall -q scripts tools/intent-training` → **passed**; generated `__pycache__`/`.pyc` removed before packaging.
- `bash -n scripts/check.sh scripts/run-dev.sh scripts/prepare-gpui-component-semantic-patch.sh scripts/cargo-nexus.sh scripts/dev-macos.sh scripts/package-macos.sh scripts/setup-cactus-needle.sh scripts/prepare-cactus-needle.sh assets/shell-integration/nexus-bash-integration.bash` → **passed**.
- `sha256sum -c MANIFEST.sha256` → **passed** → 569 payload files verified in the frozen source tree.
- `unzip -t /mnt/data/nexus-terminal-iteration-97-result.zip` → **passed** → compressed archive is structurally valid.
- Fresh extraction of result ZIP + `sha256sum -c MANIFEST.sha256` + forbidden-artifact scan → **passed** → 569/569 payload hashes verified; `target/build/dist/node_modules/__pycache__/.intent-data` and generated `*.pyc/*.log` absent.
- Fresh extraction `validate-iteration-58.py` … `validate-iteration-97.py` → **passed** → full historical contract set rechecked from the delivered archive (split into two runner batches only because the first long shell invocation hit the orchestration timeout after iteration 85; iterations 86–97 then passed separately).
- `cargo fmt --all -- --check` → **failed/not available** → `cargo: command not found`, exit `127`.
- `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` → **failed/not available** → `[nexus-semantic-input] cargo: command not found`, exit `127`.
- `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` → **failed/not available** → `[nexus-semantic-input] cargo: command not found`, exit `127`.
- `./scripts/cargo-nexus.sh test --workspace --all-features` → **failed/not available** → `[nexus-semantic-input] cargo: command not found`, exit `127`.
- `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` → **failed/not available** → `zsh: command not found`, exit `127`.
- `just run-semantic-trace` → **failed/not available** → `just: command not found`, exit `127`.
- macOS live GPUI AutoGrow/wheel/cursor/latency/UTF-8 acceptance → **not-run** → packaging host is Linux and has no macOS GPUI runtime.

## Как собрать / запустить / проверить вручную

На target Mac из корня репозитория:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
just run
```

Для change-driven semantic diagnostics без per-frame paint spam:

```bash
just run-semantic-trace
```

Только для actual renderer paint evidence:

```bash
just run-semantic-paint-trace
```

Manual acceptance iteration 97:

1. Набирать одну очень длинную строку до soft-wrap на 2/3/4+ visual rows: composer плавно растёт, blocks/timeline выталкиваются вверх.
2. Добавить Shift+Enter hard lines и смешать их с soft wraps: высота следует реальным visual rows.
3. Довести composer до половины окна: полный composer не превышает 50% viewport.
4. Продолжить ввод за cap: wheel внутри editor скроллит text; Up/Down/cursor movement автоматически удерживает caret видимым.
5. В soft-wrapped multiline draft Up/Down не должен внезапно подставлять history entry.
6. Resize окна вверх/вниз: cap меняется без потери draft/selection/IME.
7. Изменить terminal font size/line-height без resize: visible max rows пересчитываются.
8. На уже существующем пути продолжать печатать длинный argument: semantic DEBUG должен показывать `path-cache`, а не новый filesystem path-result на каждый символ.
9. Повторить semantic colour matrix iteration 96: цвета не должны регрессировать.
10. Ввести/вставить и выполнить строку с `Документы`, русским текстом, emoji и quoted paths; сравнить input, executed command, Nexus history DB и `~/.zsh_history` без повреждения символов.
11. Responsiveness оценивать без paint TRACE; при возможности измерить roadmap gate input-to-paint P95 ≤ `16.7 ms`.

## Известные ограничения

- Rust source не был нативно отформатирован/скомпилирован/проверен Clippy/tests на packaging host из-за отсутствия toolchain. Dependency-free source contracts не заменяют compiler proof.
- Живое поведение native AutoGrow, internal scrolling и cursor reveal зависит от pinned macOS GPUI/gpui-component runtime и требует target-Mac acceptance.
- Улучшение perceived input latency логически сокращает лишнюю filesystem/logging работу, но реальные P95 latency цифры этой итерацией на packaging host не измерены.
- Историческое `Документы → Ѓ�алом` повреждение не воспроизводится в supplied `it96run.md`; exact original cause остаётся неизвестной.
- Repo-local exact `gpui-component 0.5.1` patch остаётся обязательным через `scripts/cargo-nexus.sh`; обычный dependency resolution без wrapper не должен использоваться как production build path.
- External Cactus/Needle runtime/license/network limitations предыдущих итераций не изменялись.

## Что важно для следующей итерации

- Сначала выполнить target-Mac native Rust gates. При любой compile/Clippy ошибке исправлять конкретную ошибку, а не обходить native AutoGrow architecture.
- Затем пройти manual multiline matrix, особенно soft-wrap без `\n`, half-window cap, wheel scroll и cursor auto-reveal на content значительно выше cap.
- Снять semantic trace **без paint TRACE** и проверить, что unchanged existing path после первого result переходит в cache reuse; сравнить субъективную отзывчивость и при возможности input-to-paint P95 с iteration 96.
- Проверить UTF-8 на реально выполненной команде одновременно в Nexus DB и `~/.zsh_history`. Если повреждение повторится, сохранить raw bytes всех трёх boundary: editor submit, PTY write payload и history callback — текущая source audit уже сужает поиск до runtime/integration boundary.
- Только после native + live acceptance продвигать candidate в `/workspace/projects/nexus-terminal/current`.
