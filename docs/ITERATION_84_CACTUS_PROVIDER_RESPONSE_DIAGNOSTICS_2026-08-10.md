# Iteration 84 — Cactus / provider response diagnostics

**Date:** 2026-08-10  
**Input evidence:** target-Mac `it83run.md` produced from iteration 83.

## What the target log proves

The application starts and the explicit Cactus escalation path is active. For several `Ctrl+Y` requests the local semantic route returns `NoRecipeCandidates`, the selected OpenRouter profile has a credential, the request is sent to `/chat/completions`, and OpenRouter returns HTTP `200 OK` with a non-empty JSON body of roughly 2 KiB. Despite that, the old provider normalizer emits no `TextDelta`, so the pane accumulator finishes with `response_bytes=0` and the command parser has nothing to parse.

The same log repeatedly reports `output_tokens=128`, exactly matching the old hard cap. One request also fails before response headers under the old five-second header deadline. The old diagnostics do not expose `finish_reason`, `message.content`, reasoning-token accounting, resolved model, choice errors, or a bounded raw response body, so the exact 200-response shape cannot be reconstructed after the fact.

## Repair

1. The one-command OpenRouter fallback now explicitly disables reasoning. This path needs a short runnable command, not model reasoning text; hidden reasoning must not consume the command budget.
2. The specialized fallback output budget is still bounded but is widened to 512–1024 tokens instead of being truncated to 128.
3. OpenRouter strict structured output keeps JSON Schema and adds `provider.require_parameters=true`, preventing a route that silently ignores the required structured-output parameter.
4. Response-header/TTFB and body deadlines are named and logged accurately. The specialized fallback allows up to 10 s for response headers and 20 s for the bounded body.
5. A non-stream response now logs, with one `turn_id`, the resolved model, number of choices, finish/native-finish reason, content kind/bytes, reasoning bytes/details, completion tokens, reasoning tokens and provider choice error.
6. In `run-ai-trace`, the provider JSON body and bounded raw response JSON are emitted on the dedicated payload debug target. Authorization/API-key values are never logged.
7. Structured responses with no assistant content are no longer treated as a successful empty completion. They fail with a causal diagnostic such as token-limit exhaustion or missing/null content.
8. OpenAI-compatible non-stream `message.content` accepts either a normal string or an array of text parts before the strict command parser runs.
9. The strict command parser exposes an explicit parse error category (invalid JSON, extra fields, missing/non-string/empty command, multiline command, excessive length), and the pane logs that reason.
10. The local Cactus side now logs the request entry at debug and stable reason codes for explicit semantic abstention branches, while normal INFO logs remain free of the raw user request text.

## Diagnostic sequence to expect

For one explicit request, `just run-ai-trace` should make the lifecycle reconstructable by `generation` + `turn_id`:

`editor request → local semantic routing → local abstain or Needle inference → online fallback preparation → credential resolution → exact provider JSON body → HTTP send → response headers → bounded response body → response-shape diagnostics → extracted assistant content → strict command parse → UI Ready/Failed`.

If the request still fails, the next log should identify whether the cause is local routing, missing credential/config, TTFB timeout, body timeout, HTTP status, provider-side choice error, null/missing content, token exhaustion, malformed JSON or command-contract rejection.

## Safety / scope

- Automatic tips still never invoke the network fallback; escalation is explicit `Ctrl+Y` only.
- The generated command is inserted as a tip and is never auto-executed.
- Raw request/response diagnostics are debug-only and bounded. API credentials remain omitted.
- No provider/model failover is added.
- No change is made to the transitive `block` / `proc-macro-error2` future-compatibility debt.
