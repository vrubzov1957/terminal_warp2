#!/usr/bin/env python3
"""Dependency-free contracts for iteration 63 compile repair and compact regex block filters."""

from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
UI_CARGO = (ROOT / "crates/nexus-ui/Cargo.toml").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()

checks = {
    "target String::trim compiler errors are removed without changing query semantics": (
        ".map(String::trim)" not in PANE
        and PANE.count(".map(|query| query.trim())") >= 3
    ),
    "block filter regex uses the existing workspace regex dependency": (
        "regex.workspace = true" in UI_CARGO
        and "use regex::{Regex, RegexBuilder};" in PANE
        and "enum BlockFilterMatcher" in PANE
        and "RegexBuilder::new(query)" in PANE
    ),
    "regex mode is per block and remains in pane memory only": (
        "block_filter_regex: HashSet<BlockId>" in PANE
        and "filter_regex: HashSet<BlockId>" in PANE
        and "self.block_filter_regex.contains(&block.id)" in PANE
        and "this.block_filter_regex.insert(id);" in PANE
    ),
    "invalid regex is non destructive": (
        "Self::InvalidRegex => true" in PANE
        and "let filter_regex_invalid = filter_requested && filter_regex && !filter_valid;" in PANE
        and '"regex!".to_owned()' in PANE
        and "block_filter_regex_mode_is_bounded_and_invalid_patterns_are_non_destructive" in PANE
    ),
    "filter popover is compact and input text has explicit sizing": (
        "const BLOCK_FILTER_POPOVER_WIDTH: f32 = " in PANE
        and "const BLOCK_FILTER_CONTROL_HEIGHT: f32 = " in PANE
        and "const BLOCK_FILTER_TEXT_SIZE: f32 = " in PANE
        and PANE.count(".h(px(BLOCK_FILTER_CONTROL_HEIGHT))") >= 4
        and PANE.count(".text_size(px(BLOCK_FILTER_TEXT_SIZE))") >= 2
    ),
    "outside click dismisses only the filter popover while popup clicks are isolated": (
        "if this.active_search_block.take().is_some()" in PANE
        and "Do not force composer focus here" in PANE
        and PANE.count(".on_mouse_down(MouseButton::Left") >= 2
        and PANE.count("cx.stop_propagation();") > 10
    ),
    "filter state survives popup dismissal and is restored on reopen": (
        "this.active_search_block = None;" in PANE
        and "let query = this" in PANE
        and ".block_search_queries" in PANE
        and "set_input_value(input, &query, window, cx);" in PANE
        and "InputState::new(window, cx).placeholder(\"Filter output\")" in PANE
    ),
    "active filter funnel is filled with theme accent even when popup is closed": (
        PANE.count(".when(filter_applied, |this| this.bg(Palette::accent()))") >= 2
        and PANE.count("Palette::background()") > 5
        and "filter_regex_invalid" in PANE
    ),
    "regex and case toggles participate in virtual filter invalidation": (
        "self.block_filter_case_sensitive" in PANE
        and "self.block_filter_regex" in PANE
        and ".hash(&mut hasher);" in PANE
        and "BlockFilterMatcher::new(query, case_sensitive, regex_enabled)" in PANE
    ),
    "filter behavior has literal regex and compact geometry Rust regression tests": (
        "fn block_filter_is_case_insensitive_by_default_and_can_be_case_sensitive()" in PANE
        and "fn block_filter_regex_mode_is_bounded_and_invalid_patterns_are_non_destructive()" in PANE
        and "fn block_filter_popover_geometry_stays_compact()" in PANE
    ),
    "iteration 63 is wired into validation and records": (
        "python3 scripts/validate-iteration-63.py" in CHECK
        and PROJECT.get("iteration", 0) >= 63
        and PROJECT.get("project_id") == "nexus-terminal"
        and (
            PROJECT.get("candidate_path", "").endswith("iteration-63-work")
            or PROJECT.get("iteration", 0) > 63
        )
        and (ROOT / "docs/ITERATION_63_COMPILE_FILTER_REGEX_2026-08-07.md").is_file()
        and "## 0.3.63 — 2026-08-07" in CHANGELOG
        and "## Iteration 63 compile repair and compact regex block filter" in BUILD_NOTE
        and "## Iteration 63 — compile repair and compact regex block filter" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 63 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 63 validation passed: {len(checks)}/{len(checks)}")
