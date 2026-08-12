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
history = text("crates/nexus-history/src/lib.rs")
projection = text("crates/nexus-terminal/src/projection.rs")
session_profile = text("crates/nexus-session/src/profile.rs")
session = text("crates/nexus-session/src/session.rs")
ssh_model = text("crates/nexus-ssh/src/model.rs")
openssh = text("crates/nexus-ssh/src/openssh.rs")
notifications = text("crates/nexus-ui/src/desktop_notifications.rs")
services = text("crates/nexus-ui/src/services.rs")
check_sh = text("scripts/check.sh")
project = text(".llm/project.json")
project_metadata = json.loads(project)

# A fresh managed pane must know it is SSH before prefetch_shell_history runs. Otherwise
# the constructor falls through to local shell-file history until the first PTY snapshot.
constructor_start = pane.index("fn new_with_command(")
constructor_end = pane.index("fn subscribe_composer", constructor_start)
constructor = pane[constructor_start:constructor_end]
require("initial_snapshot.pane_kind = command.pane_kind.clone();" in constructor,
        "fresh pane does not seed pane_kind from SessionCommand")
require("initial_snapshot.cwd_is_remote = matches!(&command.pane_kind, PaneKind::Ssh { .. });" in constructor,
        "fresh pane does not seed remote context before SSH PTY attach")
require(constructor.index("initial_snapshot.pane_kind = command.pane_kind.clone();")
        < constructor.index("view.prefetch_shell_history(window, cx);"),
        "SSH identity is still applied after history prefetch")
require("self.performer.snapshot.cwd_is_remote = remote;" in projection,
        "projection pane identity does not authoritatively mark SSH remote context")

# Persistent history and the in-process hot cache are both scoped by the stable ssh:<host-id>
# session template. Up/Down may share same-host commands but not local/other-host entries.
for token in [
    "pub fn hot_candidates_for_session_template(",
    "session_template_id: Some(session_template_id.to_owned()),",
    "remote_context,",
    "user_commands_only: true,",
    "session_template_scope_separates_remote_host_history",
]:
    require(token in history, f"host-scoped hot history contract missing: {token}")
nav_start = pane.index("fn navigate_prompt_history(")
nav_end = pane.index("fn apply_prompt_history_value(", nav_start)
nav = pane[nav_start:nav_end]
for token in [
    "PaneKind::Ssh { .. }",
    "hot_candidates_for_session_template(",
    "Some(true)",
    ".chain(hot_host_history)",
    ".chain(self.external_prompt_history.iter().cloned())",
]:
    require(token in nav, f"SSH Up/Down history sharing contract missing: {token}")

# OpenSSH ControlMaster/probe greeting bytes must survive as bounded pre-session projection
# data and use the existing separate SSH startup card rather than becoming command output.
for token in [
    "pub startup_output: Vec<u8>",
    "with_startup_output",
]:
    require(token in session_profile, f"SessionCommand startup prelude missing: {token}")
require("profile.startup_output.clone()" in session,
        "session worker does not pass startup prelude to projection")
require("engine.advance(&startup_output);" in session,
        "projection does not receive startup prelude before PTY bytes")
require("pub startup_output: Vec<u8>" in ssh_model,
        "SSH terminal spec does not carry startup output")
for token in [
    "connection_welcome: Vec<u8>",
    "captured_connection_welcome(&stderr_capture)",
    "filtered_connection_welcome(stdout[..marker_offset].as_bytes())",
    "filtered_connection_welcome(stderr.as_bytes())",
    "append_startup_output(&mut startup_output, &probe.startup_output)",
    ".with_startup_output(spec.startup_output.clone())",
    "WELCOME_CAPTURE_LIMIT",
    "connection_welcome_preserves_server_banner_and_drops_local_known_hosts_notice",
]:
    require(token in openssh, f"SSH welcome preservation contract missing: {token}")
require("Remote server welcome" in pane,
        "SSH startup output no longer has a separate welcome-card presentation")

# Desktop completion events are focus-aware at the GPUI window boundary and dispatch outside
# the UI thread through a bounded queue. Notification bodies deliberately omit command text.
for token in [
    "window.is_window_active()",
    "desktop_completion_notification(",
    "Command completed successfully",
    "Command finished with exit code {code}",
]:
    require(token in pane, f"focus-aware completion notification contract missing: {token}")
require("block.command" not in pane[pane.index("fn desktop_completion_notification("):pane.index("fn exact_timeline_tail_offset")],
        "desktop completion helper leaks command text into notification content")
for token in [
    "NOTIFICATION_QUEUE_CAPACITY",
    "nexus-desktop-notifications",
    "try_send(request)",
    "/usr/bin/osascript",
    "sound name \\\"default\\\"",
    "notify-send",
    "sound-name:complete",
    "powershell.exe",
    "ToastNotificationManager",
]:
    require(token in notifications, f"desktop notification backend contract missing: {token}")
require("desktop_notifications: DesktopNotificationService" in services,
        "desktop notification service is not app-scoped")

require(project_metadata.get("iteration", 0) >= 109,
        "project metadata predates iteration 109")
require("validate-iteration-109.py" in check_sh, "check pipeline does not include iteration 109")
require(
    (ROOT / "docs/ITERATION_109_SSH_HISTORY_WELCOME_NOTIFICATIONS_2026-08-12.md").is_file(),
    "iteration-109 architecture note is missing",
)

print("Iteration 109 static validation passed")
