#!/usr/bin/env python3
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


pane = read("crates/nexus-ui/src/pane.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
ssh = read("crates/nexus-ssh/src/openssh.rs")

# Target-machine compiler fixes from it40_work.md.
require("ScrollableElement, ScrollbarHandle" in pane, "ScrollbarHandle import is missing")
require("fn uniform_list_max_offset" in pane, "UniformListScrollHandle max-offset helper is missing")
require(
    "uniform_list_max_offset(&this.git_review_diff_scroll)" in pane,
    "split Git Review still calls unsupported UniformListScrollHandle max_offset",
)
require("fn clear_input(input: &Entity<InputState>" in pane, "pane-local clear_input helper is missing")
require("ellipsize_middle_text," in pane.split("mod tests", 1)[1], "ellipsis test import is missing")
require(ssh.count("mut stderr: impl Read + Send + 'static") == 1, "duplicate SSH stderr parameter remains")

# Tab strip must stay a flex owner until all direct children are attached.
tab_strip = workspace[workspace.find('id("workspace-tab-scroll")') : workspace.find('id("toggle-fullscreen-button")')]
require(tab_strip, "tab-strip source section is missing")
children_at = tab_strip.find(".children(self.tabs.iter()")
require(children_at >= 0, "tab strip does not attach tabs to the direct flex row")
require(".overflow_x_scrollbar()" not in tab_strip,
        "tab strip still converts the flex owner into the overlapping scrollbar wrapper")
require(".track_scroll(&self.tab_scroll)" not in tab_strip,
        "tab strip still tracks the obsolete scrollbar owner")
require('id("workspace-tab-scroll-content")' not in tab_strip, "nested tab content breaks tab geometry")
require(tab_strip.find('id("new-tab-button")') < tab_strip.find('id("workspace-tab-gap")'), "plus is not directly before the free gap")
gap = tab_strip[tab_strip.find('id("workspace-tab-gap")') :]
require("window_control_area(WindowControlArea::Drag)" not in gap, "window drag control still consumes tab-gap double clicks")
require("last_tab_gap_click" in gap and "create_tab" in gap, "double-click new-session fallback is missing")

# Context menu and mouse reorder.
for label in ["New session tab", "Close session tab", "Close other tabs", "Close tabs to the right"]:
    require(label in workspace, f"tab context action is missing: {label}")
require("struct TabDragState" in workspace, "tab drag state is missing")
require("fn reorder_tab" in workspace and ".on_mouse_move" in tab_strip, "mouse tab reordering is missing")
require("suppress_tab_click" in workspace, "post-drag synthetic click suppression is missing")

# Quiet positive validation color, no error underline or tooltip.
require("fn composer_validation_color" in pane, "composer validation color helper is missing")
require("CommandValidityState::KnownExecutable" in pane and "Palette::success()" in pane, "known commands are not colored positively")
require("command_underline" not in pane, "obsolete command underline remains")
command_diag_section = pane.split("fn apply_editor_diagnostics", 1)[1].split("fn ", 1)[0]
require("Nexus command validation" not in command_diag_section, "command hover diagnostic card returned")
require("command_validation_colors_known_commands" in pane, "command color regression test is missing")

# Enhanced SSH must be reachable from the host card and stale Classic tabs cannot be reused.
require('"Blocks on"' in workspace and '"Blocks off"' in workspace, "host-card Enhanced toggle is missing")
require("fn set_ssh_host_remote_mode" in workspace, "host mode persistence helper is missing")
require("RemoteInteractionMode::Enhanced" in workspace and "RemoteInteractionMode::Classic" in workspace,
        "tab reuse is not filtered by actual SSH pane mode")
require("presence.has_live_session()" in workspace and "connect_new_ssh_session" in workspace,
        "SSH host cards do not separate Open from New channel semantics")
require("turn Blocks on for this host" in ssh, "Classic-mode diagnostic does not identify the visible activation control")

for path in [
    "docs/ITERATION_41_TAB_STRIP_SSH_MODE_AND_TAB_MANAGEMENT_2026-08-02.md",
]:
    require((ROOT / path).is_file(), f"missing iteration-41 documentation: {path}")

print("Iteration 41 static validation passed")
