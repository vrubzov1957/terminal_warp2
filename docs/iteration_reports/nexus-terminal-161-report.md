# Iteration 161 report: oh-my-zsh-quality completion and command highlighting

**Project:** Nexus Terminal · **Date:** 2026-12-10 · **Working document:**
`docs/working/nexus-terminal-iteration-161-working.md`

## Status

**SUCCESS**

The composer's Tab completion is now context-aware on every platform. Command position lists
commands, `cd ` lists directories, `touch ` lists entries, and a known command offers its own
subcommands down a nested path (`docker `, `docker compose `, `docker compose up `). The command
dictionary is data: a vendored, MIT-licensed Fig tree (2735 nodes) merged with a small curated
layer, refreshed by one script. Command highlighting distinguishes on-PATH commands, known
prefixes and dictionary-only commands, and PowerShell aliases/cmdlets are catalogued so `sleep`
and `gci` are not treated as missing. `scripts/check.sh` is green.

## What was done

1. **Context-aware completion** — **done**. `TokenContext` now carries the command word, the
   argument index and all completed words. History is no longer a completion source (Ctrl+R keeps
   it); filesystem candidates appear only for path-like tokens and a curated file-taking set;
   git refs appear only under `git`; `cd` is directories-only.
2. **Path-based dictionary tree** — **done**. Entries are `path = "docker compose up"`; the loader
   builds nested nodes, offers a node's subcommands at its next slot and its options after `-`, and
   resolves a chain until the first word the node does not own. ADR-0069.
3. **Vendored Fig dictionary plus a curated delta** — **done**. `assets/completions/vendor/fig.toml`
   is generated from `@withfig/autocomplete@2.692.3` (SHA256 pinned); `assets/completions/commands.toml`
   has 147 entries limited to argument policies, Git-ref slots, task sources,
   platform/distribution filters and commands Fig lacks. `tools/completion/check-dictionaries.py` fails the gate on duplicate paths or curated
   values that repeat vendor data.
4. **One-command vendoring pipeline** — **done**. `scripts/update-completion-dictionaries.sh`
   downloads the pinned package, verifies its checksum, converts it, writes the license/source
   metadata, validates and optionally runs the crate tests. Node is required only here and a
   missing Node fails immediately with a clear message.
5. **Native shell bridges** — **done**. Bash sources `bash-completion`, resolves the registered
   `complete -F` function and reads `COMPREPLY`; PowerShell runs `TabExpansion2` for cmdlets and
   parameters. Both are cached for five minutes and bounded by a deadline, and both fall back to
   the static tree on any error. zsh keeps the static tree, filesystem and git refs (see Lessons).
6. **Command highlighting** — **done**. A PATH executable is `KnownExecutable`, a prefix of a known
   command is `KnownPrefix`, a dictionary-only command is neutral `Unknown` instead of red, and a
   genuinely unknown command stays red. Nested subcommands are marked as subcommands.
7. **Directory presentation** — **done**. Directory rows carry the platform separator and an
   accent, semibold style; Tab orders by class, then directories before files, each block by
   case-insensitive name.
8. **Packaging** — **done**. macOS, Windows and Linux bundles ship `Resources/completions`;
   `verify-package.py` requires `commands.toml` and `vendor/fig.toml`.
9. **Programmatic draft replacement** — **done**. `InputState::set_value` drops the
   `set_custom_highlights` ranges and suppresses `InputEvent::Change`, so accepting a suggestion
   and then cancelling left the draft white. All programmatic replacements (Right/word accept,
   Cactus accept, picker cancel/restore, skill/internal command, history preview, workspace search)
   now go through `set_composer_draft` / `set_composer_draft_with_cursor`, which republish the
   snapshot once for the final text and caret and clear the programmatic flag so the next keystroke
   still classifies.
