#!/usr/bin/env python3
"""Manual fixed-column VT fixture for iteration 123.

Run inside Nexus and Warp with the same window geometry. The right edge of every bar/box row must
remain on one terminal column. Plain U+23E9 is included to exercise the GPUI terminal glyph adapter.
"""
from __future__ import annotations

import os
import shutil
import sys
import time

ROW_COUNT = 8
FRAME_COUNT = 180
FRAME_DELAY = 1.0 / 60.0
MEDIA = "⏩"


def write(text: str) -> None:
    sys.stdout.write(text)
    sys.stdout.flush()


def columns() -> int:
    return max(40, shutil.get_terminal_size(fallback=(120, 40)).columns)


def progress_row(index: int, frame: int, width: int) -> str:
    right = f" {100 if index else frame % 100:>3}% | 0:00:{frame % 60:02d} | {MEDIA}"
    prefix = f"│ row {index + 1:02d} frame {frame:03d} "
    bar_width = max(1, width - len(prefix) - len(right))
    return (prefix + ("━" * bar_width) + right)[:width]


def draw(frame: int) -> None:
    width = columns()
    if frame:
        write(f"\x1b[{ROW_COUNT}A")
    for row in range(ROW_COUNT):
        write("\r\x1b[2K" + progress_row(row, frame, width))
        if row + 1 != ROW_COUNT:
            write("\n")


def finish_box() -> None:
    width = columns()
    inner = max(20, width - 2)
    top = "╭" + "─" * inner + "╮"
    middle = "│" + " geometry stable " .ljust(inner) + "│"
    bottom = "╰" + "─" * inner + "╯"
    write("\n" + top[:width] + "\n" + middle[:width] + "\n" + bottom[:width] + "\n")


def main() -> int:
    write("iteration-123 Rich geometry fixture; do not resize the window during the run\n")
    for frame in range(FRAME_COUNT):
        draw(frame)
        time.sleep(FRAME_DELAY)
    finish_box()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
