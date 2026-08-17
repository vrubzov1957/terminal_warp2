#!/usr/bin/env python3
"""Small ANSI fixture for frame-atomicity and Braille spinner acceptance.

It deliberately flushes a multi-row redraw in tiny writes. A renderer may receive those writes in
separate PTY reads, but presentation should coalesce them at the frame boundary instead of exposing
a long-lived top-new/bottom-old state. Pass --dec2026 to wrap each frame in synchronized output.
"""
from __future__ import annotations

import argparse
import sys
import time

SPINNER = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏"
ROWS = 10


def write(text: str) -> None:
    sys.stdout.write(text)
    sys.stdout.flush()


def frame(step: int, synchronized: bool) -> None:
    if synchronized:
        write("\x1b[?2026h")
    if step:
        write(f"\x1b[{ROWS}A")
    for row in range(ROWS):
        progress = (step * 3 + row * 7) % 101
        spinner = SPINNER[(step + row) % len(SPINNER)]
        write(f"\r\x1b[2K{spinner} row {row + 1:02d}  {progress:3d}% | 0:00:{step % 60:02d}")
        if row + 1 < ROWS:
            write("\n")
        # Force several producer writes inside one logical visual frame.
        time.sleep(0.0008)
    if synchronized:
        write("\x1b[?2026l")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--dec2026", action="store_true")
    parser.add_argument("--frames", type=int, default=240)
    args = parser.parse_args()
    for step in range(max(1, args.frames)):
        frame(step, args.dec2026)
        time.sleep(1 / 60)
    write("\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
