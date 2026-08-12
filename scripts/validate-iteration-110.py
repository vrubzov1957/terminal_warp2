#!/usr/bin/env python3
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def text(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


pane = text("crates/nexus-ui/src/pane.rs")
openssh = text("crates/nexus-ssh/src/openssh.rs")
session = text("crates/nexus-session/src/session.rs")
projection = text("crates/nexus-terminal/src/projection.rs")
check_sh = text("scripts/check.sh")
project = json.loads(text(".llm/project.json"))

# User-reported Rust exhaustiveness regression must remain fixed without widening local history.
nav_start = pane.index("fn navigate_prompt_history(")
nav_end = pane.index("fn apply_prompt_history_value(", nav_start)
nav = pane[nav_start:nav_end]
require("(PaneKind::Ssh { .. }, None) => Vec::new()," in nav,
        "SSH history navigation still has a non-exhaustive PaneKind/template match")
require("(PaneKind::LocalShell, _) => Vec::new()," in nav,
        "local history navigation fallback changed unexpectedly")

# Enhanced SSH must recover the cached login MOTD without executing remote generators.
for token in [
    "ENHANCED_BASH_PROBE",
    "/run/motd.dynamic",
    "/etc/motd",
    "$HOME/.hushlogin",
    "command cat /run/motd.dynamic",
    "command cat /etc/motd",
    "probe_welcome_bytes",
    "startup_output_bytes = startup_output.len()",
    "enhanced_probe_reads_only_cached_motd_and_honors_hushlogin",
]:
    require(token in openssh, f"enhanced SSH welcome contract missing: {token}")
probe_const = openssh.split("const ENHANCED_BASH_PROBE", 1)[1].split(";\n", 1)[0]
require("update-motd.d" not in probe_const,
        "enhanced probe executes update-motd generators")
require('[ ! -e "$HOME/.hushlogin" ]' in probe_const,
        "enhanced probe lost shell quoting around the hushlogin path")
require('\\"$HOME/.hushlogin\\"' not in probe_const,
        "enhanced probe contains literal escaped quotes around the hushlogin path")
require('.rfind(marker)\n        .rfind(marker)' not in openssh,
        "Bash probe marker parser contains a duplicate rfind chain")
require("projecting captured terminal startup output" in session,
        "session startup transport has no observable bounded payload diagnostic")
require("ssh_prelude_is_projected_as_startup_lines_before_first_block" in projection,
        "projection has no regression contract keeping SSH welcome outside command blocks")

# Workspace search rows: content excerpt first, path/location second, path hits use leaf + parent.
for token in [
    "WorkspaceSearchRowPresentation",
    "workspace_search_row_presentation(",
    "WORKSPACE_SEARCH_ROW_PRIMARY_CHARS",
    "render_overlay_match_text(",
    "primary_match_ranges",
    "secondary_match_ranges",
    "format!(\"{} · {location}\", found.relative_path.display())",
    "workspace_search_content_row_leads_with_excerpt_and_keeps_path_location_secondary",
    "workspace_search_path_row_uses_leaf_name_and_parent_directory",
]:
    require(token in pane, f"workspace-search row presentation missing: {token}")
require('.max_h(px(220.0))' not in pane[pane.index('fn render_overlay('):pane.index('fn render_workspace_search_review(')],
        "overlay list still clips a materialized row window at the old 220px cap")
require(".h(px(viewport_height))" in pane,
        "picker list no longer uses the exact materialized viewport height")

require(project.get("iteration", 0) >= 110, "project metadata predates iteration 110")
require("validate-iteration-110.py" in check_sh, "check pipeline does not include iteration 110")
require((ROOT / "docs/ITERATION_110_SSH_WELCOME_SEARCH_PICKER_2026-08-12.md").is_file(),
        "iteration-110 architecture note is missing")

print("Iteration 110 static validation passed")
