# Iteration 169 follow-up report: Tab completion is a selector session

**Project:** Nexus Terminal · **Date:** 2026-12-13 · **Parent iteration:**
[iteration 169](nexus-terminal-iteration-169-report.md) · **Working document:**
`docs/working/nexus-terminal-iteration-169-working.md` · **Decision:**
`docs/adr/0088-tab-completion-is-a-selector-session.md`

## Status

**SUCCESS**

`cat ass` + Tab no longer mutates the composer. The selector opens with `ass` in its own filter and
`assets/` as the selected row; the composer still reads `cat ass`. Enter or a click commits, Esc
closes with the composer byte-for-byte untouched. A directory is entered inside the selector one
level at a time, and the typed filter and the highlighting now share a single shell token model.

## The defect

Iteration 169 gave Tab completion a prefill but kept a single-match fast path. In a directory that
contains `assets/`:

1. `cat ass` + Tab accepted the lone match immediately,
2. the composer became `cat assets/`,
3. the selector reopened inside `assets/` with an empty filter.

Esc could not return to `cat ass`, because the original word had already been replaced. The
follow-up also found a second, older token model: highlighting used the shell-aware
`nexus_intelligence` lexer while completion split on whitespace, so `sudo cat`, `ls|gr`, quotes and
`--flag=value` disagreed between the two features.

## What was done

1. **Tab never auto-inserts — done.** `single_tab_match_is_acceptable`, `accept_single_tab_completion`,
   `reopen_tab_completion_inside_directory`, `TabCompletionIntent` and the descend-depth bound are
   deleted. Every Tab opens the selector with a `TabCompletionSession`; only `accept_picker` edits
   the composer, over the session's original token range. Esc is a real cancel.
2. **The selector owns a session — done.** `TabCompletionSession` carries the replacement range, the
   directory prefix, the session root and the hidden-dot flag. `start_completion_request` sends one
   request per directory level (prefix only, plus a bare `.` when the filter starts with a dot),
   and the picker filters the returned rows locally by its own tail. Typing and deleting characters
   stay instant because no request is issued for a tail change.
3. **Directories are navigation rows — done.** Tab or Right on a selected directory enters it inside
   the selector; Backspace on an empty filter returns to the parent and restores the child name as
   the filter; at the session root Backspace closes. Enter and click still commit, because a
   directory is a valid final argument for commands such as `ls`.
4. **Path rows show what the filter matches — done.** `candidate_from_file` sets `display_text` to
   the name relative to the scanned directory (`components/`), while `insert_text` and the accepted
   replacement keep the full typed path (`src/components/`). Hidden entries are scanned only when
   the request token starts with `.`.
5. **One token model — done.** A public `nexus_intelligence::completion_anchor` is built on the
   existing `command_lexemes`/`command_segments` lexer: wrappers (`sudo -u root cat ass`),
   `VAR=value`, control operators (`ls|gr`, `cd foo&&ca`), quoted words and `--flag=value` are
   understood once. `nexus_ergonomics::token_context` consumes it; the UI uses the public ergonomics
   wrapper (`completion_anchor`) for the replacement range and the prefix/tail split.
6. **Prefix chip — done.** The directory prefix is a solid theme-accent chip with a clipped rounded
   right edge, theme-background text, a 32 px row height and a 360 pt cap with an ellipsis, so a
   long absolute prefix cannot push the filter off the row.
