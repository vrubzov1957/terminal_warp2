# ADR-0069: Data-driven completion dictionary with a vendored Fig tree

- Status: accepted
- Date: 2026-12-10
- Iteration: 161

## Context

Iteration 161 replaced the completion overlay's flat, history-heavy candidate list with a
context-aware one. The first draft kept the command table and the shell bridge scripts as Rust
string literals. That made the binary the only source of truth, forced a rebuild for every
command, and made the table hard to review.

The reference experience is the oh-my-zsh installation on the development Mac. oh-my-zsh itself
does not index commands: `oh-my-zsh.sh` adds plugin/completion directories to `fpath` and runs
zsh's `compinit`, which scans 966 completion functions (5.2 MB on this machine) into a
`zcompdump` cache. Each Tab then lazily calls the function for the current command (`_git` is
8.5k lines, `_docker` 3.1k). Bash has the analogous `bash-completion` package (`complete -F
_docker docker`) and PowerShell exposes `TabExpansion2`. The quality comes from a large,
per-command library plus lazy evaluation, not from indexing man pages.

Fig's autocomplete package (`@withfig/autocomplete`, MIT) is a curated, cross-platform data set
for 600+ CLIs. Its compiled specs expose static `subcommands` and `options`; dynamic generators
are functions and are not needed for the navigation layer.

## Decision

1. **The dictionary is data.** The broad tree is generated from Fig into
   `assets/completions/vendor/fig.toml` by `tools/completion/fig-import.mjs`. The file is
   committed, MIT attribution lives next to it, and the version/checksum are pinned in
   `scripts/update-completion-dictionaries.sh`.
2. **A small curated layer stays hand-written.** `assets/completions/commands.toml` adds only
   what Fig cannot express: the argument policy (`none`, `entries`, `directories`), whether the
   slot accepts Git refs (`refs = true`), which project files supply named tasks (`tasks =
   "node" | "just" | "make"`), platform and distribution filters, and commands Fig does not cover
   (PowerShell/cmd aliases and cmdlets). Per-command behaviour is a dictionary field, so the
   providers never grow a Rust list of commands.
   Lists are merged into the vendor tree, not repeated; `replace = true` is reserved for a
   deliberate correction. `tools/completion/check-dictionaries.py` fails the gate when the two
   files drift into duplication.
3. **Loading is embedded + user overrides.** The binary embeds both files, so a mispackaged
   build still completes. Packaged copies are reference material; the runtime additionally reads
   `<config-dir>/completions/*.toml` and `NEXUS_COMPLETIONS_DIR` so a user can add a private
   command without a rebuild. Packaged files are not reloaded, which avoids stale files
   overriding the build's own dictionary.
4. **The tree is path-based.** Entries use `path = "docker compose up"`; the loader builds nested
   nodes. Tab offers a node's subcommands at the next slot and its options once the token starts
   with `-` (zsh's split between the argument slot and the option slot), so `docker `,
   `docker compose ` and `docker compose up ` are three different, correct lists and `touch `
   lists files instead of flags.
5. **Native shells are queried on demand.** Bash uses `bash-completion`'s registered function
   through `COMPREPLY`; PowerShell uses `TabExpansion2` for cmdlets and parameters. Results are
   cached for five minutes and bounded by a deadline. zsh has no public programmatic completion
   API (completion functions require ZLE context), so zsh uses the static tree, filesystem and
   git refs; a pty/`compadd` bridge remains future work.
6. **No man-page index and no runtime JavaScript.** Man pages are prose, localized and absent on
   Windows; parsing them at startup is the kind of load this iteration avoids. Running Fig's
   TypeScript at runtime would add a JS engine and an execution surface for no extra navigation
   value. A one-time converter is deterministic, reviewable and offline.

## Consequences

- The package grows by about 1 MB (Fig tree plus license/source metadata). It is a directory in
  the portable builds and `Resources/completions` in the macOS bundle.
- Updating the dictionary is one command:
  `scripts/update-completion-dictionaries.sh` (add `--test` to run the crate tests). Node is
  required only for that developer task; the app never runs it. A missing Node fails fast with a
  clear message.
- The curated file is intentionally small. Adding a new command normally means adding a policy or
  a platform filter, not a list of subcommands.
- zsh parity is limited to the static tree and the providers above until a pty-based capture
  adapter exists. That limitation is explicit rather than hidden behind a second parser.
