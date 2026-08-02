#!/usr/bin/env python3
from __future__ import annotations

import hashlib
import json
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
errors: list[str] = []

def require(path: str, needle: str, label: str) -> None:
    text = (ROOT / path).read_text()
    if needle not in text:
        errors.append(f"{label}: missing {needle!r} in {path}")

require("crates/nexus-picker/src/lib.rs", "Skills,", "compile2 overlay variant")
require(
    "crates/nexus-ui/src/pane.rs",
    ".overflow_y_scroll()\n                    .track_scroll(&self.timeline_scroll)",
    "single-owner GPUI timeline scroll",
)
require("crates/nexus-skills/src/command.rs", '"/skill-dev-init"', "developer command parser")
for command in (
    '"update"',
    '"upgrade"',
    '"install"',
    '"uninstall" | "ununstall"',
    '"tap"',
    '"/skill-dev"',
    '"/skill-dev-hash"',
):
    require("crates/nexus-skills/src/command.rs", command, f"skill command {command}")
require("crates/nexus-skills/src/service.rs", "resolve_reference", "deterministic resolver")
require("crates/nexus-skills/src/service.rs", "catalog_lookup", "indexed catalog lookup")
require("crates/nexus-skills/src/service.rs", "ensure_workspace_catalog", "cached package index")
require("crates/nexus-skills/src/service.rs", "AI agent skill detected", "package kind dispatch")
require(
    "crates/nexus-skills/src/service.rs",
    "agent skills cannot execute in the Luau mini-app runtime",
    "agent package runtime isolation",
)
require(
    "crates/nexus-skills/src/package.rs",
    "agent_skill_metadata_does_not_require_luau_entrypoint",
    "agent package metadata regression test",
)
require("crates/nexus-skills/src/service.rs", "local catalog mirror", "catalog fallback logging")
require("crates/nexus-skills/src/development.rs", "replace_integrity_hash", "manifest hash updater")
require("crates/nexus-domain/src/config.rs", "pub skills: SkillsConfig", "skills config")
require("config/nexus.example.toml", "[skills]", "example catalog config")

manifest_source = (ROOT / "crates/nexus-skills/src/manifest.rs").read_text()
for obsolete in ("LegacyFsScope", "LegacyPermissionLevel", "LegacyPermissions"):
    if obsolete in manifest_source:
        errors.append(f"compile2 warning remains: {obsolete}")

pane_source = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
if re.search(r"overflow_y_scrollbar\(\)\s*\.track_scroll\(&self\.timeline_scroll\)", pane_source):
    errors.append("track_scroll still follows overflow_y_scrollbar on the block timeline")

rust_source = "\n".join(
    path.read_text(errors="ignore")
    for path in (ROOT / "crates/nexus-skills/src").glob("*.rs")
)
for forbidden in ("media.ffmpeg", "nexus.ffmpeg", "ffmpeg.convert/v1", "image.convert/v1"):
    if forbidden in rust_source:
        errors.append(f"binary-specific runtime profile returned: {forbidden}")

for path in ROOT.rglob("*.toml"):
    try:
        tomllib.loads(path.read_text())
    except Exception as error:
        errors.append(f"invalid TOML {path.relative_to(ROOT)}: {error}")
for path in ROOT.rglob("*.json"):
    try:
        json.loads(path.read_text())
    except Exception as error:
        errors.append(f"invalid JSON {path.relative_to(ROOT)}: {error}")

for package in (ROOT / "assets/skills").iterdir():
    if not package.is_dir() or not (package / "skill.toml").is_file():
        continue
    manifest = tomllib.loads((package / "skill.toml").read_text())
    entrypoint = package / manifest.get("entrypoint", "main.lua")
    expected = manifest.get("integrity", {}).get("entrypoint_sha256", "").lower()
    actual = hashlib.sha256(entrypoint.read_bytes()).hexdigest()
    if expected != actual:
        errors.append(f"built-in package hash mismatch: {package.name}")

if errors:
    print("Iteration 34 validation failed:")
    for error in errors:
        print(f"- {error}")
    sys.exit(1)
print("Iteration 34 static validation passed")
