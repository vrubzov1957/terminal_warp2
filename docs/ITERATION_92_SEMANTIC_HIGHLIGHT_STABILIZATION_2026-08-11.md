# Iteration 92 — Semantic composer highlight stabilization

**Date:** 2026-08-11  
**Source:** `nexus-terminal-iteration-91-result.zip`  
**Specification carried forward:** `nexus-terminal-semantic-input-highlighting-research-tz.md`

## Goal

Stabilize the iteration-91 semantic composer implementation after live feedback showed that a valid shell alias such as `github-backup` could visibly alternate between turquoise, white and gray. The product contract remains Warp-style semantic decoration, with one Nexus-specific difference: the first executable token may be red only when the current environment can definitively prove that neither an exact command nor any matching prefix exists.

## Root cause 1 — stock Bash capture competition

Iteration 91 correctly produced a generation-bound semantic snapshot, but the presentation bridge appended semantic Tree-sitter captures to the stock Bash highlight query. That left two independent foreground authorities on the same leaf nodes: generic Bash syntax and Nexus semantics. Capture precedence inside the pinned `gpui-component 0.5.1` highlighter is not a semantic priority system, so a command token could display a generic syntax color instead of its `CommandExact`/`CommandPrefix` role.

Iteration 92 removes that competition. The per-pane language configuration keeps the Bash grammar only for structural parsing and installs a **semantic-only highlight query**. Uncaptured text falls through to one editor foreground. There is no fallback to the stock Bash highlight query even when the semantic token set is empty.

## Root cause 2 — catalog-generation refresh gap

Shell integration learns aliases, functions and builtins asynchronously. Iteration 91 updated the completion catalog when `catalog_generation` changed, but it did not reclassify the draft that was already visible. Therefore a draft typed before alias discovery could remain neutral until another text edit happened.

Iteration 92 re-resolves command semantics immediately after the shell catalog is updated. This recomputation reads the current unchanged `InputState` buffer and rebuilds only command/semantic presentation state. It does **not** advance editor generation, mutate the draft/cursor/selection, accept or clear ghost text, trigger Next Command, invalidate Cactus state, or submit anything.

Regression contract:

```text
shell catalog contains alias github-backup
input: github-backup
=> KnownAlias
=> CommandExact
=> green
```

The same exact/prefix rule also applies to shell functions, builtins and PATH executables.

## Stable foreground ownership

The composer now follows this precedence model:

```text
semantic snapshot
    CommandExact / CommandPrefix  -> green
    CommandMissing                -> red
    Subcommand                    -> turquoise
    ExistingPath                  -> pale green
    PlainText / unresolved        -> no semantic capture
                                      -> editor.foreground
```

The stock Bash syntax palette is no longer allowed to decide command/argument foreground inside the composer.

This means ordinary text does not get a semantic `PlainText` capture. It simply remains the normal editor foreground. That removes a second source of white/gray variation.

## Structural command scoping

The pinned editor still lacks a public arbitrary foreground byte-range API, so the final adapter must currently express colored semantics as exact Tree-sitter predicates. Iteration 92 tightens that adapter:

- command exact/prefix/missing captures target the Bash AST `command_name` node;
- subcommand/path captures stay exact leaf captures (`word`, `raw_string`, `string`);
- wildcard captures remain forbidden;
- generic `PlainText` captures are not generated.

Using `command_name` fixes the common duplicate-literal hazard for command roles. For example:

```bash
echo echo
```

only the first `echo` can receive the command semantic capture; the second is an ordinary argument even though the literal text is identical.

## Warp-style invariants retained

The semantic truth remains separate from editor mechanics:

1. `InputState` is the single owner of the real draft, cursor, selection, IME, multiline wrapping and undo/redo.
2. Command positions come from the shared shell-aware command segmentation model, not an ad-hoc UI tokenizer.
3. Exact/prefix/missing lookup is in-memory over already loaded shell/PATH catalogs; no `which`, `type`, `command -v`, directory scan or process spawn is added per keypress.
4. Known subcommands come from the existing completion/signature corpus, not from the rule “second word is turquoise”.
5. Async path truth stays generation-gated and stale results are rejected against generation plus exact source text.
6. Unknown is not invalid: catalog-loading, dynamic and unresolved remote command tokens remain neutral rather than false red.
7. The semantic snapshot is the sole semantic foreground authority; render transport is replaceable.

## Neighboring UX that must not change

### Ghost / history Next Command

Ghost text remains a separate presentation layer and is not part of the semantic parser input. A catalog-only semantic recompute reads only the actual `InputState` buffer. It never accepts, hides or rewrites the ghost suggestion.

### Completion

Completion and highlighting reuse the same command/signature knowledge but retain independent UI state machines. Semantic recoloring cannot open, close or commit a completion popup.

### Cactus tips

Cactus/command tip state remains separate from semantic presentation. A catalog refresh cannot invalidate or re-run Cactus intent/model state merely because a color changed.

### Paths

Only exact positive path validation receives pale green. Missing/incomplete ordinary paths remain normal foreground. Direct command paths continue to use executable/missing filesystem truth for command validity.

## Known renderer boundary

This iteration makes the current bridge deterministic for the reported command/alias problem and removes stock syntax competition. It does **not** claim that `gpui-component 0.5.1` has gained arbitrary per-occurrence foreground ranges.

Because the current bridge uses exact literal predicates for non-command semantic roles, two identical non-command literals in one draft that truly require different semantic roles still cannot be distinguished perfectly by byte range. The domain `SemanticDecorationSnapshot` remains range-correct; the long-term replacement point is the renderer adapter only.

A future change may replace this bridge with a compile-verified upstream/local `InputState` range-style seam, but must not introduce a mirrored editor or change input ownership.

## Manual acceptance on target Mac

1. Wait until shell integration has reported aliases.
2. Type `github-backup` without executing it.
   - expected: stable green while the text is unchanged;
   - it must not flip turquoise/white/gray after background catalog snapshots.
3. Type a known command prefix such as `g` where at least one available command starts with `g`.
   - expected: green.
4. Type a definitively missing command prefix such as a unique nonsense token.
   - expected: red only after command catalog truth is available.
5. Type:
   `uv run summaries /Users/user/Desktop/subtitles/ --modes default#mistral#medium#1,socratic#5-mistral-medium`
   - `uv`: green;
   - `run`: turquoise;
   - `summaries`: normal foreground;
   - exact existing directory: pale green;
   - option/value: normal foreground.
6. Check `echo echo`.
   - first token: command green;
   - second token: normal foreground.
7. Keep a history ghost visible while typing/editing a command.
   - ghost remains faint and unchanged by semantic refresh.
8. Keep a Cactus tip visible and wait for catalog refresh/background activity.
   - tip remains governed by the existing Cactus state machine.
9. Exercise selection, Unicode, multiline, soft wrap, undo/redo and IME.

## Native release gates

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

The source-package validators are not substitutes for these native gates or the target-Mac visual acceptance above.


## Wrapper rendering boundary

Shell semantic segmentation remains wrapper-aware, but the pinned exact-literal Tree-sitter presentation bridge cannot safely color every effective command behind `sudo`/`env`/`command` without falling back to generic `word` captures. That fallback is intentionally not restored because it recreates identical-literal collisions. Until the planned byte-range style seam exists, ambiguous wrapper presentation fails neutral rather than risking a wrong/random foreground.
