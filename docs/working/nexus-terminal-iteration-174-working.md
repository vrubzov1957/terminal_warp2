# Working document: iteration 174 — mass UI localization into the Russian catalog

> Document status: complete
> Started: 2026-12-14 · Last updated: 2026-12-14 21:30
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

The user asked to continue localizing the interface more massively: wrap much more visible UI
text with the i18n mechanism and add the Russian translation at the same time.

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Massively migrate visible UI text to `nexus_i18n::tr` / `tr_args` | The main user-facing surfaces (Settings window, hosts/SSH manager, side panels, dialogs/menus, notifications, pane composer/block menu/search and Git Review) render labels and messages through `tr`/`tr_args`; English behaviour is unchanged because English is the identity id | done | `nexus_i18n::tr`/`tr_args` across workspace.rs and pane.rs; `cargo check -p nexus-ui` green |
| 2 | Add Russian translations for every migrated id | `ru.json` contains a non-empty Russian value for every source id, placeholder parity holds, no dead keys; `python3 scripts/i18n_catalog.py --check --report` passes at 100%; the audit is part of `scripts/check.sh` | done | `nexus_i18n::tr`/`tr_args` across workspace.rs and pane.rs; `cargo check -p nexus-ui` green |
| 3 | Prove live switching and default English | Visual run with `language = "ru"` shows Russian Settings/Hosts/pane chrome; default English capture is unchanged; workspace tests and gates pass | in progress | scanner tracks 980 ids; ru.json being completed; `--check` gate added |

## 2. Initial repository state

- Branch `main` at `bb50907` (iteration 173 committed and pushed); working tree clean.
- Baseline i18n status: `python3 scripts/i18n_catalog.py --check --report` fails with a pre-existing
  dead key `Search commands, tabs and settings…` (the command palette placeholder is now
  `Search commands…`); catalog has 65 entries / 67 source ids reported (97.0%, descriptions and
  helper-rendered labels were not tracked as source ids).
- Existing mechanism (ADR-0059): English text is the message id; `nexus_i18n::tr(&'static str)`
  returns the embedded catalog value or the English id; `tr_args` replaces `{name}` placeholders;
  language is `nexus_i18n::Language::{En, Ru}` and persists in `AppConfig.language`.
