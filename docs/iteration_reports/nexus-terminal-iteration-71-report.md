# Nexus Terminal — Iteration 71 Report

## Status

**PARTIAL**

The requested source implementation is complete and the dependency-free regression suite passes, but the packaging environment has no Rust toolchain and is not macOS. Native `cargo fmt/check/clippy/test/build/run` and live GPUI acceptance therefore remain mandatory before promotion to `/workspace/projects/nexus-terminal/current`.

## Source and material roles

- `nexus-terminal-iteration-70-result.zip` is the primary source tree because it is the exact direct predecessor tested by the user. SHA-256: `26a9ab99918f9d9d7f0762619269e2f8a6c9bd85e5dec4dceb64e008bce5d84f`.
- `nexus-terminal-next-command-warp-research-and-tz.md` is the authoritative iteration-71 functional/architectural specification. SHA-256: `808b5be081545a8fcff5a6b5992ae6e39cd8cd427f7e1591d4b90096467f25d6`.
- Warp findings are used only as architecture/behavior reference. No Warp implementation code is copied.
- Scope is intentionally local-only: deterministic/statistical history prediction is implemented; the future server branch is represented by bounded/redacted debug context preparation only and performs no network request.

## Work completed

### Local contextual Next Command

- Added a deterministic Next Command state machine and scorer on top of the existing ghost-text `Suggestion` path.
- Prediction starts from a semantic completed user block, not PTY bytes, paint, prepaint or a periodic timer.
- Historical transition lookup is bounded to 25 examples and keeps at most two commands preceding each matching anchor.
- Anchor matching hard-separates normalized command, shell family, local/remote class and success/failure class; contextual score additionally considers session/tab lineage, Project Workspace/session template, cwd, git root, branch and recency.
- Equal next commands are aggregated and ranked deterministically.
- Empty-prompt threshold starts at the researched Warp values: at least 2 observations and dominant probability at least 0.25.
- Prefix threshold starts at at least 1 observation and probability at least 0.10.
- At most the top five local candidates are passed through the existing command-validity/catalog caches. Known missing, non-executable and permission-denied candidates are rejected; unknown/dynamic/loading states fail open.
- Multi-line, control-containing, oversized and incomplete-shell candidates are not emitted as ghosts.

### Cached prefix path and existing ghost UX

- The zero-state transition context is retained in `ErgonomicsController` and filtered in memory as the user types a matching prefix.
- Prefix typing performs no additional SQLite transition query, output scan, network request or model inference.
- The contextual candidate is projected into the existing `Suggestion` structure, so the current faded ghost renderer remains the presentation owner.
- Right Arrow accepts the entire contextual ghost into the draft only. It never submits the command; Enter remains the separate execution action.
- Existing ordinary prefix-history fallback remains available when contextual prediction has no candidate.
- Explicit completion/Tab behavior is preserved. Iteration 71 does not schedule the completion worker on every ghost-text keystroke, avoiding new hot-path work.

### History-transition architecture

- Added a bounded exact-invocation transition cache in process memory, capped by both entry count and estimated bytes.
- Exact same-process command occurrences remain distinct so repeated A → B patterns retain real frequency.
- No new persistent behavioral-learning table/database was added.
- Existing deduplicated SQLite history remains a conservative restart fallback. A materialized persistent transition contributes one observation only; command-row `repeated_count` is deliberately not treated as proof that the same A → B pair repeated.
- Transition history accepts only user command sources and excludes `SensitiveSkipped` entries from anchors, next commands and previous-command context.
- History delete/clear operations conservatively clear or scope-clear the exact transition cache.

### Local/SSH separation

- Added `remote_context` to history metadata/search/dedup scope and schema v4.
- New local and SSH commands cannot deduplicate into each other or appear in each other's scoped history candidates/transitions.
- Schema v4 backfills legacy Nexus rows whose existing session-template metadata proves an SSH session through the established `ssh:<host-id>` namespace.
- A regression test covers the legacy SSH backfill.
- Rows old enough to have neither remote metadata nor the SSH template marker cannot be reconstructed reliably and are documented as a legacy-data limitation.

### Privacy and Private mode

