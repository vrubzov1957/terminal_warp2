#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 86."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FAILURES: list[str] = []
PASSED = 0


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def check(name: str, condition: bool, detail: str = "") -> None:
    global PASSED
    if condition:
        PASSED += 1
        print(f"PASS: {name}" + (f" — {detail}" if detail else ""))
    else:
        FAILURES.append(name + (f": {detail}" if detail else ""))
        print(f"FAIL: {name}" + (f" — {detail}" if detail else ""))


workspace = read("crates/nexus-ui/src/workspace.rs")
context = read("crates/nexus-context/src/lib.rs")
ergo = read("crates/nexus-ergonomics/src/lib.rs")
next_command = read("crates/nexus-ergonomics/src/next_command.rs")
project_lib = read("crates/nexus-project-workspace/src/lib.rs")
project_model = read("crates/nexus-project-workspace/src/model.rs")
project_registry = read("crates/nexus-project-workspace/src/registry.rs")
project_service = read("crates/nexus-project-workspace/src/service.rs")
ai = read("crates/nexus-ai/src/lib.rs")
askpass = read("crates/nexus-ssh/src/askpass.rs")
ssh_model = read("crates/nexus-ssh/src/model.rs")
openssh = read("crates/nexus-ssh/src/openssh.rs")
ssh_service = read("crates/nexus-ssh/src/service.rs")
sftp = read("crates/nexus-ssh/src/sftp.rs")
ssh_store = read("crates/nexus-ssh/src/store.rs")
root_manifest = read("Cargo.toml")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))

# Concrete target-Mac compile blocker from it85compile.md.
check(
    "GPUI drag-move listener has the concrete pinned-API event type",
    "DragMoveEvent" in workspace
    and "event: &DragMoveEvent<TabDragPayload>" in workspace
    and ".on_drag_move::<TabDragPayload>" in workspace
    and "event.drag(cx)" in workspace,
)
check(
    "typed GPUI tab drag keeps one framework drop path without raw pressed-button fallback",
    ".on_drop::<TabDragPayload>" in workspace
    and "event.drag(cx)" in workspace
    and "pressed_button" not in workspace[workspace.find("fn render_top_bar"):workspace.find("fn render_top_bar") + 22000],
)

# nexus-context: all nine hidden/visible pedantic findings represented by the supplied run are
# prevented without narrowing timestamp correctness.
check(
    "context documentation marks API/database identifiers as code",
    "`GPUI`" in context and "`PTY`" in context and "`SQLite`" in context,
)
check(
    "context Result-returning active_context does not duplicate must_use",
    "#[must_use]\n    pub fn active_context" not in context,
)
check(
    "context path redaction accepts Path rather than PathBuf references",
    "path: Option<&Path>" in context
    and "workspace_root: Option<&Path>" in context
    and "display_root: Option<&Path>" in context,
)
check(
    "context timestamps avoid i128-to-i64 truncating casts",
    "unix_timestamp_nanos() as i64" not in context
    and "fn timestamp_millis(value: OffsetDateTime) -> i64" in context
    and ".saturating_add(i64::from(value.millisecond()))" in context,
)
check(
    "context history error mapper borrows the error",
    "fn map_history_error(error: &HistoryError)" in context,
)

