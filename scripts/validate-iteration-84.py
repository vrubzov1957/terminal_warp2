#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 84."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FAILURES: list[str] = []
PASSED = 0


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def check(name: str, condition: bool, detail: str = "") -> None:
    global PASSED
    if condition:
        PASSED += 1
        print(f"PASS: {name}" + (f" — {detail}" if detail else ""))
    else:
        FAILURES.append(name + (f": {detail}" if detail else ""))
        print(f"FAIL: {name}" + (f" — {detail}" if detail else ""))


ai = read("crates/nexus-ai/src/lib.rs")
pane = read("crates/nexus-ui/src/pane.rs")
worker = read("crates/nexus-local-intent/src/worker.rs")
retrieve = read("crates/nexus-local-intent/src/retrieve.rs")
main = read("crates/nexus-app/src/main.rs")
run_dev = read("scripts/run-dev.sh")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))

check(
    "Cactus online fallback keeps a bounded structured command output budget",
    "max_output_tokens.clamp(512, 1_024)" in ai
    or "max_output_tokens.clamp(128, 256)" in ai,
)
check(
    "fallback separates response-header/TTFB and body deadlines with practical bounds",
    "connect_timeout_ms.clamp(5_000, 10_000)" in ai
    and "request_timeout_ms.clamp(10_000, 20_000)" in ai
    and "provider response headers timed out before the configured TTFB deadline" in ai,
)
check(
    "OpenRouter strict command fallback requires structured-output parameter support",
    'body["provider"] = json!({"require_parameters": true})' in ai
    and '"type": "json_schema"' in ai,
)
check(
    "OpenRouter Cactus fallback disables reasoning so command content owns the output budget",
    'body["reasoning"] = json!({"enabled": false})' in ai
    and "reasoning_enabled = ?reasoning_enabled" in ai,
)
check(
    "provider request diagnostics expose format, routing, token budget and deadline semantics",
    "response_format_type" in ai
    and "require_parameters" in ai
    and "max_output_tokens = config.max_output_tokens" in ai
    and "response_header_timeout_ms" in ai
    and "response_body_timeout_ms" in ai,
)
check(
    "non-stream provider response diagnostics expose finish/content/reasoning shape",
    "AI provider non-stream response shape decoded" in ai
    and "finish_reason" in ai
    and "native_finish_reason" in ai
    and "content_kind" in ai
    and "content_bytes" in ai
    and "reasoning_tokens" in ai
    and "completion_tokens" in ai,
)
check(
    "trace mode records a bounded raw provider body without authorization headers",
    'target: "nexus::ai_payload"' in ai
    and "bounded_json_for_log(&value, 16 * 1024)" in ai
    and "authorization headers are intentionally omitted" in ai,
)
check(
    "non-success and malformed provider bodies remain bounded and visible in trace mode",
    "AI provider non-success response body; bounded diagnostic payload" in ai
    and "AI provider malformed non-stream response body; bounded diagnostic payload" in ai
    and "bounded_bytes_for_log" in ai,
)
check(
    "structured no-content responses fail with a causal diagnostic instead of silent completion",
    "structured AI response contained no assistant command payload" in ai
    and "return Err(AiError::MalformedResponse(detail));" in ai
    and "hit its output-token limit" in ai,
)
check(
    "non-stream compatible extraction accepts text strings and text-part arrays",
    "fn extract_text_value" in ai
    and "Value::Array(parts)" in ai
    and "openai_compatible_non_stream_content_array_is_normalized" in ai,
)
check(
    "one-command parser reports exact contract failures to the Cactus UI pipeline",
    "pub enum CommandSuggestionParseError" in ai
    and "parse_command_suggestion_json_result" in ai
    and "parse_error = %error" in pane,
)
check(
    "Cactus UI logs TextDelta accumulation and correlates provider completion by turn",
    "Cactus online fallback received assistant content chunk" in pane
    and "accumulated_response_bytes" in pane
    and "Cactus online fallback provider completed" in pane
    and ("cactus-online-v3" in pane or "cactus-online-v4" in pane),
)
check(
    "local semantic pipeline logs exact request only at debug trace and safe routing summary at info",
    "Cactus command-tip request entered local semantic routing" in worker
    and "request_text = %request.text" in worker
    and "no local command recipes survived learned routing/entity/context filters" in worker,
)
check(
    "explicit local abstention branches emit stable diagnostic reason codes",
    all(reason in retrieve for reason in (
        'abstain_reason = "tip_gate_hard_reject"',
        'abstain_reason = "no_technical_semantic_signal"',
        'abstain_reason = "required_entity_missing"',
        'abstain_reason = "entity_or_runtime_precondition"',
    )),
)
check(
    "AI trace mode enables payload/debug targets and source/thread correlation",
    "nexus::ai_payload=debug" in run_dev
    and "verbose Cactus/LLM pipeline trace enabled" in run_dev
    and "with_file(true)" in main
    and "with_line_number(true)" in main
    and ("with_thread_names(true)" in main or "Thread-name formatting pads" in main),
)
check(
    "iteration-84 validator is wired before native Cargo gates",
    "python3 scripts/validate-iteration-84.py" in check_sh
    and check_sh.find("validate-iteration-84.py") < check_sh.find("cargo fmt --all"),
)
check(
    "iteration-84 metadata and repository docs are registered",
    project.get("iteration", 0) >= 84
    and (
        project.get("candidate_path", "").endswith("iteration-84-work")
        or project.get("iteration", 0) > 84
    )
    and (
        ("iteration-83-result.zip" in project.get("source", "") and "it83run.md" in project.get("source", ""))
        or project.get("iteration", 0) > 84
    )
    and (ROOT / "docs/ITERATION_84_CACTUS_PROVIDER_RESPONSE_DIAGNOSTICS_2026-08-10.md").is_file()
    and (ROOT / "docs/iteration_reports/nexus-terminal-iteration-84-report.md").is_file(),
)

if FAILURES:
    print(f"\nIteration 84 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    raise SystemExit(1)
print(f"\nIteration 84 validation passed: {PASSED}/{PASSED}")
