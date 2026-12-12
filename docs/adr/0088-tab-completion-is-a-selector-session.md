# ADR-0088: Tab completion is a selector session; the composer changes only on commit

**Status:** accepted
**Date:** 2026-12-13
**Iteration:** 169 follow-up
**Working document:** `docs/working/nexus-terminal-iteration-169-working.md`

## Context

Iteration 169 gave Tab completion a prefill: the selector opened with the word under the caret in
its own filter. It deliberately kept a single-match fast path — a lone file was inserted
immediately, and a lone directory was inserted and the menu reopened inside it. For `cat ass` in a
directory with `assets/` this produced exactly the wrong sequence:

1. Tab mutated the composer to `cat assets/`,
2. the selector reopened inside `assets/` with an empty filter,
3. Esc could no longer return to `cat ass` because the original word was gone.

The user asked for the selector to open with `ass` in its own filter and the composer to stay
untouched until an explicit commit. ADR-0080 had already removed the lone-directory fast path for
directories-only slots (`cd `); this ADR removes the remaining fast path and the reopen-inside
machinery for every slot.

The review in `tmp/nex_compose.md` described four layers: token context, spec resolution,
candidate provider and a selector session. Nexus already had the first three; the missing piece was
the session. The implementation also found a second token model: highlighting used the shell-aware
`nexus_intelligence` lexer while completion split only on whitespace. That duplication caused
`sudo cat`, `ls|gr`, quotes and `--flag=value` to disagree between the two features.

## Decision

1. **Tab never auto-inserts.** Even a lone file, directory or command opens the selector. Enter or a
   click commits; Esc closes and leaves the composer byte-for-byte untouched. This supersedes
   decision 3 of ADR-0080 and the "untouched prefill still auto-accepts" rule of iteration 169.
2. **The selector owns a session.** `TabCompletionSession` carries the composer token range, the
   current directory prefix, the session root and the hidden-dot flag. The composer is edited only
   by `accept_picker`, which applies the selected candidate over the original token range.
3. **One request per directory level, filtered locally.** The request replaces the composer token
   with the current prefix only (and a bare `.` when the filter starts with a dot). The picker
   filters the returned rows by its own tail, so typing stays instant and deleting characters can
   reveal rows that were already loaded. A new request is issued only when the level changes or the
   hidden-dot state flips.
4. **Directories are navigation rows.** They keep a trailing separator. Tab or Right on a selected
   directory enters it inside the selector; Backspace on an empty filter returns to the parent and
   restores the child name as the filter; at the session root Backspace closes. Enter and click
   still commit the row, because a directory can be a valid final argument for commands such as
   `ls`.
5. **Path rows show relative names and insert full paths.** `display_text` is the name relative to
   the scanned directory (`components/`); `insert_text` and the replacement are the full typed path
   (`src/components/`). The picker therefore filters exactly what the user sees.
6. **One token model with highlighting.** A public `nexus_intelligence::completion_anchor` is built
   on the existing `command_lexemes` / `command_segments` lexer: wrappers (`sudo`, `env`, `command`,
   `time`, …), `VAR=value`, control operators (`|`, `&&`, `;`, `(` …), quotes and escaped spaces are
   understood once. `nexus_ergonomics::token_context` consumes it, and the UI uses the public
   `nexus_ergonomics::completion_anchor` for the replacement range and prefix/tail split.
   `--flag=value` replaces only the value. No third parser is introduced and the semantic consumers
   of the lexer are unchanged.
7. **Hidden files are explicit.** The scanner includes dot entries only when the request token
   starts with `.` (the selector sends a bare `.` when its filter starts with one). Typing or
   deleting the dot flips the scanner visibility with one re-request; other edits stay local.
8. **No files-only policy.** The dictionary keeps `entries` and `directories`. A file-taking
   command such as `cat` shows directories as navigation rows and the user expands them one level
   at a time; no recursive nested dump and no new data model for a distinction the UI can express
   with navigation.
9. **Windows uses the same session.** The prefix split and parent walk accept both `/` and `\`,
   preserve drive and UNC roots, and keep backslashes verbatim in the search text (they are path
   separators, not shell escapes). The existing quoter owns insertion quoting; display names stay
   unquoted and relative. Case-insensitive matching remains in the picker.

## Alternatives

- **Keep the single-match fast path and only fix the filter.** Rejected: the composer still changes
  before the user chooses, and Esc still cannot restore the typed word.
- **Descend by accepting the directory into the composer and reopening.** Rejected: it splits one
  navigation step into a composer mutation and a second surface, which is the behaviour the user
  reported. The session keeps both steps inside the selector.
- **Write a new completion parser in the UI.** Rejected: it would drift from the lexer that already
  drives command validity, decoration and subcommand classification.
- **Add a `files` policy and hide directories for `cat`.** Rejected as unnecessary scope: the
  step-by-step navigation already avoids dumping nested files, and a new policy would need a
  second commit rule for every file command.
- **Set `show_hidden` unconditionally and filter in the picker.** Rejected: an empty filter would
  show dotfiles, and dropping them from the source list makes a later `.` unable to reveal them
  without rebuilding the batch.
- **A Warp-style preview panel or icon rail.** Rejected: the user prefers the lighter oh-my-zsh /
  fzf-tab keyboard model; the only added chrome is a muted accent chip for the directory prefix.

## Consequences

- **Easier:** the composer is predictable and Esc is a real cancel; one token model now serves
  highlighting and completion; the auto-accept, reopen and depth-boundary branches are deleted;
  the selector is one session object plus a few pure helpers.
- **Harder or more costly:** the UI owns a session; a directory level is scanned broadly (bounded
  by the existing deadline and candidate cap) instead of being prefiltered by the typed prefix; the
  hidden-dot flip causes one extra request.
- **Must be maintained:**
  `completion_anchor_splits_the_prefix_and_the_selector_filter`,
  `completion_anchor_resolves_wrappers_and_operators_for_the_engine`,
  `completion_anchor_uses_quotes_and_escapes_for_matching_only`,
  `tab_session_request_draft_replaces_only_the_original_token`,
  `parent_path_prefix_walks_up_to_the_selector_root` (plus the Windows-only root test),
  `iteration_169_followup_contracts()` in `scripts/static-validate.py`, and the harness evidence in
  the iteration follow-up report.
- **Known limits:** remote SSH panes have no filesystem scan, so only static/flag rows are offered;
  Windows hidden-attribute files are not dotfiles and keep the existing scanner semantics; the
  shared lexer still treats `<`/`>` as ordinary word characters, so redirection token boundaries
  are a possible later follow-up; `~user` expansion remains outside `path_search_root`.
