# Nexus Terminal — iteration 105 report

## Status

**PARTIAL** — source/contracts/model/tooling checks pass on the packaging host. Native Rust/Clippy/zsh/macOS runtime acceptance remains required because this host does not provide Cargo/Rust/zsh/just.

## Inputs / source of truth

- Authoritative base: `nexus-terminal-iteration-104-result.zip`, SHA-256 `f2f1aba52b1fa2cc6fb46abb4d64bdb3c549b8fe7a5b50f45dc1824b39e57a8f`.
- Target-Mac runtime evidence: `it104run.md`, SHA-256 `fcf236020548dafd69cb30f757c620fc37bb5c04a12932b608067dca7ad0ba1c`.
- Inherited semantic-input research/TZ remains unchanged.

## What the target log proves

The current functionality is healthy:

- exact `github-backup` is repeatedly `KnownAlias` and `CommandExact`;
- the live `github-backu` prefix is `KnownPrefix`;
- PTY/backend startup is about 6 ms;
- terminal runtime attachment is about 158 ms;
- first terminal snapshot arrives at about 162 ms;
- bootstrap reaches `Ready` at about 2403 ms;
- four catalog final frames arrive from `21:49:35.994493` through `21:49:35.995374`, less than 1 ms apart once catalog output begins.

The supplied trace therefore does **not** prove that catalog enumeration itself consumed the approximately 2.2-second interval before those frames. There is no timestamp at first `precmd`, so that interval can include user zsh startup/configuration. Iteration 105 adds one startup-only `bootstrap-precmd-ready` marker before scheduling the catalog to make the next trace decisive.

Hot-path performance samples are already low:

- render average samples: approximately `0.049`, `0.197`, `0.280` ms;
- direct-paint average samples: approximately `0.144`, `0.260`, `0.278` ms;
- model-sync averages: approximately `0.0023`–`0.0043` ms.

`NEXUS_SEMANTIC_PAINT_TRACE=1` intentionally logs normal paint/caret redraws and is not a latency benchmark.

The concrete avoidable startup work is different: the same completed shell catalog is exposed as four generations. The pane rebuilds the completion catalog four times and, because the composer is empty, republishes the same empty semantic highlight state four times.

## Done

### 1. One atomic catalog generation for new Nexus integrations

Changed zsh and Bash catalog transport to add optional `batch=1` / `batch_final=...` metadata.

- aliases/functions/builtins still collect and finalize inside projection;
- only the final environment frame publishes the new complete catalog generation;
- legacy frames without batch metadata retain the previous per-kind commit behavior;
- symbol limits and 128-name chunking are unchanged;
- discovery remains one-shot and background/disowned.

A real Bash smoke with more than 700 aliases confirms `github-backup` is transported and the batch has exactly one final commit frame.

### 2. Removed empty catalog-driven semantic repaint

`crates/nexus-ui/src/pane.rs` now updates the completion catalog but skips command-semantic recomputation when the composer is empty or not in shell-diagnostic mode. A non-empty draft still re-resolves immediately when an asynchronous catalog arrives, preserving the alias/function UX fixed in iterations 103–104.

### 3. Added startup phase observability

The first zsh `precmd` emits `bootstrap-precmd-ready` before catalog scheduling, guarded by `__NEXUS_CATALOG_SENT` so it happens only once and adds no per-key or recurring prompt work.

This allows the next target trace to split:

- `bootstrap-integration-loaded -> bootstrap-precmd-ready`: user-shell/startup lifecycle;
- `bootstrap-precmd-ready -> shell catalog generation committed`: Nexus catalog enumeration/transport.

### 4. Preserved hot-path architecture

No changes were made to the normal keypress semantic state machine, AutoGrow, multiline history, UTF-8 path, TextRun coverage, path cache, renderer colors, or Cactus debounce. No per-edit process lookup or filesystem scan was added.

## Changed / new files

Changed:

- `.llm/decisions.md`
- `.llm/project.json`
- `CHANGELOG.md`
- `BUILD_AND_VALIDATION_NOTE.md`
- `assets/shell-integration/nexus-bash-integration.bash`
- `assets/shell-integration/nexus-zsh-integration.zsh`
- `crates/nexus-session/src/bootstrap.rs`
- `crates/nexus-terminal/src/projection.rs`
- `crates/nexus-ui/src/pane.rs`
- `docs/IMPLEMENTATION_STATUS.md`
- `scripts/check.sh`
- historical validators `91–94`, `96–97`, `100–101`, `103–104` only for forward-compatible lineage/protocol assertions.

New:

- `docs/ITERATION_105_STARTUP_CATALOG_HOTPATH_AUDIT_2026-08-12.md`
- `scripts/validate-iteration-105.py`
- `docs/iteration_reports/nexus-terminal-iteration-105-report.md`