# nexus-ergonomics.
check(
    "NextCommandState derives Default rather than manual impl",
    "#[derive(Clone, Debug, Default)]\npub enum NextCommandState" in next_command
    and "#[default]\n    Idle" in next_command
    and "impl Default for NextCommandState" not in next_command,
)
check(
    "next-command probability conversion is localized without changing its f32 API",
    "ZERO_STATE_MIN_PROBABILITY: f32" in next_command
    and "PREFIX_MIN_PROBABILITY: f32" in next_command
    and "fn observation_ratio(observations: u32, total: u32) -> f32" in next_command
    and "#[allow(clippy::cast_precision_loss)]" in next_command
    and "candidate.observations as f32" not in next_command,
)
check(
    "editor snapshot excessive-bools exception is local and documented",
    "independent snapshots of editor/input state" in ergo
    and "#[allow(clippy::struct_excessive_bools)]" in ergo,
)
check(
    "environment cache refresh borrows cache/digest at call boundary",
    "digest: &str" in ergo
    and (
        "caches: &Arc<RwLock<HashMap<String, Option<Vec<String>>>>>" in ergo
        or "caches: &EnvironmentPathCaches" in ergo
    ),
)
check(
    "ergonomics reported boolean/history ownership warnings are repaired",
    "token.command_position == false" not in ergo
    and "entry: &HistoryEntry" in ergo
    and "candidate_from_history(request, token, &entry)" in ergo,
)
check(
    "ergonomics zero-sized map became a set",
    "BTreeSet::<String>::new()" in ergo and "BTreeMap::<String, ()>::new()" not in ergo,
)
check(
    "completion match positions avoid usize-to-u32 truncating casts",
    "fn saturating_u32_index(index: usize) -> u32" in ergo
    and ".map(saturating_u32_index)" in ergo
    and "index as u32" not in ergo,
)
check(
    "ergonomics Option fallback and executable filter use current Clippy forms",
    ".map_or_else(" in ergo
    and "&& let Some(name) = path.file_name().and_then(|value| value.to_str())" in ergo,
)

# project workspace.
check("project-workspace SQLite doc lint repaired", "`SQLite`" in project_lib)
check(
    "project activation capability matrix has a local rationale",
    "Independent file/executable probes intentionally form a capability matrix" in project_model
    and "#[allow(clippy::struct_excessive_bools)]" in project_model,
)
check(
    "project registry bool/timestamp conversions are explicit",
    "i64::from(definition.diagnostics.iter().any(|item| item.blocking))" in project_registry
    and "unix_timestamp_nanos()" not in project_registry
    and "i64::from(now.millisecond())" in project_registry,
)
check(
    "project service avoids map-unwrap and default-field reassign patterns from target log",
    "ProjectDirs::from(\"dev\", \"nexus\", \"NexusTerminal\").map_or_else(" in project_service
    and "name.clone_into(&mut file.name)" in project_service
    and "let mut file = WorkspaceFile {" in project_service
    and "file.workspace_id = Some(ProjectWorkspaceId::new())" not in project_service,
)

# AI.
check("AI OpenRouter doc lint repaired", "`OpenRouter` preset" in ai)
check(
    "structured command parser avoids double must_use and map-unwrap",
    "#[must_use]\npub fn parse_command_suggestion_json_result" not in ai
    and ".map_or(value, str::trim);" in ai,
)
check(
    "credential I/O mapper borrows std::io::Error",
    "fn credential_io_error(action: &str, error: &std::io::Error)" in ai
    and "credential_io_error(\"read encrypted credentials\", &error)" in ai,
)

