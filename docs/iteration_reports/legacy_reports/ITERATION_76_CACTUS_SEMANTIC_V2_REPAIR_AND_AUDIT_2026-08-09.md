# Iteration 76 — Cactus semantic-v2 repair and audit

Iteration 76 is a repair/hardening pass over iteration 75. Its source of truth is the full iteration-75 result archive plus the target-Mac `it75run.md` output. The scope is deliberately limited to: repair all compile/check/clippy/test blockers exposed by that run, then re-audit the Cactus/Needle DevOps semantic-v2 implementation against `docs/NEXUS_CACTUS_DEVOPS_SEMANTIC_ENGINE_V2_TZ.md` without disturbing unrelated terminal rendering behavior.

## Native failure repair

The Rust 1.97.1 compile failure came from using `u64::from(u8)` inside a `const fn` even though this hash helper is runtime-only. The helper is no longer const. The Clippy inventory from `it75run.md` is repaired in the affected terminal, history, intelligence, picker and AI crates using checked conversions, merged conditions, bounded/private enum indirection where appropriate, explicit must-use contracts and modern let-else/Option forms. The public `ProjectionEvent` shape is intentionally preserved; its size lint is narrowly documented rather than introducing a breaking public type change solely for lint size.

## Semantic-v2 audit findings and fixes

### Bounded inference ownership

Iteration 75 still used an unbounded Flume request queue and relied on draining stale generations before inference. That did not satisfy the original "one inference + one latest pending" invariant under sustained input. Iteration 76 uses one bounded wake token and one replaceable latest-job slot. Replaced pending jobs receive a stale result, GPUI never blocks waiting for queue capacity, and Cactus still executes at most one native inference at a time.

### Router is not an authority boundary

Iteration 75's entity rescue still required a minimum learned-family probability. This meant an unseen language could be rejected before Needle even when the query contained an unambiguous language-neutral technical entity. Iteration 76 removes that coupling for strong anchors: integers, HostLike values, URLs and dimensions can rescue compatible semantic actions. The rescue is still typed and bounded; for example a bare integer cannot satisfy the SSH HostLike contract.

An `other` result remains a real abstention signal for open-ended text. It is bypassed only for strong typed entities, not merely because a product token such as `docker` appears in a question. This preserves the desired behavior for `why is docker slow` while allowing unfamiliar-language queries containing concrete port/host/URL targets to reach a safe semantic neighborhood.

### Runtime no longer stores language keyword metadata

`keywords_en`, `keywords_ru`, `examples_en` and `examples_ru` remain in historical TOML/training material where useful for migration and corpus construction, but are no longer fields of the Rust `CommandRecipe`. Runtime routing therefore cannot silently fall back to those language lists without an explicit future schema/code change.

### Router training now matches the design

The shipped family router is now trained as a dependency-free multinomial logistic linear classifier over hashed Unicode char/token features instead of a perceptron whose scores were post-hoc sharpened. The runtime consumes those logits directly.

Generated evaluation now holds out whole source templates before augmentation, preventing punctuation/capitalization variants of one phrase from leaking across train and eval. Training-only hard-confusion paraphrases cover process-inspect/process-control, filesystem inspection and open-ended Docker questions. The generated holdout achieves top-3 family recall above the release tooling gate while the reviewed command-tip regression corpus remains exact-action focused.

### Ontology and renderer integrity

The catalog now validates that every `confusable_with` id exists, no action lists itself as confusable, and no two renderer selectors can overlap for the same platform/shell. This keeps the semantic ontology reviewable and makes the late platform renderer deterministic as the catalog expands.

## Preserved architecture

The iteration does not change the core authority model:

- shell/completion/history ghost own their existing precedence;
- Cactus remains local-only and gets a bounded semantic tool set, not terminal history/output/secrets;
- `nexus_no_match` remains the explicit constrained abstention path;
- Needle selects a semantic action and arguments, never authoritative shell text;
- arguments must be typed and grounded in the input unless Nexus supplies a deterministic safe default;
- application confidence/risk gates remain separate from Cactus raw confidence;
- OS/shell/dependency selection happens through the deterministic renderer after semantic selection;
- Tab inserts the tip, Escape dismisses it for the current input generation, Enter remains the execution action;
- iteration-59 virtualization/direct-render and iteration-69 repaint-coalescing contracts are untouched.

## Remaining model-quality gate

The checked-in Needle training export is still seed data, not a production fine-tuned CQ4. A real DevOps Needle promotion still requires a larger reviewed action/argument corpus, upstream fine-tuning, CQ4 conversion, pinned hash/revision and target-device end-to-end precision/latency/RSS evaluation. Likewise `confidence-v1.json` remains a conservative application gate until real held-out Needle traces are available for statistical calibration.
