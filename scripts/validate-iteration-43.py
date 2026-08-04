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
session = read("crates/nexus-session/src/session.rs")
projection = read("crates/nexus-terminal/src/projection.rs")
history = read("crates/nexus-history/src/lib.rs")
ergonomics = read("crates/nexus-ergonomics/src/lib.rs")
ssh_service = read("crates/nexus-ssh/src/service.rs")
ssh_sftp = read("crates/nexus-ssh/src/sftp.rs")
app = read("crates/nexus-app/src/main.rs")
config = read("crates/nexus-domain/src/config.rs")
example = read("config/nexus.example.toml")

# Large-output hot path and bounded retention.
for token in [
    "SNAPSHOT_PUBLISH_NORMAL",
    "SNAPSHOT_PUBLISH_MEDIUM",
    "SNAPSHOT_PUBLISH_LARGE",
    "SNAPSHOT_PUBLISH_HUGE",
    "retained_output_lines",
]:
    require(token in session or token in projection, f"adaptive projection token missing: {token}")
require("self.timeline_selection" in pane and ".then(|| Arc::new(self.timeline_transcript()))" in pane,
        "full selectable transcript is still built on every render")
require("let block = &self.snapshot.blocks[*snapshot_index];" in pane,
        "timeline render still clones every materialized block")
require("block.output.len() <= 64" in pane and "output_truncated_before" in pane,
        "semantic output enrichment is not bounded for large blocks")
incremental_projection = (
    "snapshot_output_cursor" in projection
    and (
        "styled_lines_from_absolute" in projection
        or "styled_lines_absolute_range" in projection
    )
    and "flume::unbounded()" in session
    and "publish_snapshot" in session
)
legacy_bounded_projection = (
    "MAX_SNAPSHOT_OUTPUT_LINES" in projection
    and "clone_with_output_tail" in read("crates/nexus-domain/src/block.rs")
)
require("bounded_clone" in projection and (incremental_projection or legacy_bounded_projection),
        "projection snapshots neither bound full-history cloning nor publish ordered deltas")
block_domain = read("crates/nexus-domain/src/block.rs")
require("Arc<Vec<StyledLine>>" in block_domain,
        "block output is not shared across projection publications")
require("MAX_PLAIN_OUTPUT_CACHE_BYTES" in block_domain and "MAX_PLAIN_OUTPUT_CACHE_LINES" in block_domain,
        "command completion still builds an unbounded plain-output cache")
require("terminal_hard_wrap_ranges" in pane and "extend_wrap_breaks" not in pane,
        "terminal-column hard wrapping is absent")
for token in ["FontWeight::BOLD", ".bg(background)", "style.inverse", "style.faint"]:
    require(token in pane, f"ANSI terminal styling is incomplete: {token}")
require("scrollback_lines: 100_000" in config and "scrollback_max_estimated_mib: 96" in config,
        "large bounded terminal defaults are absent")
require("max_live_lines: 100_000" in config,
        "block projection retention default was not raised")
require("scrollback_lines = 100000" in example and "max_live_lines = 100000" in example,
        "example retention configuration is stale")

# PTY geometry and immediate restored context.
for token in ["pty_resize: Option<ResizeHandle>", "last_pty_dimensions", "sync_pty_dimensions"]:
    require(token in pane, f"PTY resize ownership missing: {token}")
require("if self.snapshot.blocks.is_empty()" in pane and "self.snapshot.blocks = snapshot.blocks.clone()" in pane,
        "active restored history is not seeded before tab switching")

# Host-scoped remote history and platform completion.
require("pub session_template_id: Option<String>" in history,
        "history request has no session-template scope")
require('Some(format!("ssh:{host_id}"))' in pane,
        "SSH history is not host-scoped")
require("ReadSmallFile" in ssh_service and "read_small_file" in ssh_sftp,
        "bounded remote history file reader is absent")
require(".bash_history" in pane and ".zsh_history" in pane and "parse_remote_shell_history" in pane,
        "remote shell-history merge is absent")
require("session_template_scope_separates_remote_host_history" in history,
        "host-scoped history regression test is absent")
require("pub remote_platform: Option<Arc<str>>" in ergonomics,
        "completion request has no remote-platform context")
for command in ['"apt"', '"apt-get"', '"apt-cache"', '"dpkg"', '"journalctl"']:
    require(command in ergonomics, f"remote platform completion spec missing: {command}")
require("ubuntu_remote_static_completion_exposes_apt_family" in ergonomics,
        "Ubuntu completion regression test is absent")

# Notifications and compact SSH rows.
for token in ["struct AppNotification", "notifications_open", "notification-feed", "notification-bell"]:
    require(token in workspace, f"notification feed token missing: {token}")
require("self.push_notification" in workspace and "push_ssh_log" in workspace,
        "SSH events are not routed into the general feed")
require("ssh_connection_log" not in workspace,
        "legacy SSH-panel diagnostic log remains")
require('.h(px(46.0))' in workspace and '.border_b_1()' in workspace,
        "compact full-width SSH host rows are absent")

# New-tab, window-close and empty-enter lifecycle.
require("PaneView::new_local_at_cwd" in workspace,
        "new local tabs do not inherit a selected CWD")
require("self.create_tab(self.active_tab.saturating_add(1)" in workspace,
        "new tab is not inserted to the right of the active tab")
require("on_window_should_close" in app and "should_close_window" in workspace,
        "whole-window running-process guard is absent")
require("window_close_pending" in workspace and "continue_window_close" in workspace,
        "sequential window-close confirmation is absent")
require("queue_empty_prompt" in session and "record_empty_prompt" in projection,
        "empty Enter is not carried through session/projection")
require("empty_prompt_creates_completed_zero_exit_block" in projection,
        "empty prompt regression test is absent")

# Per-block presentation is bounded and block-local.
for token in ["enum BlockSyntaxMode", "block_syntax_modes", "syntax_highlight_ranges"]:
    require(token in pane, f"block syntax selector missing: {token}")
require("text.len() > 16 * 1024" in pane,
        "block syntax presentation has no per-line bound")

require((ROOT / "docs/ITERATION_43_RENDER_PIPELINE_REMOTE_HISTORY_NOTIFICATIONS_2026-08-03.md").is_file(),
        "iteration-43 architecture document is missing")

print("Iteration 43 static validation passed")
