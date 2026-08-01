#!/usr/bin/env python3
"""Static architecture contracts for Nexus iteration 27.

This complements, but does not replace, cargo fmt/check/clippy/test and macOS UI
validation.
"""
from __future__ import annotations

import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ERRORS: list[str] = []


def require(condition: bool, message: str) -> None:
    if not condition:
        ERRORS.append(message)


def text(relative: str) -> str:
    return (ROOT / relative).read_text(errors="replace")


def main() -> int:
    manifest = tomllib.loads(text("Cargo.toml"))
    lock = tomllib.loads(text("Cargo.lock"))
    members = set(manifest["workspace"]["members"])
    required_members = {
        "crates/nexus-policy",
        "crates/nexus-activity",
        "crates/nexus-workspace-search",
        "crates/nexus-context",
        "crates/nexus-mcp",
        "tools/nexus-mcp-stdio",
    }
    require(required_members <= members, "iteration-27 workspace crates/tools are incomplete")
    lock_names = {package["name"] for package in lock["package"]}
    require(
        {
            "nexus-policy",
            "nexus-activity",
            "nexus-workspace-search",
            "nexus-context",
            "nexus-mcp",
            "nexus-mcp-stdio",
        }
        <= lock_names,
        "Cargo.lock does not contain every iteration-27 package",
    )

    policy = text("crates/nexus-policy/src/lib.rs")
    for marker in (
        "pub enum AccessLevel",
        "pub enum CapabilityClass",
        "AiAgent",
        "McpIntegration",
        "PlatformPlugin",
        "ResourceScope",
        "RequireApproval",
        "access_allows",
        "execute_access_does_not_implicitly_grant_write_access",
    ):
        require(marker in policy, f"generic policy lost marker {marker!r}")

    activity = text("crates/nexus-activity/src/lib.rs")
    for marker in (
        "pub enum ActivityItemRef",
        "TerminalBlock",
        "Search",
        "GitReview",
        "AiMessage",
        "ArchivedSession",
        "visible_window",
    ):
        require(marker in activity, f"reference activity model lost marker {marker!r}")

    search = text("crates/nexus-workspace-search/src/lib.rs")
    for marker in (
        'Command::new("rg")',
        'arg("--json")',
        "WalkBuilder",
        "CancellationToken",
        "max_results",
        "max_preview_bytes",
        "max_file_bytes",
        "is_sensitive_relative_path",
    ):
        require(marker in search, f"workspace search lost marker {marker!r}")
    require("Command::new(\"sh\")" not in search, "workspace search must not use shell interpolation")

    pane = text("crates/nexus-ui/src/pane.rs")
    actions = text("crates/nexus-ui/src/actions.rs")
    for marker in (
        "OpenWorkspaceSearch",
        "OpenQuickOpen",
        'KeyBinding::new("cmd-shift-f"',
        'KeyBinding::new("cmd-p"',
        'KeyBinding::new("ctrl-p", PreviousCommand',
        'KeyBinding::new("ctrl-n", NextCommand',
    ):
        require(marker in actions, f"omnibox/history action lost marker {marker!r}")
    for marker in (
        "workspace_search_draft",
        "programmatic_change",
        "refresh_workspace_search",
        "WorkspaceSearchRequest::interactive",
        "this live session",
        "new_restored_local",
        "new_restored_workspace",
        "new_restored_ssh",
    ):
        require(marker in pane, f"omnibox/session implementation lost marker {marker!r}")
    require("prefix == \"/\"" not in pane, "slash intent guessing must not be introduced")

    history = text("crates/nexus-history/src/lib.rs")
    for marker in (
        "const SCHEMA_VERSION: i64 = 3",
        "session_id: Option<SessionId>",
        "tab_lineage_id: Option<TabLineageId>",
        "user_commands_only",
        "idx_history_tab_lineage_time",
    ):
        require(marker in history, f"history identity/schema lost marker {marker!r}")

    workspace = text("crates/nexus-ui/src/workspace.rs")
    for marker in (
        "ClosedTabKind",
        "recently_closed",
        "ReopenClosedTab",
        "pending_reopen",
        "new session; the previous process is not restored",
    ):
        require(marker in workspace, f"closed-session flow lost marker {marker!r}")

    context = text("crates/nexus-context/src/lib.rs")
    for marker in (
        "pub struct ContextGateway",
        "External callers never choose an arbitrary root",
        "ContextLimits",
        "ContextEnvelope",
        "disclose_absolute_paths",
    ):
        require(marker in context, f"context gateway lost marker {marker!r}")

    mcp = text("crates/nexus-mcp/src/lib.rs")
    tool_section = mcp.split("fn tools(&self)", 1)[1].split("fn read_resource", 1)[0]
    for tool in (
        "nexus_get_active_context",
        "nexus_get_recent_history",
        "nexus_search_history",
        "nexus_search_workspace",
        "nexus_get_last_failure",
    ):
        require(tool in tool_section, f"read-only MCP tool missing: {tool}")
    for forbidden in (
        "run_command",
        "write_file",
        "apply_patch",
        "git_push",
        "ssh_connect",
        "read_secret",
    ):
        require(forbidden not in tool_section, f"mutating MCP tool advertised: {forbidden}")
    for marker in (
        '"2025-11-25"',
        "validate_arguments",
        "constant_time_eq",
        "MAX_IPC_MESSAGE_BYTES",
        "socket_path",
        "notifications/initialized",
    ):
        require(marker in mcp, f"MCP boundary lost marker {marker!r}")

    bridge = text("tools/nexus-mcp-stdio/src/main.rs")
    for marker in (
        "read_bounded_line",
        "MAX_MESSAGE_BYTES",
        "response.is_null()",
        "eprintln!",
    ):
        require(marker in bridge, f"stdio bridge lost marker {marker!r}")

    config = tomllib.loads(text("config/nexus.example.toml"))
    server = config["mcp"]["server"]
    require(server["enabled"] is False, "MCP server must be disabled by default")
    require(server["allow_command_history"] is False, "MCP command history must be opt-in")
    require(server["allow_workspace_search"] is False, "MCP workspace search must be opt-in")
    require(server["allow_failure_summary"] is False, "MCP failure summary must be opt-in")
    require(server["allow_block_output"] is False, "MCP block output must be opt-in")
    require(server["disclose_host_labels"] is False, "MCP host labels must be hidden by default")
    require(config["session_archive"]["persist_output"] is False, "archive output must default off")
    require(config["workspace_search"]["fts_accelerator"] is False, "unimplemented FTS must not be enabled")

    for path in (
        "docs/MCP_IMPLEMENTATION_BASELINE.md",
        "docs/adr/0024-context-omnibox-session-history-read-only-mcp.md",
        "docs/ITERATION_27_CONTEXT_OMNIBOX_MCP_SESSION_HISTORY_2026-08-01.md",
        "docs/specs/TZ_Addendum_F_Omnibox_MCP_SessionHistory-chatgpt.md",
        "docs/specs/TZ_Addendum_F_Omnibox_MCP_SessionHistory.md",
        "docs/specs/TZ_Addendum_F_Omnibox_MCP_SessionHistory-opus.md",
    ):
        require((ROOT / path).is_file(), f"missing iteration-27 document: {path}")

    if ERRORS:
        print("Iteration 27 validation failed:", file=sys.stderr)
        for error in ERRORS:
            print(f"- {error}", file=sys.stderr)
        return 1
    print("Iteration 27 static contracts passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
