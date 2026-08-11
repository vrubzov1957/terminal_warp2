# Iteration 91 — dynamic semantic composer highlighting

## Goal

Implement the semantic input-coloring contract from `NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md` without changing command execution or editor ownership.

The target example is:

```text
uv run summaries /Users/user/Desktop/subtitles/ --modes default#mistral#medium#1,socratic#5-mistral-medium
```

with the roles:

- `uv`: valid command — green;
- `run`: known `uv` subcommand — turquoise;
- ordinary arguments/options: normal foreground;
- exact positively validated path: muted green;
- first command prefix with at least one local catalog match: green;
- definitively missing local command prefix: red;
- dynamic/loading/remote-unresolved commands: neutral.

## Architecture

### Shared shell structure

`nexus-intelligence::command_segments` is now the shared conservative shell structural model. It preserves wrapper command chains (`sudo`, `env`, `command`, etc.), command boundaries and post-command argument byte ranges. `command_tokens` is derived from the same model, so command validity and semantic presentation cannot silently diverge into separate tokenizers.

### Command resolver

`nexus-ergonomics::CompletionBroker` now distinguishes `KnownPrefix` from exact known and missing commands. PATH executable lookup stays in the existing sorted in-memory catalog; prefix resolution uses a lower-bound style `partition_point` lookup instead of spawning `which`/`type` or scanning PATH directories on each edit. Aliases/functions/builtins reuse the already-loaded shell catalog.

`SemanticDecorationSnapshot` carries the editor generation, exact source text and byte-range semantic roles. Known subcommands reuse the same `StaticCommandSpec` corpus as native completion. The iteration adds the explicitly required `uv run` signature.

### Async path merge

Path truth remains owned by the existing bounded path-validation service. Command/subcommand semantics repaint synchronously on the current editor generation; paths stay neutral while validation is pending and become muted green only on a positive generation-matched result. A direct command path can become command-valid only when path validation reports `ExistingExecutable`; definitive missing/non-executable command paths become invalid.

### Renderer bridge

`gpui-component 0.5.1` is still the single `InputState` editor. Its published multiline Input exposes Tree-sitter syntax highlighting but no public arbitrary foreground-range API. To avoid a second mirrored editor or a large unverified dependency fork, iteration 91 keeps the already-proven per-pane exact-leaf query bridge and extends it with semantic roles:

- `variable.special` — valid/existing-prefix command (green);
- `constant.special` — definitively missing command (red);
- `function` — known subcommand (turquoise);
- `string.special` — exact existing path (muted green);
- `variable` — ordinary arguments/options (normal foreground).

The query only uses `word`, `raw_string` and `string` leaves with exact `#eq?` predicates; wildcard captures remain forbidden.

This is deliberately isolated behind `SemanticDecorationSnapshot -> SemanticShellToken -> semantic_shell_highlight_query`. A future gpui-component range-style seam can replace only that final renderer adapter without changing command/path semantic services.

## UX ownership invariants

- `InputState` remains the only draft owner and continues to own cursor/selection/IME/undo.
- Inline/history ghost text remains a separate presentation layer and is not part of semantic parser input.
- Cactus/Needle tips remain a separate state machine and are neither recomputed nor accepted by semantic coloring.
- Completion popup state remains independent; only its static command knowledge is reused.
- Semantic repaint never inserts, deletes, submits or accepts text.
- Unknown remote/dynamic/loading states fail neutral rather than false-red.

## Known renderer limitation

The exact-leaf Tree-sitter bridge is keyed by literal token text because `gpui-component 0.5.1` lacks public byte-range foreground styling. If the *same literal string* occurs multiple times in one draft with different semantic roles, the adapter deterministically gives that literal the highest-priority role. The domain snapshot itself remains range-correct; only this pinned renderer adapter loses per-occurrence distinction.

Removing this limitation requires either an upstream arbitrary-range API or a small, compile-verified local patch of the exact pinned `gpui-component` source. That dependency source is not vendored in the supplied repository and the packaging host has no Cargo registry/toolchain, so iteration 91 does not introduce an unverified UI-framework fork.

## Verification intent

The repository contract verifies exact/prefix/missing command states, `uv run` semantics, stale-generation rejection, direct-path merge, exact-leaf-only query generation, palette roles and preservation of ghost/Cactus ownership. Native Rust compile/lint/test and the live macOS visual contract remain mandatory on the target Mac.
