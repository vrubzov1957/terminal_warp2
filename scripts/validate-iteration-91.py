#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 91."""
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


syntax = read("crates/nexus-intelligence/src/syntax.rs")
ergo = read("crates/nexus-ergonomics/src/lib.rs")
pane = read("crates/nexus-ui/src/pane.rs")
app = read("crates/nexus-app/src/main.rs")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))
doc = read("docs/ITERATION_91_SEMANTIC_COMPOSER_HIGHLIGHTING_2026-08-11.md")
research = read("docs/NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md")

check(
    "shell command segmentation is shared instead of introducing a UI tokenizer",
    "pub struct CommandSegment" in syntax
    and "pub fn command_segments" in syntax
    and "command_segments(buffer)" in syntax
    and "command_segments_keep_wrappers_and_arguments_in_one_invocation" in syntax,
)
check(
    "command validity has an explicit prefix state",
    "KnownPrefix" in ergo
    and "sorted_catalog_has_prefix" in ergo
    and "partition_point" in ergo
    and "At least one command in the current environment matches this prefix" in ergo,
)
command_body_start = ergo.index("pub fn command_decorations_for_environment")
command_body_end = ergo.index("pub fn semantic_decorations_for_environment", command_body_start)
command_body = ergo[command_body_start:command_body_end]
check(
    "semantic command lookup performs no process spawn or PATH directory scan per keypress",
    "Command::new" not in command_body
    and "read_dir" not in command_body
    and "which" not in command_body
    and "command -v" not in command_body,
)
check(
    "semantic model is generation and source-text bound",
    "pub struct SemanticDecorationSnapshot" in ergo
    and "pub generation: u64" in ergo
    and "pub text: Arc<str>" in ergo
    and "pub spans: Vec<InputSemanticSpan>" in ergo
    and "snapshot.generation != generation || snapshot.text.as_ref() != text" in pane,
)
check(
    "required semantic roles are explicit domain data",
    all(
        marker in ergo
        for marker in (
            "CommandExact",
            "CommandPrefix",
            "CommandMissing",
            "Subcommand",
            "PlainText",
            "ExistingPath",
        )
    ),
)
check(
    "subcommands reuse completion specs and uv run is in the corpus",
    'spec("uv", &["run"], &["--help", "--version"])' in ergo
    and "self.specs.iter().find" in ergo
    and "candidate.starts_with(argument_text)" in ergo
    and "command_is_resolved" in ergo,
)
check(
    "acceptance contract has Rust model tests",
    "command_validity_distinguishes_exact_prefix_and_missing_without_process_spawn" in ergo
    and "semantic_snapshot_matches_uv_acceptance_contract" in ergo
    and 'semantic.contains(&("uv", InputSemanticKind::CommandExact))' in ergo
    and 'semantic.contains(&("run", InputSemanticKind::Subcommand))' in ergo
    and 'semantic.contains(&("--modes", InputSemanticKind::PlainText))' in ergo,
)
check(
    "remote unresolved commands fail neutral rather than false red",
    "unknown_remote_command_is_neutral_instead_of_false_missing" in ergo
    and '"Remote command catalog unavailable"' in ergo
    and "CommandValidityState::Dynamic | CommandValidityState::Unknown => return None" in ergo,
)
check(
    "path validation merges only current positive path truth and direct command paths",
    "PathValidationState::ExistingExecutable => Some(InputSemanticKind::CommandExact)" in pane
    and "PathValidationState::NotFound => Some(InputSemanticKind::CommandMissing)" in pane
    and "InputSemanticKind::ExistingPath" in pane
    and "direct_command_path_uses_path_truth_for_command_color" in pane,
)
request_start = pane.index("fn request_path_validation")
request_end = pane.index("fn prefetch_shell_history", request_start)
request_body = pane[request_start:request_end]
refresh_call = (
    "self.refresh_editor_semantics(window, cx);"
    if "self.refresh_editor_semantics(window, cx);" in request_body
    else "self.refresh_editor_semantics(cx);"
)
check(
    "command semantics repaint immediately while path validation remains async",
    refresh_call in request_body
    and request_body.index(refresh_call)
    < request_body.index("let cancellation = CancellationToken::new();")
    and "generation == this.controller.editor_generation" in request_body,
)
check(
    "renderer adapter keeps exact-leaf safety or supersedes it with direct byte ranges",
    (
        "semantic_shell_highlight_query" in pane
        and 'for node in ["word", "raw_string", "string"]' in pane
        and "#eq? @" in pane
        and 'query.push_str("\\n((_")' not in pane
        and "semantic_shell_query_never_uses_wildcard_capture" in pane
    )
    or (
        "set_custom_highlights(highlights, cx)" in pane
        and "semantic_shell_highlight_query" not in pane
        and "semantic_input_ranges_preserve_same_literal_at_distinct_positions" in pane
    ),
)
check(
    "palette maps Nexus semantic roles to green red turquoise pale-green and neutral",
    '("variable.special", "#5ee561")' in app
    and '("constant.special", "#f05f68")' in app
    and '("function", "#17e1dc")' in app
    and '("string.special", "#7bad9b")' in app
    and '("variable", "#d7dde4")' in app,
)
check(
    "InputState remains sole draft owner and ghost/Cactus stay separate",
    "Input::new(&self.composer)" in pane
    and "let inline_ghost" in pane
    and "let command_tip" in pane
    and "let cactus_tip" in pane
    and "semantic_snapshot" in pane
    and ("semantic_shell_tokens" in pane or "set_custom_highlights(highlights, cx)" in pane),
)
check(
    "next-command validation does not treat a mere prefix as executable",
    "CommandValidityState::KnownPrefix" in pane
    and pane.index("CommandValidityState::KnownPrefix", pane.index("fn next_command_candidate_is_valid"))
    < pane.index("fn log_next_command_remote_preview"),
)
check(
    "iteration 91 validator is wired before Cargo gates",
    "python3 scripts/validate-iteration-91.py" in check_sh
    and check_sh.index("python3 scripts/validate-iteration-91.py") < check_sh.index("cargo fmt"),
)
check(
    "implementation documentation records the pinned renderer limitation",
    "Known renderer limitation" in doc
    and "same literal string" in doc
    and "`InputState` remains the only draft owner" in doc
    and "REPORT ONLY" in research,
)
check(
    "iteration metadata preserves iteration-91 semantic lineage",
    project.get("iteration", 0) >= 91
    and (
        "nexus-terminal-iteration-90-result.zip" in project.get("source", "")
        or "nexus-terminal-iteration-91-result.zip" in project.get("source", "")
        or "nexus-terminal-iteration-92-result" in project.get("source", "")
        or "nexus-terminal-iteration-93-result.zip" in project.get("source", "")
        or "nexus-terminal-iteration-94-result.zip" in project.get("source", "")
        or "archive_v95.zip" in project.get("source", "")
        or "archive_v98.zip" in project.get("source", "")
        or "archive_v99.zip" in project.get("source", "")
        or "nexus-terminal-iteration-101-result.zip" in project.get("source", "")
        or "nexus-terminal-iteration-102-result.zip" in project.get("source", "")
        or "nexus-terminal-iteration-104-result.zip" in project.get("source", "")
    )
    and (
        "nexus-terminal-semantic-input-highlighting-research-tz.md" in project.get("source", "")
        or "NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md" in project.get("source", "")
    )
    and (
        "iteration-91" in project.get("candidate_path", "")
        or "iteration-92" in project.get("candidate_path", "")
        or "iteration-93" in project.get("candidate_path", "")
        or "iteration-94" in project.get("candidate_path", "")
        or "iteration-95" in project.get("candidate_path", "")
        or "iteration-96" in project.get("candidate_path", "")
        or "iteration-97" in project.get("candidate_path", "")
        or "iteration-98" in project.get("candidate_path", "")
        or "iteration-99" in project.get("candidate_path", "")
        or project.get("iteration", 0) >= 100
    ),
)

if FAILURES:
    print(f"\nIteration 91 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 91 validation passed: {PASSED}/{PASSED}")
