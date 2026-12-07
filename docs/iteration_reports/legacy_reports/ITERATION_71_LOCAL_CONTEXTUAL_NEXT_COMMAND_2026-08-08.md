# Iteration 71: local contextual Next Command

## Scope

Iteration 71 implements the local portion of `nexus-terminal-next-command-warp-research-and-tz.md` on top of the exact iteration-70 candidate. The feature extends the existing non-executing ghost-text suggestion path. It does not add ONNX, a local generative model, a cloud dependency or a second command editor.

The supplied research identified Warp's transferable client pattern as a layered predictor: bounded historical command transitions first, existing history/completion sources second, and an optional remote AI fallback only when local confidence is insufficient. This iteration deliberately stops before the remote provider. It builds a bounded/redacted preview of the future provider context and emits that preview only at the explicit `nexus::next_command=debug` tracing target. No request is sent and the preview never affects the suggestion shown to the user.

## Local prediction pipeline

A prediction is triggered only from the semantic block-history refresh after a completed user block has final metadata and the pane has returned to `NativePrompt`. It is not triggered from PTY byte/output callbacks or GPUI paint.

Eligibility requires:

- autosuggestions and contextual Next Command enabled;
- history enabled;
- completed user-origin block in the current session;
- normal, non-private history mode;
- command accepted by the existing history secret/control policy;
- shell integration present;
- no active foreground block;
- empty draft with no selection, IME composition, paste state or password-like input.

The history service reads at most 25 contextual transitions. The anchor has the same normalized command, shell family, local/remote class and compatible success/failure class. Context score then prefers current session/tab lineage, project workspace/session template, cwd, git root/branch and recency. Every transition stays inside one session/tab lineage and includes at most two preceding commands plus the observed next command.

Exact command invocations are retained in a bounded process-memory transition cache so repeated `A -> B` sequences are not destroyed by the existing persistent history deduplication policy. After restart, the predictor can conservatively fall back to the existing bounded persistent hot history. No new behavioral-learning table or new behavioral database is introduced.

## Ranking and thresholds

`nexus-ergonomics::next_command` owns the pure local ranking/state layer.

Initial thresholds intentionally match the researched Warp behavior:

- maximum transition examples: 25;
- zero-state minimum observations: 2;
- zero-state minimum dominant probability: 0.25;
- prefix minimum observations: 1;
- prefix minimum probability: 0.10;
- at most five ranked contextual candidates are passed through existing command-validity caches.

The scorer aggregates identical observed next commands and ranks by weighted contextual relevance, observation count and recency with a stable command tie-break. Suggestions containing controls, newlines, oversized content or incomplete shell syntax are rejected.

Known missing, non-executable and permission-denied commands are rejected through the existing completion/catalog validity path. Unknown/dynamic/loading states fail open because this validation is a quality filter, not a security boundary.

## Cached prefix behavior

The zero-state transition context is cached in `ErgonomicsController`. Typing a matching prefix filters that in-memory context synchronously, using the lower prefix threshold, without another SQLite query, output scan, network request or model inference. The existing completion engine remains an explicit completion/overlay source rather than being scheduled on every ghost-text keystroke; this deliberately avoids adding per-keypress worker traffic to the current hot typing path.

The source precedence remains:

1. retained/contextual Next Command continuation;
2. existing local history suggestion;
3. existing completion UI behavior.

The existing deterministic completion actions are not replaced.

## Ghost UX and acceptance

A contextual candidate is projected into the existing `Suggestion` type. The renderer remains unaware of prediction/history internals.

The empty composer can therefore display the entire predicted command as faint ghost text without changing composer height. As the user types a matching prefix only the remainder stays visible.

Right Arrow uses the existing `AcceptSuggestionRight` action and inserts the candidate into the draft. It does not submit it. A separate Enter is still required to execute the command.

Prediction state is invalidated when a pending request's draft changes, when the session identity changes, when prompt ownership is lost, on command submission and on Private-mode changes. Async history results are applied only to their matching generation and completed block.

## Privacy

Private submissions never enter Nexus history, the exact transition cache or shell history. Enabling Private immediately clears contextual prediction state and prior Next Command feedback. Sensitive commands are excluded by the existing history redactor/policy before they can enter the transition cache.

Local and remote histories are kept separate. Contextual transition matching hard-separates the `remote_context` class and keeps subsequent/preceding commands in the same session/tab lineage. Schema v4 also backfills legacy Nexus SSH rows whose existing session template is namespaced as `ssh:<host-id>`, so the newly introduced `remote_context` default cannot silently reclassify known old SSH history as local. Rows that predate both pieces of metadata cannot be reconstructed and remain a legacy-data limitation.

Private mode also disables the pre-existing ordinary history ghost source, not only the new contextual predictor. This prevents a second history-based suggestion path from surfacing normal history while the tab is incognito.

Normal tracing events never log command text. Command/output material appears only in the explicit debug-only hypothetical provider preview and passes the existing `nexus-ai` redaction/bounding helper.

