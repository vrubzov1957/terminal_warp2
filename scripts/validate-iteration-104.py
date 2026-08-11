#!/usr/bin/env python3
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def text(path: str) -> str:
    return (ROOT / path).read_text(errors="replace")


def check(name: str, condition: bool) -> None:
    global passed
    if not condition:
        print(f"FAIL: {name}")
        sys.exit(1)
    passed += 1
    print(f"PASS: {name}")


passed = 0
project = json.loads(text(".llm/project.json"))
zsh = text("assets/shell-integration/nexus-zsh-integration.zsh")
projection = text("crates/nexus-terminal/src/projection.rs")
pane = text("crates/nexus-ui/src/pane.rs")
ergo = text("crates/nexus-ergonomics/src/lib.rs")
bootstrap = text("crates/nexus-session/src/bootstrap.rs")
check_sh = text("scripts/check.sh")

precmd = zsh.split("__nexus_precmd() {", 1)[1].split("__nexus_line_init() {", 1)[0]
line_init = zsh.split("__nexus_line_init() {", 1)[1]

check("project metadata advanced to iteration 104", project.get("iteration", 0) >= 104)
check(
    "zsh precmd owns a reliable catalog trigger after startup",
    "__nexus_emit_cwd" in precmd and "__nexus_schedule_catalog_once" in precmd,
)
check(
    "precmd catalog trigger follows cwd marker and remains off keypress path",
    precmd.index("__nexus_emit_cwd") < precmd.index("__nexus_schedule_catalog_once")
    and "__nexus_schedule_catalog_once" not in zsh.split("__nexus_preexec() {", 1)[1].split("__nexus_precmd() {", 1)[0],
)
check(
    "line-init remains a guarded secondary catalog trigger",
    "__nexus_schedule_catalog_once" in line_init
    and "(( __NEXUS_CATALOG_SENT )) && return 0" in zsh,
)
check(
    "zsh catalog discovery remains background and bounded",
    ") &!" in zsh
    and "__nexus_catalog_values aliases 4096" in zsh
    and "__nexus_catalog_values functions 4096" in zsh,
)
check(
    "bootstrap regression test guards precmd fallback",
    "zsh_catalog_has_precmd_fallback_after_user_startup" in bootstrap
    and "ZSH_INTEGRATION" in bootstrap,
)
check(
    "chunk transport still commits only final catalog chunks",
    "if catalog_final == Some(false)" in projection
    and "catalog_generation" in projection
    and "chunked_shell_catalog_accumulates_aliases_and_commits_once" in projection,
)
check(
    "final catalog transport has low-rate semantic diagnostics",
    ('"shell catalog final frame committed"' in projection or '"shell catalog generation committed"' in projection)
    and ("committed_count" in projection or "alias_count" in projection)
    and 'target: "nexus::composer_semantics"' in projection,
)
check(
    "UI refresh diagnostics still expose symbol counts",
    '"composer shell catalog refreshed"' in pane
    and "alias_count" in pane
    and "function_count" in pane,
)
check(
    "alias domain semantic remains exact command truth",
    "KnownAlias" in ergo
    and "shell_alias_is_exact_command_semantic_and_not_a_subcommand" in ergo
    and '"github-backup".to_owned()' in ergo,
)
check(
    "alias support adds no per-edit shell process lookup",
    "command -v" not in ergo and "which " not in ergo and "type -a" not in ergo,
)
check(
    "iteration-102 complete TextRun coverage invariant remains",
    "visible byte range exactly once" in text("scripts/patch-gpui-component-semantic-input.py") and "HighlightStyle::default()" in text("scripts/patch-gpui-component-semantic-input.py"),
)
check(
    "multiline history state machine remains present",
    "PromptHistoryNavigation" in pane and "Browsing" in pane,
)
check(
    "check pipeline includes iteration 104 contract",
    "validate-iteration-104.py" in check_sh,
)

print(f"Iteration 104 validation passed: {passed}/14")
