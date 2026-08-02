#!/usr/bin/env python3
"""Dependency-free iteration-33 source and package contract checks.

These checks are intentionally narrower than cargo fmt/check/clippy/test. They
make malformed packages and accidental regression to Rust-owned binary profiles
fail early when the pinned toolchain is unavailable.
"""

from __future__ import annotations

import hashlib
import json
import pathlib
import re
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[1]
SKILLS = ROOT / "crates/nexus-skills/src"


def text(path: pathlib.Path | str) -> str:
    path = ROOT / path if isinstance(path, str) else path
    return path.read_text(encoding="utf-8")


def require(path: str, *needles: str) -> None:
    value = text(path)
    missing = [needle for needle in needles if needle not in value]
    if missing:
        raise AssertionError(f"{path}: missing {missing}")


def reject(path: pathlib.Path | str, *needles: str) -> None:
    value = text(path)
    found = [needle for needle in needles if needle in value]
    if found:
        raise AssertionError(f"{path}: forbidden markers {found}")


def sha256(path: pathlib.Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def literal_binary_calls(source: str) -> set[str]:
    pattern = re.compile(
        r"(?:host|nexus|api)\.process\.(?:run|invoke)\(\s*[\"']([^\"']+)[\"']"
    )
    return set(pattern.findall(source))


def check_package(package: pathlib.Path) -> None:
    for name in ("skill.toml", "main.lua", "README.md"):
        if not (package / name).is_file():
            raise AssertionError(f"{package.relative_to(ROOT)}: missing {name}")

    with (package / "skill.toml").open("rb") as stream:
        manifest = tomllib.load(stream)
    assert manifest["schema_version"] == 1
    assert manifest.get("kind", "mini_app") == "mini_app"
    entrypoint = package / manifest.get("entrypoint", "main.lua")
    assert entrypoint.is_file()
    expected = manifest["integrity"]["entrypoint_sha256"].lower()
    actual = sha256(entrypoint)
    assert expected == actual, f"{package.name}: entrypoint hash mismatch"

    permissions = manifest.get("permissions", {})
    assert permissions.get("fs_scope", "cwd_recursive") in {
        "none",
        "cwd_recursive",
        "explicit_paths",
    }
    assert permissions.get("max_level", "read") in {
        "read",
        "write",
        "network",
        "full",
    }
    if permissions.get("network", False):
        assert permissions.get("max_level") in {"network", "full"}

    assert not manifest.get("commands"), f"{package.name}: legacy commands are forbidden"
    capabilities = manifest.get("capabilities", {})
    assert not capabilities.get("process_profiles"), (
        f"{package.name}: Rust-owned process profiles are forbidden"
    )

    binaries = manifest.get("binaries", [])
    declared: set[str] = set()
    for binary in binaries:
        binary_id = binary.get("id") or binary.get("name") or binary.get("program")
        program = binary.get("program") or binary.get("name")
        assert binary_id and program
        assert "/" not in program and "\\" not in program
        declared.add(binary_id)
        declared.add(program)
        assert binary.get("access", "read") in {"read", "write"}
        has_version_policy = any(
            key in binary
            for key in ("min_version", "tested_version", "max_version", "version_regex")
        )
        if has_version_policy:
            assert binary.get("version_probe") or binary.get("check_cmd")
        if binary.get("required_capabilities"):
            assert binary.get("capability_probe")

    source = text(entrypoint)
    assert "host or nexus" in source
    calls = literal_binary_calls(source)
    undeclared = calls - declared
    assert not undeclared, f"{package.name}: undeclared binary calls {sorted(undeclared)}"

    compat = package / "compat.json"
    if compat.exists():
        parsed = json.loads(text(compat))
        assert parsed["skill_version"] == manifest["version"]
        assert isinstance(parsed.get("verified", []), list)


def main() -> int:
    root = tomllib.loads(text("Cargo.toml"))
    assert "crates/nexus-skills" in root["workspace"]["members"]
    assert root["workspace"]["dependencies"]["mlua"]["features"] == ["luau", "send"]

    require(
        "crates/nexus-picker/src/lib.rs",
        "Skills,",
    )
    require(
        "crates/nexus-ui/src/pane.rs",
        "OverlayKind::Skills",
        ".overflow_y_scrollbar()",
        '"Installed skills and mini-apps"',
        'value == "/" || cursor <= 1',
        '"Allow once"',
        '"Deny"',
    )
    reject("crates/nexus-ui/src/pane.rs", ".max_h(px(220.0))\n                                .overflow_y_scroll()")

    require(
        "crates/nexus-skills/src/manifest.rs",
        "pub struct MiniAppPermissions",
        "pub enum FsScope",
        "pub enum PermissionLevel",
        "pub struct BinaryRequirement",
        "pub enum BinaryAccess",
        "entrypoint_sha256",
        "min_version",
        "tested_version",
        "max_version",
        "version_regex",
        "required_capabilities",
        "declares version constraints without version_probe or check_cmd",
        "[[commands]] and Rust-owned process profiles are unsupported",
    )
    require(
        "crates/nexus-skills/src/package.rs",
        "entrypoint SHA-256 mismatch",
        "host-skill-package-v1",
        "package symlink is not allowed",
    )
    require(
        "crates/nexus-skills/src/binary.rs",
        "refusing workspace-shadowed executable",
        "VersionTooOld",
        "VersionTooNew",
        "CapabilitiesMissing",
        "newer than the package-tested version",
        "BINARY_CHECK_CACHE",
    )
    require(
        "crates/nexus-skills/src/process.rs",
        "Command::new(executable)",
        ".env_clear()",
        ".stdin(Stdio::null())",
        "parse_command_line",
        "detect_network_targets",
        "path_like_arguments",
        "shell operators and substitutions are not supported",
    )
    require(
        "crates/nexus-skills/src/runtime.rs",
        'globals.set("host", host.clone())?',
        'globals.set("nexus", host)?',
        "lua.set_memory_limit(",
        "lua.set_interrupt(",
        "lua.sandbox(true)?",
        "PermissionRequestKind::WorkspaceWrite",
        "PermissionRequestKind::OutsidePath",
        "PermissionRequestKind::Network",
        "BinaryUndeclared",
        "declared_binary_id",
        "io.popen supports read mode only",
    )

    rust_sources = "\n".join(text(path) for path in sorted(SKILLS.glob("*.rs")))
    for forbidden in (
        "media.ffmpeg",
        "media.ffprobe",
        "media.magick",
        "media.exiftool",
        "supported_profile",
        "invoke_profile",
        "ExecutionGrant",
        "PermissionPlan",
        '"ffmpeg"',
        '"ffprobe"',
        '"magick"',
        '"exiftool"',
    ):
        assert forbidden not in rust_sources, f"Rust runtime contains {forbidden!r}"
    assert "WorkerStopped" not in rust_sources

    packages = sorted(path for path in (ROOT / "assets/skills").iterdir() if path.is_dir())
    assert packages
    for package in packages:
        check_package(package)

    for path in sorted(ROOT.rglob("*.toml")):
        if not any(part in {".git", "target"} for part in path.parts):
            with path.open("rb") as stream:
                tomllib.load(stream)
    for path in sorted(ROOT.rglob("*.json")):
        if not any(part in {".git", "target"} for part in path.parts):
            json.loads(text(path))

    print("Iteration 33 static validation passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
