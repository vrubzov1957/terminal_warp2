# ADR-0095: Visible UI text is an embedded-catalog id, not an ad-hoc literal

**Status:** accepted
**Date:** 2026-12-14
**Iteration:** 174
**Working document:** `docs/working/nexus-terminal-iteration-174-working.md`

## Context

The i18n mechanism from ADR-0059 was sound: English text is the message id, `tr` returns the
embedded catalog value or the English id, `tr_args` replaces named placeholders, and the language
persists in `AppConfig.language`. Adoption was not.

The catalog audit found 65 translated Russian entries against 67 statically visible ids. The visible
windows, hosts manager, settings search, AI panel, notifications, pane composer, block menu,
Workspace Search and Git Review were still built from English literals. Two consequences followed:

- Russian was selectable, but most of the application did not change language.
- The audit could not even measure the gap. Labels stored as data (`SettingsSearchEntry`,
  `SHORTCUTS`, session-menu rows) are translated at render time, so they never appeared inside a
  literal `tr("…")` call and were invisible to the scanner.

A stale key (`Search commands, tabs and settings…`) also failed the audit because the command
palette placeholder had been shortened to `Search commands…`.

## Decision

1. **Visible text is wrapped at the surface that renders it.** Settings rows, descriptions, buttons,
   notices, dialog copy, host-manager counts and empty states, session menus, pane composer,
   block menu, mini-app panel, Workspace Search and Git Review now call `tr` or `tr_args`.
   Helper-rendered labels are translated either at the call site or inside the match arm, so the
   English literal remains statically visible.
2. **Dynamic sentences use named placeholders.** `tr_args` receives `{name}`, `{count}`, `{error}`
   and similar values; counts are stringified by the caller. The audit requires the Russian value
   to carry the same placeholder set.
3. **Data labels are scanned as source ids.** `scripts/i18n_catalog.py` now understands:
   - `SettingsSearchEntry { title, keywords }`,
   - `shortcut!("id", "Label", "Group", …)`,
   - `session_menu_row("id", "Label", …)`,
   in addition to `tr`/`tr_args`, `command!` and settings section labels.
4. **Technical data stays English.** Commands, paths, action ids, keycaps and glyphs, terminal
   output, logs, status identifiers compared in code and pure diagnostics are not translated; the
   catalog may map them to themselves.
5. **The audit is a gate.** `scripts/check.sh` runs `python3 scripts/i18n_catalog.py --check`.
   Missing ids, dead keys, empty values, duplicates and placeholder mismatches fail the build.
6. **Russian ships complete.** `ru.json` contains a value for every scanned id, not a partial
   sample. English remains the identity id, so default behaviour and the test suite are unchanged.

## Alternatives

- **Keep translating only command and section labels.** Rejected: this is the state that produced
  97 % headline coverage while most visible text stayed English.
- **Translate at one central wrapper by walking all rendered strings.** Rejected: there is no
  reliable runtime enumeration of GPUI elements, and it would translate commands and terminal
  output.
- **Move labels out of data into `tr` calls at construction time.** Rejected: settings search and
  shortcuts must re-render after a live language switch; keeping data as ids and translating at
  render time is what makes that work.
- **Allow untranslated ids to pass the audit.** Rejected: silent fallback is how the gaps grew.

## Consequences

- The scanned id count rises from 67 to the high hundreds; the Russian catalog grows with it.
- A new visible string is expected to be added in both places (English id in code, Russian value in
  `ru.json`); forgetting the value now fails `scripts/check.sh`.
- The scanner must learn any new data-labelled surface, otherwise a migrated label is invisible to
  the audit. The iteration-174 static contract guards the patterns added here.
- Default English rendering is byte-for-byte the same because `tr` returns the id for `Language::En`.
