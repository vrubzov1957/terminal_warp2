# ADR-0080: Directories-only completion stays on the first level

**Status:** accepted
**Date:** 2026-12-12
**Iteration:** 167
**Working document:** `docs/working/nexus-terminal-iteration-167-working.md`

## Context

`cd` completion is a navigation surface, not a search. Iteration 134 gave Tab the oh-my-zsh
"descend" behaviour: a single match is accepted immediately, and accepting a directory reopens the
menu inside it, so repeated Tab walks down the tree. That is right for an ambiguous file argument
and wrong for `cd ` on a directory with exactly one child.

On Windows the isolated profile has a single visible child, `AppData`. Pressing Tab after `cd `
accepted it, reopened the menu inside it and listed `AppData\Local\…`, `AppData\Roaming\…`. The
user asked for the first level of the current directory, and got a nested path that looked like an
absolute one. A non-Tab trigger was worse: the filesystem scan used `max_depth: 25`, so `cd ` could
enumerate grandchildren.

Two independent rules produced the symptom:

1. the scan depth depended only on "was this a Tab completion", not on the argument's policy;
2. the single-match rule accepted any lone row, including a directory in a directories-only slot.

## Decision

1. **The scan is shallow for directories-only slots.** `filesystem_candidates` caps `max_depth` at
   1 when `tab_completion || directories_only`. `cd`, `pushd` and every other policy that resolves
   to directories only therefore list immediate children for both Tab and explicit triggers.
2. **A lone directory is not auto-accepted for directories-only slots.** `CompletionBatch` carries
   `directories_only`, and the pure helper `single_tab_match_is_acceptable` keeps the row in the
   menu when the slot is directories-only and the row is a directory. Tab no longer descends;
   the user sees the first level and can keep typing or pick a row.
3. **File matches keep the immediate accept.** A single file for a file-taking argument still
   accepts on Tab, and directory descend still applies to commands that are not directories-only,
   so the iteration-134 behaviour is unchanged outside navigation slots.
4. **Insertion stays relative and unquoted.** Accepting a row inserts the child name after the
   typed prefix; the directory quoter is untouched.
5. **There is no second surface.** When a batch produced no rows, the UI used to open the
   `Files and directories` browser, whose recursive scan listed nested files — on Windows this
   showed `…\Bin-w32\*.dll` under `cd ne`. `CompletionBatch::fallback_to_files` and the
   `open_files` call are gone: an empty result keeps the compact list and renders one muted
   `No matches` row in a reserved row height.
6. **Every list uses the same presentation.** `OverlayKind::Files` (`Cmd+T`/`Ctrl+T`), the
   internal commands and the skills list share the compact 28 pt row geometry, the inset filter
   field and the placeholder, so there is one visual language for a list above the composer on
   both platforms. The wide-card renderer and its badge palette are deleted.
7. **A feature that ships no items paints nothing.** `INTERNAL_COMMANDS` contains only `/skill`
   and exists only with the opt-in `skills` feature, so the slash handler now returns early when
   the list is empty instead of opening an empty popup.

## Alternatives

- **Keep auto-descend and filter the reopened list.** Rejected: the first Tab already changed the
  draft to `AppData\`, so the "first level" the user asked for is gone before they see anything.
- **Insert an absolute quoted path for `cd`.** Rejected: it hides the directory structure, breaks
  the relative-name contract of the completion list, and reads as a Windows path with quotes on
  macOS.
- **Special-case the Windows shell family.** Rejected: the depth and acceptance rules were wrong on
  every platform; only the isolated profile made them visible on Windows first.
- **Keep the file browser as a fallback and make it directories-only.** Rejected: two surfaces with
  two scan policies is exactly how the Windows list drifted from macOS; the compact list already
  has a filter and a placeholder.
- **Disable single-match acceptance entirely.** Rejected: it would regress the fast path for files
  and for unambiguous `cd Documents`-style prefixes.

## Consequences

- Easier: `cd `, `pushd ` and any directories-only policy have one predictable shape on both
  platforms; the popup can no longer look like it navigated on its own.
- Harder or more costly: `CompletionBatch` gained a field that every producer must set; the
  single-match decision is now a five-input predicate with a unit test instead of an inline
  expression.
- Easier: one selector means one place to fix, and a user can no longer be dropped into a
  different-looking surface by an empty prefix.
- What must be maintained or verified later:
  `directories_only_tab_keeps_a_lone_directory_on_the_first_level` (acceptance matrix),
  `directories_only_slots_scan_directories_without_a_second_surface` (single surface),
  `cd_completion_stays_shallow_even_for_an_explicit_trigger` (scan depth), the macOS visual
  `tmp/visual-167-mac-cd5` and the Windows visuals `tmp/visual-167-win-cd4` (first level) and
  `tmp/visual-167-win-color8` (vertical rail after the layout change).
