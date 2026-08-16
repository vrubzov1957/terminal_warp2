#!/usr/bin/env python3
"""Import the bundled-family Unicode fallback ranges from a supplied Warp source snapshot.

Nexus intentionally imports only the three fallback families that it can register deterministically
from its own bundled payloads. Warp ranges assigned to other families stay on Nexus' base/platform
fallback path instead of being silently redirected to the wrong font.
"""

from __future__ import annotations

import argparse
import hashlib
import re
from pathlib import Path

FAMILIES = (
    ("WARP_SYMBOLS2_RANGES", "NOTO_SANS_SYMBOLS_2"),
    ("WARP_NERD_RANGES", "HACK_NERD_FONT"),
    ("WARP_EMOJI_RANGES", "NOTO_COLOR_EMOJI"),
)
ARM_RE = re.compile(r"=>\s*Some\((\w+)\.clone\(\)\)")
RANGE_RE = re.compile(r"'\\u\{([0-9A-Fa-f]+)\}'\.\.='\\u\{([0-9A-Fa-f]+)\}'")


def parse_arms(source: str) -> dict[str, list[tuple[int, int]]]:
    arms: dict[str, list[tuple[int, int]]] = {}
    pending: list[str] = []
    in_match = False
    for line in source.splitlines():
        if "match ch {" in line:
            in_match = True
            pending.clear()
            continue
        if not in_match:
            continue
        pending.append(line)
        match = ARM_RE.search(line)
        if match is None:
            continue
        family = match.group(1)
        ranges: list[tuple[int, int]] = []
        for arm_line in pending:
            for start, end in RANGE_RE.findall(arm_line):
                ranges.append((int(start, 16), int(end, 16)))
        arms[family] = ranges
        pending.clear()
    return arms


def validate_ranges(name: str, ranges: list[tuple[int, int]]) -> None:
    if not ranges:
        raise SystemExit(f"{name}: no ranges found")
    previous_end = -1
    for start, end in ranges:
        if start > end:
            raise SystemExit(f"{name}: invalid range U+{start:04X}..U+{end:04X}")
        if start <= previous_end:
            raise SystemExit(f"{name}: ranges are not strictly sorted/disjoint at U+{start:04X}")
        previous_end = end


def render(source_path: Path, source: bytes, arms: dict[str, list[tuple[int, int]]]) -> str:
    digest = hashlib.sha256(source).hexdigest()
    lines = [
        "//! Generated Unicode fallback ranges imported from the supplied Warp reference.",
        "//!",
        f"//! Source file: `{source_path.name}`; SHA-256 `{digest}`.",
        "//! Only families bundled by Nexus are imported. Other Warp fallback families intentionally",
        "//! remain on the base/platform fallback path rather than being coerced to a different font.",
        "//! Regenerate with `tools/import-warp-terminal-fallback.py` when the reference snapshot changes.",
        "",
    ]
    for const_name, family in FAMILIES:
        ranges = arms.get(family, [])
        validate_ranges(family, ranges)
        lines.append(f"pub(super) const {const_name}: &[(u32, u32)] = &[")
        lines.extend(f"    (0x{start:X}, 0x{end:X})," for start, end in ranges)
        lines.append("];")
        lines.append("")
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path, help="Warp app/src/font_fallback.rs")
    parser.add_argument("output", type=Path, help="Nexus generated Rust output")
    args = parser.parse_args()

    raw = args.source.read_bytes()
    text = raw.decode("utf-8")
    arms = parse_arms(text)
    missing = [family for _, family in FAMILIES if family not in arms]
    if missing:
        raise SystemExit(f"missing expected Warp fallback arms: {', '.join(missing)}")

    output = render(args.source, raw, arms)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(output, encoding="utf-8")

    counts = {family: len(arms[family]) for _, family in FAMILIES}
    print(
        "generated",
        args.output,
        "symbols2=", counts["NOTO_SANS_SYMBOLS_2"],
        "nerd=", counts["HACK_NERD_FONT"],
        "emoji=", counts["NOTO_COLOR_EMOJI"],
    )


if __name__ == "__main__":
    main()
