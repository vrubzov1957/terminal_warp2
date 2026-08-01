#!/usr/bin/env python3
"""Static iteration-31 acceptance checks for environments without Rust/macOS."""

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
        "crates/nexus-intelligence/src/open_target.rs",
        "pub fn open_local_target_with_system(",
        "pub fn open_local_target_with_system_checked(",
        "fn canonical_local_target(",
        "open_with_platform_checked(&path)",
    )
    require(
        "crates/nexus-intelligence/src/lib.rs",
        "open_local_target_with_system",
        "open_local_target_with_system_checked",
    )
    require(
        "crates/nexus-ui/src/actions.rs",
        'Some("NexusWorkspaceSearchBoundary && Input")',
        'KeyBinding::new(\n            "backspace",\n            CancelOverlay',
    )
    require(
        "crates/nexus-ui/src/pane.rs",
        "workspace_search_root: Option<PathBuf>",
        "opening_target: bool",
        "open_local_target_with_system_checked(&target)",
        "input.value().is_empty() || input_cursor_byte(&input) == 0",
        "self.close_overlay(true, window, cx);",
        '"Opening selected target…"',
        "ellipsize_middle_text(&cwd, 52)",
        ".max_w(px(340.0))",
        "queue_submit_private_with_source",
        "Palette::private_surface()",
        '"Connecting to terminal"',
        '"Warming up terminal"',
        '"terminal bootstrap worker completed"',
        '"terminal bootstrap phase changed"',
    )
    reject(
        "crates/nexus-ui/src/pane.rs",
        '"Semantic terminal unavailable"',
        '"Loading terminal"',
    )
    require(
        "crates/nexus-terminal/src/projection.rs",
        "percent_decode_str(url.path()).decode_utf8_lossy()",
        'PathBuf::from("/Users/dev/Проект")',
    )
    require(
        "crates/nexus-terminal/Cargo.toml",
        "percent-encoding.workspace = true",
    )
    require(
        "crates/nexus-session/src/session.rs",
        "suppress_shell_history: bool",
        "queue_submit_private_with_source",
        "let private_prefix = suppress_shell_history && !command.starts_with(' ');",
        "bytes.push(b' ');",
        '"shell integration warm-up reached fallback timeout"',
        '"resolved local shell profile"',
        '"session runtime workers ready"',
    )
    require(
        "assets/shell-integration/nexus-zsh-integration.zsh",
        "setopt HIST_IGNORE_SPACE",
    )
    require(
        "assets/shell-integration/nexus-bash-integration.bash",
        "ignorespace",
        "HISTCONTROL",
    )
    require(
        "crates/nexus-ui/src/theme.rs",
        "PRIVATE_SURFACE_HEX",
        "pub fn private_surface",
    )
    require(
        "crates/nexus-ui/src/workspace.rs",
        '"SSH"',
        '"Workspaces"',
        "side_panel_tab(",
        "Palette::accent_soft()",
        "PaneKind::LocalShell",
        "pane.current_cwd()",
        "self.remote_browser_path.is_none()",
        'child("← Hosts")',
        "assistant_settings_button(",
        ".border_color(if configured",
        '.child("!")',
        '"requesting native fullscreen transition; AppKit owns menu-bar and titlebar reveal"',
        "window.toggle_fullscreen();",
    )
    reject(
        "crates/nexus-ui/src/workspace.rs",
        '"Setup required"',
    )
    require(
        "crates/nexus-app/src/main.rs",
        "titlebar: Some(TitlebarOptions",
        "traffic_light_position: None",
    )
    check_toml()
    subprocess.run(
        [sys.executable, str(ROOT / "scripts/validate-iteration-30.py")],
        cwd=ROOT,
        check=True,
    )
    subprocess.run(
        [sys.executable, str(ROOT / "scripts/static-validate.py")],
        cwd=ROOT,
        check=True,
    )
    print("Iteration 31 static validation passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
