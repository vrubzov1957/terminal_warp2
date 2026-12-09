# ADR 0059 — Localization runtime: English ids with partial catalogs

- **Status:** accepted (iteration 159)
- **Date:** 2026-12-09
- **Related:** `crates/nexus-i18n`, `crates/nexus-domain/src/config.rs`,
  `scripts/i18n_catalog.py`, `scripts/i18n_task.py`,
  `docs/working/nexus-terminal-iteration-159-working.md`

## Context

The UI is English-only. The request is an InkVault-style mechanism: English first, Russian next, a
developer-generated translation file, a translator round trip, and a setting that localizes
everything when a catalog exists. A full migration of every string at once would be a large,
error-prone change and would delay the rest of the iteration.

## Decision

1. **English text is the message id.** `tr("New Tab")` returns the id when no catalog is loaded or
   the language is English. This keeps call sites readable and makes a missing translation fall
   back safely instead of showing a key.
2. **Catalogs are partial.** `crates/nexus-i18n/assets/locales/<lang>.json` maps English ids to
   translated strings. A missing entry falls back to English. `Language::{En, Ru}` is stored in
   `AppConfig.language`.
3. **Migration is incremental and audited.** `scripts/i18n_catalog.py --check` fails only on dead
   keys, duplicate ids, empty values and placeholder mismatches; coverage is reported, not
   enforced. `scripts/i18n_task.py --export/--import` is the translator round trip.
4. **The language setting appears only when a catalog exists.** Settings → General shows the
   Language row when `available().len() > 1`; switching calls `set_language` and saves the config.
5. **The runtime is tiny and dependency-free.** `nexus-i18n` loads an embedded catalog once, has no
   formatting engine, and exposes `tr` plus `tr_args` for slot substitution. It does not depend on
   GPUI, the UI or the config crate.

## Consequences

- New user-visible strings should use `tr`; the audit reports a dead key if a catalog entry stops
  being referenced.
- Coverage is visible and can grow per iteration without blocking releases.
- Translators work on a JSON export, not on Rust source.
- Locale-specific plural rules and right-to-left layout are out of scope; the current catalogs use
  explicit strings.

## Alternatives considered

- **Full gettext/fluent runtime.** Rejected for 159: heavier than the current surface needs and
  would require a build step for every catalog.
- **Translate at build time.** Rejected: the language switch must apply live and the catalog must be
  editable without rebuilding the app.
- **Use the English string as a hash key.** Rejected: a wording change would silently orphan every
  translation; readable ids keep the catalog reviewable.
