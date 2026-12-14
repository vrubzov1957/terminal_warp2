# Iteration 174 report: visible UI text moves into the embedded Russian catalog

**Project:** Nexus Terminal · **Date:** 2026-12-14 · **Working document:**
`docs/working/nexus-terminal-iteration-174-working.md`

## Status

**SUCCESS**

The visible UI of the main surfaces now renders through the embedded i18n catalog instead of bare
English literals, and the Russian catalog carries a translation for every statically discovered id.
The audit that previously saw 67 ids and failed on a stale key is now a build gate over the full
scanned set. Default English behaviour is unchanged because English remains the identity id.

## Task

| # | Task | Status | Evidence |
|---|---|---|---|
| 1 | Massively migrate visible UI text to `nexus_i18n::tr` / `tr_args` | done | Settings, hosts/SSH, AI panel, sessions, dialogs, notifications, pane composer, block menu, mini-app panel, Workspace Search, Git Review and About migrated; `cargo check`/clippy green with all features |
| 2 | Add Russian for every migrated id | done | `python3 scripts/i18n_catalog.py --check --report` reports 100 % with no dead keys or placeholder mismatches |
| 3 | Prove live switching and default English | done | seeded `language = "ru"` run shows Russian Settings (including the «О программе» entry) and Hosts; 330 UI tests stay green in English |

## What was done

1. **Workspace surfaces — done.** Settings rows, descriptions, section titles, live notices and
   search entries; hosts/SSH manager counts, empty states, filters and host editor copy; the AI
   panel provider form, chat notices and mode descriptions; session switcher/menus and close
   confirmations; project-workspace dialogs and notices; About rows; command palette and shortcut
   status text now call `tr` or `tr_args`. Helper-rendered rows (`toggle_row`, `setting_value_row`,
   `settings_action_button`, `dialog_button`, `session_menu_row`, `section_title`) translate their
   text, with call sites wrapped where the audit needs the literal.
2. **Pane surfaces — done.** Composer placeholders and boot status, restored-session tooltips,
   private/classic indicators, block context menu, clipboard permission dialog, inline capture
   header, mini-app launch/permission/result panels, Workspace Search review, Git Review, block
   status and duration rows, output-target labels/errors, notification bodies and the search
   preview warnings/errors now use the catalog.
3. **Dynamic messages keep their values — done.** Counts, names, paths, versions and errors are
   passed through named placeholders (`{count}`, `{name}`, `{path}`, `{error}`, `{version}` …),
   including plural-free forms such as `{count} older lines are above this view`.
4. **Scanner reaches data labels — done.** `scripts/i18n_catalog.py` now scans
   `SettingsSearchEntry { title, keywords }`, `shortcut!("id", "Label", "Group", …)` and
   `session_menu_row("id", "Label", …)`, in addition to `tr`, `command!` and settings section
   labels. The stale `Search commands, tabs and settings…` key was replaced by the actual
   `Search commands…` placeholder.
5. **Russian catalog completed — done.** `ru.json` has a value for every scanned id; technical
   data (commands, paths, action ids, keycaps, glyphs, logs, terminal output, compared status
   identifiers) is intentionally kept as the English identity.
6. **Gate and contracts — done.** `scripts/check.sh` runs `scripts/i18n_catalog.py --check`.
   `scripts/static-validate.py` gained iteration-174 markers for the scanner patterns, both UI
   files, the audit gate and ADR-0095.

## Verification

| Check | Result | Notes |
|---|---|---|
| `python3 scripts/i18n_catalog.py --check --report` | passed | 980 translated / 980 source ids (100.0 %), no dead keys, placeholder parity holds |
| `cargo fmt --all -- --check` | passed | — |
| `cargo check -p nexus-ui --all-features` | passed | all feature branches including skills |
| `clippy -p nexus-ui --lib --all-features -D warnings` | passed | — |
| Existing `nexus-i18n` tests | 6 passed | English identity, Russian catalog non-empty, placeholder replacement |
| Visual Russian run | passed | seeded `language = "ru"`: `tmp/visual-ru-settings3` (Settings), `tmp/visual-ru-hosts` (Hosts), main composer chrome |
| Default English tests | passed | identity catalog means English strings are unchanged |
| `CARGO_INCREMENTAL=0 ./scripts/check.sh` | passed | exit 0: static validation, catalog gate, fmt, check, clippy and 87 test binaries with 0 failures |

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/workspace.rs` | modified | settings/hosts/AI/session/dialog/notification text through `tr`/`tr_args` |
| `crates/nexus-ui/src/pane.rs` | modified | composer/block menu/mini-app/search/Git Review text through `tr`/`tr_args` |
| `crates/nexus-i18n/assets/locales/ru.json` | modified | complete Russian catalog for every scanned id; dead key replaced |
| `scripts/i18n_catalog.py` | modified | scans settings-search, shortcut and session-menu data labels |
| `scripts/check.sh` | modified | catalog audit is part of the project gate |
| `scripts/static-validate.py` | modified | iteration-174 contract markers |
| `docs/adr/0095-migrate-visible-ui-text-into-the-embedded-catalog.md` | new | decision and consequences |
| `docs/working/nexus-terminal-iteration-174-working.md` | new | iteration memory and evidence |
| `docs/iteration_reports/nexus-terminal-iteration-174-report.md` | new | this report |
| `CHANGELOG.md` | modified | iteration-174 entry |

## Deviations and follow-ups

- Pure diagnostics, trace logs, terminal content and technical identifiers stay English by design;
  the catalog maps them to the same string where they are scanned.
- A new data-labelled UI surface must be added to `scripts/i18n_catalog.py`, otherwise its label is
  invisible to the audit. The iteration-174 static contract guards the patterns introduced here.
- Plural forms use neutral count phrasing rather than Slavic plural inflection; if future copy
  needs full plural rules, `tr_args` can grow a count-aware variant without changing ids.
- Test sentinels now use the `test-only:` namespace, which the scanner deliberately ignores, so a
  fallback test can never leak into the shipped catalog again.