7. **Explicit completion unchanged — done.** `open_completion` (Ctrl+Space) no longer creates a
   prefill or a session; it still opens the picker, and Enter commits the focused row (`cat ass` →
   `cat assets/`).

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-intelligence/src/syntax.rs` | modified | Public `CompletionAnchor`/`completion_anchor` on the shell lexer, `flag_value_range`, boundary clamp, three lexer tests |
| `crates/nexus-ergonomics/src/lib.rs` | modified | Public `CompletionAnchor`, `unquoted_completion_text`, prefix/tail split, dot-aware hidden scan, relative `display_text`, `token_context` on the shared lexer, `CompletionBatch::directories_only` removed, three anchor tests and the updated file-candidate test |
| `crates/nexus-ui/src/pane.rs` | modified | `TabCompletionSession`, `open_tab_completion`, one-request-per-level, descend/ascend, overlay key capture, accent prefix chip with ellipsis, explicit path without a session, removed auto-accept helpers, four unit tests |
| `scripts/static-validate.py` | modified | `iteration_169_followup_contracts()`; the 169 markers point at the session entry points |
| `CHANGELOG.md` | modified | Follow-up entry under iteration 169 |
| `docs/working/nexus-terminal-iteration-169-working.md` | modified | Follow-up plan, progress and evidence |
| `docs/adr/0088-tab-completion-is-a-selector-session.md` | new | Session ownership, commit rules, rejected alternatives |
| `docs/iteration_reports/nexus-terminal-iteration-169-completion-followup-report.md` | new | This report |

## Key decisions

- The selector owns the navigation state and the composer token range; the composer changes only
  on an explicit commit — ADR-0088.
- One request per directory level, local tail filtering: typing is local, and a level flip is the
  only network of work.
- Directories are navigation rows for every file-taking command; no `files` policy and no recursive
  nested dump.
- The existing shell lexer is the only token model; completion and highlighting cannot drift.
- Windows keeps `/` and `\` as separators, preserves drive and UNC roots, and never treats a
  backslash as an escape. The quoter still owns insertion quoting.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo test -p nexus-ui --lib --features lua-config` | passed | 316 tests |
| `cargo test -p nexus-ergonomics --lib` | passed | 52 tests |
| `cargo test -p nexus-intelligence --lib` | passed | 46 tests, including the new lexer anchors |
| `./scripts/check.sh` | passed | `tmp/check-169f5.log`, `CHECK=0` (workspace check, clippy `-D warnings`, 1 080 workspace tests, static validation) |
| `python3 scripts/static-validate.py` | passed | 178 486 files; workspace manifest `c1878e754050` |
| Harness: `cat ass` + Tab | passed | `tmp/visual-169f-final-A`: composer `cat ass`, filter `ass`, row `assets/` |
| Harness: Tab, Tab, Down, Enter | passed | `tmp/visual-169f-final-B`: composer `cat assets/b.txt` |
| Harness: Ctrl+Space explicit completion | passed | `tmp/visual-169f-final-C`: Enter commits `cat assets/` |
| Harness: long absolute prefix | passed | `tmp/visual-169f-final-F`: chip caps at 360 pt and ends with `…`; filter and rows intact |
| Harness: Esc | passed | `tmp/visual-169f-I`: selector closes, composer `cat ass` |
| Harness: Backspace ascend then edit | passed | `tmp/visual-169f-J`: parent level, restored child name, then local filter |
| Harness: Right enters a directory | passed | `tmp/visual-169f-K`: rows `a.txt`/`b.txt`, chip `assets/` |
| Harness: `cat src/co` | passed | `tmp/visual-169f-L`: chip `src/`, filter `co`, row `components/` |
| Harness: `sudo cat ass` | passed | `tmp/visual-169f-M`: row `assets/`, composer untouched |
| Harness: `cat .` | passed | `tmp/visual-169f-N`: `.env`, `.config/`, `.hidden-note` |
| Harness: `cd ` | passed | `tmp/visual-169f-O`: only directories |
| Harness: `cat ` | passed | `tmp/visual-169f-T`: files and directories with an empty filter |
| Harness: click commits | passed | `tmp/visual-169f-D` |
| Chip visual | passed | `tmp/visual-169f-chip-final3.png` (ellipsis), `tmp/visual-169f-chip.png` (normal prefix) |
| `./scripts/package-macos.sh` (`main` @ `febf2f1`) | passed | `PKG=0`, 19 checks, `dist/Nexus-Terminal-macos-unsigned.zip` (43,098,289 bytes), SHA-256 `c358980b…` |
| Windows `./scripts/package-windows.sh` via `windows-check.sh --mode package` (`main` @ `febf2f1`) | passed | `WINPKG=0`, 16 checks, `dist/Nexus-Terminal-windows-portable.zip` (42,307,023 bytes), SHA-256 `edc33ec3…`; bundled CLI reports `nexus 0.1.159` |

The local evidence directories and package logs under `tmp/` were removed after the repository-hygiene
pass; they were never tracked by git.

**Tests added:**

- `completion_anchor_keeps_the_word_and_effective_command`,
  `completion_anchor_skips_wrappers_assignments_and_operators`,
  `completion_anchor_splits_flag_values_and_keeps_quoted_words_whole` —
  `crates/nexus-intelligence/src/syntax.rs`.
