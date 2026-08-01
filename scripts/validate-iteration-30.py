#!/usr/bin/env python3
"""Static iteration-30 acceptance checks for environments without Rust/macOS."""

from __future__ import annotations

import pathlib
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(path: str, *needles: str) -> None:
    text = read(path)
    missing = [needle for needle in needles if needle not in text]
    if missing:
        raise AssertionError(f"{path}: missing {missing}")


def reject(path: str, *needles: str) -> None:
    text = read(path)
    found = [needle for needle in needles if needle in text]
    if found:
        raise AssertionError(f"{path}: forbidden legacy markers remain: {found}")


def check_toml() -> None:
    for path in sorted(ROOT.rglob("*.toml")):
        if any(part in {"target", ".git"} for part in path.parts):
            continue
        with path.open("rb") as handle:
            tomllib.load(handle)


def main() -> int:
    require(
        "crates/nexus-ui/src/semantic_output.rs",
        "struct AnsiIpv4Colorizer",
        "update_foreground_from_sgr",
        "pub(crate) fn ipv4_ranges",
        "control_payloads_are_not_scanned",
        "candidate_survives_read_boundary",
        "38;2;203;166;247",
    )
    reject(
        "crates/nexus-ui/src/semantic_output.rs",
        "VecDeque",
        "line_has_escape",
        "ansi_owned_line_is_passed_through",
    )
    require(
        "crates/nexus-ui/src/theme.rs",
        "IP_ADDRESS_HEX",
        "pub fn ip_address",
    )
    require(
        "crates/nexus-ui/src/pane.rs",
        "IpSemanticColorReader::new(reader)",
        "open_local_target_with_system_checked",
        "target_open_generation",
        "input.value().is_empty() || input_cursor_byte(&input) == 0",
        "is_backspace_key(key)",
        "snapshot_has_meaningful_activity",
        "Palette::ip_address()",
        "SessionEvent::ReaderClosed",
        "self.snapshot.interaction_mode = InteractionMode::Disconnected",
    )
    reject(
        "crates/nexus-ui/src/pane.rs",
        "snapshot_activity_revision",
        "is_ipv4_address",
    )
    require(
        "crates/nexus-session/src/session.rs",
        "event_tx.send(SessionEvent::ReaderClosed)",
        "event_tx.send(SessionEvent::ChildExited(code))",
        "panic_event_tx.send(SessionEvent::PaneCrashed",
    )
    reject(
        "crates/nexus-session/src/session.rs",
        "try_send(SessionEvent::ReaderClosed)",
        "try_send(SessionEvent::ChildExited",
        "try_send(SessionEvent::PaneCrashed",
    )
    require(
        "crates/nexus-ssh/src/store.rs",
        "pub fn delete(&mut self, id: SshHostId)",
        "rollback_host_delete",
        "restore_optional_file",
        ".deleting",
        "delete_removes_host_runtime_and_device_binding",
    )
    require(
        "crates/nexus-project-workspace/src/service.rs",
        "pub fn rename(",
        "pub fn delete_definition(",
        "nexus-delete",
        "delete_definition_removes_only_nexus_owned_config_and_registry_record",
    )
    require(
        "crates/nexus-ui/src/workspace.rs",
        "let panel_width = 320.0",
        "side_panel_icon_button",
        "assistant_settings_button",
        "Delete host",
        "Delete workspace",
        "+ SSH Server",
        "refresh_remote_directory",
        "ssh_presence_status",
        '"session ended"',
        "Open configuration file",
    )
    reject(
        "crates/nexus-ui/src/workspace.rs",
        "forget-project-workspace",
        'sidebar_button("ssh-import"',
        'sidebar_button("ssh-upload"',
    )
    require(
        "crates/nexus-ssh/src/openssh.rs",
        "self.event_tx.send(SshEvent::ConnectionStatus",
    )
    require(
        "crates/nexus-ssh/src/service.rs",
        ".send(SshEvent::TransferUpdated(final_snapshot))",
    )
    require("assets/mascot/nexus-mascot.toml", "frame_hold = 8")
    check_toml()
    subprocess.run(
        [sys.executable, str(ROOT / "scripts/validate-iteration-28.py")],
        cwd=ROOT,
        check=True,
    )
    subprocess.run(
        [sys.executable, str(ROOT / "scripts/static-validate.py")],
        cwd=ROOT,
        check=True,
    )
    print("Iteration 30 static validation passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
