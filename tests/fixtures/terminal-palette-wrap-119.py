#!/usr/bin/env python3
"""Iteration 119 regression fixture for ANSI palette, live row geometry and glyph fallback.

Run this inside Nexus and Warp at the same window geometry. The long ASCII rows are deliberately
one cell shorter than the PTY width: a UI-side rewrap using an independently rounded column count
will turn them into two visual rows even though the authoritative terminal grid keeps one row.
"""
from __future__ import annotations

import shutil
import sys


def emit(text: str = "") -> None:
    sys.stdout.write(text + "\r\n")


def padded_row(label: str, width: int) -> str:
    label = label[: max(0, width - 1)]
    return label + "." * max(0, width - len(label))


def main() -> int:
    columns = max(20, shutil.get_terminal_size(fallback=(80, 24)).columns)
    emit(f"PTY columns={columns}; every GEOMETRY row below is {columns - 1} ASCII cells")
    emit("ANSI normal: \x1b[30m0\x1b[31m1\x1b[32m2\x1b[33m3\x1b[34m4\x1b[35m5\x1b[36m6\x1b[37m7\x1b[0m")
    emit("ANSI bright: \x1b[90m8\x1b[91m9\x1b[92m10\x1b[93m11\x1b[94m12\x1b[95m13\x1b[96m14\x1b[97m15\x1b[0m")
    emit("MEDIA plain: X⏩Y X⏳Y | explicit emoji: X⏩️Y X⏳️Y")
    emit("BRAILLE: X⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏Y | CHECK/REFRESH: X✅Y X🔄Y | NERD: X\ue0b0Y")
    for row in range(8):
        emit(padded_row(f"GEOMETRY row={row:02d} ", columns - 1))
    sys.stdout.flush()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
