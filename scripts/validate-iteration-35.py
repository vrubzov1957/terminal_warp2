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


def source(path: str) -> str:
    return (ROOT / path).read_text()


def require(path: str, needle: str, label: str) -> None:
    if needle not in source(path):
        errors.append(f"{label}: missing {needle!r} in {path}")


pane = source("crates/nexus-ui/src/pane.rs")
manifest = source("crates/nexus-skills/src/manifest.rs")
package = source("crates/nexus-skills/src/package.rs")
runtime = source("crates/nexus-skills/src/runtime.rs")
service = source("crates/nexus-skills/src/service.rs")
config = source("crates/nexus-domain/src/config.rs")

require("crates/nexus-picker/src/lib.rs", "Skills,", "skills picker enum")
require("crates/nexus-ui/src/pane.rs", 'new_text.starts_with("/skill ")', "explicit launcher trigger")
require("crates/nexus-ui/src/pane.rs", 'draft.starts_with("/skill ")', "launcher draft guard")
require("crates/nexus-ui/src/pane.rs", "Selected {} · add arguments or press Enter to run", "insert-only acceptance")
require("crates/nexus-ui/src/pane.rs", "fn open_skill_gui", "host GUI action")
require("crates/nexus-ui/src/pane.rs", "ExternalPaths", "GUI drag and drop")
require("crates/nexus-ui/src/pane.rs", 'id("mini-app-path-drop-zone")', "scrollable path list")
require("crates/nexus-ui/src/pane.rs", "fn skill_gui_arguments", "schema-aware GUI argument binder")
require("crates/nexus-ui/src/pane.rs", "PackageKind::MiniApp", "agent/mini-app GUI separation")
require("crates/nexus-ui/src/pane.rs", "emit_completion_block", "completion block setting")
require("crates/nexus-ui/src/pane.rs", "completed without textual output", "empty result block fallback")
require("crates/nexus-ui/src/pane.rs", ".overflow_y_scroll()", "timeline scroll owner")
require("crates/nexus-ui/src/pane.rs", ".track_scroll(&self.timeline_scroll)", "timeline scroll handle")
require("crates/nexus-ui/src/pane.rs", ".child(div().flex_1().min_h(px(0.0)))", "bottom anchor spacer")

if re.search(r'id\("block-timeline"\)[\s\S]{0,500}overflow_y_scrollbar\(\)', pane):
    errors.append("block timeline must not use the scrollbar wrapper with its external ScrollHandle")
if 'previous_text.is_empty() && new_text == "/"' in pane:
    errors.append("legacy slash-only skill launcher remains active")

for needle, label in (
    ("pub struct SkillArgument", "manifest arguments"),
    ("pub enum SkillArgumentType", "argument types"),
    ("pub struct MiniAppUi", "host UI manifest"),
    ("trigger must be a bare alias", "bare trigger validation"),
    ("multiple argument", "variadic argument validation"),
    ("ui.enabled requires capabilities.ui", "UI capability validation"),
):
    if needle not in manifest:
        errors.append(f"{label}: missing {needle!r}")

for needle, label in (
    ("pub kind: PackageKind", "package kind summary"),
    ("pub minimum_argument_count", "minimum argument metadata"),
    ("pub maximum_argument_count", "maximum argument metadata"),
    ("pub arguments: Arc<[SkillArgument]>", "argument schema summary"),
):
    if needle not in package:
        errors.append(f"{label}: missing {needle!r}")

for needle, label in (
    ('globals.set("arg", arg)', "Lua global arg"),
    ('"arguments"', "host.context.arguments"),
    ("arguments: arguments.clone().into()", "runtime argument state"),
):
    if needle not in runtime:
        errors.append(f"{label}: missing {needle!r}")

if ".normalize_arguments(arguments)" not in service:
    errors.append("service does not validate and normalize manifest arguments")
if "pub emit_completion_block: bool" not in config:
    errors.append("skills completion block config is missing")
if "emit_completion_block = false" not in source("config/nexus.example.toml"):
    errors.append("example config does not document completion blocks")

for package_dir in (ROOT / "assets/skills").iterdir():
    if not package_dir.is_dir() or not (package_dir / "skill.toml").is_file():
        continue
    data = tomllib.loads((package_dir / "skill.toml").read_text())
    trigger = data.get("trigger", "")
    if not trigger or trigger.startswith("/") or any(ch.isspace() for ch in trigger):
        errors.append(f"built-in package trigger is not a bare alias: {package_dir.name}")
    entrypoint = package_dir / data.get("entrypoint", "main.lua")
    expected = data.get("integrity", {}).get("entrypoint_sha256", "").lower()
    actual = hashlib.sha256(entrypoint.read_bytes()).hexdigest()
    if expected != actual:
        errors.append(f"built-in package hash mismatch: {package_dir.name}")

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

if errors:
    print("Iteration 35 validation failed:")
    for error in errors:
        print(f"- {error}")
    sys.exit(1)
print("Iteration 35 static validation passed")