- Private blocks continue to bypass Nexus history and therefore never enter the exact transition cache.
- Sensitive commands fail existing history context policy before transition caching/prediction.
- Private mode suppresses both the new contextual predictor and the pre-existing ordinary history ghost source. This closes a parallel history-suggestion path while incognito.
- Toggling Private invalidates contextual state and clears retained Next Command feedback immediately.
- Stale asynchronous results are generation/block checked and cannot overwrite a changed draft/session.
- IME, selection, paste suppression, password-like input, non-NativePrompt ownership and foreground-terminal ownership suppress contextual ghost presentation.

### Future server-provider seam, debug only

- Added future-provider context structures compatible with the researched Warp client pattern, adapted to Nexus boundaries.
- A hypothetical provider preview is built only when the zero-state local branch has insufficient confidence.
- The preview contains at most five recent completed user blocks, the completed block, OS/shell/local-or-remote metadata, up to 25 transition examples, at most two preceding commands per example, current prefix, previous suggestion feedback and a reserved rejected-suggestions field.
- Terminal output is sampled from at most 100 retained head lines plus 200 retained tail lines and then byte-bounded. It never calls full `BlockRecord::plain_output()` and never materializes an enormous virtual transcript.
- Command, prefix, feedback and output content use the existing `nexus-ai` redaction/bounding helper.
- Raw remote host/user identifiers are not introduced into the future-provider history payload; internal session/tab/block/workspace/template IDs are removed from provider-eligible transition entries.
- Logging is under `nexus::next_command=debug` and explicitly says `HYPOTHETICAL ONLY` and `no network request was made`.
- No HTTP/AI provider, ONNX, ORT, Candle or local generative model path was added.
- Prefix-provider preview is intentionally not rebuilt on every keypress. A real future remote prefix path must first gain explicit debounce/cancellation semantics.

### Configuration and diagnostics

- Added `ergonomics.autosuggestions.contextual_next_command`, default `true`.
- Added a separate `Contextual next command` toggle in Ergonomics settings.
- Normal Next Command logs contain IDs/counts/source/confidence/timing but not command text.
- Command/output content appears only in the explicit debug-only hypothetical provider preview.
- Fixed the pre-existing `ComposedContext` test constructor so it includes the already-required byte/redaction fields and remains test-compilable after reusing the sanitizer.

### Performance/architecture preservation

The implementation deliberately does not modify the terminal rendering architecture.

Preserved release-critical invariants:

- `TIMELINE_OUTPUT_CHUNK_LINES = 24`;
- `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`;
- GPUI `ListState` remains the timeline scroll owner;
- display-first direct renderer remains the ordinary output path;
- no full transcript materialization for Next Command;
- no prediction SQL/network/model work in paint/prepaint;
- no per-keystroke transition database query;
- no new PTY snapshot throttle/timer;
- iteration-69 ordered snapshot merge and no-op repaint coalescing remain intact.

## Modified/new files

- `.llm/project.json` — iteration/source lineage/limitations.
- `.llm/decisions.md` — Next Command architecture decisions.
- `BUILD_AND_VALIDATION_NOTE.md` — build/validation contract.
- `CHANGELOG.md` — iteration 71 release notes.
- `config/nexus.example.toml` — contextual Next Command setting.
- `crates/nexus-domain/src/config.rs` — `contextual_next_command` config field/default.
- `crates/nexus-ai/src/lib.rs` — reusable bounded/redacted context-fragment helper and tests.
- `crates/nexus-history/src/lib.rs` — scoped local/remote history, schema v4, exact transition cache/query/scoring/tests.
- `crates/nexus-ergonomics/src/lib.rs` — Next Command state integration with existing ghost/history suggestion engine.
- `crates/nexus-ergonomics/src/next_command.rs` — new deterministic ranking/state/context types and pure regression tests.
- `crates/nexus-ui/src/pane.rs` — semantic trigger, stale/private gates, validity filtering, Right-Arrow feedback, future-provider debug preview.
- `crates/nexus-ui/src/workspace.rs` — settings toggle.
- `docs/ITERATION_71_LOCAL_CONTEXTUAL_NEXT_COMMAND_2026-08-08.md` — implementation/acceptance documentation.
- `scripts/check.sh` — iteration-71 validator wiring.
- `scripts/validate-iteration-70.py` — made prior metadata validation future-iteration safe.
- `scripts/validate-iteration-71.py` — dependency-free iteration-71 contracts.
- `MANIFEST.sha256` — regenerated after final report/packaging preparation.

## Architectural decisions

