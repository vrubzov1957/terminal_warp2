#!/usr/bin/env python3
"""Dependency-free regression contracts for Nexus Terminal iteration 120."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


surface = read("crates/nexus-session/src/terminal_surface.rs")
domain_style = read("crates/nexus-domain/src/style.rs")
theme = read("crates/nexus-ui/src/theme.rs")
project = json.loads(read(".llm/project.json"))
check = read("scripts/check.sh")
fixture = read("tests/fixtures/terminal-sgr-style-120.py")

checks = {
    "primitive alacritty text-attribute bits are mapped independently": (
        "bold: cell.flags.contains(Flags::BOLD)" in surface
        and "faint: cell.flags.contains(Flags::DIM)" in surface
        and "italic: cell.flags.contains(Flags::ITALIC)" in surface
    ),
    "composite bitflag aliases are not used with intersects for bold/dim/italic": (
        "intersects(Flags::BOLD | Flags::BOLD_ITALIC | Flags::DIM_BOLD)" not in surface
        and "intersects(Flags::DIM | Flags::DIM_BOLD)" not in surface
        and "intersects(Flags::ITALIC | Flags::BOLD_ITALIC)" not in surface
    ),
    "unit test covers single and composite SGR attribute isolation": (
        "sgr_text_attributes_do_not_cross_contaminate_composite_bitflags" in surface
        and "style_for(Flags::BOLD)" in surface
        and "style_for(Flags::DIM)" in surface
        and "style_for(Flags::ITALIC)" in surface
        and "style_for(Flags::BOLD_ITALIC)" in surface
        and "style_for(Flags::DIM_BOLD)" in surface
    ),
    "iteration-119 palette values remain unchanged from the accepted legacy visual baseline": (
        "pub const BACKGROUND: RgbColor = RgbColor::from_hex(0x002a_3b4d)" in domain_style
        and "pub const FOREGROUND: RgbColor = RgbColor::from_hex(0x009f_a3a7)" in domain_style
        and "RgbColor::from_hex(0x005e_e561)" in domain_style
        and "RgbColor::from_hex(0x0017_e1dc)" in domain_style
        and "RgbColor::from_hex(0x00e7_d36f)" in domain_style
        and "TerminalPalette::FOREGROUND.to_hex()" in theme
    ),
    "manual terminal fixture isolates SGR 1 2 3 and valid combinations": (
        "bold-only" in fixture
        and "dim-only" in fixture
        and "italic-only" in fixture
        and "bold+italic" in fixture
        and "bold+dim" in fixture
    ),
    "one-authoritative-terminal-model path is preserved": (
        "Term<SurfaceEvents>" in surface
        and "TerminalView" not in read("crates/nexus-session/src/session.rs")
        and "active_transcript" not in read("crates/nexus-terminal/src/projection.rs")
    ),
    "project metadata identifies iteration 120 or later": (
        project.get("project_id") == "nexus-terminal" and project.get("iteration", 0) >= 120
    ),
    "iteration-120 validator is wired into standard check": (
        "python3 scripts/validate-iteration-120.py" in check
    ),
}

failed = [name for name, passed in checks.items() if not passed]
for name, passed in checks.items():
    print(f"{'PASS' if passed else 'FAIL'}: {name}")
if failed:
    print(f"iteration 120 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 120 validation passed: {len(checks)}/{len(checks)}")
