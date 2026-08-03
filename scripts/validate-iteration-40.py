#!/usr/bin/env python3
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

def text(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")

def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)

pane = text("crates/nexus-ui/src/pane.rs")
workspace = text("crates/nexus-ui/src/workspace.rs")
ssh = text("crates/nexus-ssh/src/openssh.rs")
projection = text("crates/nexus-terminal/src/projection.rs")

# Enhanced SSH must use the same session-bound private marker protocol as local integration.
require("remote_mode: Classic" not in ssh, "hard-coded classic remote session remains in SSH adapter")
require("Classic SSH mode selected; enhanced rcfile integration was not requested" in ssh,
        "classic-mode diagnostic is missing")
require("633;Nexus;session=${NEXUS_SESSION_ID}" in ssh,
        "remote bootstrap does not emit canonical private Nexus markers")
require("event=bootstrap-prompt-ready" in ssh and "event=B" in ssh and "133;B" in ssh,
        "remote prompt-ready/B marker lifecycle is incomplete")
ssh_runtime = ssh.split("#[cfg(test)]", 1)[0]
require("633;NEXUS_REMOTE;1" not in ssh_runtime, "obsolete unrecognized remote marker remains")
require("connection.host.remote_mode == host.remote_mode" in ssh,
        "ControlMaster reuse ignores the selected remote integration mode")
require("with_integration_timeout(Duration::from_secs(8))" in ssh,
        "enhanced remote handshake timeout was not extended")
require("authorized_standard_marker" in projection,
        "projection no longer binds OSC 133 to session-private markers")
require("ephemeral_launcher_emits_session_bound_nexus_protocol" in ssh,
        "remote bootstrap protocol regression test is absent")

# Search review wrapping and compact navigation.
require("let sidebar_width = 168.0_f32;" in pane, "Search Review sidebar is not compact")
for obsolete in [
    "workspace-search-review-narrow-files",
    "workspace-search-review-widen-files",
    "adjust_workspace_search_review_sidebar",
]:
    require(obsolete not in pane, f"obsolete Search Review width control remains: {obsolete}")
require("terminal_hard_wrap_ranges" in pane and "workspace_search_wraps_every_long_context_line" in pane,
        "all-line Search Review terminal wrapping contract is absent")
require("wrappable_text_chunks" not in pane,
        "obsolete flex/word chunk wrapping remains in Search Review")
require("File found by name" in pane and "Directory found by name" in pane,
        "centered path/name result badge is absent")
require("review.file_scroll.set_offset" not in pane,
        "selecting a Search Review file still resets sidebar scroll")

# Sidebar, status and Settings lifecycle.
require("fn side_panel_icon_button" in workspace and ".child(caption)" in workspace,
        "SSH/Workspace side-panel controls are not labeled native themed controls")
require("Button::new(id)" not in workspace.split("fn side_panel_icon_button", 1)[1].split("fn ", 1)[0],
        "legacy black component button remains in side-panel helper")
require('return ("disconnected", Palette::muted());' in workspace,
        "ended SSH session is not presented as a neutral disconnected state")
require("this.open_settings(cx);" in workspace,
        "AI settings action does not use the persistent Settings-tab lifecycle")

# Tab strip geometry and creation behavior.
require("new-tab-button" in workspace and "workspace-tab-gap" in workspace,
        "new-tab button/gap contract is incomplete")
require(workspace.find('id("new-tab-button")') < workspace.find('id("workspace-tab-gap")'),
        "new-tab button is not immediately before the free title-bar gap")
require("last_tab_gap_click" in workspace and "Duration::from_millis(420)" in workspace,
        "double-click empty title-bar gap does not create a local session")
require("workspace-tab-scroll" in workspace and ".flex_1()" in workspace,
        "tab strip does not reserve flexible non-overlapping geometry")

# Command validity is a quiet color signal: known commands/paths become green;
# missing commands remain the normal foreground color without tooltip or underline.
command_diag_section = pane.split("fn apply_editor_diagnostics", 1)[1].split("fn ", 1)[0]
require("Nexus command validation" not in command_diag_section,
        "command-not-found diagnostic tooltip remains")
require("composer_validation_color" in pane and "Palette::success()" in pane,
        "known command/path color validation is absent")
require("command_underline" not in pane,
        "obsolete command-not-found underline remains")

# Tab is completion only, ghost is Right Arrow only, and empty completion falls back to files.
accept = pane.split("fn accept_suggestion(", 1)[1].split("fn accept_suggestion_word", 1)[0]
require("accept_all" not in accept and "open_completion_with_trigger" in accept,
        "Tab still commits ghost text")
require("accept_suggestion_right" in pane and "accept_all" in pane,
        "Right Arrow ghost acceptance is absent")
require("fallback_to_files" in pane and "this.open_files(&OpenFiles" in pane,
        "empty Tab completion does not fall back to the file/path picker")

# Prefix history and cwd browser.
require("prompt_history_matches" in pane and "command.starts_with(prefix)" in pane,
        "prefix-scoped Up/Down history is absent")
require("prompt_history_filters_by_prefix_and_preserves_newest_order" in pane,
        "prefix-history regression test is absent")
require("prompt_history_draft.clone()" in pane,
        "Down does not restore the draft that started history navigation")
require("fn open_cwd_browser" in pane and "DirectoryNavigation(PathBuf)" in pane,
        "current-directory browser is absent")
require("Set-Location" in pane and "directory_change_command" in pane,
        "cwd browser does not submit a visible shell-native directory change")
require("this.open_cwd_browser(window, cx);" in pane,
        "cwd chip is not connected to the folder browser")

print("Iteration 40 static validation passed")
