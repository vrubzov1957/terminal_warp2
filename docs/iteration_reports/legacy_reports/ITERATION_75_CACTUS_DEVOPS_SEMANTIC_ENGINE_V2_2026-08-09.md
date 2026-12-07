# Iteration 75 — Cactus/Needle DevOps Semantic Command Engine v2

**Date:** 2026-08-09  
**Source baseline:** iteration 74, explicitly reported working on the target Mac  
**Specification:** `docs/NEXUS_CACTUS_DEVOPS_SEMANTIC_ENGINE_V2_TZ.md`

## Outcome

Iteration 75 replaces the command-tip lexical keyword router with a layered semantic pipeline. Human-language keyword lists are no longer an authority in production candidate selection. Deterministic code owns structural shell exclusion, technical entities, runtime/platform possibility, typed argument grounding, risk and rendering; learned components own semantic family routing and Needle owns final action selection inside a bounded neighborhood.

The runtime path is now:

```text
existing shell/completion/ghost authority
→ structural natural-language eligibility
→ language-neutral technical entities
→ runtime/platform/dependency possibility mask
→ tiny learned multilingual family router
→ bounded semantic actions (+ nexus_no_match)
→ one Cactus/Needle function-call inference
→ semantic/argument grounding validation
→ application confidence/risk gate
→ deterministic OS/shell renderer
→ non-executing command tip
```

## Important behavioral correction

A bare integer such as `8080` is never a host-like entity. `remote.ssh_connect` requires a host-like anchor, while port inspection requires an integer anchor. Therefore a request such as `кто занимает порт 8080` cannot place SSH in the Cactus candidate neighborhood, independently of Russian/English wording.

Dotted numeric host forms such as `8.8.8` remain host-like so the iteration-73 ping use case continues to work without requiring a strict IPv4 address.

## Learned family router

A dependency-free release tool trains a compact hashed Unicode character 3–5-gram + token linear classifier. It is not a second LLM and does not choose commands. It only ranks coarse intent families such as `network.inspect`, `remote.ssh`, `process.inspect`, `docker`, `git`, `logs` and `other`.

The checked-in router artifact is loaded in Rust through a bounded binary format. English, Russian and a multilingual slice are represented as training/evaluation data rather than production rule branches. Adding a human language therefore changes data/evaluation, not the runtime action ontology.

The old per-language `keywords_en` / `keywords_ru` fields remain in the historical TOML entries only for migration/readability; the v2 runtime retriever does not consume them.

## Cactus/Needle contract

Needle still receives no terminal history, PTY output, secrets, filesystem authority or platform command templates. It receives the raw user query and at most eight compatible semantic action schemas. `nexus_no_match` is always added as an internal function so `force_tools=true` no longer means “choose a shell action even when none fits”.

Cactus Tool RAG is wired as an experimental hidden option (`tool_rag_top_k`, default `0`, maximum `4`). The production default remains Nexus semantic routing followed by one Needle inference until a target-device eval proves Tool RAG improves precision.

Cloud handoff stays disabled.

## Semantic validation and no-hallucination boundary

After Needle chooses an action, Nexus validates:

- the action was actually in the bounded candidate set;
- required typed arguments and ranges;
- entity/action compatibility;
- argument grounding in the user draft;
- process-control action agreement with the learned primary semantic family;
- application-level confidence threshold for the action risk class;
- platform/shell renderer and dependency availability;
- final command length/control-character/escaping constraints.

Optional deterministic defaults remain application-owned (for example deriving `.mp4` / `.mp3` output from a grounded input path). Needle cannot invent an SSH host, PID, URL, path or other authoritative target merely because its raw confidence is high.

## Application-level confidence

The Cactus `confidence` field is retained as one feature, not treated as correctness probability. A small post-hoc calibrator combines router probability/margin, family agreement, required-slot coverage, grounding and Needle confidence. Risk classes have separate display thresholds.

The checked-in initial calibrator is deliberately conservative and is replaceable by `tools/intent-training/calibrate.py` once real target-Mac Needle eval observations are available. It must not be described as statistically calibrated on production traffic yet.

## DevOps ontology expansion

The first-party catalog grows from 26 to at least 37 semantic recipes, adding safe/read-oriented DevOps coverage such as network interfaces/routes, memory/process inspection, free-space/tail, Git branch, Docker inspect, system logs and service status/logs where platform renderers are actually available.

Mutating Docker/service actions were intentionally not introduced in this iteration. The base Needle is not yet action-fine-tuned for those confusable side-effect pairs, and precision is preferred over coverage.

## Offline training/eval tooling

`tools/intent-training/` contains stdlib-only developer/release tooling for:

- multilingual family dataset construction;
- family-router training;
- read-only router regression evaluation;
- safe Needle dataset export scaffolding;
- application confidence calibration.

Python is not a shipped runtime dependency.

The current family corpus contains 2,454 training rows plus held-out English/Russian/multilingual slices. A reviewed end-to-end regression corpus covers port-inspection vs SSH, port-close, ping, SSH, process inspection/control, file/text search, Git, Docker, media and no-match questions.

The Needle exporter intentionally **does not fabricate final actions from family labels**. It exports reviewed exact action + typed-argument labels from the end-to-end regression corpus (plus safe `nexus_no_match` negatives), producing a seed upstream-compatible fine-tune corpus. This seed is not large enough to justify replacing the pinned production CQ4 model; the 8k–15k reviewed-action target, upstream fine-tune/conversion, hash lock update and target-Mac eval remain model-promotion gates.

## Performance constraints

The v2 router/entity/validation path is designed to add sub-millisecond work relative to the dominant Cactus call. It does not add a second sequential Needle pass. The measured iteration-74 Cactus warm range (approximately 123–205 ms in the supplied log) is treated as the practical baseline; the display deadline remains bounded.

Iteration-59 terminal chunk/cache/direct-render ownership and iteration-69 repaint coalescing are not changed.

## Validation strategy

Iteration 75 adds a dependency-free validator and a read-only router evaluator. Native Rust checks remain mandatory on a Rust/macOS-capable environment:

```text
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

A target-Mac real Cactus eval remains required before promoting a fine-tuned Needle or changing the Tool RAG default.