10. **Quick Open answers the keystroke** — **done**. `refresh_workspace_search` cleared the picker
    on every keystroke and refilled it after the debounce, which looked frozen. The previous result
    pool is now filtered locally (case-insensitive substring, then in-order subsequence) and shown
    at once; the first batch of the new generation replaces the pool, so the preview cannot leak
    stale rows, and an empty final batch is what shows "no results". The panel keeps one muted
    line (`Searching…` / `No matching files`) instead of collapsing while a query is typed, while
    an untouched Cmd+T shows no panel at all, and path scoring normalizes `\` to `/` so a slash
    query works on Windows.
11. **Cursor style drives the command-bar caret** — **done**. The setting now reaches Nexus' own
    input bar instead of the terminal grid. Beam/block/underline are projected through the existing
    gpui-base semantic patch; block and underline paint after the text, a lit block repaints its
    covered glyph in the editor background colour (classic inversion), and a blink-off frame paints
    nothing so the normal glyph stays. `composer_caret_shape_maps_every_configured_style` pins the
    mapping.
12. **Documentation** — **done**. ADR-0069, the working document, this report and the changelog.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ergonomics/src/lib.rs` | modified | Token context, nested resolution, provider gating, ordering, shell bridge, highlighting. |
| `crates/nexus-ergonomics/src/specs.rs` | new | TOML loader, path-based tree builder, additive merge, user overrides. |
| `crates/nexus-ergonomics/Cargo.toml` | modified | `serde`, `toml` and `nexus-process` dependencies. |
| `assets/completions/commands.toml` | new | Curated delta: policies, platform filters, missing commands. |
| `assets/completions/vendor/fig.toml` | new | Generated Fig tree, 2735 nodes. |
| `assets/completions/vendor/FIG-LICENSE.txt`, `FIG-SOURCE.txt` | new | MIT attribution and pinned source metadata. |
| `assets/completions/shell/bash-bridge.sh` | new | Bash native completion query. |
| `assets/completions/shell/powershell-bridge.ps1` | new | PowerShell `TabExpansion2` query. |
| `assets/shell-integration/nexus-powershell-integration.ps1` | modified | Emits the alias/function/cmdlet/env catalog on the first prompt. |
| `crates/nexus-ui/src/pane.rs` | modified | Accent/semibold directory rows; file fallback gated by the batch. |
| `tools/completion/fig-import.mjs` | new | Fig package to TOML converter. |
| `tools/completion/check-dictionaries.py` | new | Drift/duplication validator used by the gate. |
| `scripts/update-completion-dictionaries.sh` | new | Pinned download, conversion, metadata and validation in one command. |
| `scripts/check.sh` | modified | Runs the dictionary validator. |
| `scripts/package-macos.sh`, `package-windows.sh`, `package-linux.sh` | modified | Ship `Resources/completions`. |
| `scripts/verify-package.py` | modified | Requires the dictionary in every package. |
| `Cargo.lock` | modified | Added `nexus-process`, `serde` and `toml` to `nexus-ergonomics`. |
| `docs/adr/0069-completion-dictionary-data.md` | new | Dictionary data, vendoring and loading decision. |
| `docs/working/nexus-terminal-iteration-161-working.md` | modified | Task table, hypotheses, evidence, decisions. |
| `CHANGELOG.md` | modified | Iteration 161 entry. |

## Key decisions

- **The dictionary is data** (ADR-0069). The broad tree is generated and committed with its
  license; the curated file stays small and the validator prevents the two from drifting. Anything
  that varies per command is a field, not a Rust branch: `policy` for the argument slot,
  `refs = true` for Git ref slots, `tasks = "node" | "just" | "make"` for project tasks.
- **Embedded plus user overrides.** The binary embeds both TOML files so a stripped package still
  completes; `<config-dir>/completions` and `NEXUS_COMPLETIONS_DIR` extend it without a rebuild.
- **No runtime JavaScript and no man-page index.** Conversion happens once, offline. Fig's
  generators are intentionally dropped; git refs are a dedicated provider.
- **Native shells answer only when they can.** Bash needs `bash-completion`; PowerShell answers for
  cmdlets and parameters. Both are advisory, cached and deadline-bounded.
- **Dictionary-only commands are neutral, not red.** The dictionary is broader than any single
  machine, so claiming "missing" would be a false negative.

## Verification

- `scripts/check.sh` passed on macOS (`CHECK_EXIT=0`): static validation, current-contract
  validation, intent-training evaluators, the dictionary validator, `cargo fmt --check`,
  `cargo check`/`clippy -D warnings`/`test` for the workspace with all features, and shell syntax.
