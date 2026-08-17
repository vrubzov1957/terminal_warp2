#!/usr/bin/env python3
"""Rich-like exact-width redraw fixture for iteration 121 visual acceptance.

The important property is that every rendered row occupies the full terminal width.
A block renderer that reflows an already-physical terminal row can turn an otherwise
invisible trailing cell into a second blank visual row and make the list jitter.
"""
from __future__ import annotations

import shutil
import sys
import time

CSI = "\x1b["
HIDE_CURSOR = f"{CSI}?25l"
SHOW_CURSOR = f"{CSI}?25h"
CLEAR_LINE = f"{CSI}2K"
ROW_COUNT = 8
FRAME_COUNT = 120
FRAME_DELAY = 1.0 / 30.0


def terminal_width() -> int:
    return max(40, shutil.get_terminal_size(fallback=(120, 36)).columns)


def exact_row(label: str, frame: int, row: int, width: int) -> str:
    percent = (frame * 7 + row * 13) % 101
    elapsed = frame // 30
    suffix = f" {percent:3d}% | 0:00:{elapsed:02d} | >>"
    prefix = f"| {label:<18} "
    available = max(0, width - len(prefix) - len(suffix))
    fill = "=" * min(available, max(1, (available * percent) // 100))
    body = prefix + fill.ljust(available, "-") + suffix
    return body[:width].ljust(width)


def render_frame(frame: int, width: int, first: bool) -> None:
    if not first:
        sys.stdout.write(f"{CSI}{ROW_COUNT}A")
    for row in range(ROW_COUNT):
        sys.stdout.write("\r" + CLEAR_LINE)
        sys.stdout.write(exact_row(f"task-{row + 1:02d}", frame, row, width))
        sys.stdout.write("\r\n")
    sys.stdout.flush()


def main() -> None:
    width = terminal_width()
    sys.stdout.write(HIDE_CURSOR)
    try:
        for frame in range(FRAME_COUNT):
            render_frame(frame, width, frame == 0)
            time.sleep(FRAME_DELAY)
    finally:
        sys.stdout.write(SHOW_CURSOR)
        sys.stdout.write("\niteration-121 exact-width fixture complete\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
