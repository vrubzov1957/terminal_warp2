#!/usr/bin/env python3
"""Manual tiny-write redraw fixture for iteration 122.

The fixture intentionally clears and rewrites a fixed-height progress region in several flushed PTY
writes. A correct one-model/latest-paint terminal keeps the region height stable while the rows
change. It uses only ANSI and the Python standard library so it can be run on the reference Mac.
"""
from __future__ import annotations

import shutil
import sys
import time

ROW_COUNT = 10
FRAME_COUNT = 240
SPLIT_DELAY = 0.001
FRAME_DELAY = 1 / 60


def emit(text: str) -> None:
    sys.stdout.write(text)
    sys.stdout.flush()


def row_text(frame: int, row: int, width: int) -> str:
    prefix = f"122 frame={frame:03d} row={row:02d} "
    suffix = "✅" if row == ROW_COUNT - 1 else "⠋"
    budget = max(1, width - len(prefix) - 3)
    body = ("=" * min(budget, (frame + row) % max(2, budget))) or "."
    return f"{prefix}{body} {suffix}"[: max(1, width - 1)]


def main() -> None:
    width = max(40, shutil.get_terminal_size((100, 30)).columns)
    for row in range(ROW_COUNT):
        emit(row_text(0, row, width) + ("\n" if row + 1 < ROW_COUNT else ""))

    for frame in range(1, FRAME_COUNT + 1):
        emit(f"\x1b[{ROW_COUNT - 1}A\r")
        for row in range(ROW_COUNT):
            # Split erase and replacement deliberately. The active terminal surface must retain
            # its maximum grid extent instead of shrinking to the last currently nonblank row.
            emit("\x1b[2K")
            time.sleep(SPLIT_DELAY)
            emit(row_text(frame, row, width))
            if row + 1 < ROW_COUNT:
                emit("\n\r")
        time.sleep(FRAME_DELAY)
    emit("\niteration-122 fixture complete\n")


if __name__ == "__main__":
    main()