1. The native editor remains the only owner of command text. Next Command only produces an immutable `Suggestion` projection.
2. Local prediction is deterministic and local-first. No ONNX/generative model dependency is introduced because the supplied Warp research does not support that architecture for Next Command.
3. Exact transition frequency is process-memory behavior. Persistent deduplicated command history is only a conservative fallback, not a new behavioral-learning store.
4. Local/remote history is an explicit metadata dimension. Command text/cwd heuristics are not used to guess remote identity.
5. Private mode is an absolute boundary for every history-backed ghost path, not only the new predictor.
6. The future provider must reuse the existing `nexus-ai` privacy/transport boundary. Iteration 71 only prepares/logs a bounded preview.
7. Prediction context must never force full terminal transcript materialization.
8. Existing explicit completion behavior is preserved instead of adding a new completion request on every keystroke.
9. No change to iteration-59/69 rendering and snapshot-performance architecture is accepted as part of this feature.

## Checks

| Command / check | Result | Notes |
|---|---|---|
| `python3 scripts/static-validate.py` | PASSED | 423 files in the final candidate tree before manifest regeneration; workspace manifest `71d84d77ca9f`. |
| `python3 scripts/validate-iteration-58.py` | PASSED | Historical contracts. |
| `python3 scripts/validate-iteration-59.py` | PASSED | 12/12. |
| `python3 scripts/validate-iteration-60.py` | PASSED | 12/12. |
| `python3 scripts/validate-iteration-61.py` | PASSED | 10/10. |
| `python3 scripts/validate-iteration-62.py` | PASSED | 11/11. |
| `python3 scripts/validate-iteration-63.py` | PASSED | 11/11. |
| `python3 scripts/validate-iteration-64.py` | PASSED | 10/10. |
| `python3 scripts/validate-iteration-65.py` | PASSED | 10/10. |
| `python3 scripts/validate-iteration-66.py` | PASSED | 10/10. |
| `python3 scripts/validate-iteration-67.py` | PASSED | 10/10. |
| `python3 scripts/validate-iteration-68.py` | PASSED | 10/10. |
| `python3 scripts/validate-iteration-69.py` | PASSED | 10/10. |
| `python3 scripts/validate-iteration-70.py` | PASSED | 10/10. |
| `python3 scripts/validate-iteration-71.py` | PASSED | 13/13, including bounded transitions, thresholds, stale/private gates, Right Arrow insertion, provider-preview privacy and render invariants. |
| `python3 -m py_compile scripts/*.py` | PASSED | Generated cache removed afterwards. |
| `bash -n scripts/check.sh` | PASSED | Shell syntax. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | PASSED | Bash integration syntax. |
| `sha256sum -c MANIFEST.sha256` | PASSED | Final manifest is regenerated after the internal report and contains 422/422 repository files excluding the manifest itself. |
| `./scripts/check.sh` | FAILED / ENVIRONMENT | All dependency-free validators reached/passed; then line 19 failed with `cargo: command not found`, exit 127. |
| `cargo fmt --all -- --check` | NOT RUN | `cargo`/`rustfmt` unavailable on packaging host. |
| `cargo check --workspace --all-targets --all-features` | NOT RUN | Rust toolchain unavailable. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | NOT RUN | Rust/Clippy unavailable. |
| `cargo test --workspace --all-features` | NOT RUN | Rust toolchain unavailable. |
| `cargo build -p nexus-app --release` | NOT RUN | Rust toolchain unavailable. |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | NOT RUN | Rust/macOS GPUI runtime unavailable. |
| `RUST_LOG=nexus=info,nexus::next_command=debug cargo run -p nexus-app` | NOT RUN | Required for live hypothetical-provider logging acceptance on target Mac. |
| Zsh syntax/runtime verification | NOT RUN | `zsh` unavailable. |

## Exact target-Mac verification commands

Run from the unpacked iteration-71 repository:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

For the debug-only future-provider preview:

```bash
RUST_LOG=nexus=info,nexus::next_command=debug cargo run -p nexus-app
```

## Manual acceptance matrix