No dependency upgrade, renderer replacement, alternate editor, alias side table, keypress-time process query, or symbol-limit reduction was introduced.

## Architectural decisions

1. Shell catalog discovery stays outside the typing hot path.
2. A complete startup catalog is one logical snapshot. New protocol frames therefore publish one UI generation after all four symbol kinds are finalized.
3. Protocol extensions are optional; legacy unbatched catalog frames keep prior semantics.
4. Catalog arrival cannot alter semantic paint for an empty/non-diagnostic composer, so repaint/reclassification in that state is prohibited.
5. Startup optimization must be evidence-driven. The 2.403-second Ready interval is not attributed to catalog work until `bootstrap-precmd-ready` separates shell startup from catalog transport.
6. Deep paint TRACE remains diagnostic-only and must not drive latency conclusions.

## Checks completed on packaging host

### Dependency-free project contracts

All validators **58 through 105** pass in segmented runs. Latest relevant results:

- 91: 17/17
- 92: 17/17
- 93: 10/10
- 94: 12/12
- 95: 16/16
- 96: 17/17
- 97: 18/18
- 98: 18/18
- 99: 18/18
- 100: 19/19
- 101: 25/25
- 102: 19/19
- 103: 19/19
- 104: 14/14
- **105: 14/14**

`python3 scripts/static-validate.py` passes.

### Intent/model gates

Unchanged from the prior accepted candidate:

- family-router all accuracy `0.8848920863309353`, top3 `0.9928057553956835`;
- EN accuracy `0.9`, top3 `1.0`;
- RU accuracy `0.9333333333333333`, top3 `0.9777777777777777`;
- multi accuracy `0.8333333333333334`, top3 `1.0`;
- action-router top1 `0.8947368421052632`, top3 `1.0`, critical `16/16`, leakage `0`;
- tip-gate visible precision `1.0`;
- tip-policy failures `0`;
- model bundle `1.095 MiB` under the 4 MiB budget.

### Syntax / smoke checks available here

Passed:

- Bash syntax for integration and build/run helper scripts;
- Python compile for current validators;
- Python `compileall` for scripts and intent tooling;
- real interactive Bash catalog smoke with >700 aliases, including `github-backup`, three non-final kind commits and one final batch commit.

### Packaging proof

Before final handoff, generated `MANIFEST.sha256` contains **593** source entries and verifies **593/593**. The repository ZIP passes `unzip -t`; a clean extraction passes the same manifest, `scripts/static-validate.py`, and validators **91–105**. Build/cache/log/training-state exclusions are applied during packaging.

### Native commands attempted but unavailable

Each command was invoked and returned exit `127` because the packaging host lacks the tool:

```text
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
just --version
```

## Exact build / run / manual verification on target Mac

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

For responsiveness measurement, do **not** enable `NEXUS_SEMANTIC_PAINT_TRACE`.

Expected startup trace:

1. `bootstrap-integration-loaded`;
2. one `bootstrap-precmd-ready`;
3. one `shell catalog generation committed ... batched=true` with final counts;
4. one `composer shell catalog refreshed` for the same generation;
5. `github-backup -> KnownAlias -> CommandExact` remains stable.

Measure the time between 1→2 and 2→3. If 1→2 remains around two seconds while 2→3 is small, the remaining startup delay is before Nexus catalog scheduling. If 2→3 is large, catalog collection becomes the next optimization target.

Also verify normal executable/prefix/missing/path colors, multiline AutoGrow, grow/shrink/scroll, Up/Down history browsing, UTF-8 history and command execution remain unchanged.

## Known limitations

- This packaging host has no zsh binary, so the new zsh marker/batch syntax must be compiled/executed on the target Mac.
- This host has no Rust/Cargo/macOS GPUI runtime.
- The current runtime evidence contains no first-precmd timestamp, so iteration 105 intentionally does not claim the remaining 2.2-second startup interval is caused by Nexus catalog work.
- Deep semantic paint TRACE can increase log I/O and distort subjective responsiveness.
- PowerShell/Fish do not yet emit the Nexus shell catalog; the Rust catalog model remains reusable for future integrations.
- Existing transitive future-incompatibility warnings in `block 0.1.6` and `proc-macro-error2 2.0.1` remain separate dependency debt.

## Next-iteration notes

Use the new timestamps before changing catalog size or shell startup again:

- long `bootstrap-integration-loaded -> bootstrap-precmd-ready`: investigate shell startup/bootstrap lifecycle, not semantic rendering;
- short 1→2 but long `bootstrap-precmd-ready -> shell catalog generation committed`: profile catalog enumeration by kind before changing limits;
- one catalog commit but multiple pane refreshes: inspect snapshot propagation/coalescing;
- normal trace shows one text mutation causing multiple semantic snapshots: inspect that exact mutation path;
- paint TRACE alone is not evidence of semantic reclassification because caret/normal GPUI redraws paint the input without changing semantic generations.