# SSH inventory from the supplied Clippy output.
check(
    "askpass uses readable duration units and borrowed reference/router inputs",
    "Duration::from_mins(2)" in askpass
    and "password_reference: &PasswordReference" in askpass
    and "prompt_router: &Arc<PromptRouter>" in askpass,
)
check(
    "RemotePath join and local filename fallback satisfy current pedantic lints",
    "#[must_use]\n    pub fn join(&self, child: &str) -> Result<Self, String>" not in ssh_model
    and "path.file_name().map_or_else(" in ssh_model,
)
check(
    "OpenSSH broker borrows hosts/forward specs and keeps ControlMaster docs formatted",
    "pub fn connect(&mut self, host: &SshHost)" in openssh
    and "let key = connection_key(host);" in openssh
    and "pub fn start_forward(&mut self, spec: &ForwardSpec)" in openssh
    and "`ControlMaster`" in openssh,
)
check(
    "OpenSSH poll/read/hash patterns match current Clippy guidance",
    ".filter(|(_, connection)| !self.check(connection))" in openssh
    and "ErrorKind::Interrupted => {}" in openssh
    and "String::with_capacity(24)" in openssh
    and ".map(|byte| format!(\"{byte:02x}\"))" not in openssh,
)
check(
    "SSH command queue boxes its largest save-host payload",
    "SaveHost(Box<SshHostDraft>" in ssh_service
    and "ServiceCommand::SaveHost(Box::new(draft), reply)" in ssh_service,
)
check(
    "SSH remote-edit queue consumes the path safely with rollback key retained",
    "let rollback_key = key.clone();" in ssh_service
    and (
        "ServiceCommand::StartRemoteEdit { id, host_id, path }" in ssh_service
        or "ServiceCommand::StartRemoteEdit {\n            id,\n            host_id,\n            path," in ssh_service
    )
    and "remove(&rollback_key)" in ssh_service,
)
check(
    "SSH public boolean results are must_use",
    "#[must_use]\n    pub fn cancel_transfer" in ssh_service
    and "#[must_use]\n    pub fn respond_to_prompt" in ssh_service,
)
check(
    "SSH worker ownership exceptions are local rather than workspace-wide",
    "Worker entrypoint intentionally owns all thread-lifetime resources" in ssh_service
    and "Remote-edit worker owns its path" in ssh_service
    and root_manifest.count("needless_pass_by_value = \"allow\"") == 0,
)
check(
    "SSH long duration and transfer fingerprint buffer follow Clippy guidance",
    "Duration::from_hours(12)" in ssh_service
    and "vec![0_u8; 64 * 1024]" in ssh_service
    and "let mut buffer = [0_u8; 64 * 1024];" not in ssh_service,
)
check(
    "SSH queue error mapper borrows TrySendError",
    "fn map_try_send(error: &flume::TrySendError<ServiceCommand>)" in ssh_service,
)
check(
    "SFTP packet length conversions are checked",
    "u32::try_from(length).unwrap_or(u32::MAX)" in sftp
    and "let payload_len = u32::try_from(payload.len())" in sftp
    and "payload.len() as u32" not in sftp,
)
check(
    "SFTP duplicate error arms and map-unwrap fallbacks are repaired",
    "(Err(error), _) | (Ok(_), Err(error)) => Err(error)" in sftp
    and sftp.count(".map_or_else(") >= 3,
)
check(
    "SFTP approximate transfer telemetry has a narrowly scoped precision rationale",
    "Transfer-rate telemetry is approximate by design" in sftp
    and "#[allow(clippy::too_many_arguments, clippy::cast_precision_loss)]" in sftp,
)
check(
    "SSH store preserves three-state runtime rollback without Option<Option>",
    "enum RuntimeBeforeDelete" in ssh_store
    and "Present(Option<i64>)" in ssh_store
    and "Option<Option<i64>>" not in ssh_store,
)
check(
    "SSH store removes unused self/redundant closure/sign-loss patterns",
    "fn read_host_file_raw(path: &Path)" in ssh_store
    and "entries.sort_by_key(std::fs::DirEntry::file_name);" in ssh_store
    and "let port = u16::try_from(port_value).unwrap_or(22);" in ssh_store
    and "clamp(1, 65_535) as u16" not in ssh_store,
)

# Do not 'solve' the target lint inventory by weakening the workspace lint contract.
check(
    "workspace pedantic lint policy remains enabled",
    'pedantic = { level = "warn", priority = -1 }' in root_manifest
    and 'all = { level = "warn", priority = -1 }' in root_manifest,
)
check(
    "iteration-86 validator is wired before native Cargo gates",
    "python3 scripts/validate-iteration-86.py" in check_sh
    and check_sh.find("validate-iteration-86.py") < check_sh.find("cargo fmt --all"),
)
check(
    "iteration-86 metadata and repository report are registered",
    project.get("iteration", 0) >= 86
    and project.get("candidate_path", "").endswith(f"iteration-{project.get('iteration')}-work")
    and (ROOT / "docs/ITERATION_86_NATIVE_COMPILE_CLIPPY_REPAIR_2026-08-10.md").exists()
    and (ROOT / "docs/iteration_reports/nexus-terminal-iteration-86-report.md").exists(),
)

if FAILURES:
    print(f"\nIteration 86 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 86 validation passed: {PASSED}/{PASSED}")
