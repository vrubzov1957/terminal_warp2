#!/usr/bin/env python3
"""Manual/self-check fixture for Warp-compatible terminal fallback width routing (iteration 127)."""
from __future__ import annotations

import argparse
import sys
import time

ROWS = [
    ("nerd-lightning", "A⚡B", "plain U+26A1 should keep B on the next semantic presentation cell"),
    ("emoji-check", "A✅B", "plain mapped emoji should not reserve an extra block column"),
    ("emoji-refresh", "A🔄B", "plain supplementary emoji should use deterministic emoji fallback"),
    ("emoji-fast", "A⏩B", "plain media-control emoji should use deterministic emoji fallback"),
    ("emoji-hourglass", "A⏳B", "plain hourglass should use deterministic emoji fallback"),
    ("symbols2-braille", "A⠋B", "Braille remains Symbols2 and one cell"),
    ("symbols2-command", "A⌘B", "plain Symbols2 glyph remains cell-stable"),
    ("wide-cjk", "A界B", "ordinary CJK must remain two terminal cells"),
    ("complex-emoji", "A👩‍💻B", "ZWJ emoji sequence keeps authoritative model width"),
    ("explicit-vs16", "A✅️B", "explicit emoji presentation keeps model width"),
]


def self_check() -> None:
    expected = {
        "nerd-lightning": "⚡",
        "emoji-check": "✅",
        "emoji-refresh": "🔄",
        "emoji-fast": "⏩",
        "emoji-hourglass": "⏳",
        "symbols2-braille": "⠋",
        "symbols2-command": "⌘",
        "wide-cjk": "界",
        "complex-emoji": "👩‍💻",
    }
    rows = dict((name, text) for name, text, _ in ROWS)
    for name, token in expected.items():
        assert token in rows[name], (name, rows[name])
    assert "\ufe0f" in dict((name, text) for name, text, _ in ROWS)["explicit-vs16"]
    print("iteration-127 fallback-width fixture self-check passed")


def render(frames: int, delay: float) -> None:
    print("Iteration 127 fallback width fixture")
    print("Watch the B column and right border: mapped plain glyphs must not make the row jump.")
    for _ in range(len(ROWS)):
        print()
    sys.stdout.flush()

    for frame in range(frames):
        sys.stdout.write(f"\x1b[{len(ROWS)}A")
        for name, text, note in ROWS:
            sys.stdout.write("\x1b[2K\r")
            sys.stdout.write(f"{name:<20} | {text:<16} | frame={frame:04d} | {note}\n")
        sys.stdout.flush()
        if delay:
            time.sleep(delay)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--frames", type=int, default=180)
    parser.add_argument("--delay", type=float, default=1 / 60)
    args = parser.parse_args()
    if args.check:
        self_check()
    else:
        render(max(1, args.frames), max(0.0, args.delay))
