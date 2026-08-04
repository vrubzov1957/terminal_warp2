#!/usr/bin/env python3
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


config = read("crates/nexus-domain/src/config.rs")
example = read("config/nexus.example.toml")
semantic = read("crates/nexus-ui/src/semantic_output.rs")
pane = read("crates/nexus-ui/src/pane.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
changelog = read("CHANGELOG.md")

# GPUI 0.2.2 click handlers require a stateful/id-bearing Div.
header_start = pane.index("fn render_timeline_virtual_block_header(")
header_end = pane.index("fn render_timeline_virtual_output_line(", header_start)
header = pane[header_start:header_end]
focus_id = 'id(SharedString::from(format!("virtual-block-focus-{id}")))'
require(focus_id in header, "virtual block focus surface has no stable GPUI id")
require(header.index(focus_id) < header.index(".on_click(window.listener_for("),
        "virtual block focus id is attached after its click listener")

# The production dead-code warning is fixed without a global allow attribute.
require("#[cfg(test)]\npub(crate) fn ipv4_segments" in semantic,
        "test-only IPv4 segment helper still compiles into the production library")
require("allow(dead_code)" not in semantic,
        "dead-code warning was hidden with a broad allow attribute")

# Optional syntax presentation is disabled by default and avoids per-header state cloning.
for token in [
    "pub show_syntax_selector: bool",
    "show_syntax_selector: false",
    "assert!(!decoded.blocks.show_syntax_selector)",
]:
    require(token in config, f"syntax selector config contract missing: {token}")
require("show_syntax_selector = false" in example,
        "example configuration does not keep syntax selector off by default")
require('title: "Block syntax selector"' in workspace
        and '"terminal-block-syntax-selector-toggle"' in workspace,
        "Settings toggle/search entry for the block syntax selector is absent")
require("syntax_modes: if self.config.blocks.show_syntax_selector" in pane,
        "disabled selector still clones the per-block syntax map")
require(".when_some(pane_for_syntax" in header,
        "virtual header constructs the syntax control unconditionally")

# Collapse is a context-menu operation, not an adjacent arrow that changes item geometry.
require("virtual-block-collapse-" not in header,
        "inline virtual collapse control still changes block ordering/geometry")
require('"Collapse output"' in pane and '"Expand output"' in pane,
        "collapse/expand action was not retained in the context menu")

# Header/output/footer share one borderless geometry and empty footer is only spacing.
output_start = pane.index("fn render_timeline_virtual_output_line(")
footer_start = pane.index("fn render_timeline_virtual_block_footer(", output_start)
transcript_start = pane.index("fn render_timeline_virtual_transcript_line(", footer_start)
output = pane[output_start:footer_start]
footer = pane[footer_start:transcript_start]
require("virtual_block_surface_color(record, state)" in header
        and "virtual_block_surface_color(record, state)" in output
        and "virtual_block_surface_color(record, state)" in footer,
        "virtual block surfaces do not share one state-derived color contract")
require(".px_2()" in header and ".px_3()" in header
        and ".px_2()" in output and ".px_3()" in output,
        "header/output horizontal geometry is not aligned")
require("if notices.is_empty()" in footer and ".border_1()" not in footer,
        "empty virtual footer still renders an outlined block")

# Sidebar is overlay geometry, while block menus paint above it.
terminal_surface = workspace[workspace.index(".when(self.screen == WorkspaceScreen::Terminal"):
                             workspace.index(".when(self.screen == WorkspaceScreen::Settings")]
for token in [
    ".relative()",
    ".absolute()",
    ".top(px(0.0))",
    ".right(px(0.0))",
    ".bottom(px(0.0))",
    ".w(px(320.0))",
    ".child(self.render_side_panel(cx))",
]:
    require(token in terminal_surface, f"right overlay panel marker missing: {token}")
require("let overlay_inset = if self.side_panel_open" not in workspace,
        "side panel still changes pane geometry through a reserved flex inset")
require("deferred(self.render_block_menu_overlay" in pane
        and ".with_priority(101)" in pane,
        "block context menu is not painted above the overlay panel")

# Performance architecture stays on the iteration-45 virtual path.
for token in [
    "TimelineVirtualModel",
    "merge_timeline_output",
    "PanePerformanceMetrics",
    '"pane performance sample"',
]:
    require(token in pane, f"virtual/performance contract regressed: {token}")

require("## 0.3.46" in changelog, "iteration-46 changelog entry is missing")
require((ROOT / "docs/ITERATION_46_BLOCK_CHROME_SIDEBAR_OVERLAY_COMPILE_RECOVERY_2026-08-04.md").is_file(),
        "iteration-46 architecture document is missing")

print("Iteration 46 static validation passed")