1. **Zero-state learning:** run `cargo check`, then `cargo test`; repeat the sequence. After another completed `cargo check`, the empty prompt should be eligible to show `cargo test` as faded ghost text once the local 2-observation / 0.25 gate is met.
2. **One observation:** with only one A → B observation, empty-prompt zero-state remains suppressed.
3. **Cached prefix:** after the completed A query has cached context, type a matching prefix of B. The lower 1-observation / 0.10 prefix gate may show the remaining suffix without a second transition DB query.
4. **Right Arrow:** pressing Right Arrow on the contextual ghost inserts the command into the editor only. Nothing executes until Enter.
5. **Mismatching typing/stale result:** type a prefix that no longer matches while a query is outstanding. The stale result must not overwrite the changed draft.
6. **Private:** enable Private. Contextual ghosts, ordinary history ghosts, transition queries and hypothetical provider previews must all remain absent. Disable Private and verify normal history behavior returns.
7. **Sensitive command:** commands rejected by history secret policy must not enter transition context or retained prediction feedback.
8. **Local vs SSH:** teach similar sequences locally and over SSH. Neither class may suggest commands learned only from the other class.
9. **Legacy SSH history:** existing DB entries carrying `ssh:<host-id>` session-template metadata should become remote-scoped after schema v4 migration rather than appearing in local suggestions.
10. **Feature toggle:** disable `Contextual next command`. Existing ordinary prefix-history ghost and explicit completion UI must continue to work, while contextual zero-state querying/state is disabled.
11. **Debug provider seam:** with `RUST_LOG=nexus=info,nexus::next_command=debug`, force a zero-state local-confidence miss. The log should contain a bounded/redacted `HYPOTHETICAL ONLY` payload and no network request should occur.
12. **Restart behavior:** after restart, persistent fallback may be less confident than the same-process exact cache; it must not turn a deduplicated command `repeated_count` into fictitious repeated A → B observations.
13. **Huge history:** repeat iteration-59 large-output/fast-scroll tests. No Next Command path may materialize full block output or change 24-line/256-item virtualization behavior.
14. **Animated Rich workload:** repeat iteration-69 Python/Rich progress animation. CPU/FPS/render cadence should remain effectively unchanged because prediction runs only on semantic block completion.
15. **Idle/low-volume server:** verify idle and low-volume CPU behavior remains at the iteration-69 baseline.
16. **Rapid typing/completion:** type quickly, use Tab/completion, IME/selection/paste states and foreground process input. No contextual query is allowed per keypress and ghost ownership must not interfere with existing editor/completion state.

## Known limitations

- Native Rust formatting, compilation, Clippy and tests are not proven on this packaging host.
- macOS GPUI/Metal ghost rendering and live Right-Arrow UX require target-Mac acceptance.
- There is intentionally no server AI Next Command implementation in iteration 71. The remote path is debug-preview only and cannot affect suggestions.
- A real future prefix-server fallback still needs explicit debounce/cancellation and provider policy; iteration 71 intentionally does not construct provider payloads on every keypress.
- Exact repeated transition sequences are RAM-only. After restart, the existing deduplicated history cache is intentionally conservative and may produce fewer zero-state suggestions.
- Legacy history rows that predate both `remote_context` and the `ssh:<host-id>` session-template marker cannot be reliably reconstructed as local vs remote.
- The ordinary completion engine is preserved as explicit completion UI rather than automatically queried as a new ghost source per keypress.
- No candidate is promoted to `/current` until native gates pass.

## Next iteration

If iteration 71 compiles and the local ghost behavior passes target-Mac acceptance, the next feature iteration should be driven by observed quality/latency telemetry rather than immediately adding server AI. Useful follow-up data are local hit rate, candidate rejection rate, zero-state/prefix acceptance rate and history-query latency. A future remote provider should be a separate gated iteration that reuses the already-prepared bounded context contract and adds cancellation/debounce without touching the terminal render path.

## Final packaging verification

- Result archive: `nexus-terminal-iteration-71-result.zip`.
- Result archive SHA-256: `9864c0f7006635eea45e3e32998139e8689fd9f97d1ae2f139cb3393e8f3a07b`.
- `unzip -t` passed with no compressed-data errors.
- Fresh extraction contains 423 repository files.
- Extracted `MANIFEST.sha256` verification passed 422/422 entries; the manifest itself is intentionally excluded from its own list.
- Freshly extracted file tree matches the iteration-71 candidate exactly by relative path and SHA-256.
- Forbidden packaging residue check found no `target`, `build`, `dist`, `node_modules`, `__pycache__`, `.pyc` or `.log` content.
- `/workspace/projects/nexus-terminal/current` was intentionally not updated because native Rust/macOS gates remain unverified on this host.
