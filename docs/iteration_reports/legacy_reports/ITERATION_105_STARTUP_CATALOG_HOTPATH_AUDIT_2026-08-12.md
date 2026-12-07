# Iteration 105 — startup/catalog/hot-path audit

## Evidence from `it104run.md`

The target-Mac build is functional and alias semantics are now correct. Exact `github-backup` is repeatedly classified as `KnownAlias` and rendered as `CommandExact`; a live prefix such as `github-backu` is `KnownPrefix`.

Startup timing in the supplied run:

- terminal bootstrap requested: `21:49:33.601574`;
- PTY/backend workers ready: about 6 ms;
- UI runtime attached: about 158 ms;
- first terminal snapshot: about 162 ms;
- four catalog final-frame commits: `21:49:35.994493` through `21:49:35.995374`;
- `WaitingForPrompt -> Ready`: about 2403 ms.

The four catalog kinds therefore finish within roughly 0.9 ms of one another once their frames start arriving. The supplied log does **not** contain a timestamp at the beginning of the first zsh `precmd`, so the approximately 2.2-second interval between `bootstrap-integration-loaded` and catalog arrival cannot honestly be assigned either to user `.zshrc` startup or to Nexus catalog scheduling. Iteration 105 adds a one-shot `bootstrap-precmd-ready` marker immediately before catalog scheduling so the next trace can split those two phases precisely.

Hot-path telemetry is healthy in the supplied deep-trace run:

- three pane performance samples report render averages around 0.049–0.280 ms;
- direct paint averages around 0.144–0.278 ms;
- model sync averages around 0.0023–0.0043 ms;
- no async path-validation result is present in this alias-focused trace;
- composer input snapshots correspond to actual text mutations except the expected startup empty-state transition.

`NEXUS_SEMANTIC_PAINT_TRACE=1` intentionally logs paint passes for normal redraw/caret activity and is not a latency benchmark.

## Proven avoidable work

When the catalog finally arrives, iteration 104 exposes four catalog generations in quick succession:

1. aliases;
2. functions;
3. builtins;
4. environment names.

The UI consequently rebuilds the completion catalog four times. With an empty composer it also republishes the same empty semantic highlight state after each catalog refresh. The run shows four `composer shell catalog refreshed` records and matching repeated empty `publishing composer semantic ranges` records.

This work is small in absolute time in the supplied trace, but it is deterministic and unnecessary.

## Iteration 105 changes

### Atomic optional catalog batch

zsh and Bash still enumerate exactly the same bounded symbol sets, still in a background/disowned shell context, and still chunk OSC payloads below the existing per-frame limit.

New integration frames add optional `batch=1` / `batch_final=...` metadata:

- aliases/functions/builtins finalize projection-local data but do not publish a UI catalog generation;
- the final environment frame atomically publishes the complete catalog as one generation;
- legacy integrations without batch metadata preserve the previous per-kind generation behavior.

This removes three completion-catalog rebuilds and three catalog-driven UI snapshot/semantic refresh opportunities without reducing alias/function/environment coverage.

### Empty-draft semantic no-op

After the completion service accepts a changed shell catalog, command semantics are recomputed only when a non-empty shell-diagnostic draft exists. Empty or non-diagnostic composers have no visible command semantic result that can change, so they do not republish custom highlights.

### Startup timing marker

The first zsh `precmd` emits one private `bootstrap-precmd-ready` diagnostic before the one-shot catalog scheduler. It is guarded by `__NEXUS_CATALOG_SENT`, so later prompts do not emit it and normal typing is unaffected.

## Deliberately unchanged

- no keypress-time `which`, `type`, `command -v`, PATH directory scan or subprocess;
- no debounce on semantic classification;
- no reduction of alias/function/builtin/environment limits;
- no change to `KnownAlias -> CommandExact` or live prefix semantics;
- no change to AutoGrow, multiline history state machine, UTF-8 handling, path highlighting, complete TextRun coverage or internal composer scrolling;
- no broad dependency upgrade.

## Target-Mac interpretation of next trace

With `NEXUS_SEMANTIC_TRACE=1 ./scripts/run-dev.sh`, compare:

1. `bootstrap-integration-loaded`;
2. `bootstrap-precmd-ready`;
3. `shell catalog generation committed ... batched=true`;
4. `composer shell catalog refreshed ...`;
5. `WaitingForPrompt -> Ready`.

If (1)→(2) is long, the delay is before Nexus catalog scheduling, typically in shell startup/user configuration. If (2)→(3) is long, catalog enumeration/transport is the next optimization target. The new protocol should produce one catalog generation/one UI refresh rather than four.