- `scripts/i18n_catalog.py` scans literal `tr("...")` / `tr_args("...")` ids plus command! labels
  and settings section labels; `--check` fails on dead keys, empty values, duplicate keys and
  placeholder mismatches. `scripts/check.sh` does not run it yet.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-ui/src/workspace.rs` | Settings window, hosts/SSH UI, side panels, dialogs, notifications, top bar | wrap static labels/descriptions/button text/notices in `tr`; translate match-arm helpers | every literal is seen by the audit and has a Russian entry |
| `crates/nexus-ui/src/pane.rs` | Composer, block menu, mini-app panel, search/Git Review overlays, clipboard prompt | wrap static UI labels/buttons/messages in `tr`/`tr_args` | same |
| `crates/nexus-i18n/assets/locales/ru.json` | Russian catalog | add Russian for every new id; remove dead key or point it at the actual placeholder | `i18n_catalog.py --check --report` = 100% |
| `scripts/i18n_catalog.py` | Catalog audit | keep strict literal scan; ensure helper-rendered strings are wrapped at call sites so they remain statically visible | audit sees a realistic source-id count |
| `scripts/check.sh` | Project gate | add `python3 scripts/i18n_catalog.py --check` | gate fails on dead keys / untranslated ids |
| `scripts/static-validate.py` | Static contracts | iteration-174 markers for migrated surfaces and catalog gate | passes |
| `crates/nexus-app/src/main.rs` | Native menus | keep existing translated menu items; no new native menu strings required | macOS build |
| `crates/nexus-ui/src/actions.rs` | Command palette labels | already translated at render time via `PaletteEntry::title` | palette capture in Russian |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | Only section titles/command labels were migrated; most visible labels bypass `tr` | `i18n_catalog.py --report` shows 67 ids; grep shows 163 `tr` call sites (mostly command/section data) | confirmed | wrap direct render text and helper arguments |
| H2 | The audit failure is a stale key from a placeholder rename | grep `Search commands` in `workspace.rs` shows `"Search commands…"` | confirmed | update the key/id to the actual placeholder and translate it |
| H3 | Settings descriptions render through `settings_section_description` without literal `tr(...)` ids | `workspace.rs` 24529 match arms are plain strings | confirmed | translate inside the helper arms so the audit sees them |
| H4 | Russian catalog can be set from seeded config for visual verification | `AppConfig.language` is top-level `language = "ru"` (serde snake_case) | to verify with visual capture | seed config and capture Settings |

## 5. Work plan

- [x] Step 1 — Inventory visible UI strings and choose the migration tranche (Settings window, hosts/SSH, side panels/notifications, dialogs/menus, pane composer/block menu/overlays/search/Git Review).
- [x] Step 2 — Wrap workspace.rs UI text and helper-rendered labels in `tr`/`tr_args`.
- [x] Step 3 — Wrap pane.rs UI text in `tr`/`tr_args`.
- [ ] Step 4 (in progress: catalog subagent) — Extend `ru.json` with Russian translations for every source id; fix dead key; zero untranslated ids.
- [x] Step 5 — Add the catalog audit to `scripts/check.sh` and iteration-174 contracts to `scripts/static-validate.py`; add an i18n unit test if useful.
- [ ] Step 6 — Visual Russian capture (Settings/Hosts/pane chrome), gate, docs, report.

## 6. Decisions, risks, must-not-break

- English remains the identity id; tests asserting English strings must stay green in English.
- Do not translate technical data: commands, paths, action ids, keycaps (TAB), symbol glyphs, log
  messages and terminal content. Product names (Nexus Terminal, Cactus, Git Review) stay as brand
  labels where appropriate; descriptions around them are translated.
- Placeholder parity is enforced by the audit; `tr_args` keys must list placeholders explicitly.
- Must not break: `AppConfig.language` persistence, live language switch repainting, command
  palette labels, settings navigation search matching translated labels, existing tests.

## 7. Open questions

- Question: should dynamic messages with runtime counts/errors be migrated in this tranche? →
  cautious option: migrate the visible status/notice/toast messages that carry a sentence, using
  `tr_args` where placeholders are needed; leave pure diagnostics/logs in English.
- Question: should i18n coverage gate require 100%? → cautious option: since the request asks for
  Russian translation together with wrapping, require every current source id to have a Russian
  entry in `ru.json`; future migrations add both in the same change.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-14 19:00 | `python3 scripts/i18n_catalog.py --check --report` | failed | pre-existing dead key `Search commands, tabs and settings…`; 65 translated / 67 source ids |
| 2026-12-14 19:00 | `git status --short` | passed | clean at `bb50907` |
| 2026-12-14 21:30 | `cargo check -p nexus-ui` | passed | after ~200 wrapper edits in workspace.rs/pane.rs |
| 2026-12-14 21:30 | `python3 scripts/i18n_catalog.py --report` | pending catalog | 980 source ids; scanner now includes settings search, shortcuts and session menus |
| 2026-12-14 21:45 | `cargo test -p nexus-ui --lib --all-features` | passed | 330 passed, 0 failed |
| 2026-12-14 21:45 | `clippy -p nexus-ui --lib --all-features -D warnings` | passed | all feature branches compile clean |
| 2026-12-14 22:05 | `python3 scripts/i18n_catalog.py --check --report` | passed | 980 translated / 980 source ids (100.0 %), no dead keys |
| 2026-12-14 22:10 | Russian Settings run (`tmp/visual-ru-settings3`) | passed | sidebar and rows in Russian; language switch shows Русский selected |
| 2026-12-14 22:15 | Russian Hosts run (`tmp/visual-ru-hosts`) | passed | filter, import, folder, New Host, saved count and offline status in Russian |
| 2026-12-14 22:35 | `CARGO_INCREMENTAL=0 ./scripts/check.sh` | passed | exit 0; static validation, 980-id catalog audit, fmt, check, clippy and 87 test binaries |

## 9. Step log

- 2026-12-14 19:00 — Recon: i18n runtime, catalog audit, UI string distribution and visual config option mapped. Next: wrap workspace.rs surfaces.
- 2026-12-14 21:30 — Settings, hosts/SSH, AI panel, sessions, dialogs, notifications and the pane composer/block menu/mini-app/search/Git Review migrated. Dead key fixed. Catalog scanner extended to data labels. Audit and iteration-174 contracts wired into `check.sh`/`static-validate.py`; ADR-0095 and CHANGELOG written. Catalog translation running in parallel; next: 100% audit, gates, Russian capture, report.
- 2026-12-14 22:15 — Russian catalog completed at 980/980 (100 %). Visual runs confirm Russian Settings and Hosts plus the translated composer placeholder/Blocks toggle.
- 2026-12-14 22:35 — Test-only sentinels moved to the `test-only:` namespace after the first gate run showed they had been translated; full `scripts/check.sh` passes at exit 0 (87 test binaries, 0 failures).
