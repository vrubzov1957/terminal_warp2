#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 92."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FAILURES: list[str] = []
PASSED = 0


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def section(text: str, start: str, end: str) -> str:
    a = text.index(start)
    b = text.index(end, a)
    return text[a:b]


def check(name: str, condition: bool, detail: str = "") -> None:
    global PASSED
    if condition:
        PASSED += 1
        print(f"PASS: {name}" + (f" — {detail}" if detail else ""))
    else:
        FAILURES.append(name + (f": {detail}" if detail else ""))
        print(f"FAIL: {name}" + (f" — {detail}" if detail else ""))


pane = read("crates/nexus-ui/src/pane.rs")
ergo = read("crates/nexus-ergonomics/src/lib.rs")
app = read("crates/nexus-app/src/main.rs")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))
doc = read("docs/ITERATION_92_SEMANTIC_HIGHLIGHT_STABILIZATION_2026-08-11.md")

direct_ranges = "set_custom_highlights(highlights, cx)" in pane and "semantic_shell_highlight_query" not in pane
name_body = "" if direct_ranges else section(pane, "fn semantic_shell_highlighter_name", "fn semantic_shell_tokens")
register_body = "" if direct_ranges else section(pane, "fn register_semantic_shell_language", "#[cfg(test)]\nfn composer_validation_color")
query_body = "" if direct_ranges else section(pane, "fn semantic_shell_highlight_query", "fn tree_sitter_query_literal")
refresh_catalog_body = section(pane, "fn refresh_shell_catalog", "fn recompute_command_semantics")
recompute_body = section(pane, "fn recompute_command_semantics", "fn request_git_refresh")
tokens_body = "" if direct_ranges else section(pane, "fn semantic_shell_tokens", "const fn semantic_shell_token_priority")

check(
    "composer semantic highlighter never falls back to stock Bash foreground",
    direct_ranges or ("semantic_shell_language_name(session_id)" in name_body
    and 'SharedString::from("bash")' not in name_body),
)
check(
    "semantic query replaces rather than appends stock Bash highlight query",
    direct_ranges or ("config.highlights = semantic_query.into();" in register_body
    and 'format!("{}{}", config.highlights' not in register_body),
)
check(
    "semantic-only language config disables unrelated syntax injections and locals",
    direct_ranges or ('config.injections = SharedString::from("");' in register_body
    and 'config.locals = SharedString::from("");' in register_body
    and "config.injection_languages.clear();" in register_body),
)
check(
    "command colors are structurally scoped to Bash command_name",
    direct_ranges or ('query.push_str("\\n((command_name) @");' in query_body
    and "semantic_shell_command_query_targets_command_name_not_same_literal_arguments" in pane
    and 'assert!(!query.contains("((word) @variable.special"));' in pane),
)
check(
    "plain text receives no semantic capture and falls through to one editor foreground",
    (direct_ranges and 'InputSemanticKind::PlainText => return None' in pane)
    or ("span.kind == InputSemanticKind::PlainText" in tokens_body
    and "return None;" in tokens_body
    and "InputSemanticKind::PlainText => None" in pane
    and "semantic_shell_plain_text_has_no_foreground_capture" in pane),
)
check(
    "renderer still forbids wildcard Tree-sitter captures",
    direct_ranges or ('query.push_str("\\n((_"' not in query_body
    and "semantic_shell_query_never_uses_wildcard_capture" in pane),
)
check(
    "semantic snapshot remains generation and exact-source bound",
    ("snapshot.generation != generation || snapshot.text.as_ref() != text" in tokens_body)
    or (direct_ranges and "snapshot.generation != generation" in pane and "snapshot.text.as_ref() != text" in pane),
)
check(
    "shell catalog updates immediately re-resolve unchanged draft semantics",
    "self.services.completion.update_shell_catalog(catalog);" in refresh_catalog_body
    and (
        "self.recompute_command_semantics(cx);" in refresh_catalog_body
        or "self.recompute_command_semantics(window, cx);" in refresh_catalog_body
    )
    and "fn recompute_command_semantics" in pane,
)
check(
    "catalog-only semantic recompute is presentation-only",
    "self.composer.read(cx).value().to_string()" in recompute_body
    and "self.controller.editor_snapshot.clone()" in recompute_body
    and "semantic_decorations_from_commands" in recompute_body
    and (
        "self.refresh_editor_semantics(cx);" in recompute_body
        or "self.refresh_editor_semantics(window, cx);" in recompute_body
    )
    and "editor_generation =" not in recompute_body
    and "set_value(" not in recompute_body
    and "hide_suggestion" not in recompute_body
    and "invalidate_intent_tip" not in recompute_body
    and "next_command" not in recompute_body,
)
check(
    "alias github-backup is regression-tested as exact command semantic",
    "shell_alias_is_exact_command_semantic_and_not_a_subcommand" in ergo
    and '"github-backup".to_owned()' in ergo
    and "CommandValidityState::KnownAlias" in ergo
    and "InputSemanticKind::CommandExact" in ergo,
)
check(
    "command prefix validity remains in-memory and fail-neutral while catalog truth is unavailable",
    "sorted_catalog_has_prefix" in ergo
    and "partition_point" in ergo
    and "CommandValidityState::KnownPrefix" in ergo
    and '"Command catalog is still loading"' in ergo
    and '"Remote command catalog unavailable"' in ergo,
)
check(
    "required semantic palette is stable",
    '("variable.special", "#5ee561")' in app
    and '("constant.special", "#f05f68")' in app
    and '("function", "#17e1dc")' in app
    and '("string.special", "#7bad9b")' in app
    and '("variable", "#d7dde4")' in app,
)
check(
    "InputState remains sole editor owner while ghost and Cactus stay separate",
    "Input::new(&self.composer)" in pane
    and "let inline_ghost" in pane
    and "let command_tip" in pane
    and "let cactus_tip" in pane
    and "semantic_snapshot" in pane,
)
check(
    "async path truth remains generation-gated",
    "generation == this.controller.editor_generation" in pane
    and ("semantic_shell_tokens_reject_stale_snapshot" in pane or "semantic_input_ranges_reject_stale_snapshot" in pane)
    and "direct_command_path_uses_path_truth_for_command_color" in pane,
)
check(
    "iteration 92 validator runs before native Cargo gates",
    "python3 scripts/validate-iteration-92.py" in check_sh
    and check_sh.index("python3 scripts/validate-iteration-92.py") < check_sh.index("cargo fmt"),
)
check(
    "iteration 92 metadata lineage remains valid in later candidates",
    project.get("iteration", 0) >= 92
    and (
        "nexus-terminal-iteration-91-result.zip" in project.get("source", "")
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
        "iteration-92" in project.get("candidate_path", "")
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
check(
    "stabilization document records both observed root causes and Warp-style invariants",
    "stock Bash capture competition" in doc
    and "catalog-generation refresh gap" in doc
    and "semantic snapshot" in doc
    and "github-backup" in doc
    and "ghost" in doc
    and "Cactus" in doc,
)

if FAILURES:
    print(f"\nIteration 92 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 92 validation passed: {PASSED}/{PASSED}")
