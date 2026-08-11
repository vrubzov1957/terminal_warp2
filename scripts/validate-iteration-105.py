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
bash = text("assets/shell-integration/nexus-bash-integration.bash")
projection = text("crates/nexus-terminal/src/projection.rs")
pane = text("crates/nexus-ui/src/pane.rs")
bootstrap = text("crates/nexus-session/src/bootstrap.rs")
ergo = text("crates/nexus-ergonomics/src/lib.rs")
check_sh = text("scripts/check.sh")

precmd = zsh.split("__nexus_precmd() {", 1)[1].split("__nexus_line_init() {", 1)[0]

check("project metadata is iteration 105 or newer", project.get("iteration", 0) >= 105)
check(
    "first zsh precmd emits one startup timing marker before catalog scheduling",
    "bootstrap-precmd-ready" in precmd
    and precmd.index("bootstrap-precmd-ready") < precmd.index("__nexus_schedule_catalog_once")
    and "if (( ! __NEXUS_CATALOG_SENT )); then" in precmd,
)
check(
    "zsh catalog transport marks one atomic four-kind batch",
    "batch=1;batch_final=${batch_final}" in zsh
    and "__nexus_catalog_values aliases 4096 0" in zsh
    and "__nexus_catalog_values functions 4096 0" in zsh
    and "__nexus_catalog_values builtins 1024 0" in zsh
    and "__nexus_catalog_values env 2048 1" in zsh,
)
check(
    "bash catalog transport uses the same atomic batch contract",
    "batch=1;batch_final=${batch_final}" in bash
    and "__nexus_emit_catalog_kind aliases 4096 0" in bash
    and "__nexus_emit_catalog_kind env 2048 1" in bash,
)
check(
    "catalog discovery remains one-shot background work",
    "(( __NEXUS_CATALOG_SENT )) && return 0" in zsh
    and ") &!" in zsh
    and "(( __NEXUS_CATALOG_SENT )) && return 0" in bash
    and "disown \"$catalog_pid\"" in bash,
)
check(
    "projection parses optional batch markers without breaking legacy frames",
    '"batch" => catalog_batch = Some(value != "0")' in projection
    and '"batch_final" => catalog_batch_final = Some(value != "0")' in projection
    and "legacy_single_frame_catalog_still_replaces_and_commits" in projection,
)
check(
    "projection defers intermediate kind commits for batched catalogs",
    "catalog_batch == Some(true) && catalog_batch_final != Some(true)" in projection
    and "batched_shell_catalog_publishes_one_atomic_generation" in projection,
)
check(
    "catalog commit diagnostic is one generation-level event with all counts",
    '"shell catalog generation committed"' in projection
    and "alias_count" in projection
    and "function_count" in projection
    and "environment_count" in projection,
)
check(
    "empty composer skips redundant semantic repaint after catalog update",
    "Catalog arrival cannot change semantic paint" in pane
    and "text.trim().is_empty() || !self.composer_uses_shell_diagnostics(&text)" in pane,
)
check(
    "non-empty draft still re-resolves immediately when shell catalog changes",
    "self.recompute_command_semantics(window, cx);" in pane
    and 'self.trace_semantic_classification("shell-catalog")' in pane,
)
check(
    "bootstrap unit coverage includes precmd timing marker ordering",
    "zsh_first_precmd_has_startup_timing_marker_before_catalog_work" in bootstrap,
)
check(
    "alias semantics remain exact and process-free in hot path",
    "KnownAlias" in ergo
    and '"github-backup".to_owned()' in ergo
    and "command -v" not in ergo
    and "which " not in ergo,
)
check(
    "multiline/history and complete semantic renderer seams remain present",
    "PromptHistoryNavigation" in pane
    and "Browsing" in pane
    and "visible byte range exactly once" in text("scripts/patch-gpui-component-semantic-input.py"),
)
check(
    "check pipeline includes iteration 105 contract",
    "validate-iteration-105.py" in check_sh,
)

print(f"Iteration 105 validation passed: {passed}/14")
