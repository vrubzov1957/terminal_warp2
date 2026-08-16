#!/usr/bin/env python3
"""Small manual fixture for terminal fallback/presentation parity.

The fixture deliberately does not substitute glyphs. It prints the exact Unicode scalars so a
Nexus trace can be compared with the application output and a reference terminal.
"""

from __future__ import annotations

import unicodedata

SAMPLES = [
    ("plain fast-forward", "⏩"),
    ("plain hourglass", "⏳"),
    ("plain circular arrows", "🔄"),
    ("plain warning", "⚠"),
    ("plain check", "✅"),
    ("braille spinner", "⠋"),
    ("fast-forward text selector", "⏩\ufe0e"),
    ("fast-forward emoji selector", "⏩\ufe0f"),
]


def describe(text: str) -> str:
    parts = []
    for char in text:
        parts.append(f"U+{ord(char):04X} {unicodedata.name(char, 'UNKNOWN')}")
    return " + ".join(parts)


def main() -> None:
    print("Nexus/Warp terminal glyph parity fixture (no scalar substitution)")
    for label, text in SAMPLES:
        print(f"{label:30} | {text} | {describe(text)}")
    print()
    print("fixed columns:")
    print("| label                              | pct  | elapsed | glyph |")
    print("| completed item                     | 100% | 0:00:00 | ⏩    |")
    print("| waiting/raw hourglass              |   1% | 0:00:01 | ⏳    |")
    print("| waiting/raw circular arrows        |   1% | 0:00:01 | 🔄    |")


if __name__ == "__main__":
    main()