## Future remote-provider preview

When the local zero-state predictor has insufficient confidence, Nexus constructs the context that a future provider adapter would receive, but only logs it at debug level.

The preview is emitted only when the zero-state local branch has insufficient confidence. Iteration 71 intentionally does not rebuild/log the provider payload on every typed prefix, because a real prefix-provider path needs its own debounce/cancellation policy and must not add work to the hot editor path before a server feature exists. The cached local prefix branch remains fully functional.

The preview contains:

- maximum five recent completed user blocks from the same relevant session/context;
- bounded top/bottom output excerpts, 100 retained head lines and 200 retained tail lines maximum before byte bounding;
- maximum 25 historical transition examples with maximum two previous commands each;
- current completed-block command/output/exit/cwd/git/shell/local-or-remote metadata;
- OS/distribution/shell context;
- current prefix;
- bounded previous prediction feedback;
- an explicit rejected-suggestions field reserved for a future provider flow.

Output excerpts never call `BlockRecord::plain_output()` and therefore cannot materialize an enormous virtual transcript. Per-block output and history-command budgets are derived from the existing `AiConfig::max_context_bytes`. Commands/feedback are redacted/bounded before the debug preview. Internal remote host/session-template identifiers are removed from server-eligible historical examples; raw hostname/username is not added.

The log message explicitly states `HYPOTHETICAL ONLY` and `no network request was made`. The draft prefix, current command, recent commands, feedback and output excerpts are bounded/redacted before that debug object is emitted. There is no Next Command call into an AI provider or HTTP transport in iteration 71.

## Feedback

The exact transition sequence cache is also process-memory only. Repeated current-process A → B observations therefore preserve their real frequency. The persistent hot history is deduplicated by design, so a row loaded after restart is conservatively counted as one transition observation rather than treating its command-level `repeated_count` as proof that the same A → B pair repeated. This avoids false confidence without introducing a new behavioral-learning database.

The controller retains only bounded in-process feedback about the currently shown contextual prediction:

- predicted command;
- source;
- confidence/observation count;
- whether the ghost was accepted into the draft;
- actual subsequently submitted command.

Private or history-sensitive submissions clear that feedback instead of retaining command content.

## Settings

`AutosuggestionsConfig` gains `contextual_next_command`, default `true`. The Ergonomics settings page exposes a separate `Contextual next command` toggle and states that this iteration is local-only and uses no server AI.

## Performance invariants

This feature is a semantic side service and does not modify the terminal rendering path.

The following existing invariants remain release gates:

- 24-line virtual output chunks;
- 256-item bounded viewport/render cache;
- GPUI `ListState` as the timeline scroll model;
- display-first direct terminal renderer;
- no full-transcript materialization for prediction context;
- iteration-69 ordered snapshot merge and no-op repaint coalescing;
- no prediction SQL/network/model work in paint/prepaint;
- no per-keystroke transition DB query;
- no new timer or terminal snapshot throttle.

## Manual acceptance on target Mac

1. Execute `cargo check`, `cargo test`, then repeat that pair twice. After the next completed `cargo check`, an empty prompt should show `cargo test` as faint ghost text once two historical `cargo check -> cargo test` observations exist.
2. With only one matching historical transition, zero-state should remain empty. Typing a matching prefix should be eligible under the lower prefix threshold and reuse the cached context.
3. Press Right Arrow on a contextual ghost. Text is inserted into the composer and is not executed until Enter.
4. Type a mismatching prefix. The stale ghost must disappear; no asynchronous result may overwrite the changed draft.
5. Toggle Private on. No contextual prediction/history query/provider preview from a private completed command may appear, a previous normal ghost must be cleared, and ordinary history-based ghost suggestions must also remain suppressed until Private is disabled.
6. Run the same command patterns locally and over SSH. A local transition must not become an SSH suggestion and vice versa.
7. Run with `RUST_LOG=nexus=info,nexus::next_command=debug` and force a low-confidence completion. The console should show a bounded/redacted `HYPOTHETICAL ONLY` provider preview while network traffic remains unchanged.
8. Disable `Contextual next command`. Ordinary prefix history ghosts and explicit completion behavior must keep working, while zero-state contextual state/querying remains disabled.
9. Restart the app after learning a repeated sequence. The persistent fallback may be less confident than the same-process exact cache, but it must never inflate a deduplicated command row into fictitious repeated A → B observations.
10. Repeat iteration-59 huge-scroll, iteration-69 Python/Rich animation, idle and low-volume server fixtures with contextual Next Command on and off. Render/FPS behavior must remain effectively unchanged outside the brief semantic completion query.

## Native verification commands

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
RUST_LOG=nexus=info,nexus::next_command=debug cargo run -p nexus-app
```

The packaging environment does not provide Rust/Zsh or a macOS GPUI runtime, so these native gates remain target-Mac work before candidate promotion.
