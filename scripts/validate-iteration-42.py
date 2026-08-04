#!/usr/bin/env python3
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")

def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)

workspace = read("crates/nexus-ui/src/workspace.rs")
pane = read("crates/nexus-ui/src/pane.rs")
ssh = read("crates/nexus-ssh/src/openssh.rs")
projection = read("crates/nexus-terminal/src/projection.rs")
session = read("crates/nexus-domain/src/session.rs")

# Direct flex tab geometry: no scroll-wrapper conversion that overlays children.
tab = workspace[workspace.find('id("workspace-tab-scroll")'):workspace.find('id("toggle-fullscreen-button")')]
require(tab, "tab strip section is absent")
require('.children(self.tabs.iter().enumerate()' in tab, "tabs are not direct sequential flex children")
require('.overflow_x_scrollbar()' not in tab, "overlapping tab scrollbar wrapper remains")
require('.track_scroll(&self.tab_scroll)' not in tab, "obsolete tracked tab scroll owner remains")
require(tab.find('id("new-tab-button")') < tab.find('id("workspace-tab-gap")'),
        "new-tab button is not immediately after the tab sequence")
require('last_tab_gap_click' in tab and 'this.create_tab(' in tab
        and 'this.active_tab.saturating_add(1)' in tab,
        "double-click free-gap session creation is absent")
for label in ["New session tab", "Close session tab", "Close other tabs", "Close tabs to the right"]:
    require(label in workspace, f"tab context action missing: {label}")
require('fn reorder_tab' in workspace and 'TabDragState' in workspace,
        "mouse tab reordering contract is absent")

# Enhanced SSH stays in block/timeline mode for normal foreground commands.
require('fn inline_capture_visible_for' in pane, "SSH inline capture policy helper is absent")
require('RemoteInteractionMode::Classic' in pane and 'RemoteInteractionMode::Enhanced' in pane,
        "SSH classic/enhanced rendering distinction is absent")
require('enhanced_ssh_keeps_block_timeline_for_non_alternate_commands' in pane,
        "enhanced SSH timeline regression test is absent")
require('mascot_active_job' in pane and '.mascot_active_job()' in workspace,
        "mascot still treats the lifetime of the SSH client as a running command")

# Remote bootstrap: platform, private history and session-bound markers.
require('platform=${NEXUS_REMOTE_PLATFORM}' in ssh, "remote platform is not carried in private markers")
require('/etc/os-release' in ssh and 'uname -s' in ssh, "remote platform detection is absent")
require('HISTCONTROL' in ssh and 'ignorespace' in ssh,
        "remote private-mode shell-history suppression is absent")
require('pub remote_platform: Option<String>' in session,
        "projection snapshot has no remote platform field")
require('sanitize_remote_platform' in projection,
        "remote platform marker validation is absent")
require('trusted_remote_marker_records_bounded_platform_identity' in projection,
        "remote platform parser regression test is absent")
require('Remote server welcome' in pane and 'server welcome' in pane,
        "remote startup/banner card is absent")
require('remote prompt' in pane and 'prompt_mode_label' in pane,
        "remote platform prompt label is absent")

# Sidebar truth follows live channels, with detail behind an info control.
require('return ("disconnected", Palette::muted());' in workspace,
        "disconnected SSH state is not neutral")
require('notification-feed' in workspace and 'push_ssh_log' in workspace,
        "SSH error detail is not routed to the notification feed")
require('presence.has_live_session()' in workspace,
        "live SSH session state is not represented")
require('connect_new_ssh_session' in workspace,
        "offline/disconnected host has no New-session action")

# Overlay, directory navigation and positive command validation. Iteration 46
# supersedes the reserved-width sidebar with a fixed right overlay; deferred block
# menus are then painted above it instead of being clamped away from it.
legacy_overlay_contract = (
    'overlay_right_inset' in pane
    and 'set_overlay_right_inset' in pane
    and 'let overlay_inset = if self.side_panel_open' in workspace
)
overlay_panel_contract = all(
    marker in workspace
    for marker in [
        '.absolute()',
        '.right(px(0.0))',
        '.bottom(px(0.0))',
        '.child(self.render_side_panel(cx))',
    ]
) and 'deferred(self.render_block_menu_overlay' in pane and '.with_priority(101)' in pane
require(legacy_overlay_contract or overlay_panel_contract,
        "side-panel/block-menu layering contract is absent")
require('fn directory_change_command' in pane and '"cd \'config\'"' in pane,
        "relative quoted folder navigation is absent")
require('decoration.range.start == first_non_whitespace' in pane,
        "known primary commands are not selected for positive text coloring")
require('command_validation_colors_known_commands' in pane,
        "positive command-color regression test is absent")

for path in [
    "docs/ITERATION_42_TAB_GEOMETRY_ENHANCED_SSH_RUNTIME_2026-08-02.md",
]:
    require((ROOT / path).is_file(), f"missing iteration-42 documentation: {path}")

print("Iteration 42 static validation passed")
