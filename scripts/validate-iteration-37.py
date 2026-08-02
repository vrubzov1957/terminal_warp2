#!/usr/bin/env python3
"""Dependency-free contracts for iteration 37 UX and input-routing corrections."""
from __future__ import annotations

from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[1]
ERRORS: list[str] = []


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8", errors="replace")


def require(path: str, *markers: str) -> None:
    content = read(path)
    for marker in markers:
        if marker not in content:
            ERRORS.append(f"{path}: missing marker {marker!r}")


def forbid(path: str, *markers: str) -> None:
    content = read(path)
    for marker in markers:
        if marker in content:
            ERRORS.append(f"{path}: forbidden marker returned {marker!r}")


def main() -> int:
    require(
        "crates/nexus-ui/src/pane.rs",
        "shell_diagnostics_enabled",
        "OverlayKind::WorkspaceSearch",
        "workspace_search_matches",
        "all_matches: Arc<[WorkspaceSearchMatch]>",
        "workspace_search_path_key",
        ".overflow_y_scrollbar()",
        'id("mini-app-argument-tags")',
        'id("mini-app-argument-editor")',
        '"Add argument"',
        "toggle_skill_gui_argument_editor",
        "remove_skill_gui_argument",
        ".max_w(px(360.0))",
        "cx.stop_propagation();\n                                if let Some(overlay)",
        "overlay_enter_artifact_preserves_ranked_selection_until_accept",
        "internal_and_nested_mode_drafts_skip_shell_diagnostics",
        "workspace_search_identity_is_file_scoped",
    )
    forbid(
        "crates/nexus-ui/src/pane.rs",
        "id: found.stable_key(),",
        ".overflow_y_scroll()\n                .track_scroll(content_scroll)",
    )
    require(
        "crates/nexus-ui/src/workspace.rs",
        "settings_tab_open: bool",
        "self.settings_tab_open = true",
        "self.settings_tab_open = false",
        "settings_section_matches",
        "render_settings_search_results",
        'id(("settings-search-result"',
        "this.activate_persisted_tab(",
        ".pl(px(52.0))",
        ".pr(px(48.0))",
        "settings_search_matches_right_hand_setting_rows",
    )
    forbid(
        "crates/nexus-ui/src/workspace.rs",
        "linear_gradient(",
        "linear_color_stop(",
    )
    require(
        "crates/nexus-ui/src/theme.rs",
        "PRIVATE_SURFACE_HEX: u32 = 0x202a35",
    )

    mascot = tomllib.loads(read("assets/mascot/nexus-mascot.toml"))
    if mascot.get("state", {}).get("idle", {}).get("frame_hold", 0) < 8:
        ERRORS.append("idle mascot animation must retain frame_hold >= 8")

    if ERRORS:
        print("Iteration 37 validation failed:")
        for error in ERRORS:
            print(f"- {error}")
        return 1
    print("Iteration 37 static validation passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
