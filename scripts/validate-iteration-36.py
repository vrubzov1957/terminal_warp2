#!/usr/bin/env python3
"""Dependency-free contracts for iteration 36.

This validator does not replace Cargo/Clippy/tests. It protects the source-level
integration points that are easy to regress while packaging without Rust.
"""

from __future__ import annotations

import hashlib
import json
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ERRORS: list[str] = []


def read(path: str) -> str:
    target = ROOT / path
    if not target.is_file():
        ERRORS.append(f"missing file: {path}")
        return ""
    return target.read_text(encoding="utf-8", errors="replace")


def require(path: str, *markers: str) -> None:
    text = read(path)
    missing = [marker for marker in markers if marker not in text]
    if missing:
        ERRORS.append(f"{path}: missing {missing}")


def forbid(path: str, *markers: str) -> None:
    text = read(path)
    present = [marker for marker in markers if marker in text]
    if present:
        ERRORS.append(f"{path}: forbidden markers returned {present}")


def validate_skill_hash(package: str) -> None:
    root = ROOT / "assets" / "skills" / package
    manifest_path = root / "skill.toml"
    entrypoint_path = root / "main.lua"
    try:
        manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
        expected = manifest["integrity"]["entrypoint_sha256"]
        actual = hashlib.sha256(entrypoint_path.read_bytes()).hexdigest()
        if actual != expected:
            ERRORS.append(
                f"{package}: main.lua hash mismatch: expected {expected}, actual {actual}"
            )
    except Exception as error:  # noqa: BLE001
        ERRORS.append(f"{package}: invalid package metadata: {error}")


def main() -> int:
    require(
        "crates/nexus-picker/src/lib.rs",
        "Commands,",
        "Skills,",
    )
    require(
        "crates/nexus-ui/src/pane.rs",
        "const INTERNAL_COMMANDS",
        'name: "/skill"',
        "open_internal_commands",
        "OverlayKind::Commands",
        "is_internal_command_draft",
        "known_internal_command",
        "Type / to see available commands",
        "GitReviewLayout",
        "SplitLine",
        "git_review_layout_button",
        "git-review-hide-files",
        "git-review-show-files",
        "workspace-search-review-overlay",
        "build_workspace_search_preview",
        "@@ lines {}–{} @@",
        "workspace-search-review-open-file",
        "workspace-search-review-reveal-file",
        "close_workspace_search_review",
        "Mini-app completion blocks",
        "Completion block: {}",
        "append_mini_app_result_block",
        "brief_status",
    )
    require(
        "crates/nexus-skills/src/runtime.rs",
        "`print` is bounded by the output byte budget",
        "ordinary_print_output_does_not_consume_privileged_host_call_budget",
    )
    forbid(
        "crates/nexus-skills/src/runtime.rs",
        "print_state.host_call()",
    )
    require(
        "crates/nexus-ui/src/workspace.rs",
        '"Mini-app completion blocks"',
        "emit_completion_block",
    )
    require(
        "docs/SKILLS_MINI_APPS_QUICKSTART.md",
        "Typing `/` opens the internal-command picker",
        "Settings → General → Mini-app completion blocks",
    )
    require(
        "assets/skills/workspace-inventory/README.md",
        "selecting **/skill**",
    )

    pane = read("crates/nexus-ui/src/pane.rs")
    if pane.count("OverlayKind::Commands") < 8:
        ERRORS.append("internal command overlay is not integrated across input/render paths")
    if ".overflow_x_scrollbar()" not in pane or ".whitespace_nowrap()" not in pane:
        ERRORS.append("split/search review must retain no-wrap horizontal scrolling")
    if "rgba_opacity_local(Palette::accent(), 0.30)" not in pane:
        ERRORS.append("search-match word highlighting is missing")
    if "rgba_opacity_local(foreground, 0.25)" not in pane:
        ERRORS.append("split diff changed-span highlighting is missing")

    for package in ("workspace-inventory", "media-batch-converter"):
        validate_skill_hash(package)
        compat = ROOT / "assets" / "skills" / package / "compat.json"
        try:
            json.loads(compat.read_text(encoding="utf-8"))
        except Exception as error:  # noqa: BLE001
            ERRORS.append(f"{package}: invalid compat.json: {error}")

    mascot = tomllib.loads((ROOT / "assets/mascot/nexus-mascot.toml").read_text())
    if mascot.get("state", {}).get("idle", {}).get("frame_hold", 0) < 8:
        ERRORS.append("idle mascot animation regressed below the established frame hold")

    if ERRORS:
        print("Iteration 36 validation failed:")
        for error in ERRORS:
            print(f"- {error}")
        return 1

    print("Iteration 36 static validation passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