- `completion_anchor_splits_the_prefix_and_the_selector_filter`,
  `completion_anchor_uses_quotes_and_escapes_for_matching_only`,
  `completion_anchor_resolves_wrappers_and_operators_for_the_engine`, and the relative-display
  assertion in `filesystem_candidate_preserves_typed_directory_prefix` —
  `crates/nexus-ergonomics/src/lib.rs`.
- `tab_session_request_draft_replaces_only_the_original_token`,
  `parent_path_prefix_walks_up_to_the_selector_root`, `parent_path_prefix_keeps_windows_roots`,
  `completion_anchor_is_the_selector_prefill` — `crates/nexus-ui/src/pane.rs`.

**Pre-existing or environmental notes:**

- The harness needs 1 000 ms spacing between descend and Down/Enter; at 700 ms the keystroke
  races the level request. This is a synthetic-input timing artefact, not a product defect.
- The `ls|gr` visual run (`tmp/visual-169f-P`) showed “No matches” because PATH candidates were not
  ready in that isolated run; the parser behaviour (`command_position`, no command word) is covered
  by `completion_anchor_skips_wrappers_assignments_and_operators`.

## Commands

```bash
# build the debug harness binary
NEXUS_LIBGHOSTTY_VT=1 ./scripts/cargo-nexus.sh build -p nexus-app \
  --features "visual-test-capture,vt-ghostty,lua-config"

# tests
./scripts/cargo-nexus.sh test -p nexus-ui --lib --features lua-config
./scripts/cargo-nexus.sh test -p nexus-ergonomics --lib
./scripts/cargo-nexus.sh test -p nexus-intelligence --lib

# gate
./scripts/check.sh

# open the selector without changing the composer
python3 scripts/visual_test.py --binary target/debug/nexus-terminal \
  --out tmp/visual-169f-final-A \
  --seed-file tmp/seed169f/assets/a.txt=assets/a.txt \
  --seed-file tmp/seed169f/assets/b.txt=assets/b.txt \
  --command 'cd "$HOME"' --command-startup-ms 2500 \
  --input-startup-ms 8000 --input 'type:cat ass' \
  --input-delay-ms 1000 --input 'key:tab' \
  --wait 12 --quit-after-ms 17000 --keep-home

# drill one level and commit
python3 scripts/visual_test.py --binary target/debug/nexus-terminal \
  --out tmp/visual-169f-final-B \
  --seed-file tmp/seed169f/assets/a.txt=assets/a.txt \
  --seed-file tmp/seed169f/assets/b.txt=assets/b.txt \
  --command 'cd "$HOME"' --command-startup-ms 2500 \
  --input-startup-ms 8000 --input 'type:cat ass' --input-delay-ms 1000 \
  --input 'key:tab' --input 'key:tab' --input 'key:down' --input 'key:enter' \
  --wait 16 --quit-after-ms 21000 --keep-home
```

**Manual verification:**

1. Type `cat ass` and press Tab: the composer must still read `cat ass`, the filter `ass`, and
   `assets/` must be highlighted.
2. Press Tab again: the chip shows `assets/`, the rows are `a.txt` and `b.txt`, and the composer is
   still `cat ass`.
3. Press Esc: the menu closes and `cat ass` remains. Repeat and press Enter: `cat assets/`.
4. In a long path, confirm the chip ends with `…` and the filter stays visible.
5. On Windows, repeat with `src\components` and a drive path; backslashes must stay separators.

## Not done and limitations

- Remote SSH panes have no filesystem scan, so only static/flag rows are offered.
- Windows hidden-attribute files are not dotfiles; the scanner keeps its existing semantics.
- The shared lexer still treats `<`/`>` as ordinary word characters, so redirection token
  boundaries are a possible later follow-up.
- `~user` expansion remains outside `path_search_root`; only `~`, `~/…` and `..` are directory
  references.
- The harness cannot prove PATH-candidate availability in an isolated HOME; unit tests cover the
  parser and the static providers.

## Notes for the next iteration

- The completion session is UI state that dies with the overlay; if completion ever gains a
  preview pane, the session is the place to hang it.
- `TabCompletionSession::show_hidden` flips with the dot prefix and triggers exactly one extra
  request; a future prefix cache could make it free.
- The chip shows the start of a long prefix and clips the end. Showing the tail (the part nearest
  the filter) is a possible polish item.
