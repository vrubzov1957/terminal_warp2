# Iteration 106 — editable startup draft and deferred prompt adornments

**Date:** 2026-08-12  
**Status:** PARTIAL pending native Rust/zsh/macOS validation

## Runtime evidence from `it105run.md`

Iteration 105 added the timing marker needed to split terminal process startup from user-shell startup and shell-catalog discovery. The new trace makes the remaining latency unambiguous:

| Session | Backend workers ready | First terminal snapshot | integration loaded → first precmd | first precmd → catalog commit |
|---|---:|---:|---:|---:|
| first | ~20 ms | ~188 ms | 2701.292 ms | 0.847 ms |
| second | ~9 ms | ~16 ms | 2125.040 ms | 0.810 ms |
| third | ~9 ms | ~12 ms | 2086.961 ms | 0.959 ms |

The remaining ~2.1–2.7 s is therefore before the first zsh `precmd`, while the already-background shell catalog completes in under 1 ms after that marker in this trace. Optimizing alias transport further would not materially shorten the observed wait. Skipping user zsh startup files or changing login-shell semantics would be a behavior change and is not justified by the supplied evidence.

## Root UX problem

The pane already separates PTY/process attachment from shell prompt readiness internally, but the composer presentation did not: both render paths required `SessionBootstrapPhase::Ready` before the native editor became interactive. As a result, a PTY that was attached in milliseconds still presented a disabled composer throughout user zsh initialization.

That contradicted the intended native-editor ownership model and made shell startup latency feel like application/input latency.

## Implementation

### Draft editing is live during local startup

For a local shell in `Spawning`, `Attaching`, or `WaitingForPrompt`, the existing `InputState` now remains editable. The same draft survives the transition to `Ready`.

This does **not** mean early command execution. Submission remains gated by verified `SessionBootstrapPhase::Ready`; pressing Enter before that point keeps the draft intact and does not write bytes to the PTY.

### Expensive/nonessential adornments are deferred until Ready

During local startup, draft edits intentionally stop after the cheap local editor/syntax snapshot. They do not start:

- filesystem path validation;
- shell-catalog semantic foreground publication;
- history ghost lookup/contextual next-command suggestion;
- automatic or explicit Cactus command-tip work.

When the first verified prompt transitions the pane to `Ready`, `enhance_composer()` reprocesses the unchanged draft through the normal full pipeline. Aliases/functions/path truth/history/Cactus therefore appear after shell readiness without requiring a second editor or losing typed text.

### Startup state is explicit in UI

Once the PTY is attached, status now says `PTY connected · starting shell…`. The empty startup editor says `Type while shell starts`, and the footer states that draft editing is live while Enter becomes enabled only when the prompt is ready.

### Duplicate global catalog replacement is avoided

`CompletionBroker::update_shell_catalog` now returns whether the immutable catalog actually changed. An exact duplicate catalog from another tab no longer replaces the global catalog under the write lock. Pane-local command semantic recomputation still runs after every pane catalog generation so a racing tab cannot retain stale draft classification.

## Invariants intentionally preserved

- Native `InputState` remains the single draft owner.
- No prompt-regex heuristic is introduced.
- No PTY bytes are sent before the verified prompt.
- Shell aliases/functions are still discovered from the actual user shell after its startup files have run.
- Shell catalog discovery remains one-shot, background and post-prompt.
- No `which`, `command -v`, process spawn or filesystem scan is introduced on keypress.
- AutoGrow, multiline history, semantic color roles, UTF-8 handling and terminal/TUI ownership are unchanged.

## Target-Mac acceptance

Run without semantic paint TRACE when judging latency:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
NEXUS_SEMANTIC_TRACE=1 ./scripts/run-dev.sh
```

Manual assertions:

1. Immediately after opening a local tab, type before zsh reaches its first prompt. The draft must update with no visible disabled-input period.
2. Press Enter before `Ready`: no command is executed and the draft remains present.
3. When `Ready` arrives, the unchanged draft gains normal semantic/path/history behavior and Enter executes normally.
4. Type `github-backup`: after catalog arrival it must resolve `KnownAlias -> CommandExact`.
5. Open multiple tabs. An identical global shell catalog may log `catalog_changed=false`, while the pane still re-resolves its own draft.
6. Re-measure `bootstrap-integration-loaded -> bootstrap-precmd-ready`. It may remain ~2 s because iteration 106 does not alter user zsh startup semantics; the UX gate is immediate draft editing, not fake prompt readiness.

If reducing **actual command-execution readiness** below ~2 s becomes a separate requirement, profile the user's zsh startup files on the target machine before changing Nexus shell-profile semantics.
