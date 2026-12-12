# Iteration 103 — shell alias catalog and composer hot-path audit

## Scope

Iteration 103 starts from the user-accepted iteration-102 source tree and uses `it102run.md` as target-Mac runtime evidence. The goal is deliberately narrow: restore exact shell aliases such as `github-backup` to the existing Warp-like command-valid coloring and remove only clearly demonstrated redundant work without changing the working AutoGrow/history/semantic renderer architecture.

## Runtime evidence

The log demonstrates that the semantic renderer and ordinary executable catalog are otherwise healthy. `docker`, `curl`, `pmset`, `uv`, `grep`, etc. become `KnownExecutable` and render as `CommandExact`; known second-token subcommands such as `run`/`system` receive the existing turquoise role; an existing `/Users/.../Документы/subtitles/` is positively validated as `ExistingDirectory` and rendered pale green.

`github-backup`, however, is repeatedly classified as definitive `Missing` and painted red. This is upstream of rendering: the renderer is faithfully painting the state it receives. The domain resolver already has `KnownAlias`, and historical regression coverage explicitly expects `github-backup -> KnownAlias -> CommandExact`.

The log also contains deep `NEXUS_SEMANTIC_PAINT_TRACE=1` output. These TRACE lines are per GPUI paint, including caret blink, and are intentionally not semantic-generation events. Aggregating the logged performance samples gives approximately:

- normal `render`: weighted mean about 0.267 ms, observed max about 1.586 ms;
- terminal/direct paint: weighted mean about 0.395 ms, with one isolated cold max around 8.748 ms and subsequent samples normally around the low-millisecond/sub-millisecond range;
- model sync: weighted mean about 0.0037 ms, max 0.059 ms.

Across the sampled periods, terminal projection already coalesces output effectively: most snapshot updates are output-only or unchanged-presentation updates rather than full repaints/semantic refreshes. There is no evidence in this trace of a sustained renderer bottleneck that justifies a larger render architecture rewrite.

Two concrete avoidable operations are visible and are addressed:

1. programmatic submit-clear / accepted-tip paths can publish the same semantic value twice because `set_input_value` already emits synchronous `InputEvent::Change` and the caller immediately calls snapshot/semantic refresh again;
2. semantic path extraction interprets slash characters inside quoted Python/shell program bodies as path candidates. Four of nine observed async `path-result` events in this trace are the same `python3 -c` body with `MB/s` and division syntax rather than a filesystem path.

## Alias root cause

The Rust-side catalog and semantic resolver already support aliases. The loss happens in shell integration transport.

Before this iteration, both zsh and Bash enumerated aliases/functions/builtins/environment names in a background catalog job but stopped each kind after 500 accepted entries. zsh frameworks and user profiles can expose more symbols than that, and zsh's associative-key order does not provide a product guarantee that a user-defined alias will occur inside the first 500 names. The projection/domain layer already allows a much larger bounded catalog, so the integration cap was an accidental narrower bottleneck.

Running an external lookup on each keystroke would solve the symptom at unacceptable UX cost and would duplicate existing command-authority logic. Iteration 103 instead repairs the existing startup channel.

## Transport design

zsh and Bash now emit bounded OSC 633 catalog chunks. Each frame carries:

- symbol kind;
- `mode=replace` for the first chunk and `mode=append` for later chunks;
- `final=0` for intermediate chunks and `final=1` for the commit chunk;
- at most 128 names in one frame.

Current bounded maxima are 4096 aliases, 4096 functions, 1024 builtins and 2048 environment names. Enumeration stays in the existing background/disowned shell job and therefore remains outside prompt/key-press critical paths.

The terminal projection accumulates intermediate chunks without exposing a new `catalog_generation`. It performs sort/dedup/truncate once on the final chunk, increments catalog generation once, and only then allows the UI/completion/semantic layer to refresh. This avoids turning a larger alias catalog into dozens of reclassification/re-render events.

Legacy one-frame catalog events remain supported and retain replace+commit behavior.

Catalog frames do not carry the `caps` field. Projection now treats an absent `caps` field as no capability update, preserving the capabilities announced by trusted protocol events instead of replacing them with an empty set. This matters more with chunking because several catalog frames may arrive in succession.

A real Bash smoke with more than 700 generated aliases plus `github-backup` produced six bounded catalog frames, exactly one replace frame, exactly one final frame, and included `github-backup`; the largest captured frame was about 1.5 KiB. This directly exercises the scenario that the old 500-entry cutoff could not represent.

## Platform boundary

This is not a macOS-only special case. macOS default interactive shells and Linux zsh/Bash integrations feed the same platform-neutral `ShellSymbolKind::Alias` catalog. No new alias resolver was added. Future PowerShell/Fish support can map its native alias/function discovery into the same catalog kind when those shell integrations are implemented.

The current iteration intentionally does not add a PowerShell process probe, Windows-specific command lookup, or a second alias database.

## Path-validation refinement

Semantic path highlighting should only spend filesystem I/O on likely paths. Explicit forms `/...`, `./...`, `../...` and `~/...` remain immediate candidates. Relative `foo/bar` remains a candidate as well. For non-explicit relative slash tokens, common shell/program punctuation (`;`, pipes, redirection, parentheses, braces, newlines) now makes the semantic detector fail neutral.

This is intentionally asymmetric: a missed ambiguous path remains normal foreground, while a false positive would schedule async filesystem work on ordinary source/program text. Quoted relative paths with spaces remain covered by regression tests.

## Semantic publication ownership

The composer keeps the iteration-101/102 rule that the native `InputState` is the single editor owner. When a normal programmatic `set_input_value` emits synchronous `InputEvent::Change`, that event owns editor snapshot and semantic publication. Submit-clear and accepted intent-tip handlers no longer immediately repeat the same snapshot/refresh.

History preview remains the special compound transition from iteration 102: value replacement plus exact frozen UTF-8 cursor restoration must suppress the intermediate semantic publication and publish once after cursor restoration. That state machine is not changed here.

## Diagnostics

A change-driven `composer shell catalog refreshed` DEBUG event reports catalog generation and only counts for aliases/functions/builtins/environment names. It does not dump alias contents. On the target Mac this lets the next test distinguish "alias never arrived" from "alias arrived but resolver failed" without adding per-key logs or extra shell commands.

Deep renderer TRACE remains separate under `nexus::composer_semantic_paint`. Its repeated paint passes are expected when explicitly enabled and should not be optimized away based on the trace count alone.

## Acceptance matrix

After the first prompt has loaded the background catalog:

1. exact `github-backup` must classify `KnownAlias` and be green;
2. an uncommitted prefix that matches an alias/command may be green; a committed definitive miss remains red;
3. `uv run summaries /existing/path --modes value` keeps the existing roles: `uv` green, `run` turquoise, neutral args, positively validated path pale green;
4. pipeline commands still classify independently;
5. AutoGrow grows/shrinks, half-window scrolling and multiline history remain unchanged;
6. accepting history/ghost/intent values must not double-publish the same semantic snapshot;
7. a `python3 -c` body containing `MB/s` and arithmetic slash must not schedule path validation merely because it contains `/`;
8. normal explicit and quoted relative filesystem paths must still validate;
9. normal `run-semantic-trace` should be used for responsiveness evaluation; paint TRACE is diagnostic-only.
