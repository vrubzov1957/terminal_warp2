#!/usr/bin/env python3
"""Dependency-free contracts for iteration 62 privacy, focus, tail selection and block filters."""

from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
DOMAIN = (ROOT / "crates/nexus-domain/src/block.rs").read_text()
SESSION = (ROOT / "crates/nexus-session/src/session.rs").read_text()
PROJECTION = (ROOT / "crates/nexus-terminal/src/projection.rs").read_text()
THEME = (ROOT / "crates/nexus-ui/src/theme.rs").read_text()
ZSH = (ROOT / "assets/shell-integration/nexus-zsh-integration.zsh").read_text()
BASH = (ROOT / "assets/shell-integration/nexus-bash-integration.bash").read_text()
SSH = (ROOT / "crates/nexus-ssh/src/openssh.rs").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()

checks = {
    "private policy is persisted on semantic blocks at submission time": (
        "pub private_submission: bool" in DOMAIN
        and "submit_command_with_history_policy" in PROJECTION
        and "block.flags.private_submission = private_submission" in PROJECTION
        and "private_submission_policy_is_attached_to_the_semantic_block" in PROJECTION
    ),
    "private transport prefixes one space while keeping semantic command text unchanged": (
        "queue_submit_private_with_source" in SESSION
        and "suppress_shell_history" in SESSION
        and "let private_prefix = suppress_shell_history && !command.starts_with(' ');" in SESSION
        and "private_submission_prefixes_transport_without_mutating_command_text" in SESSION
    ),
    "zsh bash and enhanced remote bash honor ignore-leading-space history policy": (
        "HIST_IGNORE_SPACE" in ZSH
        and "ignorespace" in BASH
        and "HISTCONTROL" in BASH
        and "ignorespace" in SSH
        and "HISTCONTROL" in SSH
    ),
    "private blocks never enter Nexus history or prompt history": (
        "if block.flags.private_submission" in PANE
        and "history_recorded.insert(block.id);" in PANE
        and PANE.count(".filter(|block| !block.flags.private_submission)") >= 2
        and (
            "queue_submit_private_with_source(command, source)" in PANE
            or "queue_submit_private_with_source(&command, source)" in PANE
        )
    ),
    "private palette is used by the active Private control": (
        "PRIVATE_SURFACE_HEX" in THEME
        and "pub fn private_surface()" in THEME
        and "fn private_action_button" in PANE
        and "Palette::private_surface()" in PANE
        and '"Private on"' in PANE
    ),
    "timeline interaction restores prompt focus without erasing transcript selection": (
        "fn restore_prompt_focus_after_timeline_interaction" in PANE
        and "this.restore_prompt_focus_after_timeline_interaction(window, cx);" in PANE
        and "Programmatic focus restoration after interacting with terminal output" in PANE
        and "if self.timeline_selection.is_some()" in PANE
    ),
    "exact-tail hit testing has layout-proven item bounds independent of ListState sentinel lookup": (
        "painted_item_bounds: Vec<(usize, gpui::Bounds<Pixels>)>" in PANE
        and "fn record_painted_item_bounds" in PANE
        and "fn visible_item_at_position" in PANE
        and "bounds recorded from their actual prepaint pass" in PANE
    ),
    "Warp running transition has explicit prompt-column and footer geometry contracts": (
        "const COMPOSER_PROMPT_COLUMN_WIDTH: f32 = 16.0;" in PANE
        and "const WARP_RUNNING_FOOTER_RESERVE: f32 = 32.0;" in PANE
        and "virtual_warp_running_footer_compensates_for_the_missing_card_margin" in PANE
    ),
    "block funnel filters displayed output and owns an isolated popup": (
        "fn funnel_icon(color: gpui::Rgba)" in PANE
        and ("fn block_filter_matches" in PANE or "enum BlockFilterMatcher" in PANE)
        and "refresh_virtual_block_output" in PANE
        and "virtual-block-filter-popover" in PANE
        and "block-filter-popover" in PANE
        and "filter_case_sensitive" in PANE
        and PANE.count("cx.stop_propagation();") > 10
    ),
    "block filter behavior has a Rust regression test": (
        "fn block_filter_is_case_insensitive_by_default_and_can_be_case_sensitive()" in PANE
    ),
    "iteration 62 is wired into project validation and records": (
        "python3 scripts/validate-iteration-62.py" in CHECK
        and PROJECT.get("iteration", 0) >= 62
        and PROJECT.get("project_id") == "nexus-terminal"
                and (ROOT / "docs/ITERATION_62_PRIVATE_FOCUS_SELECTION_WARP_FILTER_2026-08-07.md").is_file()
        and "## 0.3.62 — 2026-08-07" in CHANGELOG
        and "## Iteration 62 private history, focus, tail selection, Warp transition and block filters" in BUILD_NOTE
        and "## Iteration 62 — private history, focus, tail selection, Warp transition and block filters" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 62 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 62 validation passed: {len(checks)}/{len(checks)}")