- `cargo test -p nexus-ergonomics`: 46 passed, covering token context, nested subcommands, `cd`
  directories-only, file-command entries, provider gating, the bridge parsers, directories-first
  ordering, data-driven refs/tasks and highlighting.
- `python3 tools/completion/check-dictionaries.py`: 147 curated entries, 2735 vendored nodes, no
  duplicates and no curated values repeating vendor data.
- macOS visual harness (`scripts/visual_test.py`, isolated HOME, real app captures):
  `cd ` + Tab listed only directories with a trailing separator in accent semibold and name order;
  `touch ` + Tab listed the `touch` options and then the current directory's entries;
  `docker ` + Tab listed attach/build/builder/buildx/commit/compose/config/container;
  `docker compose ` + Tab listed build/cp/create/down/events/exec/images/kill and the composer
  marked `compose` as a subcommand; `git ` + Tab merged Fig and curated subcommands
  (add, am, apply, archive, bisect, blame, branch, bundle); `git checkout ` listed the local
  branches from the dictionary's `refs = true` while `git add ` did not; `sleep ` stayed green as a
  detected executable and `zznotacmd` was red. Screenshots:
  `tmp/visual-161-{cd,touch,touchdash,docker,dockerdash,compose,git,checkout,gitadd,sleep,unknown}/`.
- macOS highlight regression: `brew upgra`, then Tab (single match) and Escape, then Right and
  Escape — the draft keeps the command/subcommand colours in both runs
  (`tmp/visual-161-hl3/escaped.png`, `tmp/visual-161-hl4/afterescape.png`). With a seeded history
  entry, Right accepts `brew upgrade`, Escape closes the surface, and typing ` u` afterwards keeps
  `brew` green and `upgrade` purple (`tmp/visual-161-hl6`, `tmp/visual-161-hl7`). Before the fix
  the same sequence left the whole draft white.
- Quick Open: Cmd+T, `crates`, then `/ne` — the rows already show `crates/ne` matches 0.5 s after
  the keystroke (local pool filter), and the authoritative batch matches them
  (`tmp/visual-161-qo2/`). A no-match query shows `No matching files` rather than an empty panel
  (`tmp/visual-161-qo4/`), and `path_matching_normalizes_separators_in_query_and_path` covers the
  Windows separator fix. `quick_open_local_filter_answers_typing_immediately` covers the matcher and
  the result cap.
- macOS package at `32943b1`: build 317; `scripts/package-macos.sh` passed and `verify-package.py`
  reported 19 checks plus
  the archive; `0.1.159 (312)` and `Resources/completions` are present.
- Windows bench at `aaa7dbb`: `cargo test -p nexus-ergonomics` passed 45 tests (the Unix-only
  PATH scan is skipped); `scripts/windows-check.sh --mode app` built the Ghostty app in 76 s.
  Eight interactive Task Scheduler runs of `visual_test.py` (isolated HOME, real app captures) all
  exited 0. `sleep ` was green as a PowerShell alias from the new catalog, `Get-ChildItem -` listed
  the native parameters through `TabExpansion2`, `docker compose ` matched the macOS list, `cd `
  and `touch ` listed directories with the `\\` separator in accent semibold and descended on a
  single match, and `zznotacmd` was red. Screenshots: `tmp/win161-{cd,touch,docker,compose,sleep,unknown,gci,git}/`.
- Windows package at `32943b1`: `scripts/windows-check.sh --mode package` passed `verify-package.py`
  with 16 checks plus the archive; `Resources/completions` and `ghostty-vt.dll` are in the portable
  folder.

## Lessons

- **oh-my-zsh does not index man pages.** `compinit` compiles 966 `_command` functions (5.2 MB on
  this machine) into `zcompdump` and Tab lazily calls the one function for the current command.
  Bulk collection means a curated library plus lazy evaluation, which is exactly the shape of the
  Fig tree and the shell bridges.
- **zsh completion cannot be called out of band.** `_git` and `_docker` require ZLE context and
  return nothing from a plain script, so the honest options are a pty `compadd` bridge (future
  work) or the static tree (shipped).
- **`compgen -F` is not a substitute for the real function.** It ignores the current prefix for
  git, which is why the bash bridge calls the registered function and reads `COMPREPLY`.
- **Curated data rots silently.** A validator that fails when the curated file repeats vendor
  values keeps the delta honest as the vendored tree changes.
