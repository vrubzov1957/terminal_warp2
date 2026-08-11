# Nexus Terminal — Iteration 96: semantic input stability and hot-path repair

**Date:** 2026-08-11  
**Scope:** Warp-like native composer foreground semantics introduced in iterations 91–95.  
**Reference:** `docs/NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md`.

## 1. Target-Mac evidence from iteration 95

The supplied iteration-95 traces isolate two different problems that produced one visual symptom.

For a live command prefix (`f`, `fr`, `fre`, `free`) the synchronous resolver reports `KnownPrefix` and publishes green `CommandPrefix`. A few milliseconds later the path worker reports `NotFound` for exactly the same ordinary token, after which the merge publishes red `CommandMissing`. The same path override occurs for exact `freebuff`: synchronous command truth is `KnownExecutable`, then unrelated path truth makes it red. Adding a space changes which token the cursor-oriented path extractor returns, so the green state appears to become correct by accident.

The same logs contain `path classification` ranges from the previous editor generation while a new synchronous generation is being traced. Generation checks prevent stale async batches from becoming authoritative, but retaining the old decoration until the next request makes diagnostics misleading and carries invalid byte ranges through the hot path.

Finally, the patched `gpui-component` renderer logs semantic paint pass and every paint range at DEBUG on repeated frames even when text and highlight ranges are unchanged. With semantic tracing enabled this creates high-rate synchronous log I/O unrelated to user edits and can itself make typing feel sticky.

## 2. Root cause: completion path discovery was reused as semantic path truth

`nexus-intelligence::extract_path_tokens` intentionally treats the token under the cursor as a probable path. That is correct for file completion: a user typing a bare relative name should be able to receive filesystem candidates before entering `/`.

It is not correct for semantic foreground. Reusing the same extractor in `likely_path_decorations` means every active word is scheduled for filesystem metadata validation. Therefore:

- `freebuff` is tested as both a command and a filesystem path;
- ordinary positional arguments can generate filesystem work;
- every keystroke can create an async request/result and second semantic publication;
- `PathValidationState::NotFound` can race with and overwrite command truth.

Iteration 96 separates these policies without changing the completion contract. Cursor-driven completion continues using `extract_path_tokens`; foreground path validation uses `extract_path_highlight_tokens`, which only accepts lexically path-shaped tokens.

## 3. Command prefix lifecycle

The product rule is now explicit:

- `freeb` while it is the current unfinished command token may be green when `freebuff` exists in the in-memory command catalog;
- `freeb ` has committed the shell token and is not an exact command, so it is red in a known local environment;
- `freebuff` is exact and green;
- `freebuff ` remains exact and green.

The classifier therefore permits `KnownPrefix` only when the command token ends at the end of the current draft. Exact executable/builtin/alias/function matches remain valid regardless of following whitespace/arguments. Remote/loading catalogs still fail neutral per the existing policy.

No process execution, `which`, `type`, PATH directory scan, or filesystem probe was added to synchronous command classification.

## 4. Defensive semantic merge precedence

The primary fix removes ordinary tokens from semantic path validation. The merge also now enforces a second invariant:

> Filesystem truth may replace first-command semantic truth only when that command token is itself path-shaped (`/`, `./`, `../`, `~/...`, quoted equivalent).

This preserves direct-command-path behavior such as `./tool`, but a stray `PathDecoration::NotFound` for `freeb` can no longer turn `CommandPrefix` into `CommandMissing`.

Positive existing path arguments continue to become `ExistingPath` (pale green) only after generation-matched async validation. Missing ordinary paths remain neutral.

## 5. Generation and repaint behavior

At each new editor snapshot:

1. command/subcommand semantics are computed synchronously from in-memory state;
2. previous-generation path decorations are cleared **before** sync tracing or merge;
3. current ranges are published immediately;
4. only explicit path candidates are sent to the bounded path validator;
5. a path result is accepted only for the same session and current generation;
6. `refresh_editor_semantics` calls the patched idempotent `InputState::set_custom_highlights`;
7. there is no additional unconditional pane `cx.notify()` after an async path result.

This keeps command typing on the synchronous in-memory path and makes filesystem work proportional to actual path tokens rather than all typed tokens.

## 6. Debug logging policy

`nexus::composer_semantics=debug` remains useful for:

- editor snapshot/generation;
- command classification;
- semantic foreground ranges;
- explicit path validation results;
- ranges accepted by `InputState` when those ranges actually changed.

Renderer paint-pass/range logs are now TRACE-only because they run on paint frames, not semantic changes. When low-level renderer proof is needed, explicitly enable TRACE for the target; do not use that mode for latency measurements.

## 7. Required target-Mac acceptance

Run the native gates, then launch `just run-semantic-trace` and verify:

1. Type `f → fr → fre → free → freeb → freebu → freebuf → freebuff` with `freebuff` present. No green/red oscillation is allowed. The live valid prefixes and exact command stay green.
2. `freeb ` becomes red; `freebuff ` stays green.
3. A guaranteed missing prefix such as a unique `ds...` remains red and does not produce path-validation lines merely because the caret is in it.
4. `uv run summaries /existing/path/ --modes default#mistral#medium#1,socratic#5-mistral-medium` produces green `uv`, turquoise `run`, neutral `summaries`, pale-green path after positive validation, neutral options/value.
5. Replace the path with a missing path: it returns to neutral, not red (unless it is the command token itself).
6. Rapid typing/backspace/paste should remain visually immediate. Measure without per-frame TRACE logging.
7. DEBUG trace should no longer emit `gpui input semantic paint pass/range` every frame. It should show only change-driven semantic publications/setter acceptance plus classifier/path events.
8. Selection, IME, multiline, ghost suggestion, completion, Cactus/Needle tip and undo/redo must remain behaviorally unchanged.

The packaging environment cannot prove macOS GPUI paint or input latency, so passing source contracts is not a substitute for this target run.
